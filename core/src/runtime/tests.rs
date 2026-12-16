use crate::{
    model::{CollectMode, CollectRequest, RangeError},
    runtime::resolve_collect_options,
};

fn request(start: &str, end: &str) -> CollectRequest {
    CollectRequest {
        start: start.to_string(),
        end: end.to_string(),
        mode: CollectMode::Normal,
    }
}

#[test]
fn collect_mode_is_optional_strict_and_independent_of_the_range() {
    use serde_json::{from_value, json, to_value};
    let ordinary = request("2026-03-01T00:00:00Z", "2026-03-02T00:00:00Z");
    let mut wire = to_value(&ordinary).unwrap();
    assert!(wire.get("mode").is_none());
    assert_eq!(
        from_value::<CollectRequest>(wire.clone()).unwrap().mode,
        CollectMode::Normal
    );
    for mode in [
        json!(null),
        json!("Force"),
        json!(""),
        json!(true),
        json!(1),
        json!({"force":null}),
    ] {
        wire["mode"] = mode;
        assert!(from_value::<CollectRequest>(wire.clone()).is_err());
    }
    for (name, mode) in [
        ("normal", CollectMode::Normal),
        ("force", CollectMode::Force),
    ] {
        wire["mode"] = json!(name);
        let parsed: CollectRequest = from_value(wire.clone()).unwrap();
        assert_eq!(parsed.mode, mode);
        assert_eq!(
            resolve_collect_options(&parsed),
            resolve_collect_options(&ordinary)
        );
        if mode == CollectMode::Force {
            assert_eq!(to_value(parsed).unwrap(), wire);
        }
    }
}

#[test]
fn resolve_collect_options_reads_instants_with_any_offset() {
    let options = resolve_collect_options(&request(
        "2026-03-01T00:00:00+01:00",
        "2026-03-02T00:00:00Z",
    ))
    .unwrap();

    assert_eq!(options.start.to_rfc3339(), "2026-02-28T23:00:00+00:00");
    assert_eq!(options.end.to_rfc3339(), "2026-03-02T00:00:00+00:00");
}

#[test]
fn resolve_collect_options_rejects_dates_and_empty_ranges() {
    assert_eq!(
        resolve_collect_options(&request("2026-03-01", "2026-03-02")),
        Err(RangeError::NotRfc3339)
    );
    assert_eq!(
        resolve_collect_options(&request("2026-03-02T00:00:00Z", "2026-03-02T00:00:00Z")),
        Err(RangeError::Empty)
    );
}

#[test]
fn resolve_collect_options_caps_the_range_at_ten_years() {
    assert!(
        resolve_collect_options(&request("2016-01-01T00:00:00Z", "2026-01-01T00:00:00Z")).is_ok()
    );
    assert_eq!(
        resolve_collect_options(&request("1000-01-01T00:00:00Z", "9999-12-31T00:00:00Z")),
        Err(RangeError::TooLong)
    );
}
