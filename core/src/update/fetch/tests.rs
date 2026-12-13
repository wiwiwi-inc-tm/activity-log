use serde_json::json;

use crate::provider::remote_api::test_server::{Reply, TestServer};

use super::*;

const TARGET: &str = "linux-x86_64-appimage-0123456789ABCDEF";

#[test]
fn accepts_only_a_static_manifest_and_requires_its_exact_keyed_target() {
    for raw in [
        b"not JSON".as_slice(),
        br#"{"version":"next","platforms":{}}"#,
        br#"{"version":"2.0.0","platforms":[]}"#,
        br#"{"version":"2.0.0"}"#,
        br#"{"version":"2.0.0","platforms":{},"url":"https://github.com/asset","signature":"sig"}"#,
        br#"{"version":"2.0.0","platforms":{},"url":null}"#,
        br#"{"version":"2.0.0","platforms":{},"signature":null}"#,
    ] {
        assert_eq!(
            Manifest::parse(raw).unwrap_err(),
            UpdateFailure::BadManifest,
            "{raw:?}"
        );
    }
    let asset = json!({
        "url": format!("{}Activity-Log.AppImage", asset_prefix(&Version::new(2, 0, 0))),
        "signature": "signature",
    });
    let mut raw =
        json!({"version": "2.0.0", "platforms": {"linux-x86_64-appimage": asset.clone()}});
    assert_eq!(
        Manifest::parse(raw.to_string().as_bytes())
            .unwrap()
            .require_target(TARGET),
        Err(UpdateFailure::MissingAsset)
    );
    raw["platforms"][TARGET] = asset;
    let manifest = Manifest::parse(raw.to_string().as_bytes()).unwrap();
    assert_eq!(manifest.version, Version::new(2, 0, 0));
    assert_eq!(manifest.raw, raw);
    assert_eq!(manifest.require_target(TARGET), Ok(()));
    raw["platforms"][TARGET]["url"] = json!("https://example.org/asset");
    assert_eq!(
        Manifest::parse(raw.to_string().as_bytes())
            .unwrap()
            .require_target(TARGET),
        Err(UpdateFailure::UnexpectedLocation)
    );
}

#[tokio::test]
async fn download_refuses_foreign_hosts_and_the_wrong_release_tag() {
    let version = Version::new(2, 0, 0);
    for url in [
        "https://example.org/asset".to_owned(),
        format!("{}asset", asset_prefix(&Version::new(1, 0, 0))),
        format!("{}/asset", asset_prefix(&version)),
        format!("{}asset?token=123", asset_prefix(&version)),
        format!("{}asset#fragment", asset_prefix(&version)),
        format!("{}%2E%2E%2Fasset", asset_prefix(&version)),
        format!("{}sub%5Casset", asset_prefix(&version)),
    ] {
        assert_eq!(
            download(&Url::parse(&url).unwrap(), &version, |_, _| unreachable!()).await,
            Err(UpdateFailure::UnexpectedLocation),
            "{url}"
        );
    }
}

#[test]
fn redirects_allow_only_five_https_hops_to_release_hosts() {
    for host in [
        "github.com",
        "release-assets.githubusercontent.com",
        "objects.githubusercontent.com",
    ] {
        let url = Url::parse(&format!("https://{host}/asset?signature=temporary")).unwrap();
        assert!(redirect_allowed(&url, 5));
        assert!(!redirect_allowed(&url, 6));
    }
    for url in [
        "http://github.com/asset",
        "https://github.com.example.org/asset",
        "https://example.org/asset",
        "https://user:password@github.com/asset",
    ] {
        assert!(!redirect_allowed(&Url::parse(url).unwrap(), 1), "{url}");
    }
}

#[tokio::test]
async fn an_unexpected_redirect_is_reported_without_sending_the_next_request() {
    let other = TestServer::start(|_| Reply::json(200, "{}"));
    let location = other.url.clone();
    let server = TestServer::start(move |_| Reply::redirect(location.clone()));
    let client = Client::builder()
        .no_proxy()
        .redirect(redirect_policy())
        .build()
        .unwrap();
    assert_eq!(
        request(&client, server.url.parse().unwrap(), Resource::Asset)
            .await
            .unwrap_err(),
        UpdateFailure::UnexpectedLocation
    );
    assert!(other.requests().is_empty());
}

#[tokio::test]
async fn reports_status_timeout_and_connect_failures() {
    let server = TestServer::start(|req| match req.path() {
        "/missing" => Reply::json(404, "{}"),
        "/busy" => Reply::json(429, "{}"),
        "/retry" => Reply::json(503, "{}").with_header("Retry-After", "1"),
        "/failed" => Reply::json(500, "{}"),
        "/timeout" => Reply::json(200, "{}").after(Duration::from_secs(1)),
        _ => unreachable!(),
    });
    let client = Client::builder().no_proxy().build().unwrap();
    for (path, resource, expected) in [
        ("missing", Resource::Manifest, UpdateFailure::NoRelease),
        ("missing", Resource::Asset, UpdateFailure::MissingAsset),
        ("busy", Resource::Manifest, UpdateFailure::Busy),
        ("retry", Resource::Asset, UpdateFailure::Busy),
        ("failed", Resource::Asset, UpdateFailure::Failed),
    ] {
        let url = format!("{}/{path}", server.url).parse().unwrap();
        assert_eq!(request(&client, url, resource).await.unwrap_err(), expected);
    }
    let client = Client::builder()
        .no_proxy()
        .read_timeout(Duration::from_millis(50))
        .build()
        .unwrap();
    let url = format!("{}/timeout", server.url).parse().unwrap();
    assert_eq!(
        request(&client, url, Resource::Manifest).await.unwrap_err(),
        UpdateFailure::TimedOut
    );

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap())
        .parse()
        .unwrap();
    drop(listener);
    // reqwest's read timeout also covers the connect, and Windows takes about 2 s to refuse one.
    let client = Client::builder().no_proxy().build().unwrap();
    assert_eq!(
        request(&client, url, Resource::Manifest).await.unwrap_err(),
        UpdateFailure::Offline
    );
}

#[tokio::test]
async fn enforces_both_caps_at_headers_and_while_streaming() {
    let server = TestServer::start(|req| match req.path() {
        "/asset" => Reply::html(200, "").cut_off(ASSET_CAP + 1, Duration::ZERO),
        "/manifest" => Reply::html(200, "").cut_off(MANIFEST_CAP + 1, Duration::ZERO),
        "/overflow" => Reply::html(200, "abcde").without_content_length(),
        "/unknown" => Reply::html(200, "abcd").without_content_length(),
        "/known" => Reply::html(200, "abcd"),
        _ => unreachable!(),
    });
    let client = Client::builder().no_proxy().build().unwrap();
    for (path, cap) in [
        ("asset", ASSET_CAP),
        ("manifest", MANIFEST_CAP),
        ("overflow", 4),
    ] {
        let response = client
            .get(format!("{}/{path}", server.url))
            .send()
            .await
            .unwrap();
        assert_eq!(
            read_capped(response, cap, |_, _| {}).await,
            Err(UpdateFailure::TooLarge),
            "{path}"
        );
    }
    for (path, total) in [("known", Some(4)), ("unknown", None)] {
        let response = client
            .get(format!("{}/{path}", server.url))
            .send()
            .await
            .unwrap();
        let mut progress = Vec::new();
        let bytes = read_capped(response, 4, |received, total| {
            progress.push((received, total))
        })
        .await
        .unwrap();
        assert_eq!(bytes, b"abcd");
        assert_eq!(progress.last(), Some(&(4, total)));
        assert!(progress.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert!(progress.iter().all(|(_, reported)| *reported == total));
    }
}
