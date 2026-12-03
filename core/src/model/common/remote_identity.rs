/// Who a remote token belongs to, as the server named it in the startup check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteIdentity {
    /// Stable account id: GitLab's numeric `id` as text, Jira Data Center's `key`, Jira Cloud's
    /// `accountId`. Never empty.
    pub id: String,
    /// GitLab `username`, GitHub `login`, Figma `handle`, Jira Data Center `name`; `None` when
    /// the answer names none (missing or blank alike) and for Jira Cloud, which has no user
    /// name.
    pub username: Option<String>,
}
