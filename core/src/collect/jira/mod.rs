use std::collections::HashSet;

use anyhow::{Result, bail};
use chrono::{DateTime, Days, FixedOffset};

use crate::{
    diagnostics,
    model::{
        CollectOptions, IdentityEvidence, IncompleteReason, JiraEntry, JiraEntryType, JiraTag,
        Omissions, RemoteIdentity,
        jira::{jira_changelog::JiraChangelog, jira_issue::JiraIssue},
    },
    provider::{
        jira::{
            JiraConfig,
            api::{CloudPageError, JiraApi, JiraDeployment, JiraResponseError, PageAccount},
        },
        provider_context::ProviderContext,
        remote_api::paging::PageGuard,
        remote_error::RemoteFailure,
        source_failure::CollectionIdentityError,
    },
};

/// The most Jira Cloud search pages one collection reads: 10,000 issues at 50 a page. Cloud
/// pages by fresh opaque tokens, so nothing else bounds a server that never says it is done.
pub(crate) const CLOUD_PAGE_LIMIT: usize = 200;

/// Jira answered a page of another offset than asked for, only issues it had sent before, or
/// (Cloud) a page token it had sent before: read on, the search would repeat issues or never
/// end. Its answers were readable, so this is no `ApiError::Decode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PagesOutOfStep;

impl std::fmt::Display for PagesOutOfStep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "Jira sent search pages out of step (results it had sent before); stopped reading",
        )
    }
}

impl std::error::Error for PagesOutOfStep {}

/// A Jira Cloud search that cannot be read to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloudSearchError {
    /// A page said more follow (`isLast: false`) but named no token for the next.
    NoNextPage,
    /// [`CLOUD_PAGE_LIMIT`] pages read and the search still went on.
    PageLimit,
    /// A page that names no account it was read as (`X-AAccountId`), or no verified account to
    /// compare it with: nothing shows the page is the verified account's.
    NoAccountEvidence,
}

impl std::fmt::Display for CloudSearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoNextPage => f.write_str(
                "Jira Cloud said more search results follow but sent no way to read them",
            ),
            Self::PageLimit => write!(
                f,
                "Jira Cloud sent more than {CLOUD_PAGE_LIMIT} search pages; stopped reading"
            ),
            Self::NoAccountEvidence => {
                f.write_str("Jira Cloud did not say which account a search page was read as")
            }
        }
    }
}

impl std::error::Error for CloudSearchError {}

pub async fn collect_jira(
    options: &CollectOptions,
    context: &ProviderContext,
) -> Result<Vec<JiraEntry>> {
    Ok(collect_with_omissions(options, context).await?.0)
}

pub(crate) async fn collect_with_omissions(
    options: &CollectOptions,
    context: &ProviderContext,
) -> Result<(Vec<JiraEntry>, Omissions)> {
    let config = context.config::<JiraConfig>()?;
    let api = JiraApi::new(config).map_err(|error| error.into_error())?;
    collect_with(&api, options, context.identity()).await
}

/// [`collect_jira`] on a client; `identity` is what the startup check verified.
pub(crate) async fn collect_with(
    api: &JiraApi,
    options: &CollectOptions,
    identity: &IdentityEvidence,
) -> Result<(Vec<JiraEntry>, Omissions)> {
    // JQL dates are read in the Jira user's timezone, which can be a day behind UTC; the exact
    // range is applied to every entry in `map_jira_issues`.
    let since = (options.start.date_naive() - Days::new(1))
        .format("%Y-%m-%d")
        .to_string();
    let jql = jira_search_jql(&since);

    let (issues, missing_page) = match api.deployment() {
        JiraDeployment::DataCenter => search_data_center(api, &jql).await?,
        JiraDeployment::Cloud => (search_cloud(api, &jql, identity).await?, false),
    };

    let partial = partial_changelogs(&issues);
    if !partial.is_empty() {
        diagnostics::warn(
            "jira",
            format!(
                "Jira sent only part of the change history of {}; status changes outside it are missing",
                describe_issues(&partial)
            ),
        );
    }

    let (entries, mut omissions) = map_jira_issues(&issues, options);
    if missing_page {
        omissions.record(options, IncompleteReason::PartialResponse);
    }
    Ok((entries, omissions))
}

fn search_failure(error: JiraResponseError) -> anyhow::Error {
    match error {
        JiraResponseError::Remote(error) => anyhow::Error::new(RemoteFailure {
            service: JiraApi::SERVICE.into(),
            error,
        }),
        error => anyhow::Error::new(error),
    }
}

/// Every issue of a Data Center search, paged by offset.
async fn search_data_center(api: &JiraApi, jql: &str) -> Result<(Vec<JiraIssue>, bool)> {
    let mut issues = Vec::new();
    let mut seen = HashSet::new();
    let mut start_at = 0;
    loop {
        let page = api
            .search_data_center(jql, start_at)
            .await
            .map_err(search_failure)?;

        // A page of another offset, or one with nothing new, would repeat issues or never end;
        // an issue that moved into a later page is kept once.
        let received = page.issues.len();
        let fresh: Vec<JiraIssue> = page
            .issues
            .into_iter()
            .filter(|issue| seen.insert(issue.key.clone()))
            .collect();
        if page.start_at.is_some_and(|start| start != start_at)
            || (received > 0 && fresh.is_empty())
        {
            bail!(PagesOutOfStep);
        }
        issues.extend(fresh);
        match next_start(start_at, received, page.total, page.is_last) {
            Some(next) => start_at = next,
            None => {
                let missing_page = received == 0
                    && page.is_last != Some(true)
                    && (page.is_last == Some(false)
                        || page.total.is_some_and(|total| total > start_at));
                return Ok((issues, missing_page));
            }
        }
    }
}

/// Every issue of a Jira Cloud search, paged by the token each page names. Every page must be
/// read as the account the startup check verified (`X-AAccountId`): one read as another is a
/// change of account, one that names none fails the collection before anything is kept.
async fn search_cloud(
    api: &JiraApi,
    jql: &str,
    identity: &IdentityEvidence,
) -> Result<Vec<JiraIssue>> {
    let IdentityEvidence::Verified(verified) = identity else {
        bail!(CloudSearchError::NoAccountEvidence);
    };
    let mut issues = Vec::new();
    let mut seen = HashSet::new();
    let mut tokens = PageGuard::<String, ()>::new();
    let mut token: Option<String> = None;
    for _ in 0..CLOUD_PAGE_LIMIT {
        let page = api
            .search_cloud(jql, token.as_deref(), &verified.id)
            .await
            .map_err(|error| match error {
                CloudPageError::Response(error) => search_failure(error),
                CloudPageError::Account(PageAccount::Missing) => {
                    anyhow::Error::new(CloudSearchError::NoAccountEvidence)
                }
                CloudPageError::Account(PageAccount::Other(account)) => {
                    anyhow::Error::new(CollectionIdentityError::Changed(RemoteIdentity {
                        id: account,
                        username: None,
                    }))
                }
            })?;
        // Results are eventually consistent: an issue that moved between pages is kept once.
        issues.extend(
            page.issues
                .into_iter()
                .filter(|issue| seen.insert(issue.key.clone())),
        );
        let next = page.next_page_token.filter(|next| !next.trim().is_empty());
        match (next, page.is_last) {
            (_, Some(true)) | (None, None) => return Ok(issues),
            (None, Some(false)) => bail!(CloudSearchError::NoNextPage),
            (Some(next), _) => {
                if tokens.begin(next.clone()).is_err() {
                    bail!(PagesOutOfStep);
                }
                token = Some(next);
            }
        }
    }
    bail!(CloudSearchError::PageLimit)
}

/// Where the next page starts. Paging follows what came back: the server may cap a page below
/// `PAGE_SIZE`, so only an empty page, `isLast` or reaching `total` ends it, never a short
/// page alone.
pub(crate) fn next_start(
    start_at: usize,
    received: usize,
    total: Option<usize>,
    is_last: Option<bool>,
) -> Option<usize> {
    let next = start_at + received;
    let more = received > 0 && is_last != Some(true) && total.is_none_or(|total| next < total);
    more.then_some(next)
}

/// Keys of issues whose embedded changelog is only one page of it.
pub(crate) fn partial_changelogs(issues: &[JiraIssue]) -> Vec<String> {
    issues
        .iter()
        .filter(|issue| {
            issue
                .changelog
                .as_ref()
                .is_some_and(JiraChangelog::is_partial)
        })
        .map(|issue| issue.key.clone())
        .collect()
}

/// The issues for a log line. Keys are server text, so only well-formed ones (`ABC-12`) are
/// shown, at most five; the rest are counted.
pub(crate) fn describe_issues(keys: &[String]) -> String {
    const SHOWN: usize = 5;
    let shown: Vec<&str> = keys
        .iter()
        .map(String::as_str)
        .filter(|key| is_issue_key(key))
        .take(SHOWN)
        .collect();
    let more = keys.len() - shown.len();
    match (shown.is_empty(), more) {
        (true, _) => format!("{} issues", keys.len()),
        (false, 0) => shown.join(", "),
        (false, more) => format!("{} and {more} more", shown.join(", ")),
    }
}

/// `PROJECT-123`: a project key of capitals, digits and `_` starting with a capital, a
/// number without leading zeros; at most 100 characters.
fn is_issue_key(key: &str) -> bool {
    let Some((project, number)) = key.rsplit_once('-') else {
        return false;
    };
    key.len() <= 100
        && project.starts_with(|ch: char| ch.is_ascii_uppercase())
        && project.len() >= 2
        && project
            .chars()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_')
        && number.starts_with(|ch: char| matches!(ch, '1'..='9'))
        && number.chars().all(|ch| ch.is_ascii_digit())
}

/// Issues touched on or after `since`. There is deliberately no upper bound on `updatedDate`:
/// an issue changed inside the range and again later is still relevant, and the changelog
/// filter in `map_jira_issues` cuts entries off at the end of the range.
pub(crate) fn jira_search_jql(since: &str) -> String {
    format!("updatedDate >= \"{since}\" AND (assignee = currentUser() OR reporter = currentUser())")
}

fn map_jira_issues(issues: &[JiraIssue], options: &CollectOptions) -> (Vec<JiraEntry>, Omissions) {
    let mut entries = Vec::new();
    let mut omissions = Omissions::default();

    for issue in issues {
        let created = parse_jira_timestamp(&issue.fields.created);
        let updated = parse_jira_timestamp(&issue.fields.updated);
        // Jira's search has no upper bound. Only days in this issue's
        // lifetime could have lost a creation, update or status change.
        let span = CollectOptions {
            start: created.map_or(options.start, |at| options.start.max(at.to_utc())),
            ..*options
        };
        let mut missing = |reason| {
            crate::collect::record_through(
                &mut omissions,
                &span,
                updated.map(|at| at.to_utc()),
                reason,
            );
        };
        let mut unreadable = created.is_none() || updated.is_none();
        if let Some(created) = created.filter(|at| options.contains(at.to_utc())) {
            entries.push(JiraEntry {
                source: JiraTag,
                connection: crate::model::ConnectionName::unstamped(),
                id: format!("{}:created", issue.key),
                entry_type: JiraEntryType::IssueCreated,
                timestamp: created.into(),
                key: issue.key.clone(),
                title: issue.fields.summary.clone(),
                status: issue.fields.status.name.clone(),
                issue_type: issue.fields.issuetype.name.clone(),
                from_status: None,
                to_status: None,
            });
        }

        if let Some(changelog) = &issue.changelog {
            if changelog.is_partial() {
                missing(IncompleteReason::SourceLimit);
            }
            for history in &changelog.histories {
                let mut statuses = history
                    .items
                    .iter()
                    .filter(|item| item.field.eq_ignore_ascii_case("status"));
                let Some(changed) = parse_jira_timestamp(&history.created) else {
                    unreadable |= statuses.next().is_some();
                    continue;
                };
                if !options.contains(changed.to_utc()) {
                    continue;
                }

                for item in statuses {
                    entries.push(JiraEntry {
                        source: JiraTag,
                        connection: crate::model::ConnectionName::unstamped(),
                        id: match &history.id {
                            Some(history_id) => format!("{}:status:{history_id}", issue.key),
                            None => format!(
                                "{}:status:{}:{}",
                                issue.key,
                                changed.to_rfc3339(),
                                item.to_string.as_deref().unwrap_or_default()
                            ),
                        },
                        entry_type: JiraEntryType::StatusChanged,
                        timestamp: changed.into(),
                        key: issue.key.clone(),
                        title: issue.fields.summary.clone(),
                        status: item
                            .to_string
                            .clone()
                            .unwrap_or_else(|| issue.fields.status.name.clone()),
                        issue_type: issue.fields.issuetype.name.clone(),
                        from_status: item.from_string.clone(),
                        to_status: item.to_string.clone(),
                    });
                }
            }
        }

        if unreadable {
            missing(IncompleteReason::Unreadable);
        }
        if let Some(updated) = updated.filter(|at| options.contains(at.to_utc()))
            && issue.fields.updated != issue.fields.created
            && !is_status_change(issue, updated)
        {
            entries.push(JiraEntry {
                source: JiraTag,
                connection: crate::model::ConnectionName::unstamped(),
                // Jira names only the latest change; each one seen is its own entry (cached days
                // keep earlier ones), so the instant tells them apart in any range.
                id: format!("{}:updated:{}", issue.key, updated.to_utc().to_rfc3339()),
                entry_type: JiraEntryType::IssueUpdated,
                timestamp: updated.into(),
                key: issue.key.clone(),
                title: issue.fields.summary.clone(),
                status: issue.fields.status.name.clone(),
                issue_type: issue.fields.issuetype.name.clone(),
                from_status: None,
                to_status: None,
            });
        }
    }

    (entries, omissions)
}

/// Whether the issue's latest change, `updated`, is a status change, which is shown already:
/// the latest record of its change history is one, at `updated` (Jira stamps both alike, to
/// within its second). Decided from the changes themselves, never from the range, so every
/// partition of a span gives the same entries; an edit after a status change, however soon,
/// is an entry of its own.
fn is_status_change(issue: &JiraIssue, updated: DateTime<FixedOffset>) -> bool {
    let latest = issue
        .changelog
        .iter()
        .flat_map(|changelog| &changelog.histories)
        .filter_map(|history| Some((parse_jira_timestamp(&history.created)?, history)))
        .max_by_key(|(changed, _)| *changed);
    latest.is_some_and(|(changed, history)| {
        history
            .items
            .iter()
            .any(|item| item.field.eq_ignore_ascii_case("status"))
            && (updated - changed).abs() < chrono::Duration::seconds(1)
    })
}

/// Jira writes offsets without a colon (`2026-03-05T08:00:00.000+0100`), which is not RFC 3339;
/// entries are re-emitted as RFC 3339 so every client can parse them.
pub(crate) fn parse_jira_timestamp(raw: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(raw)
        .or_else(|_| DateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.f%z"))
        .ok()
}

#[cfg(test)]
mod tests;
