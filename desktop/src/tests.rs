use std::sync::{Arc, Mutex};

use activity_log_core::{
    ipc::DESKTOP_COMMANDS,
    menu::{INSTALL_MENU_COMMAND, UPDATE_MENU_COMMAND},
    model::{BackendError, BackendErrorKind},
};
use tauri::{
    Manager,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets},
    webview::InvokeRequest,
};

use crate::{
    app_menu,
    app_state::AppState,
    commands, deep_link,
    deep_link::{DeepLinkInbox, Delivery},
    fix_action, legacy_import, main_window_focused, page_started, window_chrome,
};

/// Held by every test that logs, reads or clears the process-wide diagnostics log, which tests
/// on other threads share: the registration test below runs `clear_logs` for real.
pub(crate) static DIAGNOSTICS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The app's own handler, on the mock runtime.
pub(crate) fn handler() -> impl Fn(tauri::ipc::Invoke<MockRuntime>) -> bool + Send + Sync + 'static
{
    app_commands!()
}

/// Asks `webview` to run `name` without arguments; the answer does not matter here.
fn call(webview: &tauri::WebviewWindow<MockRuntime>, name: &str) {
    let _ = get_ipc_response(
        webview,
        InvokeRequest {
            cmd: name.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: webview.url().unwrap(),
            body: InvokeBody::Json(serde_json::json!({})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    );
}

#[test]
fn packaged_csp_allows_local_assets_and_only_the_platform_ipc() {
    use std::{collections::HashMap, path::Path};

    use tauri::utils::{assets::STYLE_NONCE_TOKEN, config, platform::Target};

    let html = include_str!("../../dashboard/src/index.html");
    assert!(html.contains(&format!(r#"ngCspNonce="{STYLE_NONCE_TOKEN}""#)));

    let desktop = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (target, ipc) in [
        (Target::Linux, "ipc://localhost"),
        (Target::MacOS, "ipc://localhost"),
        (Target::Windows, "http://ipc.localhost"),
    ] {
        let (raw, _) = config::parse::read_from(target, desktop).unwrap();
        let app = serde_json::from_value::<config::Config>(raw).unwrap().app;
        if target == Target::Windows {
            assert!(!app.windows[0].use_https_scheme);
        }
        let injection = app.security.dangerous_disable_asset_csp_modification;
        assert!(injection.can_modify("script-src") && injection.can_modify("style-src"));
        let mut policy = HashMap::from(app.security.csp.unwrap());
        for (directive, source) in [
            ("default-src", "'none'"),
            ("base-uri", "'self'"),
            ("form-action", "'none'"),
            ("frame-ancestors", "'none'"),
            ("worker-src", "'none'"),
            ("script-src", "'self'"),
            ("style-src", "'self'"),
            ("font-src", "'self'"),
            ("img-src", "'self'"),
            ("connect-src", ipc),
        ] {
            let sources = Vec::<String>::from(policy.remove(directive).unwrap());
            assert_eq!(sources, [source], "{target} {directive}");
        }
        assert!(policy.is_empty(), "{target} extra directives: {policy:?}");
    }
}

/// The names the dashboard calls commands by (`DESKTOP_COMMANDS`, `MENU_COMMANDS`) are the
/// names Tauri registered them under: the app's own handler takes each one.
#[test]
fn every_command_the_dashboard_names_is_registered() {
    let _log = DIAGNOSTICS.blocking_lock();
    let taken = Arc::new(Mutex::new(Vec::new()));
    let handler = handler();
    let record = taken.clone();
    let app = mock_builder()
        .invoke_handler(move |invoke| {
            let name = invoke.message.command().to_string();
            let handled = handler(invoke);
            record.lock().unwrap().push((name, handled));
            handled
        })
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview =
        tauri::WebviewWindowBuilder::<MockRuntime, _>::new(&app, "main", Default::default())
            .build()
            .unwrap();
    let names = DESKTOP_COMMANDS
        .iter()
        .map(|(_, name)| *name)
        .chain([INSTALL_MENU_COMMAND, UPDATE_MENU_COMMAND])
        .collect::<Vec<_>>();

    for name in &names {
        // Without its arguments or state each command refuses; only whether it was taken counts.
        call(&webview, name);
    }

    let taken = taken.lock().unwrap().clone();
    let expected = names
        .iter()
        .map(|name| (name.to_string(), true))
        .collect::<Vec<_>>();
    assert_eq!(taken, expected);
}

#[test]
fn local_fix_ipc_refuses_an_unrecognized_target_as_an_invalid_request() {
    use serde_json::json;

    let app = mock_builder()
        .manage(AppState::start(
            None,
            activity_log_core::vault::Secrets::none(),
        ))
        .invoke_handler(handler())
        .build(mock_context(noop_assets()))
        .unwrap();
    let window =
        tauri::WebviewWindowBuilder::<MockRuntime, _>::new(&app, "main", Default::default())
            .build()
            .unwrap();
    let error = get_ipc_response(
        &window,
        InvokeRequest {
            cmd: "open_local_fix".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: window.url().unwrap(),
            body: InvokeBody::Json(json!({ "request": {
                    "connection": { "source": "outlook", "name": "work" },
                    "target": { "kind": "systemSettings", "pane": "fullDiskAccess" },
                } })),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        },
    )
    .unwrap_err();
    let error: BackendError = serde_json::from_value(error).unwrap();
    assert_eq!(error.kind, BackendErrorKind::InvalidRequest);
}

/// A name the handler does not have is not taken, so the test above can fail.
#[test]
fn a_name_the_app_does_not_register_is_not_taken() {
    let handler = handler();
    let taken = Arc::new(Mutex::new(None));
    let record = taken.clone();
    let app = mock_builder()
        .invoke_handler(move |invoke| {
            let handled = handler(invoke);
            *record.lock().unwrap() = Some(handled);
            handled
        })
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview =
        tauri::WebviewWindowBuilder::<MockRuntime, _>::new(&app, "main", Default::default())
            .build()
            .unwrap();
    call(&webview, "get_runtime_stat");
    assert_eq!(*taken.lock().unwrap(), Some(false));
}

/// B58: a page that starts loading again in the main window holds the links that come until
/// it asks; another window's page does not.
#[test]
fn a_reloading_main_page_gets_the_links_that_come_meanwhile() {
    let app = mock_builder()
        .manage(DeepLinkInbox::default())
        .build(mock_context(noop_assets()))
        .unwrap();
    let inbox = app.state::<DeepLinkInbox>();
    let link = || "activity-log://timeline".to_string();
    inbox.take();

    page_started("other", app.handle());
    assert_eq!(inbox.receive(link()), Delivery::Forward(link()));

    page_started(deep_link::MAIN_WINDOW, app.handle());
    assert_eq!(inbox.receive(link()), Delivery::Held);
    assert_eq!(inbox.take(), Some(link()));
}

/// The main window's focus is asked of the window itself; without one it is not found, which
/// `collection_notice` counts as in the background.
#[test]
fn the_main_window_s_focus_is_read_from_it() {
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    let handle = app.handle();
    assert!(matches!(
        main_window_focused(handle),
        Err(tauri::Error::WindowNotFound)
    ));

    tauri::WebviewWindowBuilder::<MockRuntime, _>::new(
        &app,
        deep_link::MAIN_WINDOW,
        Default::default(),
    )
    .build()
    .unwrap();
    // The mock runtime's windows never have focus.
    assert!(!main_window_focused(handle).unwrap());
}
