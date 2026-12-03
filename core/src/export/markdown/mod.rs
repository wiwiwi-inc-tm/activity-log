//! The Markdown export: entries grouped by day in the reader's time zone.

use chrono::{DateTime, TimeZone};

use crate::model::{
    ActivityEntry, ActivityLog, CalendarEntry, FigmaActivity, FigmaEntry, GitActivity, GitCommit,
    GitEntry, GitLabEntry, GitStash, JiraEntry, MeetingBody, OutlookEntry, SystemEntry,
    github::{CommentTarget, GitHubAction, GitHubEntry, GitHubReviewState, Item},
};

#[cfg(test)]
mod tests;

/// Renders `log` grouped by calendar day in `tz`, the reader's timezone.
pub fn to_markdown<Tz: TimeZone>(log: &ActivityLog, tz: &Tz) -> String {
    let local = |timestamp: &str| {
        DateTime::parse_from_rfc3339(timestamp)
            .ok()
            .map(|instant| instant.with_timezone(tz).naive_local())
    };
    let range = |timestamp: &str| {
        local(timestamp)
            .map(|instant| instant.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_else(|| text(timestamp))
    };
    let mut markdown = format!(
        "# Activity Summary — {} to {}\n\nTotal: {} events\n\n",
        range(&log.meta.start),
        range(&log.meta.end),
        log.entries.len()
    );

    let mut by_day = std::collections::BTreeMap::<chrono::NaiveDate, Vec<_>>::new();
    for entry in &log.entries {
        let instant = entry.timestamp().instant().with_timezone(tz).naive_local();
        by_day
            .entry(instant.date())
            .or_default()
            .push((instant, entry));
    }

    for (day, entries) in by_day.into_iter().rev() {
        let label = day.format("%A, %-d %B %Y");
        markdown.push_str(&format!("## {label}\n\n"));

        for (instant, entry) in entries {
            markdown.push_str(&entry_line(entry, instant.format("%H:%M")));
        }

        markdown.push('\n');
    }

    markdown
}

/// The list item of one entry, at `time` of its day.
fn entry_line(entry: &ActivityEntry, time: impl std::fmt::Display) -> String {
    match entry {
        ActivityEntry::Git(GitEntry { repo, activity, .. }) => match activity {
            GitActivity::Committed(GitCommit { message, .. }) => {
                format!("- **[git]** {} {} ({time})\n", code(repo), text(message))
            }
            GitActivity::Stashed(GitStash { message, .. }) => {
                let message = message
                    .as_deref()
                    .map(|message| format!(": {}", text(message)))
                    .unwrap_or_default();
                format!("- **[git]** {} stashed{message} ({time})\n", code(repo))
            }
        },
        ActivityEntry::GitLab(GitLabEntry {
            entry_type, title, ..
        }) => {
            let title = title
                .as_deref()
                .map(|title| format!(": {}", text(title)))
                .unwrap_or_default();
            format!("- **[gitlab]** {entry_type}{title} ({time})\n")
        }
        ActivityEntry::GitHub(entry) => github_line(entry, time),
        ActivityEntry::Jira(JiraEntry {
            key, title, status, ..
        }) => format!(
            "- **[jira]** {}: {} [{}] ({time})\n",
            text(key),
            text(title),
            text(status)
        ),
        ActivityEntry::Outlook(OutlookEntry {
            title,
            location,
            meeting,
            ..
        }) => meeting_line(
            "outlook",
            title.as_deref(),
            location.as_deref(),
            meeting,
            time,
        ),
        ActivityEntry::System(SystemEntry { label, .. }) => {
            format!("- **[system]** {} ({time})\n", text(label))
        }
        ActivityEntry::Calendar(CalendarEntry {
            title,
            location,
            meeting,
            ..
        }) => meeting_line(
            "calendar",
            title.as_deref(),
            location.as_deref(),
            meeting,
            time,
        ),
        ActivityEntry::Figma(FigmaEntry {
            file_name,
            project,
            activity,
            ..
        }) => {
            let action = match activity {
                FigmaActivity::VersionSaved { label, .. } => {
                    format!("saved version \"{}\"", text(label))
                }
                FigmaActivity::Edited { .. } => "edited".to_owned(),
                FigmaActivity::Commented {
                    message, number, ..
                } => {
                    format!(
                        "{}: {}",
                        match number {
                            Some(number) => format!("commented #{number}"),
                            None => "commented".to_owned(),
                        },
                        text(message.as_deref().unwrap_or("(No comment text)"))
                    )
                }
                FigmaActivity::Replied {
                    message,
                    thread_number,
                    ..
                } => {
                    format!(
                        "{}: {}",
                        match thread_number {
                            Some(number) => format!("replied in #{number}"),
                            None => "replied".to_owned(),
                        },
                        text(message.as_deref().unwrap_or("(No comment text)"))
                    )
                }
            };
            let place = match project {
                Some(project) => format!("{} in {}", text(file_name), text(project)),
                None => text(file_name),
            };
            format!("- **[figma]** {place}: {action} ({time})\n")
        }
    }
}

fn github_line(entry: &GitHubEntry, time: impl std::fmt::Display) -> String {
    let (action, kind, number, title) = match &entry.action {
        GitHubAction::Opened {
            target: Item::PullRequest(pull),
        } => ("Opened", "pull request", pull.number, &pull.title),
        GitHubAction::Opened {
            target: Item::Issue(issue),
        } => ("Opened", "issue", issue.number, &issue.title),
        GitHubAction::Closed {
            target: Item::PullRequest(pull),
        } => ("Closed", "pull request", pull.number, &pull.title),
        GitHubAction::Closed {
            target: Item::Issue(issue),
        } => ("Closed", "issue", issue.number, &issue.title),
        GitHubAction::Merged { pull_request } => (
            "Merged",
            "pull request",
            pull_request.number,
            &pull_request.title,
        ),
        GitHubAction::Reviewed {
            pull_request,
            state,
        } => {
            let action = match state {
                GitHubReviewState::Approved => "Approved",
                GitHubReviewState::ChangesRequested => "Requested changes on",
                GitHubReviewState::Commented => "Reviewed",
                GitHubReviewState::Dismissed => "Reviewed (dismissed)",
            };
            (
                action,
                "pull request",
                pull_request.number,
                &pull_request.title,
            )
        }
        GitHubAction::CommentedOn { target, body } => {
            let (subject, title) = match target {
                CommentTarget::PullRequest(pull) => {
                    (format!("pull request #{}", pull.number), &pull.title)
                }
                CommentTarget::Issue(issue) => (format!("issue #{}", issue.number), &issue.title),
                CommentTarget::ReviewLine { pull_request, path } => (
                    format!("{} in pull request #{}", code(path), pull_request.number),
                    &pull_request.title,
                ),
            };
            let body = body
                .as_deref()
                .map_or_else(String::new, |body| format!(": {}", text(body)));
            return format!(
                "- **[github]** {} Commented on {subject} {}{body} ({time})\n",
                code(&entry.repository),
                text(title),
            );
        }
        GitHubAction::Committed {
            sha,
            message,
            branch,
            ..
        } => {
            let short_sha = sha.chars().take(7).collect::<String>();
            let headline = message
                .as_deref()
                .map_or_else(String::new, |message| format!(" {}", text(message)));
            return format!(
                "- **[github]** {} Committed to {} {}{headline} ({time})\n",
                code(&entry.repository),
                code(branch),
                code(&short_sha),
            );
        }
        GitHubAction::Released { release } => {
            let action = if release.prerelease {
                "Published prerelease"
            } else {
                "Published release"
            };
            let name = release
                .name
                .as_deref()
                .map_or_else(String::new, |name| format!(" {}", text(name)));
            return format!(
                "- **[github]** {} {action} {}{name} ({time})\n",
                code(&entry.repository),
                code(&release.tag),
            );
        }
    };
    format!(
        "- **[github]** {} {action} {kind} #{number} {} ({time})\n",
        code(&entry.repository),
        text(title)
    )
}

/// A meeting's list item, whichever source it came from.
fn meeting_line(
    source: &str,
    title: Option<&str>,
    location: Option<&str>,
    meeting: &MeetingBody,
    time: impl std::fmt::Display,
) -> String {
    format!(
        "- **[{source}]** {}{} ({time}, {})\n",
        text(title.unwrap_or(NO_TITLE)),
        location
            .map(|location| format!(" @ {}", text(location)))
            .unwrap_or_default(),
        format_duration(meeting.duration_minutes),
    )
}

/// Text from a source on one line, with the characters that would start Markdown inline
/// syntax (emphasis, links, code, HTML, entities) escaped. Line breaks become spaces, so no
/// title or message can start a heading, a list or a block of its own. Kept apart from the
/// terminal's sanitizing: this is about the document's structure.
fn text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in one_line(raw).chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '&' | '~' | '|'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `raw` as a code span: fenced by more backticks than any run inside it, and padded where
/// CommonMark would take a character off (it strips one space on each side when both sides
/// have one and the span is not all spaces, and a fence next to a backtick would grow). An
/// empty text is no span at all: two backticks would show as such.
fn code(raw: &str) -> String {
    let raw = one_line(raw);
    if raw.is_empty() {
        return String::new();
    }
    let longest_run = raw.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest_run + 1);
    // CommonMark counts ASCII spaces only.
    let stripped = raw.starts_with(' ') && raw.ends_with(' ') && raw.bytes().any(|b| b != b' ');
    let pad = if raw.starts_with('`') || raw.ends_with('`') || stripped {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{raw}{pad}{fence}")
}

/// `raw` with every line break and other control character as a space.
fn one_line(raw: &str) -> String {
    raw.split(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// What a meeting without a subject is called.
const NO_TITLE: &str = "(No title)";

pub fn format_duration(duration_minutes: i32) -> String {
    if duration_minutes >= 60 {
        let hours = duration_minutes / 60;
        let minutes = duration_minutes % 60;
        if minutes == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h {minutes}m")
        }
    } else {
        format!("{duration_minutes}m")
    }
}
