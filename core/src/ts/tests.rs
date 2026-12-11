use super::activity_typescript;
use strum::IntoEnumIterator;

use crate::model::{CollectOptions, MaximizeButtonState, Source};

#[test]
fn holds_the_range_limit_the_backend_checks() {
    let output = activity_typescript();

    assert!(output.contains(&format!(
        "export const COLLECT_MAX_DAYS = {}\n",
        CollectOptions::MAX_DAYS
    )));
    assert!(output.ends_with('\n') && !output.ends_with("\n\n"));
}

#[test]
fn lists_every_source_by_its_wire_name() {
    assert!(activity_typescript().contains(
        "export const SOURCES = [\"git\", \"gitlab\", \"github\", \"jira\", \"outlook\", \"system\", \"calendar\", \"figma\"] as const satisfies readonly Source[]\n"
    ));
}

/// Config files, URLs and `ConnectionId`s spell a source the strum way, the wire the serde way:
/// one name for both.
#[test]
fn every_source_has_one_name() {
    for source in Source::iter() {
        let wire = serde_json::to_value(&source).unwrap();
        assert_eq!(wire, serde_json::Value::from(source.as_ref()), "{source:?}");
        assert_eq!(source.as_ref().parse::<Source>().unwrap(), source);
    }
}

/// The desktop emits this payload and the dashboard reads it as generated.
#[test]
fn the_maximize_button_payload_keeps_its_shape() {
    let payload = MaximizeButtonState {
        hovered: true,
        pressed: false,
    };
    assert_eq!(
        serde_json::to_string(&payload).unwrap(),
        r#"{"hovered":true,"pressed":false}"#
    );
    assert!(
        activity_typescript()
            .contains("export type MaximizeButtonState = { hovered: boolean, pressed: boolean, };")
    );
}

#[test]
fn provider_fix_actions_keep_the_generated_wire_shape() {
    use crate::model::{
        CalendarFeedGuide, CalendarFeedService, ConnectionId, LocalFixTarget, OpenLocalFixRequest,
        ProviderFixAction, ProviderProblem, Source, SystemSettingsPane, WebFixAction,
    };
    use serde_json::json;

    let local = ProviderFixAction::Local {
        target: LocalFixTarget::SystemSettings {
            pane: SystemSettingsPane::FilesAndFolders,
        },
    };
    assert_eq!(
        serde_json::to_value(local).unwrap(),
        json!({
            "kind": "local", "target": {"kind": "systemSettings", "pane": "filesAndFolders"},
        })
    );
    let open = OpenLocalFixRequest {
        connection: ConnectionId::new(Source::Outlook, "work"),
        target: LocalFixTarget::SystemSettings {
            pane: SystemSettingsPane::Automation,
        },
    };
    assert_eq!(
        serde_json::to_string(&open).unwrap(),
        r#"{"connection":{"source":"outlook","name":"work"},"target":{"kind":"systemSettings","pane":"automation"}}"#
    );
    let token = |classic_url: Option<&str>| ProviderFixAction::Web {
        action: WebFixAction::CreateToken {
            url: "https://example.org/tokens/new".into(),
            instructions: "Select read access.".into(),
            classic_url: classic_url.map(str::to_owned),
        },
    };
    let mut wire = json!({"kind": "web", "action": {
        "kind": "createToken", "url": "https://example.org/tokens/new",
        "instructions": "Select read access.",
    }});
    assert_eq!(serde_json::to_value(token(None)).unwrap(), wire);
    wire["action"]["classicUrl"] = json!("https://example.org/classic-tokens/new");
    assert_eq!(
        serde_json::to_value(token(Some("https://example.org/classic-tokens/new"))).unwrap(),
        wire
    );
    let feed = WebFixAction::FeedHelp {
        guides: vec![CalendarFeedGuide {
            service: CalendarFeedService::ICloud,
            label: "iCloud".into(),
            instructions: "Share the calendar.".into(),
            url: None,
        }],
        recovery: None,
    };
    assert_eq!(
        serde_json::to_value(feed).unwrap(),
        json!({"kind": "feedHelp", "guides": [
            {"service": "iCloud", "label": "iCloud", "instructions": "Share the calendar."}
        ]})
    );
    assert_eq!(
        serde_json::to_value(ProviderProblem::ScopeMissing).unwrap(),
        json!("scopeMissing")
    );
    assert_eq!(
        serde_json::to_string(&ProviderProblem::FeedUnavailable).unwrap(),
        r#""feedUnavailable""#
    );
    let recovery = ProviderFixAction::Web {
        action: WebFixAction::FeedHelp {
            guides: vec![],
            recovery: Some("Paste the current ICS link.".into()),
        },
    };
    assert_eq!(
        serde_json::to_string(&recovery).unwrap(),
        r#"{"kind":"web","action":{"kind":"feedHelp","guides":[],"recovery":"Paste the current ICS link."}}"#
    );
    let ts = activity_typescript();
    for shape in [
        r#"export type ProviderFixAction = { "kind": "web", action: WebFixAction, } | { "kind": "local", target: LocalFixTarget, };"#,
        "fixAction?: ProviderFixAction",
        "export type OpenLocalFixRequest = { connection: ConnectionId, target: LocalFixTarget, };",
        "fixAction?: WebFixAction",
        "fieldFix?: ProviderConfigFieldFixDto",
        "classicUrl?: string",
        "\"scopeMissing\"",
        "\"feedUnavailable\"",
        "\"iCloud\"",
    ] {
        assert!(ts.contains(shape), "{shape}");
    }
}

/// The desktop's menu commands and event, by the names and shapes the dashboard reads.
#[test]
fn names_the_menu_commands_and_event_and_keeps_their_shapes() {
    use crate::model::{MenuCommand, MenuInstall, MenuItemKey, MenuItemState};

    let output = activity_typescript();
    assert!(output.contains("export const MENU_COMMAND_EVENT = \"menu-command\"\n"));
    assert!(output.contains(
        "export const MENU_SUBMENUS = [\"app\", \"file\", \"edit\", \"view\", \"window\", \"help\"] as const satisfies readonly MenuSubmenu[]\n"
    ));
    assert!(output.contains(
        "export const MENU_COMMANDS = { install: \"install_menu\", update: \"update_menu\" } as const\n"
    ));
    assert_eq!(
        serde_json::to_value(MenuCommand {
            generation: 3,
            key: MenuItemKey(7)
        })
        .unwrap(),
        serde_json::json!({ "generation": 3, "key": 7 })
    );
    assert_eq!(
        serde_json::to_value(MenuInstall::Installed { generation: 1 }).unwrap(),
        serde_json::json!({ "kind": "installed", "generation": 1 })
    );
    assert_eq!(
        serde_json::to_value(MenuInstall::NotOffered).unwrap(),
        serde_json::json!({ "kind": "notOffered" })
    );
    assert_eq!(
        serde_json::to_value(MenuItemState::Check {
            title: "Day".into(),
            enabled: true,
            checked: false
        })
        .unwrap(),
        serde_json::json!({ "kind": "check", "title": "Day", "enabled": true, "checked": false })
    );
}

/// The desktop's own commands and events, and the events of the host's state, by the names the
/// desktop registers and the dashboard calls.
#[test]
fn names_the_desktop_commands_and_events() {
    let output = activity_typescript();
    assert!(output.contains(
        "export const DESKTOP_COMMANDS = { getRuntimeState: \"get_runtime_state\", collect: \"collect\","
    ));
    assert!(output.contains(
        "export const DESKTOP_EVENTS = { deepLink: \"deep-link\", maximizeButton: \"maximize-button\", update: \"update\" } as const\n"
    ));
    assert!(output.contains(
        "getUpdateState: \"get_update_state\", checkForUpdate: \"check_for_update\", installUpdate: \"install_update\" } as const\n"
    ));
    assert!(output.contains(
        "export const RUNTIME_EVENTS = [\"state\", \"activity\", \"providers\", \"ping\"] as const\n"
    ));
}

#[test]
fn no_generated_line_ends_in_a_space() {
    let output = activity_typescript();
    let trailing = output
        .lines()
        .filter(|line| line.ends_with(char::is_whitespace))
        .collect::<Vec<_>>();
    assert!(trailing.is_empty(), "{trailing:#?}");
}

#[test]
fn update_contract_keeps_the_generated_typescript_shape() {
    let output = activity_typescript();
    for shape in [
        "export type UpdateInfo = { installed: string, revision: number, state: UpdateState, };",
        concat!(
            r#"export type UpdateState = { "state": "off", reason: UpdatesOff, }"#,
            r#" | { "state": "checking", offer: UpdateOffer | null, }"#,
            r#" | { "state": "upToDate", checkedAt: string, }"#,
            r#" | { "state": "available", offer: UpdateOffer, checkedAt: string, }"#,
            r#" | { "state": "checkFailed", failure: UpdateFailure, offer: UpdateOffer | null, at: string, }"#,
            r#" | { "state": "confirming", offer: UpdateOffer, }"#,
            r#" | { "state": "downloading", offer: UpdateOffer, receivedBytes: number, totalBytes: number | null, }"#,
            r#" | { "state": "installing", offer: UpdateOffer, }"#,
            r#" | { "state": "installFailed", failure: UpdateFailure, offer: UpdateOffer, };"#,
        ),
        "export type UpdateOffer = { version: string, releasePage: string, delivery: UpdateDelivery, };",
        r#"export type UpdateDelivery = "inPlace" | "systemPackage" | "releasePage";"#,
        r#"export type UpdatesOff = "devProfile" | "notBundled";"#,
        concat!(
            r#"export type UpdateFailure = "offline" | "timedOut" | "busy" | "noRelease" | "badManifest""#,
            r#" | "missingAsset" | "tooLarge" | "unexpectedLocation" | "badSignature" | "notWritable""#,
            r#" | "packageManagerRefused" | "installFailed" | "failed";"#,
        ),
        "export type InstallUpdateRequest = { version: string, };",
        r#"export type InstallUpdateAnswer = { outcome: "started" | "cancelled", info: UpdateInfo, };"#,
    ] {
        assert!(output.lines().any(|line| line == shape), "{shape}");
    }
}

#[test]
fn every_update_state_keeps_its_serialized_shape() {
    use crate::model::{
        Timestamp, UpdateDelivery, UpdateFailure, UpdateOffer, UpdateState, UpdatesOff,
    };
    use serde_json::{json, to_value};

    let time = "2026-12-11T12:34:56Z";
    let at = Timestamp::parse(time).unwrap();
    let offer = UpdateOffer {
        version: "2.0.0".into(),
        release_page: "https://github.com/wiwiwi-inc-tm/activity-log/releases/tag/v2.0.0".into(),
        delivery: UpdateDelivery::InPlace,
    };
    let wire = json!({
        "version": "2.0.0",
        "releasePage": "https://github.com/wiwiwi-inc-tm/activity-log/releases/tag/v2.0.0",
        "delivery": "inPlace",
    });
    for (state, expected) in [
        (
            UpdateState::Off {
                reason: UpdatesOff::DevProfile,
            },
            json!({"state": "off", "reason": "devProfile"}),
        ),
        (
            UpdateState::Checking { offer: None },
            json!({"state": "checking", "offer": null}),
        ),
        (
            UpdateState::Checking {
                offer: Some(offer.clone()),
            },
            json!({"state": "checking", "offer": wire}),
        ),
        (
            UpdateState::UpToDate {
                checked_at: at.clone(),
            },
            json!({"state": "upToDate", "checkedAt": time}),
        ),
        (
            UpdateState::Available {
                offer: offer.clone(),
                checked_at: at.clone(),
            },
            json!({"state": "available", "offer": wire, "checkedAt": time}),
        ),
        (
            UpdateState::CheckFailed {
                failure: UpdateFailure::Offline,
                offer: Some(offer.clone()),
                at: at.clone(),
            },
            json!({"state": "checkFailed", "failure": "offline", "offer": wire, "at": time}),
        ),
        (
            UpdateState::CheckFailed {
                failure: UpdateFailure::Offline,
                offer: None,
                at,
            },
            json!({"state": "checkFailed", "failure": "offline", "offer": null, "at": time}),
        ),
        (
            UpdateState::Confirming {
                offer: offer.clone(),
            },
            json!({"state": "confirming", "offer": wire}),
        ),
        (
            UpdateState::Downloading {
                offer: offer.clone(),
                received_bytes: 12,
                total_bytes: None,
            },
            json!({"state": "downloading", "offer": wire, "receivedBytes": 12, "totalBytes": null}),
        ),
        (
            UpdateState::Downloading {
                offer: offer.clone(),
                received_bytes: 12,
                total_bytes: Some(123),
            },
            json!({"state": "downloading", "offer": wire, "receivedBytes": 12, "totalBytes": 123}),
        ),
        (
            UpdateState::Installing {
                offer: offer.clone(),
            },
            json!({"state": "installing", "offer": wire}),
        ),
        (
            UpdateState::InstallFailed {
                failure: UpdateFailure::BadSignature,
                offer,
            },
            json!({"state": "installFailed", "failure": "badSignature", "offer": wire}),
        ),
    ] {
        assert_eq!(to_value(&state).unwrap(), expected);
        assert_eq!(
            serde_json::from_value::<UpdateState>(expected).unwrap(),
            state
        );
    }
}

#[test]
fn update_commands_and_unit_variants_keep_their_serialized_shapes() {
    use crate::model::{
        InstallUpdateAnswer, InstallUpdateOutcome, InstallUpdateRequest, UpdateDelivery,
        UpdateFailure, UpdateInfo, UpdateState, UpdatesOff,
    };
    use serde_json::{json, to_value};

    assert_eq!(
        to_value(InstallUpdateRequest {
            version: "2.0.0".into()
        })
        .unwrap(),
        json!({"version": "2.0.0"})
    );
    let info = UpdateInfo {
        installed: "1.0.0".into(),
        revision: 3,
        state: UpdateState::Checking { offer: None },
    };
    for (outcome, name) in [
        (InstallUpdateOutcome::Started, "started"),
        (InstallUpdateOutcome::Cancelled, "cancelled"),
    ] {
        assert_eq!(
            to_value(InstallUpdateAnswer {
                outcome,
                info: info.clone()
            })
            .unwrap(),
            json!({
                "outcome": name,
                "info": {"installed": "1.0.0", "revision": 3, "state": {"state": "checking", "offer": null}},
            })
        );
    }
    for (delivery, name) in [
        (UpdateDelivery::InPlace, "inPlace"),
        (UpdateDelivery::SystemPackage, "systemPackage"),
        (UpdateDelivery::ReleasePage, "releasePage"),
    ] {
        assert_eq!(to_value(delivery).unwrap(), json!(name));
    }
    for (reason, name) in [
        (UpdatesOff::DevProfile, "devProfile"),
        (UpdatesOff::NotBundled, "notBundled"),
    ] {
        assert_eq!(to_value(reason).unwrap(), json!(name));
    }
    for (failure, name) in [
        (UpdateFailure::Offline, "offline"),
        (UpdateFailure::TimedOut, "timedOut"),
        (UpdateFailure::Busy, "busy"),
        (UpdateFailure::NoRelease, "noRelease"),
        (UpdateFailure::BadManifest, "badManifest"),
        (UpdateFailure::MissingAsset, "missingAsset"),
        (UpdateFailure::TooLarge, "tooLarge"),
        (UpdateFailure::UnexpectedLocation, "unexpectedLocation"),
        (UpdateFailure::BadSignature, "badSignature"),
        (UpdateFailure::NotWritable, "notWritable"),
        (
            UpdateFailure::PackageManagerRefused,
            "packageManagerRefused",
        ),
        (UpdateFailure::InstallFailed, "installFailed"),
        (UpdateFailure::Failed, "failed"),
    ] {
        assert_eq!(to_value(failure).unwrap(), json!(name));
    }
}
