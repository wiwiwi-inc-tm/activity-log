use super::{JiraAccess, JiraModeProblem, mode_problems};
use crate::provider::{connection::ConnectionValues, jira::JiraConfig};

fn config(url: &str, email: Option<&str>, insecure: bool) -> JiraConfig {
    JiraConfig {
        url: url.to_string(),
        token: "jira-example-token".to_string(),
        insecure,
        email: email.map(str::to_string),
    }
}

fn values(url: &str, email: Option<&str>, insecure: Option<&str>) -> ConnectionValues {
    ConnectionValues::new(
        [
            ("JIRA_URL".to_string(), Some(url.to_string())),
            ("JIRA_EMAIL".to_string(), email.map(str::to_string)),
            ("JIRA_INSECURE".to_string(), insecure.map(str::to_string)),
        ]
        .into(),
    )
}

#[test]
fn an_email_means_cloud_and_none_means_data_center() {
    let cloud = JiraAccess::of(&config(
        "https://jira.example.org",
        Some("someone@example.com"),
        false,
    ));
    assert!(matches!(cloud, Ok(JiraAccess::Cloud { .. })));
    for url in [
        "https://jira.example.org",
        "http://jira.example.org:8080/jira",
    ] {
        for insecure in [false, true] {
            assert!(
                matches!(
                    JiraAccess::of(&config(url, None, insecure)),
                    Ok(JiraAccess::DataCenter { .. })
                ),
                "{url} {insecure}"
            );
        }
    }
}

#[test]
fn an_atlassian_site_without_an_email_needs_one_before_anything_is_sent() {
    for url in [
        "https://example.atlassian.net",
        "https://Example.Atlassian.NET./",
    ] {
        assert_eq!(
            JiraAccess::of(&config(url, None, false)),
            Err(JiraModeProblem::EmailMissing),
            "{url}"
        );
    }
    // Atlassian's own domain alone, or a name that only ends alike, is no Cloud site.
    for url in ["https://atlassian.net", "https://notatlassian.net"] {
        assert!(matches!(
            JiraAccess::of(&config(url, None, false)),
            Ok(JiraAccess::DataCenter { .. })
        ));
    }
}

#[test]
fn cloud_refuses_plain_http_and_certificate_checks_off() {
    for (url, email, insecure, problem) in [
        (
            "http://jira.example.org",
            Some("someone@example.com"),
            false,
            JiraModeProblem::PlainHttp,
        ),
        (
            "https://jira.example.org",
            Some("someone@example.com"),
            true,
            JiraModeProblem::CertificateChecksOff,
        ),
        // A Cloud site is Cloud also without its email.
        (
            "http://example.atlassian.net",
            None,
            false,
            JiraModeProblem::PlainHttp,
        ),
        (
            "https://example.atlassian.net",
            None,
            true,
            JiraModeProblem::CertificateChecksOff,
        ),
    ] {
        assert_eq!(
            JiraAccess::of(&config(url, email, insecure)),
            Err(problem),
            "{url}"
        );
    }
}

#[test]
fn the_settings_check_finds_every_problem_at_its_field() {
    let found = mode_problems(&values("http://example.atlassian.net", None, Some("true")));
    assert_eq!(
        found,
        [
            JiraModeProblem::PlainHttp,
            JiraModeProblem::CertificateChecksOff,
            JiraModeProblem::EmailMissing,
        ]
    );
    assert_eq!(
        found
            .iter()
            .map(|problem| problem.field().name)
            .collect::<Vec<_>>(),
        ["JIRA_URL", "JIRA_INSECURE", "JIRA_EMAIL"]
    );
    assert!(mode_problems(&values("http://jira.example.org", None, Some("true"))).is_empty());
    assert!(
        mode_problems(&values(
            "https://example.atlassian.net",
            Some("someone@example.com"),
            Some("false")
        ))
        .is_empty()
    );
    // A blank email is none.
    assert_eq!(
        mode_problems(&values("https://example.atlassian.net", Some("  "), None)),
        [JiraModeProblem::EmailMissing]
    );
}

#[test]
fn debug_output_names_the_way_in_only() {
    let cloud = JiraAccess::of(&config(
        "https://example.atlassian.net",
        Some("someone@example.com"),
        false,
    ))
    .unwrap();
    let data_center = JiraAccess::of(&config("https://jira.example.org", None, false)).unwrap();
    for access in [cloud, data_center] {
        let shown = format!("{access:?}");
        assert!(!shown.contains("jira-example-token"), "{shown}");
        assert!(!shown.contains("someone@example.com"), "{shown}");
    }
}

/// Jira Cloud is the usual case, yet a Cloud site has no one address: the URL keeps no default
/// and stays required, and its placeholder is a Cloud site, which needs the email it suggests.
#[test]
fn the_empty_fields_suggest_a_cloud_site_and_its_email() {
    use crate::provider::{
        jira::{JIRA_EMAIL, JIRA_URL},
        provider_config::value_problem,
    };

    const { assert!(JIRA_URL.required && JIRA_URL.default.is_none()) };
    let site = JIRA_URL.placeholder.expect("the Jira URL suggests a site");
    let email = JIRA_EMAIL
        .placeholder
        .expect("the email suggests an address");
    assert_eq!(value_problem(site, JIRA_URL), None);
    assert_eq!(value_problem(email, JIRA_EMAIL), None);
    assert_eq!(
        mode_problems(&values(site, None, None)),
        vec![JiraModeProblem::EmailMissing]
    );
    assert_eq!(mode_problems(&values(site, Some(email), None)), Vec::new());
}
