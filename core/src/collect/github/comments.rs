use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use tokio::sync::Mutex as AsyncMutex;

use crate::{
    diagnostics,
    model::{
        ConnectionId, IncompleteReason, Timestamp,
        github::{CommentTarget, GitHubAction, IssueRef},
    },
    provider::{
        github::api::{
            GitHubApi,
            pager::{Page, PageError, Pager},
        },
        remote_error::{ApiError, QueryErrorKind},
    },
};

use super::{
    Collection,
    commit_repositories::{RepositoryNode, RepositoryQuery},
    entry,
    error::CollectionError,
    node_refusals, pull_request_ref,
    releases::ReleaseScan,
    response::{HostedItem, Viewer, nonblank},
};

pub(super) const ISSUE_COMMENTS: &str = include_str!("queries/issue_comments.graphql");
pub(super) const MORE_REVIEW_COMMENTS: &str = concat!(
    include_str!("queries/more_review_comments.graphql"),
    include_str!("queries/review_comment_page.graphql")
);

#[derive(Default)]
pub(crate) struct GitHubCollection {
    runs: Mutex<HashMap<ConnectionId, Arc<ConnectionRun>>>,
}

impl GitHubCollection {
    pub(super) fn run(&self, connection: &ConnectionId) -> Arc<ConnectionRun> {
        let mut runs = self.runs.lock().unwrap_or_else(|error| error.into_inner());
        runs.entry(connection.clone())
            .or_insert_with(|| Arc::new(ConnectionRun::new(connection.to_string())))
            .clone()
    }
}

pub(super) struct ConnectionRun {
    scope: String,
    state: AsyncMutex<ConnectionState>,
    pub(super) releases: AsyncMutex<ReleaseScan>,
}

impl Default for ConnectionRun {
    fn default() -> Self {
        Self::new("github".into())
    }
}

impl ConnectionRun {
    fn new(scope: String) -> Self {
        Self {
            scope,
            state: AsyncMutex::default(),
            releases: AsyncMutex::default(),
        }
    }

    pub(super) async fn record_refused_candidates(&self, count: usize) {
        if count > 0 {
            self.state.lock().await.refused_candidates += count;
        }
    }
}

impl Drop for ConnectionRun {
    fn drop(&mut self) {
        let state = self.state.get_mut();
        self.releases.get_mut().report(&self.scope);
        if state.refused_comments > 0 {
            diagnostics::warn(
                &self.scope,
                format!(
                    "Skipped {} GitHub conversation comments the token could not read",
                    state.refused_comments,
                ),
            );
        }
        if state.refused_candidates > 0 {
            diagnostics::warn(
                &self.scope,
                format!(
                    "Skipped {} refused search results from GitHub",
                    state.refused_candidates
                ),
            );
        }
    }
}

#[derive(Default)]
struct ConnectionState {
    walk: ConversationWalk,
    refused_comments: usize,
    refused_candidates: usize,
}

struct ConversationWalk {
    pager: Pager,
    missing_through: BTreeMap<IncompleteReason, Option<DateTime<Utc>>>,
    oldest_update: Option<DateTime<Utc>>,
    comments: BTreeMap<DateTime<Utc>, Vec<ConversationComment>>,
    refused_comments: usize,
}

impl Default for ConversationWalk {
    fn default() -> Self {
        Self {
            pager: Pager::new(),
            missing_through: BTreeMap::new(),
            oldest_update: None,
            comments: BTreeMap::new(),
            refused_comments: 0,
        }
    }
}

#[derive(Serialize)]
struct ConversationVariables<'a> {
    after: Option<&'a str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Conversations {
    issue_comments: Page,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConversationComment {
    #[serde(deserialize_with = "nonblank")]
    id: String,
    created_at: Timestamp,
    updated_at: Timestamp,
    #[serde(deserialize_with = "comment_body")]
    body: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pull_request: Option<HostedItem>,
    issue: Option<HostedItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InlineComment {
    #[serde(deserialize_with = "nonblank")]
    id: String,
    #[serde(deserialize_with = "nonblank")]
    path: String,
    #[serde(deserialize_with = "comment_body")]
    body: Option<String>,
}

#[derive(Serialize)]
struct MoreCommentVariables<'a> {
    id: &'a str,
    after: &'a str,
}

#[derive(Deserialize)]
struct ReviewComments {
    id: String,
    comments: Page,
}

impl Collection<'_> {
    pub(super) async fn conversation_comments(&mut self, run: &ConnectionRun) -> Result<()> {
        let mut state = run.state.lock().await;
        // A failed or cancelled request can advance a pager. Publish the memo and new count
        // only on success.
        let mut walk = std::mem::take(&mut state.walk);
        while walk
            .oldest_update
            .is_none_or(|update| update >= self.options.start)
        {
            let mut denied = 0;
            let Some(batch) = walk
                .pager
                .next::<_, anyhow::Error>(
                    async |after| {
                        let answer = self
                            .api
                            .graphql_answer(ISSUE_COMMENTS, &ConversationVariables { after })
                            .await?;
                        let (response, refused): (Viewer<Conversations>, _) = node_refusals::read(
                            answer,
                            &[&["viewer", "issueComments", "nodes"]],
                            &[QueryErrorKind::Forbidden, QueryErrorKind::NotFound],
                        )
                        .map_err(GitHubApi::failure)?;
                        denied = refused;
                        Ok(response.viewer.issue_comments)
                    },
                    |row: &ConversationComment| &row.id,
                )
                .await?
            else {
                break;
            };
            self.skipped += batch.skipped;
            walk.refused_comments += denied;
            // Pages descend by update time. An unreadable comment can have been
            // created no later than the previous page's last readable update.
            for (count, reason) in [
                (denied, IncompleteReason::AccessRestricted),
                (batch.skipped, IncompleteReason::Unreadable),
            ] {
                if count > 0 {
                    walk.missing_through
                        .entry(reason)
                        .or_insert(walk.oldest_update);
                }
            }
            // Save the entire page, including rows that belong to a later, older chunk.
            for comment in batch.rows {
                let created_at = comment.created_at.utc();
                let updated_at = comment.updated_at.utc();
                if updated_at < created_at
                    || walk.oldest_update.is_some_and(|oldest| updated_at > oldest)
                {
                    return Err(CollectionError::CommentOrder.into());
                }
                walk.oldest_update = Some(updated_at);
                walk.comments.entry(created_at).or_default().push(comment);
            }
        }

        for (&reason, &latest) in &walk.missing_through {
            crate::collect::record_through(&mut self.omissions, &self.options, latest, reason);
        }
        for (_, comments) in walk.comments.range(self.options.start..self.options.end) {
            for comment in comments {
                self.conversation_comment(comment);
            }
        }
        state.refused_comments += std::mem::take(&mut walk.refused_comments);
        state.walk = walk;
        Ok(())
    }

    fn conversation_comment(&mut self, comment: &ConversationComment) {
        let (item, target) = if let Some(pull) = &comment.pull_request {
            let web_url = self.shown_url(pull.url.as_deref());
            (
                pull,
                CommentTarget::PullRequest(pull_request_ref(pull, web_url)),
            )
        } else if let Some(issue) = &comment.issue {
            let web_url = self.shown_url(issue.url.as_deref());
            (
                issue,
                CommentTarget::Issue(IssueRef {
                    number: issue.number.get(),
                    title: issue.title.clone(),
                    web_url,
                }),
            )
        } else {
            self.skipped += 1;
            self.omissions.record_day(
                comment.created_at.utc().date_naive(),
                IncompleteReason::Unreadable,
            );
            return;
        };
        self.entries.push(entry(
            comment.id.clone(),
            comment.created_at.clone(),
            item.repository.name_with_owner.clone(),
            GitHubAction::CommentedOn {
                target,
                body: comment.body.clone(),
            },
        ));
    }

    pub(super) async fn inline_comments(
        &mut self,
        review_id: &str,
        submitted_at: &Timestamp,
        first: Page,
        item: &HostedItem,
    ) -> Result<()> {
        let mut first = Some(first);
        let mut pager = Pager::new();
        while let Some(batch) = pager
            .next_or_stop::<_, anyhow::Error>(
                async |after| {
                    if let Some(first) = first.take() {
                        return Ok(Some(first));
                    }
                    let after = after.ok_or(PageError::MissingNextCursor)?;
                    match more_comments(
                        self.api,
                        MoreCommentVariables {
                            id: review_id,
                            after,
                        },
                    )
                    .await?
                    {
                        RepositoryNode::Readable(page) => Ok(Some(page)),
                        RepositoryNode::Unavailable => {
                            self.omissions.record_day(
                                submitted_at.utc().date_naive(),
                                IncompleteReason::AccessRestricted,
                            );
                            self.unreadable_comment_repositories
                                .insert(item.repository.name_with_owner.clone());
                            Ok(None)
                        }
                    }
                },
                |row: &InlineComment| &row.id,
            )
            .await?
        {
            if batch.skipped > 0 {
                self.skipped += batch.skipped;
                self.omissions.record_day(
                    submitted_at.utc().date_naive(),
                    IncompleteReason::Unreadable,
                );
            }
            for comment in batch.rows {
                let web_url = self.shown_url(item.url.as_deref());
                self.entries.push(entry(
                    comment.id,
                    submitted_at.clone(),
                    item.repository.name_with_owner.clone(),
                    GitHubAction::CommentedOn {
                        target: CommentTarget::ReviewLine {
                            pull_request: pull_request_ref(item, web_url),
                            path: comment.path,
                        },
                        body: comment.body,
                    },
                ));
            }
        }
        Ok(())
    }
}

async fn more_comments(
    api: &GitHubApi,
    variables: MoreCommentVariables<'_>,
) -> Result<RepositoryNode<Page>> {
    let answer = api.graphql_answer(MORE_REVIEW_COMMENTS, &variables).await?;
    let nodes = RepositoryQuery::Node
        .read::<ReviewComments>(answer)
        .map_err(GitHubApi::failure)?;
    match nodes
        .into_iter()
        .next()
        .ok_or_else(|| GitHubApi::failure(ApiError::Decode))?
    {
        RepositoryNode::Unavailable => Ok(RepositoryNode::Unavailable),
        RepositoryNode::Readable(response) => {
            if response.id != variables.id {
                return Err(CollectionError::CommentReviewMismatch.into());
            }
            Ok(RepositoryNode::Readable(response.comments))
        }
    }
}

fn comment_body<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let body = String::deserialize(deserializer)?;
    let body = body.trim();
    Ok((!body.is_empty()).then(|| body.to_owned()))
}
