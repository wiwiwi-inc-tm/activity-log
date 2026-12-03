//! Which Jira a connection talks to, and how it signs in: the one place the deployment is
//! decided. An Atlassian account email means Jira Cloud (Basic auth with an API token), none
//! means Jira Data Center (a personal access token as Bearer). A site on Atlassian's own domain
//! is Cloud whatever the email says, so a missing email is named before anything is sent.

use std::fmt;

use reqwest::Url;

use crate::provider::{
    jira::{JIRA_EMAIL, JIRA_INSECURE, JIRA_URL, JiraConfig},
    provider_config::{ConfigSource, ProviderConfigKey, parse_bool},
};

#[cfg(test)]
mod tests;

/// How the connection signs in. Built only by [`JiraAccess::of`].
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum JiraAccess {
    /// Jira Data Center or Server: a personal access token, sent as `Bearer`.
    DataCenter { token: String },
    /// Jira Cloud: an Atlassian account email and a classic API token, sent as `Basic`.
    Cloud { email: String, token: String },
}

impl fmt::Debug for JiraAccess {
    // The token never; the email is no secret but is personal, so neither.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DataCenter { .. } => f.write_str("DataCenter"),
            Self::Cloud { .. } => f.write_str("Cloud"),
        }
    }
}

/// Why a connection's values name no Jira this program may sign in to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JiraModeProblem {
    /// A Jira Cloud site without the account email its API tokens sign in with.
    CloudNeedsEmail,
    /// Jira Cloud over plain `http`: the email and token would cross the network readable.
    CloudNeedsHttps,
    /// Jira Cloud with certificate checks off (`insecure`), which Cloud never needs.
    CloudNeedsCertificateChecks,
}

impl JiraModeProblem {
    /// The setting to change.
    pub(crate) fn field(self) -> ProviderConfigKey {
        match self {
            Self::CloudNeedsEmail => JIRA_EMAIL,
            Self::CloudNeedsHttps => JIRA_URL,
            Self::CloudNeedsCertificateChecks => JIRA_INSECURE,
        }
    }

    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::CloudNeedsEmail => {
                "Jira Cloud signs in with your Atlassian account email and an API token; enter the email."
            }
            Self::CloudNeedsHttps => "Jira Cloud needs an https address.",
            Self::CloudNeedsCertificateChecks => {
                "Jira Cloud needs certificate checks; turn Jira Insecure off."
            }
        }
    }
}

impl fmt::Display for JiraModeProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for JiraModeProblem {}

impl JiraAccess {
    /// The connection's way in, or the first reason there is none.
    pub(crate) fn of(config: &JiraConfig) -> Result<Self, JiraModeProblem> {
        let mode = Mode::of(&config.url, config.email.as_deref(), config.insecure);
        if let Some(&problem) = mode.problems.first() {
            return Err(problem);
        }
        let token = config.token.clone();
        Ok(match config.email.clone() {
            Some(email) => Self::Cloud { email, token },
            None => Self::DataCenter { token },
        })
    }
}

/// Every mode problem of `values`, for the settings check of a draft; the same rule as
/// [`JiraAccess::of`].
pub(crate) fn mode_problems(values: &dyn ConfigSource) -> Vec<JiraModeProblem> {
    let Some(url) = values.get(JIRA_URL.name) else {
        return Vec::new();
    };
    let email = values
        .get(JIRA_EMAIL.name)
        .filter(|email| !email.trim().is_empty());
    let insecure = values
        .get(JIRA_INSECURE.name)
        .and_then(|value| parse_bool(&value))
        .unwrap_or(false);
    Mode::of(&url, email.as_deref(), insecure).problems
}

struct Mode {
    problems: Vec<JiraModeProblem>,
}

impl Mode {
    fn of(url: &str, email: Option<&str>, insecure: bool) -> Self {
        let parsed = Url::parse(url.trim()).ok();
        let on_cloud_site = parsed.as_ref().is_some_and(is_cloud_site);
        let cloud = email.is_some() || on_cloud_site;
        let mut problems = Vec::new();
        if cloud && parsed.as_ref().is_some_and(|url| url.scheme() != "https") {
            problems.push(JiraModeProblem::CloudNeedsHttps);
        }
        if cloud && insecure {
            problems.push(JiraModeProblem::CloudNeedsCertificateChecks);
        }
        if on_cloud_site && email.is_none() {
            problems.push(JiraModeProblem::CloudNeedsEmail);
        }
        Self { problems }
    }
}

/// A site on Atlassian's Cloud domain (`<site>.atlassian.net`). Only a hint that settles a
/// missing email; a Cloud site elsewhere is told by its email.
fn is_cloud_site(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        host.strip_suffix(".atlassian.net")
            .is_some_and(|site| !site.is_empty())
    })
}
