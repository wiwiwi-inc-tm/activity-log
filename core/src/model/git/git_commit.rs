use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::model::{
    github::{GitHubAction, GitHubEntry},
    gitlab::gitlab_entry::GitLabEntry,
};

/// A commit reachable from a branch, a tag, a remote branch or HEAD.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GitCommit {
    pub hash: String,
    pub message: String,
    /// The branch HEAD names, on the commit HEAD points at; absent on every other commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "gitlabEvent")]
    #[ts(rename = "gitlabEvent", optional)]
    pub gitlab_event: Option<Box<GitLabEntry>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "githubEvent",
        deserialize_with = "read_github_commit"
    )]
    #[ts(
        rename = "githubEvent",
        optional,
        type = "Extract<GitHubEntry, { type: 'committed' }>"
    )]
    pub github_event: Option<Box<GitHubEntry>>,
}

impl GitCommit {
    pub(crate) fn has_host_event(&self) -> bool {
        self.gitlab_event.is_some() || self.github_event.is_some()
    }
}

fn read_github_commit<'de, D>(deserializer: D) -> Result<Option<Box<GitHubEntry>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error as _;

    let event = Option::<Box<GitHubEntry>>::deserialize(deserializer)?;
    if event
        .as_ref()
        .is_some_and(|entry| !matches!(entry.action, GitHubAction::Committed { .. }))
    {
        return Err(D::Error::custom("a folded GitHub event must name a commit"));
    }
    Ok(event)
}
