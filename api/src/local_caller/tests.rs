use std::{
    io::{BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use activity_log_core::{
    diagnostics,
    model::{BackendError, BackendErrorKind, ConnectionId, LogsResponse, ProviderStatus, Source},
    profile::Profile,
    provider::{
        connection::{Connection, ConnectionLocation, ConnectionValues},
        current_os,
    },
    runtime::{Collector, FixSurface, Host},
};
use rocket::{
    fairing::AdHoc,
    http::{ContentType, Header, Status},
    local::asynchronous::{Client, LocalRequest, LocalResponse},
};

use super::{DEV_API_PORT, DEV_DASHBOARD_PORT, Endpoint, Loopback, Refusal, dev_dashboard_port};
use crate::{
    listener, spawner,
    testing::{API_PORT, LOGS, LOOPBACK, addressed, local, served, served_as},
    tests::{fixture_providers, settle},
};

const MARCH_FIRST_WEEK: &str = r#"{"start":"2026-03-01T00:00:00Z","end":"2026-03-06T00:00:00Z"}"#;

/// A name the server is not called by, at its port.
const ANOTHER_NAME: &str = "evil.example:3000";

/// A page that is not the server's.
const ANOTHER_ORIGIN: &str = "http://evil.example";

fn origin(value: &'static str) -> Header<'static> {
    Header::new("Origin", value)
}

/// A caller on another machine.
fn elsewhere() -> SocketAddr {
    "192.0.2.7:50000".parse().unwrap()
}

async fn client() -> Client {
    client_as(Profile::Installed, API_PORT).await
}

async fn client_as(profile: Profile, port: u16) -> Client {
    let host = Host::fixed(&[], spawner());
    Client::tracked(served_as(host, profile, port))
        .await
        .unwrap()
}

/// Checks `response` is the typed refusal, for `reason`.
async fn refused(response: LocalResponse<'_>, reason: Refusal) {
    assert_eq!(response.status(), Status::Forbidden);
    assert_eq!(response.content_type(), Some(ContentType::JSON));
    let error: BackendError = response.into_json().await.expect("an error body");
    assert_eq!(error.kind, BackendErrorKind::Forbidden);
    assert_eq!(error.message, reason.message());
}

/// Every mounted route as a request that matches it, with no peer and no `Host` yet.
fn each_route(client: &Client) -> Vec<LocalRequest<'_>> {
    client
        .rocket()
        .routes()
        .map(|route| {
            let request = client.req(route.method, route.uri.to_string());
            match &route.format {
                Some(format) => request.header(ContentType(format.clone())),
                None => request,
            }
        })
        .collect()
}

#[rocket::async_test]
async fn every_route_refuses_what_the_policy_refuses() {
    let client = client().await;
    assert_eq!(client.rocket().routes().count(), 9);

    for request in each_route(&client) {
        let response = request.dispatch().await;
        refused(response, Refusal::Peer).await;
    }
    for request in each_route(&client) {
        let response = local(request).remote(elsewhere()).dispatch().await;
        refused(response, Refusal::Peer).await;
    }
    for request in each_route(&client) {
        let response = addressed(request, ANOTHER_NAME)
            .remote(LOOPBACK)
            .dispatch()
            .await;
        refused(response, Refusal::Host).await;
    }
    for request in each_route(&client) {
        let response = local(request)
            .header(origin(ANOTHER_ORIGIN))
            .dispatch()
            .await;
        refused(response, Refusal::Origin).await;
    }
}

#[rocket::async_test]
async fn no_route_refuses_a_program_on_this_machine() {
    // One of the routes clears the log.
    let _logs = LOGS.lock().await;
    let client = client().await;

    for request in each_route(&client) {
        let response = local(request).dispatch().await;
        assert_ne!(response.status(), Status::Forbidden);
    }
}

#[rocket::async_test]
async fn a_caller_is_the_sockets_peer_whatever_its_headers_say() {
    let client = client().await;
    let providers = || local(client.get("/api/providers"));

    for header in ["X-Real-IP", "X-Forwarded-For", "Forwarded"] {
        let response = providers()
            .remote(elsewhere())
            .header(Header::new(header, "127.0.0.1"))
            .dispatch()
            .await;
        refused(response, Refusal::Peer).await;
    }
    // Nor does a header that names another caller turn a local one away.
    let response = providers()
        .header(Header::new("X-Real-IP", "192.0.2.7"))
        .header(Header::new("X-Forwarded-Host", ANOTHER_NAME))
        .dispatch()
        .await;
    assert_eq!(response.status(), Status::Ok);
}

#[rocket::async_test]
async fn a_request_is_for_the_server_only_by_a_loopback_name_at_its_port() {
    let client = client().await;
    let providers = |host: &str| addressed(client.get("/api/providers"), host).remote(LOOPBACK);

    for host in [
        "localhost:3000",
        "LOCALHOST:3000",
        "127.0.0.1:3000",
        "[::1]:3000",
    ] {
        let response = providers(host).dispatch().await;
        assert_eq!(response.status(), Status::Ok, "{host}");
    }
    for host in [
        "localhost",
        "localhost:3001",
        "localhost:3200",
        "localhost:",
        "localhost:03000",
        "user@localhost:3000",
        "localhost.:3000",
        "localhost.evil.example:3000",
        "localhost:3000.evil.example",
        ANOTHER_NAME,
    ] {
        let response = providers(host).dispatch().await;
        refused(response, Refusal::Host).await;
    }
    // A forwarding header names the server; the request is still for another.
    let response = providers(ANOTHER_NAME)
        .header(Header::new("X-Forwarded-Host", "localhost:3000"))
        .dispatch()
        .await;
    refused(response, Refusal::Host).await;
}

#[rocket::async_test]
async fn a_request_needs_one_host_that_rocket_routes_by() {
    let client = client().await;
    let providers = || client.get("/api/providers").remote(LOOPBACK);
    let host = |value: &'static str| Header::new("Host", value);
    let routed = |value: &'static str| rocket::http::uri::Host::parse(value).unwrap();

    let none = providers().dispatch().await;
    refused(none, Refusal::Host).await;

    let twice = addressed(providers(), "localhost:3000")
        .header(host("localhost:3000"))
        .dispatch()
        .await;
    refused(twice, Refusal::Host).await;

    // HTTP/2 has `:authority` in place of the header: with it alone a request is refused, and
    // with a header that names another server too.
    let mut authority_only = providers();
    authority_only
        .inner_mut()
        .set_host(routed("localhost:3000"));
    refused(authority_only.dispatch().await, Refusal::Host).await;

    let mut disagreeing = providers().header(host("localhost:3000"));
    disagreeing
        .inner_mut()
        .set_host(routed("evil.example:3000"));
    refused(disagreeing.dispatch().await, Refusal::Host).await;

    let mut agreeing = providers().header(host("localhost:3000"));
    agreeing.inner_mut().set_host(routed("LOCALHOST:3000"));
    assert_eq!(agreeing.dispatch().await.status(), Status::Ok);
}

#[rocket::async_test]
async fn a_page_is_answered_only_from_the_servers_own_origin() {
    let client = client().await;
    let providers = |host: &str| addressed(client.get("/api/providers"), host).remote(LOOPBACK);

    for (host, page) in [
        ("localhost:3000", "http://localhost:3000"),
        ("LOCALHOST:3000", "http://localhost:3000"),
        ("127.0.0.1:3000", "http://127.0.0.1:3000"),
        ("[::1]:3000", "http://[::1]:3000"),
    ] {
        let response = providers(host).header(origin(page)).dispatch().await;
        assert_eq!(response.status(), Status::Ok, "{host} from {page}");
    }
    for page in [
        ANOTHER_ORIGIN,
        "null",
        "",
        "http://localhost",
        "http://localhost:3001",
        "http://127.0.0.1:3000",
        "https://localhost:3000",
        "HTTP://localhost:3000",
        "http://LOCALHOST:3000",
        "http://localhost:3000/",
        "http://localhost:3000?",
        "http://user@localhost:3000",
        "http://localhost:03000",
        "http://localhost.evil.example:3000",
        "http://localhost:3000, http://localhost:3000",
    ] {
        let response = providers("localhost:3000")
            .header(origin(page))
            .dispatch()
            .await;
        refused(response, Refusal::Origin).await;
    }
    let twice = providers("localhost:3000")
        .header(origin("http://localhost:3000"))
        .header(origin("http://localhost:3000"))
        .dispatch()
        .await;
    refused(twice, Refusal::Origin).await;
}

/// A browser leaves port 80 out of an origin, whether or not the `Host` names it.
#[rocket::async_test]
async fn a_server_on_port_80_is_named_with_or_without_its_port() {
    let client = client_as(Profile::Installed, 80).await;
    let providers = |host: &str| addressed(client.get("/api/providers"), host).remote(LOOPBACK);

    for host in ["localhost", "localhost:80", "LOCALHOST:80"] {
        let response = providers(host)
            .header(origin("http://localhost"))
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::Ok, "{host}");
    }
    let written_out = providers("localhost:80")
        .header(origin("http://localhost:80"))
        .dispatch()
        .await;
    refused(written_out, Refusal::Origin).await;
}

#[rocket::async_test]
async fn only_the_dev_api_answers_the_dev_dashboards_proxy() {
    /// A read as the dev dashboard's proxy sends it on: the browser's `Host` and `Origin`.
    fn proxied(client: &Client) -> LocalRequest<'_> {
        addressed(client.get("/api/providers"), "localhost:3200")
            .remote(LOOPBACK)
            .header(origin("http://localhost:3200"))
    }

    let dev_api = client_as(Profile::Dev, DEV_API_PORT).await;
    assert_eq!(proxied(&dev_api).dispatch().await.status(), Status::Ok);

    for (profile, port) in [
        (Profile::Dev, API_PORT),
        (Profile::Dev, DEV_API_PORT + 1),
        (Profile::Installed, DEV_API_PORT),
        (Profile::Installed, API_PORT),
    ] {
        let client = client_as(profile, port).await;
        refused(proxied(&client).dispatch().await, Refusal::Host).await;
    }
}

#[test]
fn the_dev_dashboard_is_paired_with_the_dev_api_alone() {
    for (profile, api_port, expected) in [
        (Profile::Dev, DEV_API_PORT, Some(DEV_DASHBOARD_PORT)),
        (Profile::Dev, API_PORT, None),
        (Profile::Dev, DEV_DASHBOARD_PORT, None),
        (Profile::Installed, DEV_API_PORT, None),
        (Profile::Installed, API_PORT, None),
    ] {
        assert_eq!(
            dev_dashboard_port(profile, api_port),
            expected,
            "{profile:?} on {api_port}"
        );
    }
}

/// The ports the guard pairs are the ones the dev scripts start.
#[test]
fn the_dev_pairing_is_the_dev_scripts() {
    let angular: serde_json::Value =
        serde_json::from_str(include_str!("../../../dashboard/angular.json")).unwrap();
    let serve = &angular["projects"]["dashboard"]["architect"]["serve"];
    assert_eq!(serve["options"]["port"], DEV_DASHBOARD_PORT);

    let package: serde_json::Value =
        serde_json::from_str(include_str!("../../../package.json")).unwrap();
    let api_dev = package["scripts"]["api:dev"].as_str().unwrap();
    assert!(api_dev.contains(&format!("PORT={DEV_API_PORT} ")));
    assert!(api_dev.contains("ACTIVITY_LOG_PROFILE=dev"));

    // The proxy sends to the listener's own address: a name may resolve to another one.
    let proxy = include_str!("../../../dashboard/proxy.conf.mjs");
    let address = listener(DEV_API_PORT).address;
    assert!(proxy.contains(&format!("target: 'http://{address}:{DEV_API_PORT}'")));
}

#[test]
fn a_host_reads_as_its_endpoint_only_written_as_it_reads_back() {
    let at = |name: Loopback, port: u16| Some(Endpoint { name, port });
    for (raw, expected) in [
        ("localhost:3000", at(Loopback::Localhost, 3000)),
        ("LocalHost:3000", at(Loopback::Localhost, 3000)),
        ("127.0.0.1:3000", at(Loopback::V4, 3000)),
        ("[::1]:3000", at(Loopback::V6, 3000)),
        ("localhost", at(Loopback::Localhost, 80)),
        ("localhost:80", at(Loopback::Localhost, 80)),
        ("localhost:", None),
        ("localhost:03000", None),
        ("localhost:3000/", None),
        (" localhost:3000", None),
        ("localhost:3000 ", None),
        ("user@localhost:3000", None),
        ("user:secret@localhost:3000", None),
        ("localhost.:3000", None),
        ("localhost.evil.example:3000", None),
        ("127.0.0.1.evil.example:3000", None),
        ("[::ffff:127.0.0.1]:3000", None),
        ("0.0.0.0:3000", None),
        ("evil.example:3000", None),
        ("", None),
    ] {
        assert_eq!(Endpoint::of_host(raw), expected, "{raw:?}");
    }
}

#[test]
fn an_origin_reads_as_its_endpoint_only_as_a_browser_writes_it() {
    let at = |name: Loopback, port: u16| Some(Endpoint { name, port });
    for (raw, expected) in [
        ("http://localhost:3000", at(Loopback::Localhost, 3000)),
        ("http://127.0.0.1:3000", at(Loopback::V4, 3000)),
        ("http://[::1]:3000", at(Loopback::V6, 3000)),
        ("http://localhost", at(Loopback::Localhost, 80)),
        ("http://localhost:80", None),
        ("http://LOCALHOST:3000", None),
        ("HTTP://localhost:3000", None),
        ("https://localhost:3000", None),
        ("http://localhost:3000/", None),
        ("http://localhost:3000?", None),
        ("http://localhost:", None),
        ("http://localhost:03000", None),
        ("http://user@localhost:3000", None),
        ("http://evil.example", None),
        ("localhost:3000", None),
        ("null", None),
        ("", None),
    ] {
        assert_eq!(Endpoint::of_origin(raw), expected, "{raw:?}");
    }
}

/// A browser sends `Origin` with every change. Without one, a change is refused only when the
/// browser itself says another site asked for it.
#[rocket::async_test]
async fn a_change_without_an_origin_is_refused_when_the_browser_says_another_site_sent_it() {
    let client = client().await;
    let collect = || {
        local(client.post("/api/collect"))
            .header(ContentType::JSON)
            .body(MARCH_FIRST_WEEK)
    };
    let site = |value: &'static str| Header::new("Sec-Fetch-Site", value);

    for value in ["cross-site", "same-site", "SAME-ORIGIN", ""] {
        let response = collect().header(site(value)).dispatch().await;
        refused(response, Refusal::CrossSite).await;
    }
    for value in ["same-origin", "none"] {
        let response = collect().header(site(value)).dispatch().await;
        assert_ne!(response.status(), Status::Forbidden, "{value}");
    }
    // A program on this machine sends neither header.
    assert_ne!(collect().dispatch().await.status(), Status::Forbidden);
    // A read changes nothing, and its answer goes to no page of another origin.
    let read = local(client.get("/api/providers"))
        .header(site("cross-site"))
        .dispatch()
        .await;
    assert_eq!(read.status(), Status::Ok);
}

/// Counts the collections it is asked for.
fn counting(calls: &Arc<AtomicUsize>) -> Collector {
    let calls = calls.clone();
    Arc::new(move |_options, plans, _progress| {
        calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { settle(plans).await })
    })
}

#[rocket::async_test]
async fn a_refused_collect_starts_no_collection() {
    let calls = Arc::new(AtomicUsize::new(0));
    let host = Host::with_collector(
        counting(&calls),
        fixture_providers(),
        spawner(),
        FixSurface::Web,
        current_os(),
    );
    let client = Client::tracked(served(host)).await.unwrap();
    let collect = || {
        local(client.post("/api/collect"))
            .header(ContentType::JSON)
            .body(MARCH_FIRST_WEEK)
    };

    let response = collect().header(origin(ANOTHER_ORIGIN)).dispatch().await;
    refused(response, Refusal::Origin).await;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    // A browser that sends no `Origin` still says another site asked.
    let response = collect()
        .header(Header::new("Sec-Fetch-Site", "cross-site"))
        .dispatch()
        .await;
    refused(response, Refusal::CrossSite).await;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let activity = local(client.get("/api/activity")).dispatch().await;
    assert_eq!(activity.status(), Status::ServiceUnavailable);

    // The same collect from this machine runs, so the count above is the refusal's.
    assert_ne!(collect().dispatch().await.status(), Status::Forbidden);
    for _ in 0..50 {
        if calls.load(Ordering::SeqCst) == 1 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the collection never started");
}

/// The providers part of the runtime state, its stamp included.
async fn providers_state(client: &Client) -> serde_json::Value {
    let state: serde_json::Value = local(client.get("/api/runtime-state"))
        .dispatch()
        .await
        .into_json()
        .await
        .unwrap();
    state["providers"].clone()
}

/// Waits until the host shows no source as being checked. A host runs each check on a task of
/// its own, the startup check included, and publishes the result whenever it is in: a snapshot
/// taken meanwhile changes without any request.
async fn checks_settled(client: &Client) {
    let host = client.rocket().state::<Host>().expect("the host");
    let mut published = host.subscribe();
    let settled = published.wait_for(|state| {
        let providers = &state.providers.value.providers;
        providers
            .iter()
            .all(|provider| provider.status != ProviderStatus::Checking)
    });
    tokio::time::timeout(Duration::from_secs(30), settled)
        .await
        .expect("the checks settle")
        .expect("the host publishes");
}

#[rocket::async_test]
async fn a_refused_recheck_checks_nothing() {
    let calendar = Connection::new(
        ConnectionId::new(Source::Calendar, "team"),
        "Team",
        ConnectionLocation::Local,
        ConnectionValues::default(),
    );
    let client = Client::tracked(served(Host::fixed(&[calendar], spawner())))
        .await
        .unwrap();
    let recheck = || {
        local(client.post("/api/connections/recheck"))
            .header(ContentType::JSON)
            .body(r#"{"source":"calendar","name":"team"}"#)
    };

    // With the startup check in, only a recheck changes the providers.
    checks_settled(&client).await;
    let before = providers_state(&client).await;
    assert_ne!(before["providers"]["providers"][0]["status"], "checking");

    let response = recheck().header(origin(ANOTHER_ORIGIN)).dispatch().await;
    refused(response, Refusal::Origin).await;
    assert_eq!(providers_state(&client).await, before);

    // The same recheck from this machine is taken: the source is checked again, under a later
    // revision, and the check runs to its end.
    let response = recheck().dispatch().await;
    assert_eq!(response.status(), Status::Ok);
    let answer: serde_json::Value = response.into_json().await.unwrap();
    assert_eq!(answer["providers"][0]["status"], "checking");
    let installed = answer["stamp"]["revision"].as_u64().unwrap();
    assert!(installed > before["revision"].as_u64().unwrap());
    checks_settled(&client).await;
    let after = providers_state(&client).await;
    assert_ne!(after["providers"]["providers"][0]["status"], "checking");
    assert!(after["revision"].as_u64().unwrap() > installed);
}

async fn logged(client: &Client, message: &str) -> bool {
    let body: LogsResponse = local(client.get("/api/logs"))
        .dispatch()
        .await
        .into_json()
        .await
        .expect("logs json");
    body.entries.iter().any(|entry| entry.message == message)
}

/// Rocket routes a form's `POST` by its `_method` field, so a page of another site can ask for
/// a `DELETE` with a form, which a browser sends without asking first.
#[rocket::async_test]
async fn a_refused_delete_keeps_the_log_also_sent_as_a_form() {
    const LINE: &str = "a_refused_delete_keeps_the_log_also_sent_as_a_form";
    let _logs = LOGS.lock().await;
    let client = client().await;
    diagnostics::warn("tests", LINE);
    let form = || {
        local(client.post("/api/logs"))
            .header(ContentType::Form)
            .body("_method=delete")
    };

    let direct = local(client.delete("/api/logs"))
        .header(origin(ANOTHER_ORIGIN))
        .dispatch()
        .await;
    refused(direct, Refusal::Origin).await;
    let from_a_page = form().header(origin(ANOTHER_ORIGIN)).dispatch().await;
    refused(from_a_page, Refusal::Origin).await;
    let without_origin = form()
        .header(Header::new("Sec-Fetch-Site", "cross-site"))
        .dispatch()
        .await;
    refused(without_origin, Refusal::CrossSite).await;
    assert!(logged(&client, LINE).await);

    // From this machine the form is routed as before.
    assert_eq!(form().dispatch().await.status(), Status::NoContent);
    assert!(!logged(&client, LINE).await);
}

/// The guard runs after routing and before payload decoding. A refusal takes precedence
/// over payload errors and leaves unmatched requests alone.
#[rocket::async_test]
async fn a_refusal_comes_after_the_route_and_before_the_body() {
    fn from_a_page(request: LocalRequest<'_>) -> LocalRequest<'_> {
        local(request).header(origin(ANOTHER_ORIGIN))
    }
    async fn kind_of(response: LocalResponse<'_>) -> BackendErrorKind {
        let error: BackendError = response.into_json().await.expect("an error body");
        error.kind
    }
    let client = client().await;

    for body in [r#"{"start":"#, r#"{"from":"2026-03-01"}"#] {
        let response = from_a_page(client.post("/api/collect"))
            .header(ContentType::JSON)
            .body(body)
            .dispatch()
            .await;
        refused(response, Refusal::Origin).await;
    }
    let export = from_a_page(client.post("/api/export"))
        .header(ContentType::JSON)
        .body("{}")
        .dispatch()
        .await;
    refused(export, Refusal::Origin).await;

    let plain = from_a_page(client.post("/api/collect"))
        .header(ContentType::Plain)
        .body(MARCH_FIRST_WEEK)
        .dispatch()
        .await;
    assert_eq!(plain.status(), Status::NotFound);
    assert_eq!(kind_of(plain).await, BackendErrorKind::NotFound);
    let unknown = from_a_page(client.get("/api/nothing-here"))
        .dispatch()
        .await;
    assert_eq!(unknown.status(), Status::NotFound);
    assert_eq!(kind_of(unknown).await, BackendErrorKind::NotFound);

    for (body, status) in [
        (r#"{"start":"#, Status::BadRequest),
        (r#"{"from":"2026-03-01"}"#, Status::UnprocessableEntity),
    ] {
        let response = local(client.post("/api/collect"))
            .header(ContentType::JSON)
            .body(body)
            .dispatch()
            .await;
        assert_eq!(response.status(), status);
        assert_eq!(kind_of(response).await, BackendErrorKind::InvalidRequest);
    }
}

/// A refused event stream is one answer the dashboard reads the kind of, not a stream.
#[rocket::async_test]
async fn a_refused_event_stream_is_the_typed_refusal() {
    let client = client().await;

    let response = local(client.get("/api/events"))
        .header(origin(ANOTHER_ORIGIN))
        .dispatch()
        .await;

    refused(response, Refusal::Origin).await;
}

#[test]
fn the_listener_is_this_machine_and_takes_no_header_for_a_peer() {
    let config = listener(API_PORT);

    assert!(config.address.is_loopback());
    assert_eq!(config.port, API_PORT);
    assert_eq!(config.ip_header, None);
}

/// The server on a socket of its own, for what only a request hyper parsed shows.
struct Listening {
    port: u16,
    shutdown: rocket::Shutdown,
}

async fn listening() -> Listening {
    listening_to(Host::fixed(&[], spawner())).await
}

async fn listening_to(host: Host) -> Listening {
    let (sent, bound) = tokio::sync::oneshot::channel();
    let config = rocket::Config {
        shutdown: rocket::config::Shutdown {
            ctrlc: false,
            force: false,
            ..Default::default()
        },
        // Any free port: the guard reads the one that was bound.
        ..listener(0)
    };
    let rocket = served(host)
        .configure(config)
        .attach(AdHoc::on_liftoff("bound port", move |rocket| {
            Box::pin(async move {
                let _ = sent.send(rocket.config().port);
            })
        }))
        .ignite()
        .await
        .expect("the server ignites");
    let shutdown = rocket.shutdown();
    tokio::spawn(rocket.launch());
    Listening {
        port: bound.await.expect("the server lifts off"),
        shutdown,
    }
}

/// A `GET` of `path` as its bytes, each header as written.
fn get(path: &str, version: &str, headers: &[Vec<u8>]) -> Vec<u8> {
    let mut request = format!("GET {path} HTTP/{version}\r\n").into_bytes();
    for header in headers {
        request.extend_from_slice(header);
        request.extend_from_slice(b"\r\n");
    }
    request.extend_from_slice(b"Connection: close\r\n\r\n");
    request
}

/// A collect as its bytes, each header as written.
fn post_collect(headers: &[Vec<u8>]) -> Vec<u8> {
    let length = MARCH_FIRST_WEEK.len();
    let mut request = b"POST /api/collect HTTP/1.1\r\n".to_vec();
    for header in headers {
        request.extend_from_slice(header);
        request.extend_from_slice(b"\r\n");
    }
    request.extend_from_slice(
        format!("Content-Type: application/json\r\nContent-Length: {length}\r\n").as_bytes(),
    );
    request.extend_from_slice(b"Connection: close\r\n\r\n");
    request.extend_from_slice(MARCH_FIRST_WEEK.as_bytes());
    request
}

fn host(value: &str) -> Vec<u8> {
    format!("Host: {value}").into_bytes()
}

/// Sends `request` as written and reads the answer's lines until `wanted` takes one.
async fn answer<T: Send + 'static>(
    port: u16,
    request: Vec<u8>,
    wanted: impl Fn(&str) -> Option<T> + Send + 'static,
) -> T {
    tokio::task::spawn_blocking(move || {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("it connects");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream.write_all(&request).expect("the request is sent");
        let mut lines = BufReader::new(stream).lines();
        loop {
            let line = lines
                .next()
                .expect("the answer ends before the line")
                .expect("a line");
            if let Some(found) = wanted(&line) {
                return found;
            }
        }
    })
    .await
    .expect("the request ran")
}

/// The status of the server's answer to `request`.
async fn status(port: u16, request: Vec<u8>) -> u16 {
    answer(port, request, |line| {
        let code = line.strip_prefix("HTTP/1.")?.split(' ').nth(1)?;
        code.parse().ok()
    })
    .await
}

#[rocket::async_test]
async fn a_request_on_a_socket_is_judged_by_the_host_it_sent() {
    let server = listening().await;
    let port = server.port;
    let here = format!("localhost:{port}");
    let providers = "/api/providers";

    for name in [
        here.clone(),
        format!("LOCALHOST:{port}"),
        format!("127.0.0.1:{port}"),
        format!("[::1]:{port}"),
    ] {
        let request = get(providers, "1.1", &[host(&name)]);
        assert_eq!(status(port, request).await, 200, "{name}");
    }
    for headers in [
        vec![host(&here), host(&here)],
        vec![host(&here), host("evil.example")],
        vec![host("evil.example"), host(&here)],
        vec![host(&format!("evil.example:{port}"))],
        vec![host(&format!("user@localhost:{port}"))],
        vec![host(&format!("localhost:0{port}"))],
        vec![host(&format!("localhost:{}", port.wrapping_add(1)))],
        vec![host("localhost:")],
        vec![host("localhost")],
        // Rocket drops a value that is no UTF-8 and routes by the first `Host`: the one left
        // is not the one routed by.
        vec![b"Host: \xff".to_vec(), host(&here)],
    ] {
        let request = get(providers, "1.1", &headers);
        assert_eq!(status(port, request).await, 403, "{headers:?}");
    }
    // HTTP/1.0 needs no `Host`.
    assert_eq!(status(port, get(providers, "1.0", &[])).await, 403);

    server.shutdown.notify();
}

/// The limit of a guard that sees what Rocket's parser shows it: a second `Host` that is no
/// UTF-8 is dropped before the guard, which then sees one. No browser sends two.
#[rocket::async_test]
async fn a_second_host_that_is_no_utf8_is_not_seen() {
    let server = listening().await;
    let port = server.port;
    let here = format!("localhost:{port}");

    let request = get(
        "/api/providers",
        "1.1",
        &[host(&here), b"Host: \xff".to_vec()],
    );

    assert_eq!(status(port, request).await, 200);
    server.shutdown.notify();
}

/// Where the guard's promise ends on a direct connection: Rocket drops a header whose value is
/// no UTF-8 before any guard runs, so the guard judges the request as if that header was not
/// sent. What it does see it still judges, and a browser that says another site asked is
/// refused without any `Origin`. No browser writes such a header, the dev proxy refuses one
/// (`scripts/dev-proxy.test.mjs`), and a caller on another machine is refused by its peer
/// before any header is read: what is left is a program on this machine, which the guard
/// never kept out.
#[rocket::async_test]
async fn an_origin_that_is_no_utf8_is_judged_as_not_sent() {
    let calls = Arc::new(AtomicUsize::new(0));
    let started = Arc::new(tokio::sync::Notify::new());
    let collector: Collector = {
        let (calls, started) = (calls.clone(), started.clone());
        Arc::new(move |_options, plans, _progress| {
            calls.fetch_add(1, Ordering::SeqCst);
            started.notify_one();
            Box::pin(async move { settle(plans).await })
        })
    };
    let server = listening_to(Host::with_collector(
        collector,
        fixture_providers(),
        spawner(),
        FixSurface::Web,
        current_os(),
    ))
    .await;
    let port = server.port;
    let here = host(&format!("localhost:{port}"));
    let own_page = format!("Origin: http://localhost:{port}").into_bytes();
    let another_page = format!("Origin: {ANOTHER_ORIGIN}").into_bytes();
    let unreadable = b"Origin: \xff".to_vec();
    let another_site = b"Sec-Fetch-Site: cross-site".to_vec();
    let providers = "/api/providers";

    // A read: the unreadable `Origin` is not seen, alone or beside the server's own.
    for headers in [
        vec![here.clone(), unreadable.clone()],
        vec![here.clone(), own_page.clone(), unreadable.clone()],
        vec![here.clone(), unreadable.clone(), own_page.clone()],
    ] {
        let request = get(providers, "1.1", &headers);
        assert_eq!(status(port, request).await, 200, "{headers:?}");
    }
    // The `Origin` that is seen is judged as ever, and so are two that are seen.
    for headers in [
        vec![here.clone(), another_page.clone(), unreadable.clone()],
        vec![here.clone(), unreadable.clone(), another_page.clone()],
        vec![
            here.clone(),
            own_page.clone(),
            unreadable.clone(),
            own_page.clone(),
        ],
    ] {
        let request = get(providers, "1.1", &headers);
        assert_eq!(status(port, request).await, 403, "{headers:?}");
    }

    // A change: refused, and nothing collected, where another page is seen or the browser says
    // another site asked, whatever else is unreadable.
    for headers in [
        vec![here.clone(), another_page.clone(), unreadable.clone()],
        vec![here.clone(), unreadable.clone(), another_site.clone()],
        vec![here.clone(), another_site.clone()],
    ] {
        assert_eq!(
            status(port, post_collect(&headers)).await,
            403,
            "{headers:?}"
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    // The deviation: with nothing else to judge by, a change whose only `Origin` is unreadable
    // is a program's on this machine, as one without `Origin` is, and is taken.
    let taken = status(port, post_collect(&[here.clone(), unreadable.clone()])).await;
    assert!(matches!(taken, 200 | 202));
    tokio::time::timeout(Duration::from_secs(30), started.notified())
        .await
        .expect("the collection starts");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    // Fetch metadata that is unreadable is not seen either.
    let unreadable_site = b"Sec-Fetch-Site: \xff".to_vec();
    let taken = status(port, post_collect(&[here, unreadable_site])).await;
    assert!(matches!(taken, 200 | 202));

    server.shutdown.notify();
}

#[rocket::async_test]
async fn the_event_stream_on_a_socket_starts_for_a_local_program_only() {
    let server = listening().await;
    let port = server.port;
    let events = |name: String| get("/api/events", "1.1", &[host(&name)]);

    let for_another = events(format!("evil.example:{port}"));
    assert_eq!(status(port, for_another).await, 403);

    let first = answer(port, events(format!("localhost:{port}")), |line| {
        let event = line.strip_prefix("event:")?;
        Some(event.trim().to_string())
    })
    .await;
    assert_eq!(first, "state");

    server.shutdown.notify();
}
