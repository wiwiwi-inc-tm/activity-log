use super::*;

#[test]
fn install_location_requires_a_bundle_and_the_plugins_path() {
    let rows = [
        (None, None, Err(UpdatesOff::NotBundled)),
        (
            Some(Bundle::Nsis),
            Some("C:/Activity Log/activity-log.exe"),
            Ok(UpdateDelivery::InPlace),
        ),
        (
            Some(Bundle::AppImage),
            Some("/home/user/Activity Log.AppImage"),
            Ok(UpdateDelivery::InPlace),
        ),
        (Some(Bundle::AppImage), None, Err(UpdatesOff::NotBundled)),
        (
            Some(Bundle::AppImage),
            Some(""),
            Err(UpdatesOff::NotBundled),
        ),
        (
            Some(Bundle::Deb),
            Some("/usr/bin/activity-log"),
            Ok(UpdateDelivery::SystemPackage),
        ),
        (
            Some(Bundle::Rpm),
            Some("/usr/bin/activity-log"),
            Ok(UpdateDelivery::SystemPackage),
        ),
        (
            Some(Bundle::App),
            Some("/Applications/Activity Log.app/Contents/MacOS/activity-log"),
            Ok(UpdateDelivery::InPlace),
        ),
        (
            Some(Bundle::App),
            Some("/usr/bin/activity-log"),
            Err(UpdatesOff::NotBundled),
        ),
        (
            Some(Bundle::App),
            Some("/Applications/Activity.app/Contents/MacOS/tools/activity-log"),
            Err(UpdatesOff::NotBundled),
        ),
        (
            Some(Bundle::App),
            Some("/Applications/not-an-app/Contents/MacOS/activity-log"),
            Err(UpdatesOff::NotBundled),
        ),
        (
            Some(Bundle::App),
            Some("/Applications/Activity.app/Contents/MacOS/.."),
            Err(UpdatesOff::NotBundled),
        ),
        (Some(Bundle::App), None, Err(UpdatesOff::NotBundled)),
    ];
    for (bundle, path, expected) in rows {
        let path = path.map(Path::new);
        assert_eq!(
            install_location(path, bundle, Profile::Installed),
            expected,
            "{path:?}, {bundle:?}"
        );
        assert_eq!(
            install_location(path, bundle, Profile::Dev),
            Err(UpdatesOff::DevProfile)
        );
    }
}

#[test]
fn offers_only_a_strictly_newer_stable_version() {
    let installed = Version::parse("1.2.3").unwrap();
    for (version, offered) in [
        ("1.2.4", true),
        ("2.0.0-rc.1", false),
        ("1.2.3", false),
        ("1.2.3+repack", false),
        ("1.2.2", false),
    ] {
        let manifest =
            Manifest::parse(format!(r#"{{"version":"{version}","platforms":{{}}}}"#).as_bytes())
                .unwrap();
        assert_eq!(
            offer_for(&installed, &manifest).is_some(),
            offered,
            "{version}"
        );
    }
}

#[test]
fn release_addresses_and_keyed_target_names_share_the_release_conventions() {
    let version = Version::parse("1.2.3").unwrap();
    let key = KeyId(0x0123_4567_89AB_CDEF);
    assert_eq!(
        manifest_url().as_str(),
        "https://github.com/wiwiwi-inc-tm/activity-log/releases/latest/download/latest.json"
    );
    assert_eq!(
        release_page(&version),
        "https://github.com/wiwiwi-inc-tm/activity-log/releases/tag/v1.2.3"
    );
    assert_eq!(
        asset_prefix(&version),
        "https://github.com/wiwiwi-inc-tm/activity-log/releases/download/v1.2.3/"
    );
    for (os, arch, bundle, expected) in [
        (
            "windows",
            "x86_64",
            Bundle::Nsis,
            "windows-x86_64-nsis-0123456789ABCDEF",
        ),
        (
            "darwin",
            "aarch64",
            Bundle::App,
            "darwin-aarch64-app-0123456789ABCDEF",
        ),
        (
            "linux",
            "x86_64",
            Bundle::AppImage,
            "linux-x86_64-appimage-0123456789ABCDEF",
        ),
        (
            "linux",
            "x86_64",
            Bundle::Deb,
            "linux-x86_64-deb-0123456789ABCDEF",
        ),
        (
            "linux",
            "x86_64",
            Bundle::Rpm,
            "linux-x86_64-rpm-0123456789ABCDEF",
        ),
    ] {
        assert_eq!(target(os, arch, bundle, key), expected);
    }
}
