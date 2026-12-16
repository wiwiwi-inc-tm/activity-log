pub mod calendar;
pub(crate) mod change_stack;
pub(crate) mod figma;
pub mod git;
pub(crate) mod github;
pub mod gitlab;
pub mod jira;
mod meeting_text;
pub mod outlook;
pub mod system;
pub(crate) mod web_link;

/// A missing row can have happened any time up to its last known update.
fn record_through(
    omissions: &mut crate::model::Omissions,
    span: &crate::model::CollectOptions,
    latest: Option<chrono::DateTime<chrono::Utc>>,
    reason: crate::model::IncompleteReason,
) {
    let end = match latest {
        Some(at) if at < span.end => at + chrono::TimeDelta::nanoseconds(1),
        _ => span.end,
    };
    if span.start < end {
        omissions.record(&crate::model::CollectOptions { end, ..*span }, reason);
    }
}
