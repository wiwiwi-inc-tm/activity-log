use crate::{
    model::{
        AddConnectionRequestDto, BackendError, BackendErrorKind, ConnectionId,
        ProviderConfigConnectionStateDto, ProviderConfigFieldRefDto, ProviderConfigFieldValueDto,
        ProviderConfigIssueKindDto, ProviderConfigSaveRequestDto, ProviderConfigSaveValueDto,
        ProviderConfigValueDto, ProviderConfigValueTypeDto, Source, SupportedOs, WebFixAction,
    },
    provider::{connection::Connection, git::default_git_root},
    settings::ConfigFile,
};

use super::{
    SaveBase, Submitted, apply_add, apply_save, build_snapshot, check_save, normalize, save_changes,
};

fn check_issues(
    request: &ProviderConfigSaveRequestDto,
    base: SaveBase,
    current: Option<&ConfigFile>,
) -> Vec<crate::model::ProviderConfigFieldIssueDto> {
    check_save(request, base, current).issues
}

const OS: SupportedOs = SupportedOs::Macos;

fn file(text: &str) -> ConfigFile {
    ConfigFile::parse("config.toml", text.as_bytes()).unwrap()
}

fn connections(file: &ConfigFile) -> Vec<Connection> {
    file.connections().connections
}

fn connection_state(file: &ConfigFile, id: &str) -> ProviderConfigConnectionStateDto {
    let id = id.parse::<ConnectionId>().unwrap();
    build_snapshot(
        &connections(file),
        &OS,
        "r1".to_string(),
        &crate::vault::Secrets::none(),
    )
    .connections
    .into_iter()
    .find(|state| state.connection == id)
    .unwrap_or_else(|| panic!("no connection {id}"))
}

fn field(state: &ProviderConfigConnectionStateDto, key: &str) -> ProviderConfigFieldValueDto {
    state
        .fields
        .iter()
        .find(|field| field.key == key)
        .unwrap_or_else(|| panic!("no field {key}"))
        .value
        .clone()
}

fn save(
    connection: &str,
    values: Vec<(&str, Option<ProviderConfigValueDto>)>,
) -> ProviderConfigSaveRequestDto {
    ProviderConfigSaveRequestDto {
        connection: connection.parse().unwrap(),
        label: None,
        values: values
            .into_iter()
            .map(|(key, value)| ProviderConfigSaveValueDto {
                key: key.to_string(),
                value,
            })
            .collect(),
        based_on: "snapshot".to_string(),
    }
}

/// Checks `request` and applies it, as the save command does under the config lock.
fn apply(
    file: &mut ConfigFile,
    request: &ProviderConfigSaveRequestDto,
) -> Result<(), BackendError> {
    let changes = save_changes(request)?;
    Ok(apply_save(file, &changes)?)
}

fn text(value: &str) -> Option<ProviderConfigValueDto> {
    Some(ProviderConfigValueDto::Text(value.to_string()))
}

/// Each key is labelled where it is declared; the labels read as they did when they were
/// built from the key's name.
#[test]
fn fields_are_labelled_as_their_keys_declare() {
    let file = file(
        "[[gitlab]]\nlabel = \"Work\"\n\n[[jira]]\nlabel = \"Jira\"\n\n[[git]]\nlabel = \"Git\"\n",
    );
    let labels = build_snapshot(
        &connections(&file),
        &OS,
        "r1".to_string(),
        &crate::vault::Secrets::none(),
    )
    .connections
    .into_iter()
    .flat_map(|state| state.fields)
    .map(|field| (field.key, field.label))
    .collect::<Vec<_>>();
    let label = |key: &str| {
        labels
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, label)| label.as_str())
    };
    assert_eq!(label("GITLAB_URL"), Some("GitLab URL"));
    assert_eq!(label("JIRA_INSECURE"), Some("Jira Insecure"));
    assert_eq!(label("GIT_DIRS"), Some("Git Dirs"));
}

#[test]
fn snapshot_lists_kinds_and_connections() {
    let empty = build_snapshot(
        &connections(&file("")),
        &OS,
        "r1".to_string(),
        &crate::vault::Secrets::none(),
    );
    assert!(empty.connections.is_empty());
    let gitlab = empty
        .kinds
        .iter()
        .find(|kind| kind.source == Source::Gitlab)
        .unwrap();
    assert!(gitlab.multiple && gitlab.supported);
    assert_eq!(
        gitlab.description,
        "Merge requests, pushes, comments and reviews"
    );
    assert!(empty.kinds.iter().all(|kind| !kind.description.is_empty()));
    let on_linux = build_snapshot(
        &[],
        &SupportedOs::Linux,
        "r1".to_string(),
        &crate::vault::Secrets::none(),
    );
    let outlook = on_linux
        .kinds
        .iter()
        .find(|kind| kind.source == Source::Outlook)
        .unwrap();
    assert!(!outlook.multiple);
    assert!(!outlook.supported);
    assert_eq!(
        outlook.supported_os,
        [SupportedOs::Windows, SupportedOs::Macos]
    );

    let snapshot = build_snapshot(
        &connections(&file("[[git]]\n")),
        &OS,
        "r1".to_string(),
        &crate::vault::Secrets::none(),
    );
    assert_eq!(
        snapshot.connections[0].connection,
        ConnectionId::new(Source::Git, "this-computer")
    );
    assert_eq!(snapshot.connections[0].label, "This computer");
}

#[test]
fn snapshot_masks_secrets_and_shows_the_default_git_folder() {
    let config = file("[[gitlab]]\nlabel = \"Work\"\ntoken = \"secret\"\n\n[[git]]\n");

    let gitlab = connection_state(&config, "gitlab/work");
    let token = gitlab
        .fields
        .iter()
        .find(|field| field.key == "GITLAB_TOKEN")
        .unwrap();
    assert!(token.is_set);
    assert_eq!(
        token.value,
        ProviderConfigFieldValueDto::Secret {
            value_type: ProviderConfigValueTypeDto::Password,
            stored: Some(crate::model::SecretStoredDto::PlainText),
        }
    );
    let default_root = default_git_root().expect("home directory");
    assert_eq!(
        field(&connection_state(&config, "git/this-computer"), "GIT_DIRS"),
        ProviderConfigFieldValueDto::List {
            item_type: ProviderConfigValueTypeDto::String,
            items: vec![default_root.display().to_string()],
        }
    );
}

#[test]
fn saves_values_and_labels_of_one_connection() {
    let mut config = file("[[gitlab]]\n");
    let mut request = save(
        "gitlab/gitlab",
        vec![
            ("GITLAB_URL", text(" https://gitlab.example.com ")),
            ("GITLAB_USER", text("")),
        ],
    );
    request.label = Some("Work".to_string());
    apply(&mut config, &request).unwrap();

    let gitlab = connection_state(&config, "gitlab/gitlab");
    assert_eq!(gitlab.label, "Work");
    assert_eq!(
        field(&gitlab, "GITLAB_URL"),
        ProviderConfigFieldValueDto::Single {
            value_type: ProviderConfigValueTypeDto::Url,
            value: Some("https://gitlab.example.com".to_string()),
            reads_as: None,
        }
    );
    let refused = |request| apply(&mut file("[[gitlab]]\n"), &request).unwrap_err().kind;
    assert_eq!(
        refused(save("gitlab/gitlab", vec![("GITLAB_URL", text("nope"))])),
        BackendErrorKind::InvalidRequest
    );
    assert_eq!(
        refused(save("gitlab/gitlab", vec![("JIRA_URL", text("x"))])),
        BackendErrorKind::InvalidRequest
    );
    // Another program removed it meanwhile.
    assert_eq!(
        refused(save(
            "gitlab/gone",
            vec![("GITLAB_URL", text("https://a.example.org"))]
        )),
        BackendErrorKind::NotFound
    );
    // Also for a save that changes nothing.
    assert_eq!(
        refused(save("gitlab/gone", vec![])),
        BackendErrorKind::NotFound
    );
}

#[test]
fn saves_lists_cleaned_and_keeps_an_empty_list_apart_from_a_cleared_one() {
    let mut config = file("[[git]]\n");
    let items = vec![
        " ~/work ".to_string(),
        String::new(),
        "\"/srv/repos\"".to_string(),
    ];
    apply(
        &mut config,
        &save(
            "git/this-computer",
            vec![("GIT_DIRS", Some(ProviderConfigValueDto::List(items)))],
        ),
    )
    .unwrap();
    assert_eq!(
        field(&connection_state(&config, "git/this-computer"), "GIT_DIRS"),
        ProviderConfigFieldValueDto::List {
            item_type: ProviderConfigValueTypeDto::String,
            items: vec!["~/work".to_string(), "/srv/repos".to_string()],
        }
    );

    apply(
        &mut config,
        &save(
            "git/this-computer",
            vec![("GIT_DIRS", Some(ProviderConfigValueDto::List(Vec::new())))],
        ),
    )
    .unwrap();
    let git = connection_state(&config, "git/this-computer");
    assert!(git.fields[0].is_set);
    assert!(config.to_string().contains("dirs = []"));

    apply(
        &mut config,
        &save("git/this-computer", vec![("GIT_DIRS", None)]),
    )
    .unwrap();
    assert!(!connection_state(&config, "git/this-computer").fields[0].is_set);
}

#[test]
fn rejects_a_list_for_a_single_value_key() {
    let mut config = file("[[jira]]\n");
    let request = save(
        "jira/jira",
        vec![(
            "JIRA_URL",
            Some(ProviderConfigValueDto::List(vec!["https://a".into()])),
        )],
    );

    assert_eq!(
        apply(&mut config, &request).unwrap_err().kind,
        BackendErrorKind::InvalidRequest
    );
}

#[test]
fn adds_wsl_git_connections_with_home_as_the_default_folder() {
    let mut config = file("");
    let id = apply_add(
        &mut config,
        &AddConnectionRequestDto {
            source: Source::Git,
            label: None,
            wsl_distro: Some("Ubuntu".to_string()),
        },
    )
    .unwrap();

    let state = connection_state(&config, &id.to_string());
    assert_eq!(state.label, "WSL · Ubuntu");
    assert_eq!(state.wsl_distro.as_deref(), Some("Ubuntu"));
    assert_eq!(
        field(&state, "GIT_DIRS"),
        ProviderConfigFieldValueDto::List {
            item_type: ProviderConfigValueTypeDto::String,
            items: vec!["~".to_string()],
        }
    );
}

#[test]
fn a_second_connection_of_a_single_kind_already_exists() {
    let mut config = file("[[outlook]]\n");
    let refused = apply_add(
        &mut config,
        &AddConnectionRequestDto {
            source: Source::Outlook,
            label: None,
            wsl_distro: None,
        },
    )
    .unwrap_err();

    assert_eq!(
        BackendError::from(refused).kind,
        BackendErrorKind::AlreadyExists
    );
}

#[test]
fn debug_output_of_a_settings_snapshot_shows_no_url_query() {
    let file = file(
        "[[gitlab]]\nname = \"work\"\nurl = \"https://gitlab.example.com/?private_token=query-secret\"\ntoken = \"glpat-secret\"\nuser = \"jane\"\n",
    );

    let debug = format!(
        "{:?}",
        build_snapshot(
            &connections(&file),
            &OS,
            "r1".to_string(),
            &crate::vault::Secrets::none()
        )
    );

    assert!(!debug.contains("query-secret"), "{debug}");
    assert!(!debug.contains("glpat-secret"), "{debug}");
}

fn key_of(source: Source, name: &str) -> crate::provider::provider_config::ProviderConfigKey {
    crate::provider::adapter(&source)
        .config_requirements()
        .iter()
        .copied()
        .find(|key| key.name == name)
        .unwrap_or_else(|| panic!("no key {name}"))
}

fn problem(source: Source, name: &str, value: &str) -> Option<String> {
    normalize(key_of(source, name), Submitted::Text(value))
        .err()
        .map(|issues| issues[0].message.clone())
}

/// One rule per value type (B64: Rust accepted any URL scheme, the pane only http and https).
#[test]
fn values_are_checked_by_their_type() {
    let url = |value| problem(Source::Jira, "JIRA_URL", value);
    assert_eq!(url("https://jira.example.org/jira"), None);
    assert_eq!(url("http://jira.example.org"), None);
    for bad in [
        "ftp://x",
        "https://",
        "jira.example.org",
        "mailto:a@example.org",
    ] {
        assert_eq!(
            url(bad).as_deref(),
            Some("Enter an http or https address."),
            "{bad}"
        );
    }
    assert_eq!(
        url("https://user:pass@jira.example.org").as_deref(),
        Some("Enter the address without a user name or password.")
    );
    let insecure = |value| problem(Source::Jira, "JIRA_INSECURE", value);
    assert_eq!(insecure(" TRUE "), None);
    assert_eq!(insecure("yes").as_deref(), Some("Enter true or false."));
    // A token is any text, and a blank one clears the key.
    assert_eq!(problem(Source::Jira, "JIRA_TOKEN", "a b c"), None);
    assert_eq!(
        normalize(key_of(Source::Jira, "JIRA_TOKEN"), Submitted::Text("  ")),
        Ok(None)
    );
}

#[test]
fn the_rule_the_file_is_read_with_refuses_other_schemes_too() {
    use crate::provider::provider_config::{
        ProviderConfigValueType, provider_config_value_matches_type,
    };
    assert!(!provider_config_value_matches_type(
        "ftp://x",
        ProviderConfigValueType::Url
    ));
    // A file that holds user info still loads: its check says what to change.
    assert!(provider_config_value_matches_type(
        "https://user:pass@jira.example.org",
        ProviderConfigValueType::Url
    ));
}

/// The CLI's several arguments are a list, one argument its text form: both store the same.
#[test]
fn a_list_as_items_or_as_text_is_stored_alike() {
    let dirs = key_of(Source::Git, "GIT_DIRS");
    let items = ["~/work".to_string(), "/srv/repos".to_string()];
    assert_eq!(
        normalize(dirs, Submitted::List(&items)),
        normalize(dirs, Submitted::Text("~/work, /srv/repos"))
    );
    assert_eq!(
        normalize(dirs, Submitted::List(&[])),
        Ok(Some("[]".to_string()))
    );
}

#[test]
fn a_save_lists_every_issue_in_request_order_without_the_values() {
    let mut request = save(
        "gitlab/work",
        vec![
            ("GITLAB_URL", text("ftp://gitlab.example.org")),
            ("GITLAB_SHOE", text("x")),
            (
                "GITLAB_USER",
                Some(ProviderConfigValueDto::List(vec!["a".into()])),
            ),
        ],
    );
    request.label = Some("  ".to_string());
    let read = file("[[gitlab]]\nlabel = \"Work\"\n");
    let base = SaveBase::Known(read.edit_base(&request.connection, &[]).unwrap());

    let issues = check_issues(&request, base, None);

    assert_eq!(
        issues
            .iter()
            .map(|issue| (issue.field.clone(), issue.message.as_str()))
            .collect::<Vec<_>>(),
        [
            (
                ProviderConfigFieldRefDto::Label,
                "A connection needs a label."
            ),
            (
                ProviderConfigFieldRefDto::Value {
                    key: "GITLAB_URL".into()
                },
                "Enter an http or https address."
            ),
            (
                ProviderConfigFieldRefDto::Value {
                    key: "GITLAB_SHOE".into()
                },
                "This kind has no such setting."
            ),
            (
                ProviderConfigFieldRefDto::Value {
                    key: "GITLAB_USER".into()
                },
                "Enter one value, not a list."
            ),
        ]
    );
    assert!(issues.iter().all(|issue| !issue.message.contains("ftp")));
}

/// An item's issue names its place among the items sent, blank rows not counted.
#[test]
fn an_item_issue_names_its_place() {
    let mut key = key_of(Source::Git, "GIT_DIRS");
    key.shape = crate::provider::provider_config::ProviderConfigShape::List(
        crate::provider::provider_config::ProviderConfigValueType::Url,
    );
    let items = [
        "https://a.example.org".to_string(),
        String::new(),
        "nope".to_string(),
    ];
    let issues = normalize(key, Submitted::List(&items)).unwrap_err();
    assert_eq!(
        issues[0].field,
        ProviderConfigFieldRefDto::Item {
            key: "GIT_DIRS".into(),
            index: 1
        }
    );
}

/// A refused save names the field as the settings show it, then the issue.
#[test]
fn a_refused_save_says_its_first_issue() {
    let refused = save_changes(&save(
        "jira/jira",
        vec![("JIRA_URL", text("ftp://jira.example.org"))],
    ))
    .err()
    .unwrap();
    assert_eq!(refused.kind, BackendErrorKind::InvalidRequest);
    assert_eq!(refused.message, "Jira URL: Enter an http or https address.");
}

/// What another program changed since the draft's base is listed as issues of their own kind,
/// one per field, never with a value; a connection that is gone is one issue for the whole.
#[test]
fn a_check_against_the_current_file_names_what_changed_since_the_base() {
    use crate::settings::FieldId;
    let read = file("[[gitlab]]\nlabel = \"Work\"\nurl = \"https://gitlab.example.org\"\n");
    let id = "gitlab/work".parse::<ConnectionId>().unwrap();
    let mut request = save("gitlab/work", vec![]);
    request.label = Some("Mine".to_string());
    let base = || SaveBase::Known(read.edit_base(&id, &[FieldId::Label]).unwrap());

    let unchanged = check_issues(&request, base(), Some(&read));
    assert!(unchanged.is_empty(), "{unchanged:?}");

    let relabelled = file(
        "[[gitlab]]\nlabel = \"Theirs\"\nname = \"work\"\nurl = \"https://gitlab.example.org\"\n",
    );
    let issues = check_issues(&request, base(), Some(&relabelled));
    assert_eq!(
        issues
            .iter()
            .map(|issue| (issue.field.clone(), issue.problem))
            .collect::<Vec<_>>(),
        [(
            ProviderConfigFieldRefDto::Label,
            ProviderConfigIssueKindDto::Changed
        )]
    );
    assert!(issues.iter().all(|issue| !issue.message.contains("Theirs")));

    // Another account: an untouched account field changed too.
    let moved = file("[[gitlab]]\nlabel = \"Work\"\nurl = \"https://other.example.org\"\n");
    assert_eq!(
        check_issues(&request, base(), Some(&moved))[0].field,
        ProviderConfigFieldRefDto::Value {
            key: "GITLAB_URL".into()
        }
    );

    let gone = file("");
    assert_eq!(
        check_issues(&request, base(), Some(&gone))[0].problem,
        ProviderConfigIssueKindDto::Removed
    );
    assert_eq!(
        check_issues(&request, SaveBase::Unknown(id), Some(&read))[0].problem,
        ProviderConfigIssueKindDto::UnknownBase
    );
}

/// A secret is shown only by how it is stored, read from the file and the key already held:
/// sealed, sealed for another server than the table names now, sealed with another key than
/// the one held, by a newer version, unreadable, plain text, or unset.
#[tokio::test]
async fn a_secret_shows_how_it_is_stored() {
    use std::sync::Arc;

    use crate::{
        model::{SecretStoreKindDto, SecretStoredDto},
        vault::{DataKey, FrontEnd, KEY_LEN, MemoryStore, SecretStore, Secrets, StoreKind},
    };

    // Sealed with [1; 64] for https://gitlab.example.test (the pinned vector).
    let sealed = "v1:os:2c9b4508:e5add042:Z6q9UyLkNkvLurag57DDwPh66TvP6jkJwkov3dxk6g";
    let config = file(&format!(
        r#"
[[gitlab]]
label = "Sealed"
url = "https://gitlab.example.test"
token = {{ sealed = "{sealed}" }}

[[gitlab]]
label = "Moved"
url = "https://other.example.test"
token = {{ sealed = "{sealed}" }}

[[gitlab]]
label = "Newer"
token = {{ sealed = "v2:os:00000000:00000000:AAAAAAAAAAAAAAAAAAAAAA" }}

[[gitlab]]
label = "Damaged"
token = {{ sealed = "v1:os:2c9b4508:e5add042:!!" }}

[[gitlab]]
label = "Plain"
token = "glpat-test-0000"

[[gitlab]]
label = "Unset"
"#
    ));
    let stored = |secrets: &Secrets, id: &str| {
        let id = id.parse::<ConnectionId>().unwrap();
        let state = build_snapshot(&connections(&config), &OS, "r1".to_string(), secrets)
            .connections
            .into_iter()
            .find(|state| state.connection == id)
            .unwrap();
        match field(&state, "GITLAB_TOKEN") {
            ProviderConfigFieldValueDto::Secret { stored, .. } => stored,
            other => panic!("{other:?}"),
        }
    };
    let os = SecretStoreKindDto::Os;
    let none = Secrets::none();
    for (id, expected) in [
        ("gitlab/sealed", Some(SecretStoredDto::Sealed { store: os })),
        (
            "gitlab/moved",
            Some(SecretStoredDto::SealedForOtherServer { store: os }),
        ),
        ("gitlab/newer", Some(SecretStoredDto::SavedByNewerVersion)),
        ("gitlab/damaged", Some(SecretStoredDto::Unreadable)),
        ("gitlab/plain", Some(SecretStoredDto::PlainText)),
        ("gitlab/unset", None),
    ] {
        assert_eq!(stored(&none, id), expected, "{id}");
    }

    // Only once another key is held does it say the value was sealed with another one.
    let held = |byte| async move {
        let store = Arc::new(MemoryStore::holding(
            StoreKind::Os,
            DataKey::from_slice(&[byte; KEY_LEN]).unwrap(),
        ));
        let file: Arc<dyn SecretStore> = Arc::new(MemoryStore::new(StoreKind::File));
        let secrets = Secrets::with_stores(
            FrontEnd::Desktop,
            Some((store as Arc<dyn SecretStore>, None)),
            (file, None),
        );
        secrets.key(StoreKind::Os).await.unwrap();
        secrets
    };
    assert_eq!(
        stored(&held(2).await, "gitlab/sealed"),
        Some(SecretStoredDto::SealedWithOtherKey { store: os })
    );
    assert_eq!(
        stored(&held(1).await, "gitlab/sealed"),
        Some(SecretStoredDto::Sealed { store: os })
    );
}

/// A new address for a sealed token, without the token, is an issue at the token's field, as
/// the save would be refused; with the token it is none.
#[test]
fn a_new_address_for_a_sealed_token_is_an_issue_at_the_token() {
    let sealed = "v1:os:2c9b4508:e5add042:Z6q9UyLkNkvLurag57DDwPh66TvP6jkJwkov3dxk6g";
    let read = file(&format!(
        "[[gitlab]]\nlabel = \"Work\"\nname = \"work\"\nurl = \"https://gitlab.example.test\"\ntoken = {{ sealed = \"{sealed}\" }}\n"
    ));
    let id = "gitlab/work".parse::<ConnectionId>().unwrap();
    let base = || SaveBase::Known(read.edit_base(&id, &[]).unwrap());

    let moved = save(
        "gitlab/work",
        vec![("GITLAB_URL", text("https://other.example.test"))],
    );
    let checked = check_save(&moved, base(), Some(&read));
    let fix = checked.field_fix.unwrap();
    assert_eq!(fix.key, "GITLAB_TOKEN");
    assert!(matches!(
        fix.action,
        WebFixAction::CreateToken { url, .. } if url.starts_with("https://other.example.test/")
    ));
    assert_eq!(
        checked
            .issues
            .iter()
            .map(|issue| (issue.field.clone(), issue.problem))
            .collect::<Vec<_>>(),
        [(
            ProviderConfigFieldRefDto::Value {
                key: "GITLAB_TOKEN".to_string()
            },
            ProviderConfigIssueKindDto::Invalid
        )]
    );

    let with_token = save(
        "gitlab/work",
        vec![
            ("GITLAB_URL", text("https://other.example.test")),
            ("GITLAB_TOKEN", text("glpat-test-0001")),
        ],
    );
    assert!(check_issues(&with_token, base(), Some(&read)).is_empty());
}

#[test]
fn token_setup_tracks_the_effective_address_and_omits_conflicted_drafts() {
    let read = file(
        "[[jira]]\nname = 'work'\nurl = 'https://jira.example.org/jira'\ntoken = 'example-secret'\n",
    );
    let id = "jira/work".parse::<ConnectionId>().unwrap();
    let based_on = || {
        SaveBase::Known(
            read.edit_base(&id, &[crate::settings::FieldId::Value("JIRA_URL")])
                .unwrap(),
        )
    };
    let state = connection_state(&read, "jira/work");
    let [token] = state
        .fields
        .iter()
        .filter(|field| field.fix_action.is_some())
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected an action only on the token field");
    };
    assert_eq!(token.key, "JIRA_TOKEN");
    let url_of = |action| match action {
        WebFixAction::CreateToken { url, .. } => url,
        _ => panic!("expected token setup"),
    };
    let saved_url = "https://jira.example.org/jira/secure/ViewProfile.jspa";
    assert_eq!(url_of(token.fix_action.clone().unwrap()), saved_url);
    for (values, expected) in [
        (vec![], Some(saved_url)),
        (vec![("JIRA_URL", None)], None),
        (vec![("JIRA_URL", text("ftp://jira.example.org"))], None),
        (
            vec![
                ("JIRA_URL", text("https://unused.example.org")),
                ("JIRA_URL", text(" https://new.example.org/install/ ")),
                ("JIRA_INSECURE", text("invalid")),
            ],
            Some("https://new.example.org/install/secure/ViewProfile.jspa"),
        ),
    ] {
        let request = save("jira/work", values);
        let checked = check_save(&request, based_on(), Some(&read));
        let url = checked.field_fix.map(|fix| {
            assert_eq!(fix.key, "JIRA_TOKEN");
            url_of(fix.action)
        });
        assert_eq!(url.as_deref(), expected);
    }
    let changed = file("[[jira]]\nname = 'work'\nurl = 'https://changed.example.org'\n");
    let request = save(
        "jira/work",
        vec![("JIRA_URL", text("https://draft.example.org"))],
    );
    let checked = check_save(&request, based_on(), Some(&changed));
    assert!(checked.field_fix.is_none());
    assert_eq!(
        checked.issues[0].problem,
        ProviderConfigIssueKindDto::Changed
    );
    assert!(check_save(&request, based_on(), None).field_fix.is_none());
}

#[test]
fn calendar_help_is_on_the_secret_field_even_without_a_link() {
    for saved in [
        "",
        "ics_url = 'https://calendar.example.org/path-secret.ics?key=query-secret'",
    ] {
        let read = file(&format!("[[calendar]]\nname = 'work'\n{saved}\n"));
        let state = connection_state(&read, "calendar/work");
        let [field] = state.fields.as_slice() else {
            panic!("expected one Calendar field");
        };
        assert_eq!(field.key, "CALENDAR_ICS_URL");
        assert!(matches!(
            field.value,
            ProviderConfigFieldValueDto::Secret { .. }
        ));
        assert_eq!(
            field.fix_action.as_ref(),
            Some(&crate::provider::fix_action::calendar::field_help())
        );
        let wire = serde_json::to_string(&state).unwrap();
        assert!(!wire.contains("path-secret") && !wire.contains("query-secret"));
    }
}

/// A token for a connection without an address is an issue at the token's field, as the save
/// would be refused; with the address in the same save it is none. Jira's URL has no default.
#[test]
fn a_token_without_an_address_is_an_issue_at_the_token() {
    let read = file("[[jira]]\nlabel = \"New\"\nname = \"new\"\n");
    let id = "jira/new".parse::<ConnectionId>().unwrap();
    let base = || SaveBase::Known(read.edit_base(&id, &[]).unwrap());

    let token = save("jira/new", vec![("JIRA_TOKEN", text("jira-test-0001"))]);
    let issues = check_issues(&token, base(), Some(&read));
    assert_eq!(
        issues
            .iter()
            .map(|issue| (issue.field.clone(), issue.problem))
            .collect::<Vec<_>>(),
        [(
            ProviderConfigFieldRefDto::Value {
                key: "JIRA_TOKEN".to_string()
            },
            ProviderConfigIssueKindDto::Invalid
        )]
    );

    let with_url = save(
        "jira/new",
        vec![
            ("JIRA_URL", text("https://jira.example.test")),
            ("JIRA_TOKEN", text("jira-test-0001")),
        ],
    );
    assert!(check_issues(&with_url, base(), Some(&read)).is_empty());
}

/// A GitHub or GitLab token saved with the URL empty (unset, blank, or cleared by the draft)
/// is no issue: the URL's default, the public server, is what it is bound to.
#[test]
fn a_token_without_a_url_is_no_issue_where_the_url_has_a_default() {
    for (kind, url_key, token_key) in [
        ("github", "GITHUB_URL", "GITHUB_TOKEN"),
        ("gitlab", "GITLAB_URL", "GITLAB_TOKEN"),
    ] {
        for saved in ["", "url = \"\"\n"] {
            let read = file(&format!(
                "[[{kind}]]\nlabel = \"New\"\nname = \"new\"\n{saved}"
            ));
            let id = format!("{kind}/new").parse::<ConnectionId>().unwrap();
            let base = || SaveBase::Known(read.edit_base(&id, &[]).unwrap());
            for values in [
                vec![(token_key, text("test-token-0001"))],
                vec![(url_key, text("")), (token_key, text("test-token-0001"))],
            ] {
                let request = save(&id.to_string(), values);
                assert!(
                    check_issues(&request, base(), Some(&read)).is_empty(),
                    "{kind} {saved:?}"
                );
            }
        }
    }
}

/// A defaulted URL is no required field, and its default is its placeholder; Jira's has no
/// default, so it stays required and shows only the site it suggests.
#[test]
fn the_snapshot_shows_a_default_as_the_placeholder() {
    use crate::provider::jira::JIRA_URL;

    let read =
        file("[[github]]\nname = 'gh'\n\n[[gitlab]]\nname = 'gl'\n\n[[jira]]\nname = 'jr'\n");
    assert_eq!(JIRA_URL.default, None);
    for (connection, key, required, placeholder) in [
        ("github/gh", "GITHUB_URL", false, Some("https://github.com")),
        ("gitlab/gl", "GITLAB_URL", false, Some("https://gitlab.com")),
        ("jira/jr", "JIRA_URL", true, JIRA_URL.placeholder),
    ] {
        let state = connection_state(&read, connection);
        let field = state.fields.iter().find(|field| field.key == key).unwrap();
        assert_eq!(field.required, required, "{key}");
        assert_eq!(field.placeholder.as_deref(), placeholder, "{key}");
        assert!(!field.is_set, "{key}");
    }
}

/// The token link of a GitLab connection whose URL is unset, blank or cleared by the draft
/// points at the public server.
#[test]
fn a_token_link_uses_the_default_address() {
    let url_of = |action: WebFixAction| match action {
        WebFixAction::CreateToken { url, .. } => url,
        _ => panic!("expected token setup"),
    };
    let public = "https://gitlab.com/-/user_settings/personal_access_tokens";
    for saved in ["", "url = ''\n"] {
        let read = file(&format!("[[gitlab]]\nname = 'work'\n{saved}"));
        let state = connection_state(&read, "gitlab/work");
        let token = state
            .fields
            .iter()
            .find(|field| field.key == "GITLAB_TOKEN")
            .unwrap();
        assert!(
            url_of(token.fix_action.clone().unwrap()).starts_with(public),
            "{saved:?}"
        );
    }
    let read = file("[[gitlab]]\nname = 'work'\nurl = 'https://gitlab.example.org'\n");
    let id = "gitlab/work".parse::<ConnectionId>().unwrap();
    let base = SaveBase::Known(
        read.edit_base(&id, &[crate::settings::FieldId::Value("GITLAB_URL")])
            .unwrap(),
    );
    let cleared = save("gitlab/work", vec![("GITLAB_URL", None)]);
    let fix = check_save(&cleared, base, Some(&read)).field_fix.unwrap();
    assert_eq!(fix.key, "GITLAB_TOKEN");
    assert!(url_of(fix.action).starts_with(public));
}

#[test]
fn github_url_validation_reports_the_field_and_uses_the_web_address() {
    let read = file("[[github]]\nname = \"work\"\nlabel = \"Work\"\n");
    for value in [
        "http://github.com",
        "https://acme.ghe.com:8443",
        "https://enterprise.example.org/api/v3/",
    ] {
        let request = save("github/work", vec![("GITHUB_URL", text(value))]);
        let base = SaveBase::Known(read.edit_base(&request.connection, &[]).unwrap());
        let issues = check_issues(&request, base, Some(&read));
        assert_eq!(issues.len(), 1);
        assert_eq!(
            issues[0].field,
            ProviderConfigFieldRefDto::Value {
                key: "GITHUB_URL".into()
            }
        );
        assert_eq!(issues[0].problem, ProviderConfigIssueKindDto::Invalid);
        assert!(
            !crate::provider::provider_config::provider_config_key_accepts(
                crate::provider::github::GITHUB_URL,
                value,
            )
        );
        assert!(save_changes(&request).is_err());
    }

    let request = save(
        "github/work",
        vec![("GITHUB_URL", text("https://github.com"))],
    );
    let base = SaveBase::Known(read.edit_base(&request.connection, &[]).unwrap());
    assert!(check_issues(&request, base, Some(&read)).is_empty());
}

#[test]
fn snapshot_only_sends_placeholders_declared_by_the_provider() {
    let read = file("[[github]]\nname = \"work\"\nlabel = \"Work\"\n");
    let state = connection_state(&read, "github/work");
    let fields = state
        .fields
        .iter()
        .map(|field| (field.key.as_str(), serde_json::to_value(field).unwrap()))
        .collect::<std::collections::BTreeMap<_, _>>();

    assert_eq!(fields["GITHUB_URL"]["placeholder"], "https://github.com");
    assert!(fields["GITHUB_TOKEN"].get("placeholder").is_none());
}

#[test]
fn figma_settings_offer_file_and_team_lists_and_a_token_with_no_address_to_bind() {
    let configured =
        file("[[figma]]\nlabel = \"Design\"\nfiles = [\"F1\", \"F2\"]\nteams = [\"100001\"]\n");
    let state = connection_state(&configured, "figma/design");
    assert_eq!(
        field(&state, "FIGMA_FILES"),
        ProviderConfigFieldValueDto::List {
            item_type: ProviderConfigValueTypeDto::String,
            items: vec!["F1".into(), "F2".into()],
        }
    );
    assert_eq!(
        field(&state, "FIGMA_TEAMS"),
        ProviderConfigFieldValueDto::List {
            item_type: ProviderConfigValueTypeDto::String,
            items: vec!["100001".into()],
        }
    );
    assert_eq!(
        field(&state, "FIGMA_TOKEN"),
        ProviderConfigFieldValueDto::Secret {
            value_type: ProviderConfigValueTypeDto::Password,
            stored: None,
        }
    );

    let request = save(
        "figma/design",
        vec![("FIGMA_TOKEN", text("test-figma-token"))],
    );
    let base = SaveBase::Known(configured.edit_base(&request.connection, &[]).unwrap());
    assert!(check_issues(&request, base, Some(&configured)).is_empty());
}

/// The email Jira Cloud signs in with is no part of what a sealed Jira token is bound to: a
/// token sealed before the email existed opens with one set, cleared or changed. The address
/// and the TLS setting still are.
#[test]
fn a_jira_email_edit_keeps_a_sealed_token_and_an_address_edit_does_not() {
    let sealed = "v1:os:2c9b4508:e5add042:Z6q9UyLkNkvLurag57DDwPh66TvP6jkJwkov3dxk6g";
    for email in ["", "email = 'old@example.com'\n"] {
        let read = file(&format!(
            "[[jira]]\nname = 'work'\nurl = 'https://jira.example.org'\ntoken = {{ sealed = \"{sealed}\" }}\n{email}"
        ));
        let id = "jira/work".parse::<ConnectionId>().unwrap();
        let base = || SaveBase::Known(read.edit_base(&id, &[]).unwrap());
        let rebound = |values| {
            check_issues(&save("jira/work", values), base(), Some(&read))
                .into_iter()
                .filter(|issue| {
                    issue.field
                        == ProviderConfigFieldRefDto::Value {
                            key: "JIRA_TOKEN".to_string(),
                        }
                })
                .count()
        };
        assert_eq!(
            rebound(vec![("JIRA_EMAIL", text("someone@example.com"))]),
            0
        );
        assert_eq!(rebound(vec![("JIRA_EMAIL", None)]), 0);
        assert_eq!(
            rebound(vec![("JIRA_URL", text("https://other.example.org"))]),
            1
        );
        assert_eq!(rebound(vec![("JIRA_INSECURE", text("true"))]), 1);
    }
}

#[test]
fn a_jira_draft_that_cannot_sign_in_says_so_at_the_field_to_change() {
    let read = file(
        "[[jira]]\nname = 'work'\nurl = 'https://jira.example.org'\ntoken = 'example-secret'\n",
    );
    let id = "jira/work".parse::<ConnectionId>().unwrap();
    let base = || SaveBase::Known(read.edit_base(&id, &[]).unwrap());
    let at = |values| {
        check_issues(&save("jira/work", values), base(), Some(&read))
            .into_iter()
            .map(|issue| (issue.field, issue.problem))
            .collect::<Vec<_>>()
    };
    let invalid = |key: &str| {
        (
            ProviderConfigFieldRefDto::Value {
                key: key.to_string(),
            },
            ProviderConfigIssueKindDto::Invalid,
        )
    };
    // The address alone settles nothing for Data Center.
    assert_eq!(at(vec![("JIRA_URL", text("http://jira.example.org"))]), []);
    assert_eq!(
        at(vec![("JIRA_URL", text("https://example.atlassian.net"))]),
        [invalid("JIRA_EMAIL")]
    );
    assert_eq!(
        at(vec![
            ("JIRA_URL", text("http://jira.example.org")),
            ("JIRA_EMAIL", text("someone@example.com")),
        ]),
        [invalid("JIRA_URL")]
    );
    assert_eq!(
        at(vec![
            ("JIRA_INSECURE", text("true")),
            ("JIRA_EMAIL", text("someone@example.com")),
        ]),
        [invalid("JIRA_INSECURE")]
    );
    assert_eq!(
        at(vec![
            ("JIRA_URL", text("https://example.atlassian.net")),
            ("JIRA_EMAIL", text("someone@example.com")),
        ]),
        []
    );
}

#[test]
fn the_jira_token_link_follows_the_drafts_email() {
    let url_of = |checked: crate::model::ProviderConfigCheckResponseDto| match checked
        .field_fix
        .map(|fix| fix.action)
    {
        Some(WebFixAction::CreateToken { url, .. }) => Some(url),
        _ => None,
    };
    let data_center = "https://jira.example.org/secure/ViewProfile.jspa";
    let cloud = "https://id.atlassian.com/manage-profile/security/api-tokens";
    for (saved_email, values, expected) in [
        ("", vec![], data_center),
        ("", vec![("JIRA_EMAIL", text("someone@example.com"))], cloud),
        ("email = 'someone@example.com'\n", vec![], cloud),
        (
            "email = 'someone@example.com'\n",
            vec![("JIRA_EMAIL", None)],
            data_center,
        ),
    ] {
        let read = file(&format!(
            "[[jira]]\nname = 'work'\nurl = 'https://jira.example.org'\ntoken = 'example-secret'\n{saved_email}"
        ));
        let id = "jira/work".parse::<ConnectionId>().unwrap();
        let base = SaveBase::Known(read.edit_base(&id, &[]).unwrap());
        let checked = check_save(&save("jira/work", values.clone()), base, Some(&read));
        assert_eq!(
            url_of(checked).as_deref(),
            Some(expected),
            "{saved_email} {values:?}"
        );
        if values.is_empty() {
            let state = connection_state(&read, "jira/work");
            let saved = state
                .fields
                .iter()
                .find_map(|field| field.fix_action.clone())
                .and_then(|action| match action {
                    WebFixAction::CreateToken { url, .. } => Some(url),
                    _ => None,
                });
            assert_eq!(saved.as_deref(), Some(expected), "saved {saved_email}");
        }
    }
}

#[test]
fn a_jira_email_with_a_colon_is_an_issue_at_the_email() {
    let key = key_of(Source::Jira, "JIRA_EMAIL");
    assert!(normalize(key, Submitted::Text("review:alias@example.org")).is_err());
    assert_eq!(
        normalize(key, Submitted::Text(" someone@example.org ")),
        Ok(Some("someone@example.org".to_string()))
    );
    assert_eq!(normalize(key, Submitted::Text("   ")), Ok(None));
    assert!(problem(Source::Jira, "JIRA_EMAIL", "review:alias@example.org").is_some());
}

/// A `bool` field says what its value reads as, so the settings' switch needs no reading of
/// its own: unset and a value that does not read say nothing, and the readers take both as
/// `false`.
#[test]
fn a_bool_field_says_what_it_reads_as() {
    for (saved, reads_as) in [
        ("", None),
        ("insecure = 'true'\n", Some(true)),
        ("insecure = ' TRUE '\n", Some(true)),
        ("insecure = 'false'\n", Some(false)),
        ("insecure = 'yes'\n", None),
    ] {
        let read = file(&format!(
            "[[jira]]\nname = 'work'\nurl = 'https://jira.example.org'\n{saved}"
        ));
        let state = connection_state(&read, "jira/work");
        let ProviderConfigFieldValueDto::Single {
            reads_as: found, ..
        } = field(&state, "JIRA_INSECURE")
        else {
            panic!("expected a single value");
        };
        assert_eq!(found, reads_as, "{saved:?}");
        let ProviderConfigFieldValueDto::Single { reads_as: url, .. } = field(&state, "JIRA_URL")
        else {
            panic!("expected a single value");
        };
        assert_eq!(url, None);
    }
}
