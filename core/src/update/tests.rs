use super::*;

#[test]
fn release_addresses_share_the_release_conventions() {
    assert_eq!(
        manifest_url().as_str(),
        "https://github.com/wiwiwi-inc-tm/activity-log/releases/latest/download/latest.json"
    );
    assert_eq!(
        release_page("1.2.3"),
        "https://github.com/wiwiwi-inc-tm/activity-log/releases/tag/v1.2.3"
    );
    assert_eq!(
        asset_prefix("1.2.3"),
        "https://github.com/wiwiwi-inc-tm/activity-log/releases/download/v1.2.3/"
    );
}
