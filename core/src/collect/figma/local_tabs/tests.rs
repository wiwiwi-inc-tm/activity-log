use std::fs;

use super::*;

#[test]
fn current_windows_use_each_tabs_account_and_ignore_closed_and_legacy_files() {
    let outcome = parse(
        br#"{
        "windows": [
            {"userId":"1", "tabs":[
                {"path":"/file/First?node-id=0", "userId":"1"},
                {"path":"/file/Other", "userId":2},
                {"path":"/file/Unattributed"},
                {"path":"/files/recent", "userId":"1"}
            ]},
            {"tabs":[]},
            {"tabs":[{"path":"/design/Parent/branch/Second", "userId":1}]}
        ],
        "lastOpenWindow":{"tabs":[{"path":"/file/Stale", "userId":"1"}]},
        "sharedRecentlyClosedHistory":[{"path":"/file/Closed", "userId":1}]
    }"#,
    );
    let files = |user| {
        outcome
            .files_for(user)
            .map(FigmaFileKey::as_str)
            .collect::<Vec<_>>()
    };
    assert_eq!(files("1"), ["First", "Second"]);
    assert_eq!(files("2"), ["Other"]);
    assert!(files("3").is_empty());
    assert!(outcome.has_snapshot());
}

#[test]
fn empty_windows_are_a_snapshot_but_broken_windows_cannot_clear_known_tabs() {
    let empty = parse(br#"{"windows":[]}"#);
    assert!(empty.has_snapshot());
    assert!(empty.files_for("1").next().is_none());
    for data in [
        r#"{"windows":{},"lastOpenWindow":{"tabs":[]}}"#,
        r#"{"windows":[{"tabs":[]},{"tabs":null}]}"#,
        r#"{"windows":[{}]}"#,
    ] {
        let invalid = parse(data.as_bytes());
        assert!(matches!(invalid, Outcome::Unrecognized));
        assert!(!invalid.has_snapshot());
    }
}

#[test]
fn reads_owned_tabs_and_keeps_only_well_typed_rows_for_each_account() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("settings.json");
    fs::write(
        &path,
        br#"{"lastOpenWindow":{"tabs":[
        {"path":"/design/ExampleFile", "userId":"1001"},
        {"path":"/design/ExampleFile/branch/ExampleBranch", "userId":1001},
        {"path":"/design/AnotherFile", "userId":"2002"},
        {"path":"/design/NoAccount"},
        {"path":"/design/WrongAccountType", "userId":{}},
        {"path":["/design/WrongPathType"], "userId":"1001"},
        {"userId":"1001"},
        null
    ]}}"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    }
    let outcome = read(&path);
    let keys = |user| {
        outcome
            .files_for(user)
            .map(FigmaFileKey::as_str)
            .collect::<Vec<_>>()
    };
    assert_eq!(keys("1001"), ["ExampleFile", "ExampleBranch"]);
    assert_eq!(keys("2002"), ["AnotherFile"]);
    assert_eq!(outcome.warning(), None);
}

#[test]
fn distinguishes_absent_unrecognized_and_oversize_input() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("settings.json");
    assert!(matches!(read(&path), Outcome::Absent));
    fs::write(&path, br#"{"lastOpenWindow":{"tabs":42}}"#).unwrap();
    assert!(matches!(read(&path), Outcome::Unrecognized));
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(u64::from(LIMIT) + 1)
        .unwrap();
    assert!(matches!(read(&path), Outcome::TooLarge));
}

#[cfg(unix)]
#[test]
fn refuses_world_writable_input_and_never_follows_a_symlink() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use rustix::io::Errno;

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("settings.json");
    fs::write(&path, br#"{"lastOpenWindow":{"tabs":[]}}"#).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).unwrap();
    assert!(matches!(read(&path), Outcome::NotOwned));

    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let link = temp.path().join("link.json");
    symlink(&path, &link).unwrap();
    assert!(
        matches!(read(&link), Outcome::Unreadable(error) if Errno::from_io_error(&error) == Some(Errno::LOOP))
    );
}
