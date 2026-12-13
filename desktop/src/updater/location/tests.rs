use super::*;

#[test]
fn delivery_requires_a_bundle_and_the_plugins_path() {
    let rows = [
        (None, None, Err(UpdatesOff::NotBundled)),
        (
            Some(BundleType::Nsis),
            Some("C:/Activity Log/activity-log.exe"),
            Ok(UpdateDelivery::InPlace),
        ),
        (
            Some(BundleType::Msi),
            Some("C:/a.exe"),
            Err(UpdatesOff::NotBundled),
        ),
        (
            Some(BundleType::AppImage),
            Some("/home/user/Activity Log.AppImage"),
            Ok(UpdateDelivery::InPlace),
        ),
        (
            Some(BundleType::AppImage),
            None,
            Err(UpdatesOff::NotBundled),
        ),
        (
            Some(BundleType::AppImage),
            Some(""),
            Err(UpdatesOff::NotBundled),
        ),
        (
            Some(BundleType::Deb),
            Some("/usr/bin/activity-log"),
            Ok(UpdateDelivery::SystemPackage),
        ),
        (
            Some(BundleType::Rpm),
            Some("/usr/bin/activity-log"),
            Ok(UpdateDelivery::SystemPackage),
        ),
        (
            Some(BundleType::App),
            Some("/Applications/Activity Log.app/Contents/MacOS/activity-log"),
            Ok(UpdateDelivery::InPlace),
        ),
        (
            Some(BundleType::App),
            Some("/usr/bin/activity-log"),
            Err(UpdatesOff::NotBundled),
        ),
        (
            Some(BundleType::App),
            Some("/Applications/Activity.app/Contents/MacOS/tools/activity-log"),
            Err(UpdatesOff::NotBundled),
        ),
        (
            Some(BundleType::App),
            Some("/Applications/not-an-app/Contents/MacOS/activity-log"),
            Err(UpdatesOff::NotBundled),
        ),
        (
            Some(BundleType::App),
            Some("/Applications/Activity.app/Contents/MacOS/.."),
            Err(UpdatesOff::NotBundled),
        ),
        (Some(BundleType::App), None, Err(UpdatesOff::NotBundled)),
        (
            Some(BundleType::Dmg),
            Some("/x"),
            Err(UpdatesOff::NotBundled),
        ),
    ];
    for (bundle, path, expected) in rows {
        let path = path.map(Path::new);
        assert_eq!(
            delivery(path, bundle.as_ref(), Profile::Installed),
            expected,
            "{path:?}, {bundle:?}"
        );
        assert_eq!(
            delivery(path, bundle.as_ref(), Profile::Dev),
            Err(UpdatesOff::DevProfile)
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn appimage_uses_tauris_outer_path_and_requires_it() {
    let bundle = Some(&BundleType::AppImage);
    let mut env = tauri::Env::default();
    env.appimage = Some("Activity Log.AppImage".into());
    let path = plugin_path(&env, bundle);
    assert_eq!(path, Some(PathBuf::from("Activity Log.AppImage")));
    assert_eq!(
        delivery(path.as_deref(), bundle, Profile::Installed),
        Ok(UpdateDelivery::InPlace)
    );
    env.appimage = None;
    let path = plugin_path(&env, bundle);
    assert_eq!(
        delivery(path.as_deref(), bundle, Profile::Installed),
        Err(UpdatesOff::NotBundled)
    );
}

#[cfg(not(target_os = "linux"))]
#[test]
fn an_appimage_elsewhere_is_not_bundled() {
    let bundle = Some(&BundleType::AppImage);
    let env = tauri::Env::default();
    let path = plugin_path(&env, bundle);
    assert_eq!(path, None);
    assert_eq!(
        delivery(path.as_deref(), bundle, Profile::Installed),
        Err(UpdatesOff::NotBundled)
    );
    assert!(plugin_path(&env, Some(&BundleType::Nsis)).is_some());
}
