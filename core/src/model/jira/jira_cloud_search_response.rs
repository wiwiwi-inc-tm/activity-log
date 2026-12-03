use serde::Deserialize;

use super::jira_issue::JiraIssue;

/// A page of Jira Cloud's `GET /rest/api/3/search/jql`, which pages by an opaque token and
/// sends no `total`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct JiraCloudSearchResponse {
    pub issues: Vec<JiraIssue>,
    /// The next page's token; absent or `null` on the last page.
    #[serde(default)]
    pub next_page_token: Option<String>,
    #[serde(default)]
    pub is_last: Option<bool>,
}
