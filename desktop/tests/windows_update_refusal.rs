#![cfg(windows)]

use std::{
    env, fs,
    path::PathBuf,
    process::Command,
    sync::{Arc, mpsc},
    time::Duration,
};

use activity_log_core::{
    model::{RunOutcome, UpdateFailure},
    runtime::Host,
    update,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use minisign::KeyPair;
use serde_json::json;
use tauri::{
    Manager, Resource, RunEvent, Wry,
    test::{mock_context, noop_assets},
    utils::config::WindowConfig,
};
use tauri_plugin_updater::Error;

#[path = "../src/updater/install.rs"]
mod install;

use install::{Install, NativeInstall};

const SCRATCH: &str = "ACTIVITY_LOG_WINDOWS_REFUSAL_SCRATCH";

#[test]
fn refused_windows_installer_leaves_window_resources_and_collection_alive() {
    // The plugin calls process::exit(0) if ShellExecuteW succeeds. Keep the assertion in a
    // parent process and make the child's TEMP settings private to that process.
    if let Some(scratch) = env::var_os(SCRATCH) {
        exercise_real_refusal(PathBuf::from(scratch));
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let installer_temp = scratch.path().join("installer-temp");
    fs::create_dir(&installer_temp).unwrap();
    let who = Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()
        .unwrap();
    assert!(who.status.success());
    let identity = String::from_utf8_lossy(&who.stdout);
    let sid = identity
        .split('"')
        .find(|field| field.starts_with("S-1-"))
        .expect("whoami returned the current user's SID");
    // Inherit the execute denial to files, while allowing extraction to the temp directory.
    let acl = Command::new("icacls")
        .arg(&installer_temp)
        .args(["/deny", &format!("*{sid}:(OI)(IO)(X)")])
        .output()
        .unwrap();
    assert!(acl.status.success(), "icacls: {acl:?}");
    let result = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "refused_windows_installer_leaves_window_resources_and_collection_alive",
            "--nocapture",
        ])
        .env(SCRATCH, scratch.path())
        .env("TEMP", &installer_temp)
        .env("TMP", &installer_temp)
        .output()
        .unwrap();
    assert!(result.status.success(), "Windows updater test: {result:?}");
    assert!(
        scratch.path().join("checked").is_file(),
        "installer exited before refusal assertions"
    );
}

struct Witness;

impl Resource for Witness {}

fn exercise_real_refusal(scratch: PathBuf) {
    // where.exe is a small, native PE that treats the updater's flags as invalid arguments.
    let system = PathBuf::from(env::var_os("SystemRoot").unwrap()).join("System32");
    let bytes = fs::read(system.join("where.exe")).unwrap();
    let key = KeyPair::generate_unencrypted_keypair().unwrap();
    let pubkey = STANDARD.encode(key.pk.to_box().unwrap().to_string());
    let version = "1.1.0".parse().unwrap();
    let signature = minisign::sign(
        Some(&key.pk),
        &key.sk,
        bytes.as_slice(),
        Some("timestamp:0\tversion:1.1.0\tfile:update.exe"),
        None,
    )
    .unwrap();
    let base = tauri_plugin_updater::target().unwrap();
    let (os, arch) = base.split_once('-').unwrap();
    let target = update::target(
        os,
        arch,
        update::Bundle::Nsis,
        update::key_id(&pubkey).unwrap(),
    );
    let manifest = json!({
        "version": version,
        "platforms": {
            (&target): {
                "url": format!("{}update.exe", update::asset_prefix(&version)),
                "signature": STANDARD.encode(signature.to_string())
            }
        }
    });
    let mut context = mock_context(noop_assets());
    context.config_mut().identifier = "com.activitylog.updater-test".into();
    context.config_mut().app.windows.push(WindowConfig {
        label: "main".into(),
        data_directory: Some(scratch.join("webview")),
        ..Default::default()
    });
    context.config_mut().plugins.0.insert(
        "updater".into(),
        json!({ "pubkey": pubkey, "requireSignedVersion": true, "windows": { "installMode": "passive" } }),
    );
    let app = tauri::Builder::<Wry>::default()
        .any_thread()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .unwrap();
    let code = app.run_return(move |app, event| {
        if let RunEvent::Ready = event {
            let main = app.get_webview_window("main").unwrap();
            assert!(main.is_visible().unwrap());
            let witness = main.resources_table().add(Witness);
            let (send, received) = mpsc::channel();
            let host = Host::fixed(
                &[],
                Arc::new(move |work| {
                    let send = send.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Some(end) = work.await {
                            send.send(end.outcome).unwrap();
                        }
                    });
                }),
            );
            let restored = install::builder(app, target.clone())
                .unwrap()
                .restore_update(manifest.clone())
                .unwrap()
                .unwrap();
            restored.verify(&bytes).unwrap();
            let error = NativeInstall.install(&restored, &bytes).unwrap_err();
            assert!(
                matches!(&error.cause, Error::Io(error) if error.raw_os_error() == Some(5)),
                "{error:?}"
            );
            assert_eq!(error.log(), UpdateFailure::InstallFailed);
            assert!(main.is_visible().unwrap());
            assert!(main.resources_table().has(witness));
            host.start_initial_collection();
            assert_eq!(
                received.recv_timeout(Duration::from_secs(10)).unwrap(),
                RunOutcome::Ready { entries: 0 }
            );
            host.shutdown();
            fs::write(scratch.join("checked"), "").unwrap();
            app.exit(0);
        }
    });
    assert_eq!(code, 0);
}
