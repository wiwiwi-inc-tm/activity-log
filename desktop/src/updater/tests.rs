use std::sync::atomic::{AtomicUsize, Ordering};

use activity_log_core::{
    model::{BackendErrorKind, RunOutcome},
    vault::Secrets,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use minisign::KeyPair;
use serde_json::{Value, json};
use tauri::{
    App, Listener, WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets},
    webview::InvokeRequest,
};
use tauri_plugin_updater::Error;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    sync::{Notify, mpsc},
    task::JoinHandle,
    time::{advance, timeout},
};

use super::*;
use crate::{app_state::AppState, tests::DIAGNOSTICS};

const INSTALLED: &str = "1.1.0";
const NEXT: &str = "1.3.0";
const PAYLOAD: &[u8] = b"Activity Log update test payload";
const TEST_WAIT: Duration = Duration::from_secs(10);

struct TestRelease {
    pubkey: String,
    manifest: String,
    bytes: Vec<u8>,
}

impl TestRelease {
    fn new(announced: &str, signed: &str, other_key: bool) -> Self {
        let key = KeyPair::generate_unencrypted_keypair().unwrap();
        let pubkey = STANDARD.encode(key.pk.to_box().unwrap().to_string());
        let target = tauri_plugin_updater::target().unwrap();
        let (os, arch) = target.split_once('-').unwrap();
        let version = Version::parse(announced).unwrap();
        let url = format!("{}update", update::asset_prefix(&version));
        let key_id = update::key_id(&pubkey).unwrap();
        let other;
        let signer = if other_key {
            other = KeyPair::generate_unencrypted_keypair().unwrap();
            &other
        } else {
            &key
        };
        let signature = minisign::sign(
            Some(&signer.pk),
            &signer.sk,
            PAYLOAD,
            Some(&format!("timestamp:0\tversion:{signed}\tfile:update")),
            None,
        )
        .unwrap();
        let asset = json!({
            "url": url,
            "signature": STANDARD.encode(signature.to_string())
        });
        let manifest = json!({
            "version": announced,
            "platforms": {
                (update::target(os, arch, Bundle::Nsis, key_id)): asset,
                (update::target(os, arch, Bundle::Deb, key_id)): asset,
            },
        })
        .to_string();
        Self {
            pubkey,
            manifest,
            bytes: PAYLOAD.to_vec(),
        }
    }
}

struct TestServer {
    url: String,
    checks: Arc<AtomicUsize>,
    downloads: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl TestServer {
    async fn start(release: &TestRelease) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let checks = Arc::new(AtomicUsize::new(0));
        let downloads = Arc::new(AtomicUsize::new(0));
        let (manifest, bytes) = (release.manifest.clone(), release.bytes.clone());
        let task = tokio::spawn({
            let (checks, downloads) = (checks.clone(), downloads.clone());
            async move {
                loop {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut stream = BufReader::new(stream);
                    let mut line = String::new();
                    stream.read_line(&mut line).await.unwrap();
                    let target = line.split_whitespace().nth(1).unwrap();
                    let body = match target {
                        "/latest.json" => {
                            checks.fetch_add(1, Ordering::SeqCst);
                            manifest.as_bytes()
                        }
                        "/update" => {
                            downloads.fetch_add(1, Ordering::SeqCst);
                            bytes.as_slice()
                        }
                        _ => panic!("unexpected request: {target}"),
                    };
                    loop {
                        line.clear();
                        let count = stream.read_line(&mut line).await.unwrap();
                        if count == 0 || line == "\r\n" {
                            break;
                        }
                    }
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                        body.len()
                    );
                    stream.write_all(response.as_bytes()).await.unwrap();
                    stream.write_all(body).await.unwrap();
                }
            }
        });
        Self {
            url,
            checks,
            downloads,
            task,
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct LocalSource {
    server: TestServer,
    get: reqwest::Client,
    download_gate: Option<Arc<Notify>>,
}

impl ReleaseSource for LocalSource {
    fn manifest(&self) -> BoxFuture<'_, Result<Manifest, UpdateFailure>> {
        Box::pin(async {
            let bytes = self
                .get
                .get(format!("{}/latest.json", self.server.url))
                .send()
                .await
                .unwrap()
                .bytes()
                .await
                .unwrap();
            Manifest::parse(&bytes)
        })
    }

    fn download<'a>(
        &'a self,
        _: &'a Update,
        _: &'a Version,
        _: &'a mut Progress<'_>,
    ) -> BoxFuture<'a, Result<Vec<u8>, UpdateFailure>> {
        Box::pin(async {
            if let Some(gate) = &self.download_gate {
                gate.notified().await;
            }
            Ok(self
                .get
                .get(format!("{}/update", self.server.url))
                .send()
                .await
                .unwrap()
                .bytes()
                .await
                .unwrap()
                .to_vec())
        })
    }
}

struct ConfirmAnswer(bool);

impl Confirm<MockRuntime> for ConfirmAnswer {
    fn ask<'a>(&'a self, _: &'a AppHandle<MockRuntime>, _: &'a UpdateOffer) -> BoxFuture<'a, bool> {
        Box::pin(std::future::ready(self.0))
    }
}

struct RefuseInstall {
    calls: Arc<AtomicUsize>,
    refuse: fn() -> Error,
}

impl Install for RefuseInstall {
    fn install(&self, _: &Update, _: &[u8]) -> Result<(), InstallError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err((self.refuse)().into())
    }
}

struct Fixture {
    app: App<MockRuntime>,
    main: WebviewWindow<MockRuntime>,
    updates: Arc<Updates<MockRuntime>>,
    checks: Arc<AtomicUsize>,
    downloads: Arc<AtomicUsize>,
    installs: Arc<AtomicUsize>,
    events: mpsc::UnboundedReceiver<UpdateInfo>,
}

impl Fixture {
    async fn new(
        release: TestRelease,
        profile: Profile,
        bundle: Bundle,
        confirm: bool,
        refuse: fn() -> Error,
        download_gate: Option<Arc<Notify>>,
    ) -> Self {
        let server = TestServer::start(&release).await;
        let (checks, downloads) = (server.checks.clone(), server.downloads.clone());
        let mut context = mock_context(noop_assets());
        context.package_info_mut().version = Version::parse(INSTALLED).unwrap();
        context.config_mut().plugins.0.insert(
            "updater".into(),
            json!({ "pubkey": release.pubkey, "requireSignedVersion": true }),
        );
        let app = mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .invoke_handler(crate::tests::handler())
            .build(context)
            .unwrap();
        let app_handle = app.handle();
        let installs = Arc::new(AtomicUsize::new(0));
        let updates = Updates::new(
            app_handle,
            profile,
            Some(bundle),
            None,
            Services {
                source: Box::new(LocalSource {
                    server,
                    get: reqwest::Client::builder().no_proxy().build().unwrap(),
                    download_gate,
                }),
                confirm: Box::new(ConfirmAnswer(confirm)),
                install: Box::new(RefuseInstall {
                    calls: installs.clone(),
                    refuse,
                }),
            },
        );
        app.manage(updates.clone());
        let main = WebviewWindowBuilder::new(&app, MAIN_WINDOW, Default::default())
            .build()
            .unwrap();
        let (send, events) = mpsc::unbounded_channel();
        main.listen(UPDATE_EVENT, move |event| {
            let info = serde_json::from_str(event.payload()).unwrap();
            let _ = send.send(info);
        });
        Self {
            app,
            main,
            updates,
            checks,
            downloads,
            installs,
            events,
        }
    }

    async fn check(&self) -> UpdateInfo {
        timeout(TEST_WAIT, self.updates.check(self.app.handle()))
            .await
            .unwrap()
    }

    async fn install(&self, version: &str) -> Result<InstallUpdateAnswer, BackendError> {
        self.ipc(
            "install_update",
            json!({ "request": { "version": version } }),
        )
        .await
        .map(|value| serde_json::from_value(value).unwrap())
    }

    async fn ipc(&self, command: &'static str, body: Value) -> Result<Value, BackendError> {
        let main = self.main.clone();
        let result = tokio::task::spawn_blocking(move || {
            get_ipc_response(
                &main,
                InvokeRequest {
                    cmd: command.into(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: main.url().unwrap(),
                    body: InvokeBody::Json(body),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.into(),
                },
            )
        })
        .await
        .unwrap();
        result
            .map(|value| value.deserialize().unwrap())
            .map_err(|error| serde_json::from_value(error).unwrap())
    }

    async fn event(&mut self, matches: impl Fn(&UpdateState) -> bool) -> UpdateInfo {
        timeout(TEST_WAIT, async {
            loop {
                let info = self.events.recv().await.unwrap();
                if matches(&info.state) {
                    return info;
                }
            }
        })
        .await
        .unwrap()
    }

    async fn install_failure(&mut self) -> (UpdateFailure, UpdateOffer) {
        let state = self
            .event(|state| matches!(state, UpdateState::InstallFailed { .. }))
            .await
            .state;
        let UpdateState::InstallFailed { failure, offer } = state else {
            unreachable!()
        };
        (failure, offer)
    }
}

fn install_io_error() -> Error {
    Error::Io(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
}

#[tokio::test(start_paused = true)]
async fn startup_emits_available_within_ten_seconds() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::new(
        TestRelease::new(NEXT, NEXT, false),
        Profile::Installed,
        Bundle::Nsis,
        true,
        install_io_error,
        None,
    )
    .await;
    // Keep paused time from auto-advancing past the deadline while loopback I/O is pending.
    let (release_clock, wait_for_io) = std::sync::mpsc::channel::<()>();
    let clock = tokio::task::spawn_blocking(move || {
        let _ = wait_for_io.recv_timeout(TEST_WAIT);
    });
    let start = Instant::now();
    let task = tokio::spawn(
        fixture
            .updates
            .clone()
            .schedule(fixture.app.handle().clone(), start + FIRST_CHECK),
    );
    advance(FIRST_CHECK - Duration::from_millis(1)).await;
    assert_eq!(fixture.checks.load(Ordering::SeqCst), 0);
    advance(Duration::from_millis(2)).await;
    let info = fixture
        .event(|state| matches!(state, UpdateState::Available { .. }))
        .await;
    assert!(start.elapsed() <= TEST_WAIT);
    assert_eq!(info.revision, 2);
    assert!(matches!(info.state, UpdateState::Available { offer, .. } if offer.version == NEXT));
    assert_eq!(fixture.checks.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.downloads.load(Ordering::SeqCst), 0);
    task.abort();
    drop(release_clock);
    clock.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn dev_start_and_check_ipc_make_no_requests_and_install_is_invalid() {
    let _log = DIAGNOSTICS.lock().await;
    let fixture = Fixture::new(
        TestRelease::new(NEXT, NEXT, false),
        Profile::Dev,
        Bundle::Nsis,
        true,
        install_io_error,
        None,
    )
    .await;
    let first = Instant::now() + FIRST_CHECK;
    let task = tokio::spawn(
        fixture
            .updates
            .clone()
            .schedule(fixture.app.handle().clone(), first),
    );
    advance(CHECK_INTERVAL).await;
    task.await.unwrap();
    let info = fixture.ipc("check_for_update", json!({})).await.unwrap();
    assert_eq!(
        info["state"],
        json!({ "state": "off", "reason": "devProfile" })
    );
    assert_eq!(
        fixture.install(NEXT).await.unwrap_err().kind,
        BackendErrorKind::InvalidRequest
    );
    assert_eq!(fixture.checks.load(Ordering::SeqCst), 0);
    assert_eq!(fixture.downloads.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn tampering_wrong_signer_and_signed_version_mismatch_never_reach_install() {
    let _log = DIAGNOSTICS.lock().await;
    let mut tampered = TestRelease::new(NEXT, NEXT, false);
    tampered.bytes[0] ^= 1;
    for release in [
        tampered,
        TestRelease::new(NEXT, NEXT, true),
        TestRelease::new(NEXT, "1.2.0", false),
    ] {
        let mut fixture = Fixture::new(
            release,
            Profile::Installed,
            Bundle::Nsis,
            true,
            install_io_error,
            None,
        )
        .await;
        assert!(matches!(
            fixture.check().await.state,
            UpdateState::Available { .. }
        ));
        assert_eq!(
            fixture.install(NEXT).await.unwrap().outcome,
            InstallUpdateOutcome::Started
        );
        let (failure, offer) = fixture.install_failure().await;
        assert_eq!(failure, UpdateFailure::BadSignature);
        assert_eq!(offer.version, NEXT);
        assert_eq!(fixture.installs.load(Ordering::SeqCst), 0);
        assert_eq!(fixture.downloads.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn equal_and_older_signed_releases_cannot_be_installed() {
    let _log = DIAGNOSTICS.lock().await;
    for version in [INSTALLED, "1.0.0"] {
        let fixture = Fixture::new(
            TestRelease::new(version, version, false),
            Profile::Installed,
            Bundle::Nsis,
            true,
            install_io_error,
            None,
        )
        .await;
        assert!(matches!(
            fixture.check().await.state,
            UpdateState::UpToDate { .. }
        ));
        assert_eq!(
            fixture.install(version).await.unwrap_err().kind,
            BackendErrorKind::Conflict
        );
        assert_eq!(fixture.downloads.load(Ordering::SeqCst), 0);
        assert_eq!(fixture.installs.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn declined_or_stale_offer_makes_no_download_request() {
    let _log = DIAGNOSTICS.lock().await;
    let fixture = Fixture::new(
        TestRelease::new(NEXT, NEXT, false),
        Profile::Installed,
        Bundle::Nsis,
        false,
        install_io_error,
        None,
    )
    .await;
    let available = fixture.check().await;
    assert_eq!(
        fixture.install("1.2.0").await.unwrap_err().kind,
        BackendErrorKind::Conflict
    );
    assert_eq!(fixture.updates.info(), available);
    let declined = fixture.install(NEXT).await.unwrap();
    assert_eq!(declined.outcome, InstallUpdateOutcome::Cancelled);
    assert_eq!(declined.info.state, available.state);
    assert_eq!(declined.info.revision, available.revision + 2);
    assert_eq!(fixture.downloads.load(Ordering::SeqCst), 0);
    assert_eq!(fixture.installs.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn competing_install_while_downloading_is_busy() {
    let _log = DIAGNOSTICS.lock().await;
    let gate = Arc::new(Notify::new());
    let mut fixture = Fixture::new(
        TestRelease::new(NEXT, NEXT, false),
        Profile::Installed,
        Bundle::Nsis,
        true,
        install_io_error,
        Some(gate.clone()),
    )
    .await;
    fixture.check().await;
    let started = fixture.install(NEXT).await.unwrap();
    assert_eq!(started.outcome, InstallUpdateOutcome::Started);
    assert!(matches!(
        started.info.state,
        UpdateState::Downloading {
            received_bytes: 0,
            ..
        }
    ));
    assert_eq!(
        fixture.install(NEXT).await.unwrap_err().kind,
        BackendErrorKind::Busy
    );
    gate.notify_one();
    assert_eq!(
        fixture.install_failure().await.0,
        UpdateFailure::InstallFailed
    );
    assert_eq!(fixture.downloads.load(Ordering::SeqCst), 1);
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
            TestRelease::new(NEXT, NEXT, false),
            Profile::Installed,
            Bundle::Deb,
            true,
            refuse,
            None,
        )
        .await;
        fixture.check().await;
        for attempt in 1..=2 {
            assert_eq!(
                fixture.install(NEXT).await.unwrap().outcome,
                InstallUpdateOutcome::Started
            );
            let (failure, offer) = fixture.install_failure().await;
            assert_eq!(failure, UpdateFailure::PackageManagerRefused);
            assert_eq!(offer.delivery, UpdateDelivery::SystemPackage);
            assert_eq!(offer.version, NEXT);
            assert_eq!(fixture.installs.load(Ordering::SeqCst), attempt);
        }
    }
}

#[tokio::test]
async fn an_install_failure_leaves_the_host_able_to_collect() {
    let _log = DIAGNOSTICS.lock().await;
    let mut fixture = Fixture::new(
        TestRelease::new(NEXT, NEXT, false),
        Profile::Installed,
        Bundle::Nsis,
        true,
        install_io_error,
        None,
    )
    .await;
    let (state, mut run_ends) = AppState::start_following(None, Secrets::none());
    fixture.app.manage(state.clone());
    fixture.check().await;
    fixture.install(NEXT).await.unwrap();
    assert_eq!(
        fixture.install_failure().await.0,
        UpdateFailure::InstallFailed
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

#[cfg(target_os = "linux")]
#[test]
fn appimage_uses_tauris_outer_path_and_requires_it() {
    let bundle = Some(Bundle::AppImage);
    let mut env = tauri::Env::default();
    env.appimage = Some("Activity Log.AppImage".into());
    let path = plugin_path(&env, bundle);
    assert_eq!(path, Some(PathBuf::from("Activity Log.AppImage")));
    assert_eq!(
        update::install_location(path.as_deref(), bundle, Profile::Installed),
        Ok(UpdateDelivery::InPlace)
    );
    env.appimage = None;
    let path = plugin_path(&env, bundle);
    assert_eq!(
        update::install_location(path.as_deref(), bundle, Profile::Installed),
        Err(UpdatesOff::NotBundled)
    );
}
