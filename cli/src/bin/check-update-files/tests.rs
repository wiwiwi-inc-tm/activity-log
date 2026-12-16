use super::*;
use activity_log_core::update::REPOSITORY;
use minisign::KeyPair;
use serde_json::json;
use tempfile::TempDir;

const VERSION: &str = "2.1.0";

struct Release {
    dir: TempDir,
    pubkey: String,
    manifest: Value,
}

fn pubkey_of(key: &KeyPair) -> String {
    STANDARD.encode(key.pk.to_box().unwrap().to_string())
}

fn sign(key: &KeyPair, bytes: &[u8], comment: &str) -> String {
    let signature = minisign::sign(Some(&key.pk), &key.sk, bytes, Some(comment), None).unwrap();
    STANDARD.encode(signature.to_string())
}

/// Five staged installers, each signed for `signed` with a fresh key, under a manifest
/// announcing `VERSION`.
fn release(signed: Option<&str>) -> Release {
    let dir = TempDir::new().unwrap();
    let key = KeyPair::generate_unencrypted_keypair().unwrap();
    let mut platforms = serde_json::Map::new();
    for (target, suffix) in PLATFORMS {
        let name = format!("activity-log{suffix}");
        let bytes = format!("{target} installer").into_bytes();
        fs::write(dir.path().join(&name), &bytes).unwrap();
        let comment = match signed {
            Some(version) => format!("timestamp:0\tfile:{name}\tversion:{version}"),
            None => format!("timestamp:0\tfile:{name}"),
        };
        platforms.insert(
            target.into(),
            json!({
                "url": format!("https://github.com/{REPOSITORY}/releases/download/v{VERSION}/{name}"),
                "signature": sign(&key, &bytes, &comment),
            }),
        );
    }
    Release {
        dir,
        pubkey: pubkey_of(&key),
        manifest: json!({"version": VERSION, "notes": "Changes", "platforms": platforms}),
    }
}

impl Release {
    fn check(&self) -> Result<()> {
        check(&self.manifest, self.dir.path(), &self.pubkey)
    }

    fn platforms(&mut self) -> &mut serde_json::Map<String, Value> {
        self.manifest["platforms"].as_object_mut().unwrap()
    }
}

#[test]
fn accepts_all_five_platforms() {
    release(Some(VERSION)).check().unwrap();
}

#[test]
fn refuses_a_valid_signature_from_another_key() {
    let mut release = release(Some(VERSION));
    release.pubkey = pubkey_of(&KeyPair::generate_unencrypted_keypair().unwrap());
    let error = release.check().unwrap_err();
    assert!(
        error.downcast_ref::<minisign_verify::Error>().is_some(),
        "{error:#}"
    );
}

#[test]
fn refuses_a_changed_installer() {
    let release = release(Some(VERSION));
    fs::write(release.dir.path().join("activity-log.deb"), b"changed").unwrap();
    let error = release.check().unwrap_err();
    assert!(
        error.downcast_ref::<minisign_verify::Error>().is_some(),
        "{error:#}"
    );
}

#[test]
fn refuses_a_signed_version_that_differs_from_the_manifest() {
    assert!(release(Some("2.0.0")).check().is_err());
}

#[test]
fn refuses_a_signature_without_a_signed_version() {
    assert!(release(None).check().is_err());
}

#[test]
fn refuses_a_missing_or_an_extra_platform() {
    let mut missing = release(Some(VERSION));
    missing.platforms().remove("darwin-aarch64-app");
    assert!(missing.check().is_err());

    let mut extra = release(Some(VERSION));
    let appimage = extra.platforms()["linux-x86_64-appimage"].clone();
    extra.platforms().insert("linux-x86_64".into(), appimage);
    assert!(extra.check().is_err());

    // Five keys, but one of them is not one of ours.
    let mut renamed = release(Some(VERSION));
    let rpm = renamed.platforms().remove("linux-x86_64-rpm").unwrap();
    renamed.platforms().insert("linux-x86_64".into(), rpm);
    assert!(renamed.check().is_err());
}

#[test]
fn refuses_an_asset_outside_the_release() {
    let mut release = release(Some(VERSION));
    let entry = &mut release.platforms()["linux-x86_64-deb"];
    entry["url"] = json!(format!(
        "https://example.com/{REPOSITORY}/releases/download/v{VERSION}/activity-log.deb"
    ));
    assert!(release.check().is_err());
}

/// Every installer is validly signed, but the deb key hands out the rpm: each key must name the
/// installer for its own target.
#[test]
fn refuses_a_swapped_asset() {
    let mut release = release(Some(VERSION));
    let rpm = release.platforms()["linux-x86_64-rpm"].clone();
    release.platforms().insert("linux-x86_64-deb".into(), rpm);
    assert!(release.check().is_err());
}
