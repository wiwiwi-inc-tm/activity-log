use std::{
    collections::HashMap,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use activity_log_core::{
    model::{BackendErrorKind, RunOutcome},
    profile::Profile,
    vault::Secrets,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::Duration as WallDuration;
use minisign::KeyPair;
use semver::Version;
use serde_json::{Value, json};
use tauri::{
    App, Listener, WebviewWindow, WebviewWindowBuilder,
    test::{MockRuntime, mock_builder, mock_context, noop_assets},
    utils::config::BundleType,
};
use tauri_plugin_updater::Error;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::{Notify, mpsc},
    task::JoinHandle,
    time::{advance, timeout},
};

use super::{plugin::failure_of, *};
use crate::{app_state::AppState, tests::DIAGNOSTICS};

const INSTALLED: &str = "1.1.0";
const NEXT: &str = "1.3.0";
const PAYLOAD: &[u8] = b"Activity Log update test payload";
const TEST_WAIT: Duration = Duration::from_secs(10);

#[derive(Clone)]
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// The reply waits until notified.
    gate: Option<Arc<Notify>>,
    /// Never replies; says the request arrived.
    stall: Option<Arc<Notify>>,
}

impl Reply {
    fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body: body.into(),
            gate: None,
            stall: None,
        }
    }

    fn status(status: u16) -> Self {
        Self {
            status,
            ..Self::ok(Vec::new())
        }
    }

    fn redirect(location: &str) -> Self {
        Self {
            headers: vec![("Location".into(), location.into())],
            ..Self::status(302)
        }
    }

    fn stall(arrived: &Arc<Notify>) -> Self {
        Self {
            stall: Some(arrived.clone()),
            ..Self::status(200)
        }
    }

    fn after(mut self, gate: &Arc<Notify>) -> Self {
        self.gate = Some(gate.clone());
        self
    }
}

/// A loopback server whose answers a test can change while the app runs.
struct TestServer {
    url: String,
    routes: Arc<Mutex<HashMap<String, Reply>>>,
    requests: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

impl TestServer {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let routes = Arc::new(Mutex::new(HashMap::<String, Reply>::new()));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let task = tokio::spawn({
            let (routes, requests) = (routes.clone(), requests.clone());
            async move {
                loop {
                    let (stream, _) = listener.accept().await.unwrap();
                    let (routes, requests) = (routes.clone(), requests.clone());
                    tokio::spawn(async move {
                        let mut stream = BufReader::new(stream);
                        let mut line = String::new();
                        if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let path = line.split_whitespace().nth(1).unwrap().to_owned();
                        loop {
                            let mut header = String::new();
                            let count = stream.read_line(&mut header).await.unwrap();
                            if count == 0 || header == "\r\n" {
                                break;
                            }
                        }
                        requests.lock().unwrap().push(path.clone());
                        let reply = routes.lock().unwrap().get(&path).cloned();
                        let reply = reply.unwrap_or_else(|| Reply::status(404));
                        if let Some(arrived) = &reply.stall {
                            arrived.notify_one();
                            std::future::pending::<()>().await;
                        }
                        if let Some(gate) = &reply.gate {
                            gate.notified().await;
                        }
                        let mut head = format!(
                            "HTTP/1.1 {} Test\r\nConnection: close\r\nContent-Length: {}\r\n",
                            reply.status,
                            reply.body.len()
                        );
                        for (name, value) in &reply.headers {
                            head.push_str(&format!("{name}: {value}\r\n"));
                        }
                        head.push_str("\r\n");
                        let _ = stream.write_all(head.as_bytes()).await;
                        let _ = stream.write_all(&reply.body).await;
                    });
                }
            }
        });
        Self {
            url,
            routes,
            requests,
            task,
        }
    }

    fn route(&self, path: &str, reply: Reply) {
        self.routes.lock().unwrap().insert(path.into(), reply);
    }

    fn count(&self, path: &str) -> usize {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|request| *request == path)
            .count()
    }

    fn endpoint(&self) -> Url {
        format!("{}/latest.json", self.url).parse().unwrap()
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// How a test release's installer is signed.
#[derive(Clone, Copy)]
enum Signed<'a> {
    For(&'a str),
    WithoutVersion,
    ByAnotherKey,
}

/// Every key the plugin may look the installer up by: an unpatched test binary reports no
/// bundle on some systems and `App` on macOS.
fn platform_keys() -> Vec<String> {
    let base = tauri_plugin_updater::target().unwrap();
    ["nsis", "msi", "app", "appimage", "deb", "rpm"]
        .iter()
        .map(|installer| format!("{base}-{installer}"))
        .chain([base.clone()])
        .collect()
}

fn manifest(version: &str, url: &str, signature: &str, notes: Option<&str>) -> Value {
    let platforms = platform_keys()
        .into_iter()
        .map(|key| (key, json!({ "url": url, "signature": signature })))
        .collect::<serde_json::Map<_, _>>();
    let mut manifest = json!({ "version": version, "platforms": platforms });
    if let Some(notes) = notes {
        manifest["notes"] = json!(notes);
    }
    manifest
}

struct Fixture {
    app: App<MockRuntime>,
    main: WebviewWindow<MockRuntime>,
    updates: Arc<Updates>,
    server: TestServer,
    key: KeyPair,
    installs: Arc<AtomicUsize>,
    events: mpsc::UnboundedReceiver<UpdateInfo>,
}

impl Fixture {
    async fn new(
        delivery: Result<UpdateDelivery, UpdatesOff>,
        transport: Transport,
        refuse: impl Fn() -> Error + Send + Sync + 'static,
    ) -> Self {
        let server = TestServer::start().await;
        let key = KeyPair::generate_unencrypted_keypair().unwrap();
        let pubkey = STANDARD.encode(key.pk.to_box().unwrap().to_string());
        let mut context = mock_context(noop_assets());
        context.package_info_mut().version = Version::parse(INSTALLED).unwrap();
        context.config_mut().plugins.0.insert(
            "updater".into(),
            json!({ "pubkey": pubkey, "requireSignedVersion": true }),
        );
        let app = mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .invoke_handler(crate::tests::handler())
            .build(context)
            .unwrap();
        let installs = Arc::new(AtomicUsize::new(0));
        let updates = Updates::new(
            INSTALLED.into(),
            delivery,
            server.endpoint(),
            transport,
            Box::new({
                let installs = installs.clone();
                move |_, _| {
                    installs.fetch_add(1, Ordering::SeqCst);
                    Err(refuse())
                }
            }),
        );
        app.manage(updates.clone());
        let main = WebviewWindowBuilder::new(&app, MAIN_WINDOW, Default::default())
            .build()
            .unwrap();
        let (send, events) = mpsc::unbounded_channel();
        main.listen(UPDATE_EVENT, move |event| {
            let _ = send.send(serde_json::from_str(event.payload()).unwrap());
        });
        Self {
            app,
            main,
            updates,
            server,
            key,
            installs,
            events,
        }
    }

    async fn installed_here() -> Self {
        Self::new(
            Ok(UpdateDelivery::InPlace),
            Transport::LoopbackHttp,
            io_error,
        )
        .await
    }

    fn signature(&self, bytes: &[u8], signed: Signed) -> String {
        let other;
        let (key, comment) = match signed {
            Signed::For(version) => (&self.key, format!("timestamp:0\tversion:{version}")),
            Signed::WithoutVersion => (&self.key, "timestamp:0".into()),
            Signed::ByAnotherKey => {
                other = KeyPair::generate_unencrypted_keypair().unwrap();
                (&other, format!("timestamp:0\tversion:{NEXT}"))
            }
        };
        let signature = minisign::sign(Some(&key.pk), &key.sk, bytes, Some(&comment), None);
        STANDARD.encode(signature.unwrap().to_string())
    }

    /// Announces `version` with an installer signed as `signed`, and serves that installer.
    fn serve(&self, version: &str, signed: Signed, notes: Option<&str>) {
        let signature = self.signature(PAYLOAD, signed);
        let url = format!("{}/update", self.server.url);
        let manifest = manifest(version, &url, &signature, notes);
        self.server
            .route("/latest.json", Reply::ok(manifest.to_string()));
        self.server.route("/update", Reply::ok(PAYLOAD));
    }

    fn serve_next(&self) {
        self.serve(NEXT, Signed::For(NEXT), None);
    }

    async fn ipc(&self, command: &'static str, body: Value) -> Result<UpdateInfo, BackendError> {
        let main = self.main.clone();
        let result =
            tokio::task::spawn_blocking(move || crate::tests::invoke_json(&main, command, body))
                .await
                .unwrap();
        result
            .map(|value| value.deserialize().unwrap())
            .map_err(|error| serde_json::from_value(error).unwrap())
    }

    async fn check(&self) -> Result<UpdateInfo, BackendError> {
        self.ipc("check_for_update", json!({})).await
    }

    async fn download(&self, version: &str) -> Result<UpdateInfo, BackendError> {
        self.ipc(
            "download_update",
            json!({ "request": { "version": version } }),
        )
        .await
    }

    async fn install(&self, version: &str) -> Result<UpdateInfo, BackendError> {
        self.ipc(
            "install_update",
            json!({ "request": { "version": version } }),
        )
        .await
    }

    /// The next event whose state matches, and every event before it.
    async fn events_until(&mut self, matches: impl Fn(&UpdateState) -> bool) -> Vec<UpdateInfo> {
        self.events_within(TEST_WAIT, matches).await
    }

    async fn events_within(
        &mut self,
        wait: Duration,
        matches: impl Fn(&UpdateState) -> bool,
    ) -> Vec<UpdateInfo> {
        timeout(wait, async {
            let mut seen = Vec::new();
            loop {
                let info = self.events.recv().await.unwrap();
                let done = matches(&info.state);
                seen.push(info);
                if done {
                    return seen;
                }
            }
        })
        .await
        .unwrap()
    }

    async fn event(&mut self, matches: impl Fn(&UpdateState) -> bool) -> UpdateState {
        self.events_until(matches).await.pop().unwrap().state
    }

    /// The state the running check, download or install ends in.
    async fn settled(&mut self) -> UpdateState {
        self.settled_within(TEST_WAIT).await
    }

    async fn settled_within(&mut self, wait: Duration) -> UpdateState {
        let seen = self
            .events_within(wait, |state| {
                !matches!(
                    state,
                    UpdateState::Checking { .. }
                        | UpdateState::Downloading { .. }
                        | UpdateState::Installing { .. }
                )
            })
            .await;
        seen.last().unwrap().state.clone()
    }

    async fn available(&mut self) -> UpdateOffer {
        self.check().await.unwrap();
        match self.settled().await {
            UpdateState::Available { offer } => offer,
            state => panic!("{state:?}"),
        }
    }

    async fn ready(&mut self, version: &str) {
        self.download(version).await.unwrap();
        let state = self.settled().await;
        assert!(matches!(state, UpdateState::Ready { .. }), "{state:?}");
    }

    /// Move only the UTC completion timestamp. Tokio keeps the original completion instant.
    fn set_wall_elapsed(&self, elapsed: WallDuration) {
        self.updates.snapshot().last_check.as_mut().unwrap().at = (Utc::now() - elapsed).into();
    }

    /// The next poll, a day after the last check: it starts a check at once, so a
    /// longer interval fails here rather than at the held clock's limit.
    async fn poll_overdue(&self) {
        let before = self.updates.info().revision;
        self.backdate_last_check();
        advance_and_yield(CHECK_POLL).await;
        assert!(
            self.updates.info().revision > before,
            "the overdue poll did not check"
        );
    }

    fn backdate_last_check(&self) {
        // Just past a day, written out rather than read from the constant it checks.
        self.set_wall_elapsed(WallDuration::minutes(24 * 60 + 1));
    }
}

/// An address nothing listens on.
async fn closed_address() -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap()
}

/// Advance paused Tokio time and let the tasks it woke run without waiting for I/O.
async fn advance_and_yield(duration: Duration) {
    advance(duration).await;
    for _ in 0..5 {
        tokio::task::yield_now().await;
    }
}

fn io_error() -> Error {
    Error::Io(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
}

fn kind(result: Result<UpdateInfo, BackendError>) -> BackendErrorKind {
    result.unwrap_err().kind
}

fn failed(state: &UpdateState) -> Option<(UpdateFailure, Option<&str>)> {
    match state {
        UpdateState::Failed { failure, offer } => {
            Some((*failure, offer.as_ref().map(|offer| offer.version.as_str())))
        }
        _ => None,
    }
}

/// Keeps paused time from jumping past the client's timeouts while loopback I/O is pending:
/// Tokio does not auto-advance while a blocking task runs.
struct HeldClock(Option<std::sync::mpsc::Sender<()>>, JoinHandle<()>);

impl HeldClock {
    fn hold() -> Self {
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let task = tokio::task::spawn_blocking(move || {
            let _ = wait.recv_timeout(TEST_WAIT * 3);
        });
        Self(Some(release), task)
    }

    async fn release(mut self) {
        drop(self.0.take());
        (&mut self.1).await.unwrap();
    }
}

#[test]
fn stable_newer_offers_only_a_strictly_newer_stable_version() {
    let installed = Version::parse("1.2.3").unwrap();
    for (offered, newer) in [
        ("1.2.4", true),
        ("2.0.0-rc.1", false),
        ("1.2.3", false),
        ("1.2.3+repack", false),
        ("1.2.4+build.7", true),
        ("1.2.2", false),
    ] {
        assert_eq!(
            plugin::stable_newer(&installed, &Version::parse(offered).unwrap()),
            newer,
            "{offered}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn startup_emits_available_within_ten_seconds() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::installed_here().await;
    fixture.serve_next();
    let clock = HeldClock::hold();
    let start = Instant::now();
    let task = tokio::spawn(
        fixture
            .updates
            .clone()
            .schedule(fixture.app.handle().clone(), start + FIRST_CHECK),
    );
    advance(FIRST_CHECK - Duration::from_millis(1)).await;
    assert_eq!(fixture.server.count("/latest.json"), 0);
    advance(Duration::from_millis(2)).await;
    let state = fixture
        .event(|state| matches!(state, UpdateState::Available { .. }))
        .await;
    assert!(start.elapsed() <= TEST_WAIT);
    assert_eq!(fixture.updates.info().revision, 2);
    assert!(matches!(state, UpdateState::Available { offer } if offer.version == NEXT));
    assert_eq!(fixture.server.count("/latest.json"), 1);
    assert_eq!(fixture.server.count("/update"), 0);
    task.abort();
    clock.release().await;
}

/// The daily check keeps running while an offer is shown or failed, so a newer release
/// replaces it, and a withdrawn one leaves nothing to offer. A failed check counts as a check.
#[tokio::test(start_paused = true)]
async fn the_daily_check_replaces_a_shown_or_failed_offer() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::installed_here().await;
    fixture.serve_next();
    let clock = HeldClock::hold();
    let app = fixture.app.handle().clone();
    let task = tokio::spawn(
        fixture
            .updates
            .clone()
            .schedule(app.clone(), Instant::now() + FIRST_CHECK),
    );
    advance(FIRST_CHECK).await;
    fixture
        .event(|state| matches!(state, UpdateState::Available { offer } if offer.version == NEXT))
        .await;

    // Not now: nothing is sent. Until 24 hours have passed the poll does not check again,
    // and the offer stays.
    fixture.serve("1.4.0", Signed::For("1.4.0"), None);
    let shown = fixture.updates.info();
    advance_and_yield(CHECK_POLL).await;
    assert_eq!(fixture.updates.info(), shown);
    // The rule is a day, written out here rather than read from the constant it checks.
    fixture.set_wall_elapsed(WallDuration::minutes(24 * 60 - 1));
    advance_and_yield(CHECK_POLL).await;
    assert_eq!(fixture.updates.info(), shown);
    assert_eq!(fixture.server.count("/latest.json"), 1);

    fixture.poll_overdue().await;
    let seen = fixture
        .events_until(|state| matches!(state, UpdateState::Available { .. }))
        .await;
    assert!(matches!(
        &seen[0].state,
        UpdateState::Checking { offer: Some(offer) } if offer.version == NEXT
    ));
    assert!(matches!(
        &seen.last().unwrap().state,
        UpdateState::Available { offer } if offer.version == "1.4.0"
    ));

    // A withdrawn asset fails the download and keeps the offer...
    fixture.server.route("/update", Reply::status(404));
    fixture.updates.download(&app, "1.4.0").unwrap();
    let state = fixture.settled().await;
    assert_eq!(
        failed(&state),
        Some((UpdateFailure::Unavailable, Some("1.4.0")))
    );
    // ...until the next day's check finds the release that replaced it.
    fixture.serve("1.5.0", Signed::For("1.5.0"), None);
    fixture.poll_overdue().await;
    let state = fixture.settled().await;
    assert!(matches!(state, UpdateState::Available { offer } if offer.version == "1.5.0"));

    // The host answered 503. Only a typed offline failure gets an hourly retry.
    fixture.server.route("/latest.json", Reply::status(503));
    fixture.poll_overdue().await;
    let state = fixture.settled().await;
    assert_eq!(
        failed(&state),
        Some((UpdateFailure::Unavailable, Some("1.5.0")))
    );
    let shown = fixture.updates.info();
    let checks = fixture.server.count("/latest.json");
    advance_and_yield(Duration::from_secs(60 * 60)).await;
    assert_eq!(fixture.updates.info(), shown);
    assert_eq!(fixture.server.count("/latest.json"), checks);

    // The release is withdrawn back to the installed version: nothing is offered.
    fixture.serve(INSTALLED, Signed::For(INSTALLED), None);
    fixture.poll_overdue().await;
    assert!(matches!(
        fixture.settled().await,
        UpdateState::Idle {
            checked_at: Some(_)
        }
    ));
    task.abort();
    clock.release().await;
}

#[tokio::test(start_paused = true)]
async fn offline_retries_an_hour_after_each_completion_then_returns_to_daily() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::installed_here().await;
    let clock = HeldClock::hold();
    let arrived = Arc::new(Notify::new());
    fixture.server.route("/latest.json", Reply::stall(&arrived));
    let task = tokio::spawn(
        fixture
            .updates
            .clone()
            .schedule(fixture.app.handle().clone(), Instant::now() + FIRST_CHECK),
    );
    advance(FIRST_CHECK).await;
    for count in 1..=2 {
        timeout(TEST_WAIT, arrived.notified()).await.unwrap();
        advance(Duration::from_secs(61)).await;
        assert_eq!(
            failed(&fixture.settled().await),
            Some((UpdateFailure::Offline, None))
        );
        let before = fixture.updates.info();
        advance_and_yield(Duration::from_secs(59 * 60)).await;
        assert_eq!(fixture.updates.info(), before);
        assert_eq!(fixture.server.count("/latest.json"), count);
        if count == 2 {
            fixture.serve_next();
        }
        advance(Duration::from_secs(60)).await;
    }
    assert!(matches!(
        fixture.settled().await,
        UpdateState::Available { .. }
    ));
    assert_eq!(fixture.server.count("/latest.json"), 3);

    // Correct UTC backwards. Monotonic time still makes the next check due at 24 h.
    fixture.set_wall_elapsed(-WallDuration::days(2));
    let before = fixture.updates.info();
    advance_and_yield(Duration::from_secs(24 * 3600 - 60)).await;
    assert_eq!(fixture.updates.info(), before);
    advance(Duration::from_secs(60)).await;
    assert!(matches!(
        fixture.settled().await,
        UpdateState::Available { .. }
    ));
    assert_eq!(fixture.server.count("/latest.json"), 4);
    task.abort();
    clock.release().await;
}

#[tokio::test(start_paused = true)]
async fn suspend_past_an_offline_deadline_checks_once_without_advancing_an_hour() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::installed_here().await;
    let clock = HeldClock::hold();
    let arrived = Arc::new(Notify::new());
    fixture.server.route("/latest.json", Reply::stall(&arrived));
    let app = fixture.app.handle().clone();
    fixture.updates.check(&app).unwrap();
    timeout(TEST_WAIT, arrived.notified()).await.unwrap();
    advance(Duration::from_secs(61)).await;
    assert_eq!(
        failed(&fixture.settled().await),
        Some((UpdateFailure::Offline, None))
    );
    fixture.serve_next();
    fixture.set_wall_elapsed(WallDuration::seconds(3601));
    let first = Instant::now() + Duration::from_secs(60);
    let task = tokio::spawn(fixture.updates.clone().schedule(app.clone(), first));
    advance(Duration::from_secs(60)).await;
    assert!(matches!(
        fixture.settled().await,
        UpdateState::Available { .. }
    ));
    let shown = fixture.updates.info();
    for _ in 0..3 {
        fixture.updates.poll(&app);
    }
    assert_eq!(fixture.updates.info(), shown);
    assert_eq!(fixture.server.count("/latest.json"), 2);
    task.abort();
    clock.release().await;
}

#[tokio::test(start_paused = true)]
async fn manual_completion_resets_startup_and_overdue_polls_reserve_once() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::installed_here().await;
    let clock = HeldClock::hold();
    let app = fixture.app.handle().clone();
    fixture.serve_next();
    let task = tokio::spawn(
        fixture
            .updates
            .clone()
            .schedule(app.clone(), Instant::now() + FIRST_CHECK),
    );
    fixture.updates.check(&app).unwrap();
    fixture.settled().await;
    let shown = fixture.updates.info();
    advance_and_yield(FIRST_CHECK).await;
    assert_eq!(fixture.updates.info(), shown);

    // Suspend past several UTC deadlines with only one monotonic poll elapsed.
    fixture.set_wall_elapsed(WallDuration::days(7));
    let gate = Arc::new(Notify::new());
    fixture
        .server
        .route("/latest.json", Reply::status(204).after(&gate));
    advance_and_yield(Duration::from_secs(60)).await;
    assert!(matches!(
        fixture.updates.check(&app),
        Err(UpdateCommandError::Busy)
    ));
    for _ in 0..3 {
        assert_eq!(fixture.updates.poll(&app), Duration::from_secs(60));
    }
    gate.notify_one();
    assert!(matches!(
        fixture.settled().await,
        UpdateState::Idle {
            checked_at: Some(_)
        }
    ));
    assert_eq!(fixture.server.count("/latest.json"), 2);
    fixture.updates.poll(&app);
    assert_eq!(fixture.updates.info().revision, shown.revision + 2);

    fixture.backdate_last_check();
    fixture.server.route("/latest.json", Reply::status(204));
    fixture.updates.check(&app).unwrap();
    fixture.updates.poll(&app);
    fixture.settled().await;
    fixture.updates.poll(&app);
    assert_eq!(fixture.updates.info().revision, shown.revision + 4);
    assert_eq!(fixture.server.count("/latest.json"), 3);
    task.abort();
    clock.release().await;
}

#[tokio::test(start_paused = true)]
async fn the_dev_profile_makes_no_requests_and_refuses_every_command() {
    let _log = DIAGNOSTICS.lock().await;
    let fixture = Fixture::new(
        location::delivery(None, Some(&BundleType::Nsis), Profile::Dev),
        Transport::LoopbackHttp,
        io_error,
    )
    .await;
    fixture.serve_next();
    // `start` spawns no schedule for an updater that is off; one run anyway checks nothing.
    let task = tokio::spawn(
        fixture
            .updates
            .clone()
            .schedule(fixture.app.handle().clone(), Instant::now() + FIRST_CHECK),
    );
    advance(CHECK_INTERVAL).await;
    task.abort();
    assert_eq!(
        fixture.updates.info().state,
        UpdateState::Off {
            reason: UpdatesOff::DevProfile
        }
    );
    assert_eq!(
        kind(fixture.check().await),
        BackendErrorKind::InvalidRequest
    );
    assert_eq!(
        kind(fixture.download(NEXT).await),
        BackendErrorKind::InvalidRequest
    );
    assert_eq!(
        kind(fixture.install(NEXT).await),
        BackendErrorKind::InvalidRequest
    );
    assert_eq!(fixture.server.requests.lock().unwrap().len(), 0);
}

/// Each refusal comes from the plugin's own verification in `download`, with the app's
/// configured key and `requireSignedVersion`, online.
#[tokio::test]
async fn a_bad_signature_is_never_ready_or_installed() {
    let _log = DIAGNOSTICS.lock().await;
    for (case, signed, tamper) in [
        ("altered payload", Signed::For(NEXT), true),
        ("another key", Signed::ByAnotherKey, false),
        ("another signed version", Signed::For("1.2.0"), false),
        ("no signed version", Signed::WithoutVersion, false),
    ] {
        let mut fixture = Fixture::installed_here().await;
        fixture.serve(NEXT, signed, None);
        if tamper {
            let mut altered = PAYLOAD.to_vec();
            altered[0] ^= 1;
            fixture.server.route("/update", Reply::ok(altered));
        }
        fixture.available().await;
        fixture.download(NEXT).await.unwrap();
        let seen = fixture.events_until(|state| failed(state).is_some()).await;
        assert!(
            seen.iter()
                .all(|info| !matches!(info.state, UpdateState::Ready { .. })),
            "{case}"
        );
        assert_eq!(
            failed(&seen.last().unwrap().state),
            Some((UpdateFailure::BadSignature, Some(NEXT))),
            "{case}"
        );
        assert_eq!(
            kind(fixture.install(NEXT).await),
            BackendErrorKind::Conflict
        );
        assert_eq!(fixture.installs.load(Ordering::SeqCst), 0, "{case}");
        assert_eq!(fixture.server.count("/update"), 1, "{case}");
    }
}

#[tokio::test]
async fn equal_older_repacked_and_prerelease_versions_are_not_offered() {
    let _log = DIAGNOSTICS.lock().await;
    for version in [INSTALLED, "1.0.0", "1.1.0+repack", "1.2.0-rc.1"] {
        let mut fixture = Fixture::installed_here().await;
        fixture.serve(version, Signed::For(version), None);
        fixture.check().await.unwrap();
        assert!(
            matches!(
                fixture.settled().await,
                UpdateState::Idle {
                    checked_at: Some(_)
                }
            ),
            "{version}"
        );
        assert_eq!(
            kind(fixture.download(version).await),
            BackendErrorKind::Conflict
        );
        assert_eq!(
            kind(fixture.install(version).await),
            BackendErrorKind::Conflict
        );
        assert_eq!(fixture.server.count("/update"), 0);
        assert_eq!(fixture.installs.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn the_release_notes_reach_the_offer_and_blank_notes_are_absent() {
    let _log = DIAGNOSTICS.lock().await;
    for (notes, expected) in [
        (
            Some("### Features\n- Updates"),
            Some("### Features\n- Updates"),
        ),
        (Some("  \n"), None),
        (None, None),
    ] {
        let mut fixture = Fixture::installed_here().await;
        fixture.serve(NEXT, Signed::For(NEXT), notes);
        let offer = fixture.available().await;
        assert_eq!(offer.notes.as_deref(), expected);
        assert_eq!(
            offer.release_page,
            "https://github.com/wiwiwi-inc-tm/activity-log/releases/tag/v1.3.0"
        );
        let wire = serde_json::to_value(&offer).unwrap();
        assert_eq!(wire.get("notes").is_some(), expected.is_some(), "{wire}");
    }
}

/// `https_only` reaches the plugin's client through `configure_client`: an `http` endpoint is
/// refused before any request is sent.
#[tokio::test]
async fn https_only_refuses_a_plain_http_endpoint() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture =
        Fixture::new(Ok(UpdateDelivery::InPlace), Transport::HttpsOnly, io_error).await;
    fixture.serve_next();
    fixture.check().await.unwrap();
    assert_eq!(
        failed(&fixture.settled().await),
        Some((UpdateFailure::Unavailable, None))
    );
    assert_eq!(fixture.server.requests.lock().unwrap().len(), 0);
}

/// The plugin applies the same HTTPS policy to the asset URL from the unsigned manifest.
#[tokio::test]
async fn https_only_refuses_a_plain_http_asset() {
    let _log = DIAGNOSTICS.lock().await;
    let fixture = Fixture::new(Ok(UpdateDelivery::InPlace), Transport::HttpsOnly, io_error).await;
    let url = format!("{}/update", fixture.server.url);
    let signature = fixture.signature(PAYLOAD, Signed::For(NEXT));
    fixture.server.route("/update", Reply::ok(PAYLOAD));

    // Restore the offer locally so only the asset URL is exercised.
    let endpoint = update::manifest_url();
    let update = plugin::updater(fixture.app.handle(), endpoint, Transport::HttpsOnly)
        .unwrap()
        .restore_update(manifest(NEXT, &url, &signature, None))
        .unwrap()
        .unwrap();
    let error = timeout(TEST_WAIT, update.download(|_, _| {}, || {}))
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(
        &error,
        Error::Reqwest(e) if e.is_builder()
            && e.url().is_some_and(|rejected| rejected.as_str() == url.as_str())
    ));
    assert_eq!(failure_of(&error), UpdateFailure::Unavailable);
    assert_eq!(fixture.server.requests.lock().unwrap().len(), 0);
}

/// Redaction is the product here, so the logged text is asserted.
#[tokio::test]
async fn logs_carry_no_address_or_signature() {
    let _log = DIAGNOSTICS.lock().await;
    let logged = |secret: &str| {
        diagnostics::entries()
            .iter()
            .any(|entry| entry.message.contains(secret))
    };

    // A redirect's signed query, in the error of a redirect the client refuses.
    let mut fixture = Fixture::installed_here().await;
    fixture.serve_next();
    fixture.server.route(
        "/update",
        Reply::redirect("ftp://127.0.0.1/asset?sig=REDIRECT-SECRET"),
    );
    fixture.available().await;
    fixture.download(NEXT).await.unwrap();
    assert_eq!(
        failed(&fixture.settled().await),
        Some((UpdateFailure::Unavailable, Some(NEXT)))
    );
    assert!(logged("Update download failed"));
    assert!(!logged("REDIRECT-SECRET"));

    // A manifest field that does not parse, which serde quotes in its message.
    let mut fixture = Fixture::installed_here().await;
    let bad = manifest(NEXT, "asset?sig=MANIFEST-SECRET", "c2ln", None);
    fixture
        .server
        .route("/latest.json", Reply::ok(bad.to_string()));
    fixture.check().await.unwrap();
    assert_eq!(
        failed(&fixture.settled().await),
        Some((UpdateFailure::Unavailable, None))
    );
    assert!(!logged("MANIFEST-SECRET"));
    assert!(logged("The update manifest is not valid"));

    // A signature that is not UTF-8, which the plugin's error holds whole.
    let mut fixture = Fixture::installed_here().await;
    let signature = STANDARD.encode(b"\xffSIGNATURE-SECRET");
    let manifest = manifest(
        NEXT,
        &format!("{}/update", fixture.server.url),
        &signature,
        None,
    );
    fixture
        .server
        .route("/latest.json", Reply::ok(manifest.to_string()));
    fixture.server.route("/update", Reply::ok(PAYLOAD));
    fixture.available().await;
    fixture.download(NEXT).await.unwrap();
    assert_eq!(
        failed(&fixture.settled().await),
        Some((UpdateFailure::BadSignature, Some(NEXT)))
    );
    assert!(!logged(&signature));
    assert!(logged("The update signature is not valid UTF-8"));
}

/// A cause that is itself a reqwest error, as a refused redirect's is, keeps its address out.
#[tokio::test]
async fn a_nested_reqwest_error_is_described_without_its_address() {
    #[derive(Debug)]
    struct Refused(reqwest::Error);
    impl std::fmt::Display for Refused {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("error following redirect")
        }
    }
    impl std::error::Error for Refused {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }
    let closed = closed_address().await;
    let nested = reqwest::Client::new()
        .get(format!("http://{closed}/asset?sig=NESTED-SECRET"))
        .send()
        .await
        .unwrap_err();
    assert!(nested.to_string().contains("NESTED-SECRET"));
    let detail = plugin::describe(&Refused(nested));
    assert!(detail.starts_with("error following redirect: "), "{detail}");
    assert!(!detail.contains("NESTED-SECRET"), "{detail}");
}

/// A download redirected to a server that stalls ends at the client's read timeout, and the
/// Logs entry carries neither address's query.
#[tokio::test(start_paused = true)]
async fn a_download_stalled_after_a_redirect_times_out_without_logging_a_query() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::installed_here().await;
    let clock = HeldClock::hold();
    let app = fixture.app.handle().clone();
    let origin = format!("{}/update?sig=ORIGIN-SECRET", fixture.server.url);
    let signature = fixture.signature(PAYLOAD, Signed::For(NEXT));
    let release = manifest(NEXT, &origin, &signature, None);
    fixture
        .server
        .route("/latest.json", Reply::ok(release.to_string()));
    fixture.server.route(
        "/update?sig=ORIGIN-SECRET",
        Reply::redirect(&format!("{}/asset?sig=REDIRECT-SECRET", fixture.server.url)),
    );
    let arrived = Arc::new(Notify::new());
    fixture
        .server
        .route("/asset?sig=REDIRECT-SECRET", Reply::stall(&arrived));
    fixture.updates.check(&app).unwrap();
    assert!(matches!(
        fixture.settled().await,
        UpdateState::Available { .. }
    ));
    fixture.updates.download(&app, NEXT).unwrap();
    // A download that ends before it stalls (the redirect missed) fails here at once; the
    // held clock lets nothing else time out.
    tokio::select! {
        () = arrived.notified() => {}
        state = fixture.settled() => panic!("the download ended before it stalled: {state:?}"),
    }
    // Only the client's read timeout is left to end the download: let paused time reach it.
    clock.release().await;
    let state = fixture.settled_within(Duration::from_secs(60 * 60)).await;
    assert_eq!(failed(&state), Some((UpdateFailure::Offline, Some(NEXT))));
    let messages = diagnostics::entries()
        .into_iter()
        .map(|entry| entry.message)
        .collect::<Vec<_>>();
    assert!(
        messages
            .iter()
            .any(|message| message.starts_with("Update download failed")),
        "{messages:?}"
    );
    assert!(
        messages.iter().all(|message| !message.contains("SECRET")),
        "{messages:?}"
    );
}

#[tokio::test]
async fn failures_map_by_variant_and_transport_kind() {
    use UpdateFailure::{BadSignature, Failed, NotWritable, PackageManagerRefused, Unavailable};

    let _log = DIAGNOSTICS.lock().await;
    let reqwest_error = |client: reqwest::Client, url: String| async move {
        Error::Reqwest(client.get(url).send().await.unwrap_err())
    };
    let closed = closed_address().await;
    let refused = reqwest_error(reqwest::Client::new(), format!("http://{closed}/")).await;
    assert_eq!(failure_of(&refused), UpdateFailure::Offline);

    let stalled = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = stalled.local_addr().unwrap();
    let held = tokio::spawn(async move {
        let (_stream, _) = stalled.accept().await.unwrap();
        std::future::pending::<()>().await
    });
    let client = reqwest::Client::builder()
        .read_timeout(Duration::from_millis(50))
        .build()
        .unwrap();
    let timed_out = reqwest_error(client, format!("http://{address}/")).await;
    assert_eq!(failure_of(&timed_out), UpdateFailure::Offline);
    held.abort();

    // A missing manifest and one that is not JSON, through the plugin's `check`.
    for reply in [Reply::status(404), Reply::ok("<html>")] {
        let mut fixture = Fixture::installed_here().await;
        fixture.server.route("/latest.json", reply);
        fixture.check().await.unwrap();
        assert_eq!(
            failed(&fixture.settled().await),
            Some((UpdateFailure::Unavailable, None))
        );
    }

    let serialization = Error::Serialization(serde_json::from_str::<Value>("{").unwrap_err());
    for (error, failure) in [
        (serialization, Unavailable),
        (Error::ReleaseNotFound, Unavailable),
        (Error::Network("404".into()), Unavailable),
        (Error::TargetsNotFound(vec![]), Unavailable),
        (
            Error::Minisign(minisign_verify::Error::InvalidSignature),
            BadSignature,
        ),
        (
            Error::Base64(base64::DecodeError::InvalidLength(1)),
            BadSignature,
        ),
        (Error::SignatureUtf8("x".into()), BadSignature),
        (
            Error::SignedVersionMismatch {
                signed: "1.2.0".into(),
                announced: NEXT.into(),
            },
            BadSignature,
        ),
        (Error::MissingSignedVersion, BadSignature),
        (Error::TempDirNotOnSameMountPoint, NotWritable),
        (
            Error::Io(std::io::ErrorKind::ReadOnlyFilesystem.into()),
            NotWritable,
        ),
        (Error::PackageInstallFailed, PackageManagerRefused),
        (Error::DebInstallFailed, PackageManagerRefused),
        (Error::AuthenticationFailed, PackageManagerRefused),
        (io_error(), Failed),
        (
            Error::PreviousAppNotRestored(PathBuf::from("/tmp/old")),
            Failed,
        ),
        (Error::InvalidUpdaterFormat, Failed),
    ] {
        assert_eq!(failure_of(&error), failure, "{error:?}");
    }
}

#[test]
fn installer_admission_depends_on_delivery_and_failure_evidence() {
    use UpdateFailure::{
        BadSignature, Failed, InstallUncertain, NotWritable, PackageManagerRefused,
    };
    for (error, in_place, package) in [
        (
            Error::Minisign(minisign_verify::Error::InvalidSignature),
            BadSignature,
            BadSignature,
        ),
        (
            Error::Base64(base64::DecodeError::InvalidLength(1)),
            BadSignature,
            BadSignature,
        ),
        (
            Error::SignatureUtf8("invalid".into()),
            BadSignature,
            BadSignature,
        ),
        (Error::MissingSignedVersion, BadSignature, BadSignature),
        (
            Error::SignedVersionMismatch {
                signed: INSTALLED.into(),
                announced: NEXT.into(),
            },
            BadSignature,
            BadSignature,
        ),
        (Error::TempDirNotOnSameMountPoint, NotWritable, NotWritable),
        (Error::TempDirNotFound, Failed, Failed),
        (Error::BinaryNotFoundInArchive, Failed, Failed),
        (Error::InvalidUpdaterFormat, Failed, Failed),
        (
            Error::PreviousAppNotRestored(PathBuf::from("old.app")),
            Failed,
            Failed,
        ),
        (
            Error::PackageInstallFailed,
            PackageManagerRefused,
            PackageManagerRefused,
        ),
        (
            Error::AuthenticationFailed,
            PackageManagerRefused,
            PackageManagerRefused,
        ),
        (
            Error::DebInstallFailed,
            PackageManagerRefused,
            PackageManagerRefused,
        ),
        (io_error(), Failed, InstallUncertain),
        (
            Error::Io(std::io::ErrorKind::BrokenPipe.into()),
            Failed,
            InstallUncertain,
        ),
        (
            Error::Io(std::io::ErrorKind::NotFound.into()),
            Failed,
            InstallUncertain,
        ),
        (
            Error::Io(std::io::ErrorKind::ReadOnlyFilesystem.into()),
            NotWritable,
            InstallUncertain,
        ),
        // An error outside the installer's known failure paths must not grant retry.
        (Error::UnsupportedOs, InstallUncertain, InstallUncertain),
    ] {
        assert_eq!(
            plugin::install_failure(UpdateDelivery::InPlace, &error),
            in_place,
            "{error:?}"
        );
        assert_eq!(
            plugin::install_failure(UpdateDelivery::SystemPackage, &error),
            package,
            "{error:?}"
        );
    }
}

#[tokio::test]
async fn a_preserved_previous_app_has_one_recovery_log_and_a_retryable_offer() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::new(Ok(UpdateDelivery::InPlace), Transport::LoopbackHttp, || {
        Error::PreviousAppNotRestored(PathBuf::from("synthetic-previous.app"))
    })
    .await;
    fixture.serve_next();
    fixture.available().await;
    fixture.ready(NEXT).await;
    fixture.install(NEXT).await.unwrap();
    assert_eq!(
        failed(&fixture.settled().await),
        Some((UpdateFailure::Failed, Some(NEXT)))
    );
    assert_eq!(
        diagnostics::entries()
            .iter()
            .filter(|entry| entry.message.contains("synthetic-previous.app"))
            .count(),
        1
    );
    fixture.ready(NEXT).await;
    assert_eq!(fixture.installs.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn uncertainty_survives_replay_manual_checks_and_the_next_deadline() {
    let _log = DIAGNOSTICS.lock().await;
    for panic_after_entry in [true, false] {
        let started = Arc::new(Notify::new());
        let signal = started.clone();
        let (release, held) = std::sync::mpsc::channel();
        let held = Mutex::new(held);
        let mut fixture = Fixture::new(
            Ok(UpdateDelivery::SystemPackage),
            Transport::LoopbackHttp,
            move || {
                signal.notify_one();
                held.lock().unwrap().recv_timeout(TEST_WAIT).unwrap();
                assert!(!panic_after_entry, "synthetic-private-panic");
                Error::Io(std::io::ErrorKind::BrokenPipe.into())
            },
        )
        .await;
        fixture.serve_next();
        fixture.available().await;
        fixture.ready(NEXT).await;
        // The user never sees this reply. A replay while the worker is blocked is refused.
        fixture.install(NEXT).await.unwrap();
        timeout(TEST_WAIT, started.notified()).await.unwrap();
        assert_eq!(kind(fixture.install(NEXT).await), BackendErrorKind::Busy);
        fixture.backdate_last_check();
        fixture.updates.poll(fixture.app.handle());
        assert!(matches!(
            fixture.updates.info().state,
            UpdateState::Installing { .. }
        ));
        release.send(()).unwrap();
        assert_eq!(
            failed(&fixture.settled().await),
            Some((UpdateFailure::InstallUncertain, None))
        );
        let terminal = fixture.updates.info();
        assert_eq!(kind(fixture.check().await), BackendErrorKind::Busy);
        assert_eq!(kind(fixture.download(NEXT).await), BackendErrorKind::Busy);
        assert_eq!(kind(fixture.install(NEXT).await), BackendErrorKind::Busy);
        assert_eq!(fixture.updates.poll(fixture.app.handle()), CHECK_POLL);
        assert_eq!(
            fixture.ipc("get_update_state", json!({})).await.unwrap(),
            terminal
        );
        assert_eq!(fixture.server.count("/latest.json"), 1);
        assert_eq!(fixture.installs.load(Ordering::SeqCst), 1);
        assert!(
            !diagnostics::entries()
                .iter()
                .any(|entry| entry.message.contains("synthetic-private-panic"))
        );
    }
}

#[tokio::test]
async fn cancelled_install_is_retryable_only_before_entry() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::installed_here().await;
    fixture.serve_next();
    fixture.available().await;
    let offer = fixture
        .updates
        .snapshot()
        .phase
        .offer()
        .unwrap()
        .unwrap()
        .clone();
    let app = fixture.app.handle().clone();
    for entered in [false, true] {
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        fixture.updates.snapshot().phase = Phase::Installing {
            owner: owner.clone(),
            offer: offer.clone(),
            entered,
        };
        let task = tokio::spawn(async move {
            let _token = token;
            std::future::pending::<()>().await;
        });
        task.abort();
        fixture
            .updates
            .clone()
            .observe(app.clone(), owner, task)
            .await;
        let expected = if entered {
            (UpdateFailure::InstallUncertain, None)
        } else {
            (UpdateFailure::Failed, Some(NEXT))
        };
        assert_eq!(failed(&fixture.updates.info().state), Some(expected));
    }
    assert_eq!(fixture.installs.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn interrupted_workers_recover_only_their_own_phase_even_after_poison() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::installed_here().await;
    fixture.serve_next();
    fixture.available().await;
    let offer = fixture
        .updates
        .snapshot()
        .phase
        .offer()
        .unwrap()
        .unwrap()
        .clone();
    let app = fixture.app.handle().clone();
    for (checking, cancel) in [(true, false), (false, false), (true, true), (false, true)] {
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        fixture.updates.snapshot().phase = if checking {
            Phase::Checking {
                owner: owner.clone(),
                offer: Some(offer.clone()),
            }
        } else {
            Phase::Downloading {
                owner: owner.clone(),
                offer: offer.clone(),
                received: 1,
                total: None,
            }
        };
        let updates = fixture.updates.clone();
        let task: JoinHandle<()> = tokio::spawn(async move {
            let _token = token;
            let _guard = updates.snapshot();
            panic!("synthetic worker panic");
        });
        if cancel {
            task.abort();
        }
        fixture
            .updates
            .clone()
            .observe(app.clone(), owner.clone(), task)
            .await;
        let recovered = fixture.updates.info();
        assert_eq!(
            failed(&recovered.state),
            Some((UpdateFailure::Failed, Some(NEXT)))
        );
        let replacement = Arc::new(());
        fixture.updates.snapshot().phase = Phase::Checking {
            owner: Arc::downgrade(&replacement),
            offer: None,
        };
        fixture.updates.publish(&app, &owner, |_| Phase::Idle);
        assert!(matches!(
            fixture.updates.info().state,
            UpdateState::Checking { .. }
        ));
        assert_eq!(fixture.updates.info().revision, recovered.revision);
    }
    assert_eq!(fixture.installs.load(Ordering::SeqCst), 0);
}

/// What each command does in each state (R4.1's table); consent is the dashboard's confirm,
/// and nothing but `install_update` from `ready` reaches the installer.
#[tokio::test]
async fn commands_follow_the_state_table() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::installed_here().await;
    fixture.serve_next();

    // idle
    assert_eq!(
        kind(fixture.download(NEXT).await),
        BackendErrorKind::Conflict
    );
    assert_eq!(
        kind(fixture.install(NEXT).await),
        BackendErrorKind::Conflict
    );

    // checking
    let gate = Arc::new(Notify::new());
    let manifest = fixture.server.routes.lock().unwrap()["/latest.json"].clone();
    fixture
        .server
        .route("/latest.json", manifest.clone().after(&gate));
    let checking = fixture.check().await.unwrap();
    assert_eq!(checking.state, UpdateState::Checking { offer: None });
    assert_eq!(kind(fixture.check().await), BackendErrorKind::Busy);
    assert_eq!(kind(fixture.download(NEXT).await), BackendErrorKind::Busy);
    assert_eq!(kind(fixture.install(NEXT).await), BackendErrorKind::Busy);
    gate.notify_one();
    assert!(matches!(
        fixture.settled().await,
        UpdateState::Available { .. }
    ));
    fixture.server.route("/latest.json", manifest);

    // available
    assert_eq!(
        kind(fixture.install(NEXT).await),
        BackendErrorKind::Conflict
    );
    assert_eq!(
        kind(fixture.download("1.2.0").await),
        BackendErrorKind::Conflict
    );
    let rechecking = fixture.check().await.unwrap();
    assert!(matches!(
        rechecking.state,
        UpdateState::Checking { offer: Some(offer) } if offer.version == NEXT
    ));
    fixture.settled().await;

    // downloading
    fixture
        .server
        .route("/update", Reply::ok(PAYLOAD).after(&gate));
    let downloading = fixture.download(NEXT).await.unwrap();
    assert!(matches!(
        downloading.state,
        UpdateState::Downloading {
            received_bytes: 0,
            total_bytes: None,
            ..
        }
    ));
    assert_eq!(kind(fixture.check().await), BackendErrorKind::Busy);
    assert_eq!(kind(fixture.download(NEXT).await), BackendErrorKind::Busy);
    assert_eq!(kind(fixture.install(NEXT).await), BackendErrorKind::Busy);
    gate.notify_one();
    assert!(matches!(fixture.settled().await, UpdateState::Ready { .. }));
    assert_eq!(fixture.installs.load(Ordering::SeqCst), 0);

    // ready: Cancel in the dialog sends nothing, so it stays ready.
    assert_eq!(kind(fixture.check().await), BackendErrorKind::Conflict);
    assert_eq!(
        kind(fixture.download(NEXT).await),
        BackendErrorKind::Conflict
    );
    assert_eq!(
        kind(fixture.install("1.2.0").await),
        BackendErrorKind::Conflict
    );
    assert!(matches!(
        fixture.updates.info().state,
        UpdateState::Ready { .. }
    ));
    let installing = fixture.install(NEXT).await.unwrap();
    assert!(matches!(installing.state, UpdateState::Installing { .. }));
    assert_eq!(
        failed(&fixture.settled().await),
        Some((UpdateFailure::Failed, Some(NEXT)))
    );
    assert_eq!(fixture.installs.load(Ordering::SeqCst), 1);
    // A retry downloads again: the bytes went with the failed install.
    assert_eq!(
        kind(fixture.install(NEXT).await),
        BackendErrorKind::Conflict
    );
}

#[tokio::test]
async fn package_manager_refusal_keeps_the_offer_and_allows_retry() {
    let _log = DIAGNOSTICS.lock().await;
    for refuse in [
        (|| Error::PackageInstallFailed) as fn() -> Error,
        || Error::AuthenticationFailed,
        || Error::DebInstallFailed,
    ] {
        let mut fixture = Fixture::new(
            Ok(UpdateDelivery::SystemPackage),
            Transport::LoopbackHttp,
            refuse,
        )
        .await;
        fixture.serve_next();
        let offer = fixture.available().await;
        assert_eq!(offer.delivery, UpdateDelivery::SystemPackage);
        for attempt in 1..=2 {
            fixture.ready(NEXT).await;
            fixture.install(NEXT).await.unwrap();
            assert_eq!(
                failed(&fixture.settled().await),
                Some((UpdateFailure::PackageManagerRefused, Some(NEXT)))
            );
            assert_eq!(fixture.installs.load(Ordering::SeqCst), attempt);
        }
    }
}

#[tokio::test]
async fn an_install_failure_leaves_the_host_able_to_collect() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::installed_here().await;
    fixture.serve_next();
    let (state, mut run_ends) = AppState::start_following(None, Secrets::none());
    fixture.app.manage(state.clone());
    fixture.available().await;
    fixture.ready(NEXT).await;
    fixture.install(NEXT).await.unwrap();
    assert_eq!(
        failed(&fixture.settled().await),
        Some((UpdateFailure::Failed, Some(NEXT)))
    );
    state.host.start_initial_collection();
    let run = timeout(TEST_WAIT, run_ends.recv()).await.unwrap().unwrap();
    assert_eq!(run.outcome, RunOutcome::Ready { entries: 0 });
    state.host.shutdown();
}

#[test]
fn desktop_capabilities_grant_no_updater_or_process_permissions() {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("capabilities");
    let mut checked = 0;
    for path in std::fs::read_dir(directory).unwrap() {
        let path = path.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let capability: tauri::utils::acl::capability::Capability =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            for permission in capability.permissions {
                let name = permission.identifier().get();
                assert!(
                    !name.starts_with("updater:") && !name.starts_with("process:"),
                    "{name}"
                );
            }
            checked += 1;
        }
    }
    assert!(checked > 0);
}
