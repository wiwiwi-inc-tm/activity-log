use super::*;
use serde_json::json;
use tempfile::TempDir;

// Disposable minisign fixture from core's signature tests. The signed version is 2.1.0.
const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IGtleQpSV1R2emF1SlowVWpBZWpYYUFiZ1BnblZ4WUNSWEVzQVBiV3RzZStSM2VxK2RJOGwvcEdUZXE4Qwo=";
const OTHER_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IGtleQpSV1FBRVNJelJGVm1kenBVaDZYclJtNkxzNCtzQmRIUytneWcwckFqY1lzZFhLcVFrTzNIWVl1MQo=";
const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZQpSVVR2emF1SlowVWpBU3ZBQXpsVVhCRFNkeUhWRDlyb0NYSFZObmp4QWZCanhUTStrWlFhOEJKeTlRTCtaMUpFanpuRTBlR1lJUldWcEsyMUZmdHJONXFiT2paRVlZSnh2UWs9CnRydXN0ZWQgY29tbWVudDogdGltZXN0YW1wOjE3MDAwMDAwMDAJZmlsZTpmaXh0dXJlCXZlcnNpb246Mi4xLjAKek0ybnNuNk52YmNIckZSZ2tkVVhqVmxQb2h2VGtDM3Nkc2VkQmRSQnZicWFKbEFSR2VvZHExTld4a0RXY09ETVNzc2ZXbTF2bEZrVXp2R2RzcmwyRHc9PQo=";

fn fixture(version: &str, key: &str) -> (TempDir, Manifest) {
    let dir = TempDir::new().unwrap();
    let kid = key_id(key).unwrap();
    let mut platforms = serde_json::Map::new();
    for (os, arch, bundle, suffix) in PLATFORMS {
        let name = format!("fixture{suffix}");
        fs::write(dir.path().join(&name), b"activity-log test payload\n").unwrap();
        platforms.insert(target(os, arch, bundle, kid), json!({
            "url": format!("https://github.com/{}/releases/download/v{version}/{name}", activity_log_core::update::REPOSITORY),
            "signature": SIGNATURE,
        }));
    }
    let bytes = serde_json::to_vec(&json!({"version": version, "platforms": platforms})).unwrap();
    (dir, Manifest::parse(&bytes).unwrap())
}

#[test]
fn accepts_all_five_platforms() {
    let (dir, manifest) = fixture("2.1.0", KEY);
    check(&manifest, dir.path(), &[KEY.to_owned()]).unwrap();
}

#[test]
fn refuses_a_valid_signature_from_the_wrong_key() {
    let (dir, manifest) = fixture("2.1.0", OTHER_KEY);
    let error = check(&manifest, dir.path(), &[OTHER_KEY.to_owned()]).unwrap_err();
    assert!(error.to_string().contains("signature"), "{error:#}");
}

#[test]
fn refuses_a_signed_version_that_differs_from_the_manifest() {
    let (dir, manifest) = fixture("2.2.0", KEY);
    let error = check(&manifest, dir.path(), &[KEY.to_owned()]).unwrap_err();
    assert!(
        error.to_string().contains("differs from manifest version"),
        "{error:#}"
    );
}

#[test]
fn refuses_a_missing_platform() {
    let (dir, mut manifest) = fixture("2.1.0", KEY);
    let target = target("darwin", "aarch64", Bundle::App, key_id(KEY).unwrap());
    manifest.raw["platforms"]
        .as_object_mut()
        .unwrap()
        .remove(&target);
    let error = check(&manifest, dir.path(), &[KEY.to_owned()]).unwrap_err();
    assert!(
        error
            .to_string()
            .contains(&format!("{target} entry: MissingAsset")),
        "{error:#}"
    );
}
