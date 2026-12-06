use std::collections::VecDeque;

use activity_log_core::{
    model::{ConnectionId, ProviderFixAction, ProviderInfo, ProviderStatus, Source, WebFixAction},
    provider::{
        connection::Connection,
        github::{GITHUB_TOKEN, GITHUB_URL},
        gitlab::{GITLAB_TOKEN, GITLAB_URL},
        jira::JIRA_INSECURE,
        provider_config::ConfigSource,
    },
    settings::ConfigFile,
};

use super::{
    Lines, NO_SOURCES, Prompt, SourcesError, add, ask_values, key, list_lines, resolve_connection,
    value_for,
};

/// Answers questions in order and remembers which were secret.
#[derive(Default)]
struct Script {
    answers: VecDeque<&'static str>,
    questions: Vec<String>,
    secret_questions: Vec<String>,
}

impl Script {
    fn new(answers: &[&'static str]) -> Self {
        Self {
            answers: answers.iter().copied().collect(),
            questions: Vec::new(),
            secret_questions: Vec::new(),
        }
    }
}

impl Prompt for Script {
    fn ask(&mut self, question: &str, secret: bool) -> anyhow::Result<String> {
        self.questions.push(question.to_string());
        if secret {
            self.secret_questions.push(question.to_string());
        }
        Ok(self
            .answers
            .pop_front()
            .unwrap_or_else(|| panic!("unexpected question: {question}"))
            .to_string())
    }
}

fn connections(file: &ConfigFile) -> Vec<Connection> {
    file.connections().connections
}

fn value(file: &ConfigFile, id: &str, key: &str) -> Option<String> {
    let id = id.parse::<ConnectionId>().unwrap();
    connections(file)
        .into_iter()
        .find(|connection| connection.id == id)
        .and_then(|connection| connection.values().get(key))
}

#[test]
fn adds_a_connection_and_asks_for_its_values() {
    let mut file = ConfigFile::parse("config.toml", b"").unwrap();
    let mut script = Script::new(&["not a url", "https://gitlab.com", "", "glpat-x", "me"]);

    let values = ask_values(&Source::Gitlab, &mut script).unwrap();
    let id = add(
        &mut file,
        &Source::Gitlab,
        Some("Open Source"),
        None,
        &values,
    )
    .unwrap();

    assert_eq!(id, ConnectionId::new(Source::Gitlab, "open-source"));
    assert_eq!(
        value(&file, "gitlab/open-source", "GITLAB_URL").as_deref(),
        Some("https://gitlab.com")
    );
    assert_eq!(
        value(&file, "gitlab/open-source", "GITLAB_TOKEN").as_deref(),
        Some("glpat-x")
    );
    // The empty answer to the required token is asked again.
    assert_eq!(
        script.secret_questions,
        [
            "token (password, required): ",
            "token (password, required): "
        ]
    );
}

/// A URL with a default says so, and Enter keeps it unset: nothing is written for it, and the
/// connection reads the public server.
#[test]
fn enter_for_a_defaulted_url_writes_nothing() {
    for (source, url, token, answers, default) in [
        (
            Source::Github,
            GITHUB_URL,
            GITHUB_TOKEN,
            &["", "ghp-test"][..],
            "https://github.com",
        ),
        (
            Source::Gitlab,
            GITLAB_URL,
            GITLAB_TOKEN,
            &["", "glpat-test", "jane"][..],
            "https://gitlab.com",
        ),
    ] {
        let mut file = ConfigFile::parse("config.toml", b"").unwrap();
        let mut script = Script::new(answers);

        let values = ask_values(&source, &mut script).unwrap();
        assert_eq!(
            script.questions[0],
            format!("url (url, Enter for {default}): ")
        );
        assert!(values.iter().all(|(key, _)| *key != url));
        let id = add(&mut file, &source, Some("Work"), None, &values).unwrap();
        assert_eq!(value(&file, &id.to_string(), url.name), None);
        assert_eq!(
            value(&file, &id.to_string(), token.name).as_deref(),
            Some(answers[1])
        );
    }
}

#[test]
fn sets_lists_and_single_values_and_unsets_them() {
    let mut file = ConfigFile::parse("config.toml", b"[[git]]\n\n[[jira]]\n").unwrap();
    let git = ConnectionId::new(Source::Git, "this-computer");
    let jira = ConnectionId::new(Source::Jira, "jira");
    let mut script = Script::new(&["s3cret"]);

    let (dirs, raw) = value_for(
        &git,
        "dirs",
        vec!["~/a".into(), "~/b,~/c".into()],
        &mut script,
    )
    .unwrap();
    file.set(&git, dirs, raw.as_deref()).unwrap();
    let (token, raw) = value_for(&jira, "token", Vec::new(), &mut script).unwrap();
    file.set(&jira, token, raw.as_deref()).unwrap();

    assert_eq!(
        value(&file, "git/this-computer", "GIT_DIRS").as_deref(),
        Some(r#"["~/a","~/b","~/c"]"#)
    );
    assert_eq!(
        value(&file, "jira/jira", "JIRA_TOKEN").as_deref(),
        Some("s3cret")
    );
    assert_eq!(script.secret_questions, ["token for jira/jira: "]);

    file.set(&git, key(&Source::Git, "dirs").unwrap(), None)
        .unwrap();
    assert_eq!(value(&file, "git/this-computer", "GIT_DIRS"), None);

    let refused = |field: &str, value: &str, script: &mut Script| {
        value_for(&jira, field, vec![value.into()], script)
            .unwrap_err()
            .downcast::<SourcesError>()
            .unwrap()
    };
    assert_eq!(
        refused("insecure", "maybe", &mut script),
        SourcesError::InvalidValue {
            key: JIRA_INSECURE,
            message: "Enter true or false.".to_string(),
        }
    );
    let unknown = refused("nope", "x", &mut script);
    assert_eq!(
        unknown,
        SourcesError::UnknownSetting {
            source: Source::Jira,
            field: "nope".to_string(),
        }
    );
    // What the terminal says lists the fields there are.
    assert!(
        unknown
            .to_string()
            .ends_with("use one of: url, token, insecure, email")
    );
}

/// B42: piped input that ends before a required answer stops the setup instead of asking
/// again forever.
#[test]
fn input_that_ends_early_stops_the_questions() {
    let mut piped = Lines(&b"https://gitlab.com\n"[..]);

    let err = ask_values(&Source::Gitlab, &mut piped).unwrap_err();

    assert_eq!(
        err.to_string(),
        "The input ended before every question was answered; nothing was saved"
    );
    assert!(Lines(&b""[..]).ask("url: ", false).is_err());
    assert_eq!(Lines(&b"x\r\n"[..]).ask("url: ", false).unwrap(), "x");
}

#[test]
fn resolves_connections_by_id_or_unique_name() {
    let file = ConfigFile::parse(
        "config.toml",
        b"[[gitlab]]\nlabel = \"Work\"\n\n[[gitlab]]\nname = \"oss\"\nlabel = \"OSS\"\n\n[[jira]]\nlabel = \"Work\"\n",
    )
    .unwrap();
    let connections = connections(&file);

    assert_eq!(
        resolve_connection(&connections, "oss").unwrap(),
        ConnectionId::new(Source::Gitlab, "oss")
    );
    assert_eq!(
        resolve_connection(&connections, "gitlab/work").unwrap(),
        ConnectionId::new(Source::Gitlab, "work")
    );
    assert!(matches!(
        resolve_connection(&connections, "work"),
        Err(SourcesError::Ambiguous { .. })
    ));
    assert_eq!(
        resolve_connection(&connections, "gitlab/nope"),
        Err(SourcesError::NoConnection("gitlab/nope".to_string()))
    );
}

#[test]
fn lists_connections_in_columns() {
    let info = |source: Source, name: &str, label: &str, usable: bool, reason: Option<&str>| {
        ProviderInfo {
            connection: ConnectionId::new(source, name),
            label: label.to_string(),
            wsl_distro: None,
            status: if usable {
                ProviderStatus::Available
            } else {
                ProviderStatus::Unavailable
            },
            usable,
            supported_os: Vec::new(),
            reason: reason.map(str::to_string),
            problem: None,
            recheckable: false,
            fix_action: None,
            checked_at: String::new(),
        }
    };

    let mut gitlab = info(
        Source::Gitlab,
        "oss",
        "OSS",
        false,
        Some("GitLab credentials invalid"),
    );
    gitlab.fix_action = Some(ProviderFixAction::Web {
        action: WebFixAction::CreateToken {
            url:
                "https://gitlab.example.org/-/user_settings/personal_access_tokens?scopes=read_api"
                    .into(),
            instructions: "Create a legacy token with read_api.".into(),
            classic_url: None,
        },
    });
    let lines = list_lines(&[
        info(Source::Git, "this-computer", "This computer", true, None),
        gitlab,
    ]);

    assert_eq!(
        lines,
        [
            "git/this-computer  This computer  ✓ ready",
            "gitlab/oss         OSS            ✗ GitLab credentials invalid",
            "    Create token  https://gitlab.example.org/-/user_settings/personal_access_tokens?scopes=read_api",
            "    Create a legacy token with read_api.",
        ]
    );

    let mut github = info(
        Source::Github,
        "work",
        "Work",
        false,
        Some("GitHub credentials invalid"),
    );
    github.fix_action = Some(ProviderFixAction::Web {
        action: WebFixAction::CreateToken {
            url: "https://github.com/settings/personal-access-tokens/new".into(),
            instructions: "Grant read-only access.".into(),
            classic_url: Some("https://github.com/settings/tokens/new?scopes=repo".into()),
        },
    });
    assert_eq!(
        list_lines(&[github]),
        [
            "github/work  Work  ✗ GitHub credentials invalid",
            "    Create fine-grained token  https://github.com/settings/personal-access-tokens/new",
            "    Classic token              https://github.com/settings/tokens/new?scopes=repo",
            "    Grant read-only access.",
        ]
    );
    assert_eq!(list_lines(&[]), [NO_SOURCES]);

    let mut calendar = info(
        Source::Calendar,
        "work",
        "Work",
        false,
        Some("calendar.example.org answered 404"),
    );
    calendar.fix_action = Some(ProviderFixAction::Web {
        action: WebFixAction::FeedHelp {
            guides: vec![activity_log_core::model::CalendarFeedGuide {
                service: activity_log_core::model::CalendarFeedService::OutlookCom,
                label: "Outlook.com".into(),
                instructions: "Publish the calendar.".into(),
                url: Some("https://outlook.live.com/calendar/".into()),
            }],
            recovery: Some("Paste the current ICS link.".into()),
        },
    });
    assert_eq!(
        list_lines(&[calendar]),
        [
            "calendar/work  Work  ✗ calendar.example.org answered 404",
            "    Paste the current ICS link.",
            "    Outlook.com  https://outlook.live.com/calendar/",
        ]
    );
}

#[test]
fn adding_figma_prompts_for_a_hidden_token_and_file_and_team_lists() {
    let mut file = ConfigFile::parse("config.toml", b"").unwrap();
    let mut script = Script::new(&[
        "test-figma-token",
        "https://www.figma.com/design/F1/One, F2",
        "https://www.figma.com/files/team/100001/Design, 200002",
    ]);
    let values = ask_values(&Source::Figma, &mut script).unwrap();
    let id = add(&mut file, &Source::Figma, Some("Design"), None, &values).unwrap();

    assert_eq!(id, ConnectionId::new(Source::Figma, "design"));
    assert_eq!(script.secret_questions, ["token (password, required): "]);
    assert_eq!(
        value(&file, "figma/design", "FIGMA_FILES").as_deref(),
        Some(r#"["https://www.figma.com/design/F1/One","F2"]"#)
    );
    assert_eq!(
        value(&file, "figma/design", "FIGMA_TEAMS").as_deref(),
        Some(r#"["https://www.figma.com/files/team/100001/Design","200002"]"#)
    );
}

/// Piped answers that stop after the last required one leave the optional questions after
/// it unanswered instead of failing the setup.
#[test]
fn piped_answers_may_stop_after_the_last_required_one() {
    let mut piped = Lines(&b"test-figma-token\n"[..]);
    let values = ask_values(&Source::Figma, &mut piped).unwrap();
    let keys: Vec<_> = values.iter().map(|(key, _)| key.name).collect();
    assert_eq!(keys, ["FIGMA_TOKEN"]);
}

/// A Data Center script written before Jira Cloud gives three answers (address, token,
/// insecure); the email question after them meets the end of its input and is left unset.
#[test]
fn a_jira_script_without_the_email_still_adds_its_connection() {
    let mut piped = Lines(&b"https://jira.example.org\njira-token\n\n"[..]);
    let values = ask_values(&Source::Jira, &mut piped).unwrap();
    let keys: Vec<_> = values.iter().map(|(key, _)| key.name).collect();
    assert_eq!(keys, ["JIRA_URL", "JIRA_TOKEN"]);

    let mut piped =
        Lines(&b"https://example.atlassian.net\napi-token\n\nsomeone@example.com\n"[..]);
    let values = ask_values(&Source::Jira, &mut piped).unwrap();
    let keys: Vec<_> = values.iter().map(|(key, _)| key.name).collect();
    assert_eq!(keys, ["JIRA_URL", "JIRA_TOKEN", "JIRA_EMAIL"]);
}

#[test]
fn input_that_ends_before_a_required_answer_still_fails() {
    for input in [&b""[..], &b"https://jira.example.org\n"[..]] {
        let err = ask_values(&Source::Jira, &mut Lines(input)).unwrap_err();
        assert!(err.is::<super::InputEnded>(), "{err:#}");
    }
}
