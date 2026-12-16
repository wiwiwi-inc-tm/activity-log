//! Activity written to a file, the same for the CLI, the desktop app and the API: JSON is the
//! `ActivityLog`, Markdown is `markdown::to_markdown` grouped by day in the reader's time zone.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, TimeZone};
use chrono_tz::Tz;

use crate::{
    model::{
        ActivityEntry, ActivityLog, ActivityLogMeta, CollectRequest, CollectedActivitySummary,
        ConnectionCount, ConnectionId, ExportFile, ExportRequest, OutputFormat, RangeError,
    },
    runtime::resolve_collect_options,
    utils::now_iso,
};

mod markdown;
#[cfg(test)]
mod tests;

use markdown::to_markdown;

/// `log` as a file of `format`, with days and times in `tz`.
pub fn render_export<Z: TimeZone>(log: &ActivityLog, format: OutputFormat, tz: &Z) -> ExportFile {
    let content = match format {
        OutputFormat::Json => {
            serde_json::to_string_pretty(log).expect("an activity log serializes")
        }
        OutputFormat::Markdown => to_markdown(log, tz),
    };
    ExportFile {
        file_name: file_name(&log.meta, format, tz),
        content,
    }
}

/// Why an export request cannot be rendered. Both are the request's fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    UnknownZone(String),
    Range(RangeError),
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownZone(zone) => write!(f, "Unknown time zone \"{zone}\""),
            Self::Range(err) => write!(f, "Invalid export range: {err}"),
        }
    }
}

impl std::error::Error for ExportError {}

/// The entries of `request` as a file: the range must be valid and the zone an IANA name. The
/// request is taken whole, so its entries (up to 64 MiB of them) become the log without a copy.
pub fn render_export_request(request: ExportRequest) -> Result<ExportFile, ExportError> {
    let ExportRequest {
        format,
        start,
        end,
        time_zone,
        entries,
    } = request;
    let tz = time_zone
        .parse::<Tz>()
        .map_err(|_| ExportError::UnknownZone(time_zone))?;
    let options = resolve_collect_options(&CollectRequest {
        start,
        end,
        mode: Default::default(),
    })
    .map_err(ExportError::Range)?;
    let log = ActivityLog {
        meta: ActivityLogMeta {
            generated: now_iso(),
            start: options.start.to_rfc3339(),
            end: options.end.to_rfc3339(),
            pending: Vec::new(),
            incomplete: Vec::new(),
        },
        summary: summary_of(&entries),
        entries,
    };
    Ok(render_export(&log, format, &tz))
}

/// `activity-2026-11-16-2026-11-22.md`: the first and last local day of `[start, end)`.
fn file_name<Z: TimeZone>(meta: &ActivityLogMeta, format: OutputFormat, tz: &Z) -> String {
    let day = |instant: Option<DateTime<_>>| {
        instant.map_or_else(
            || "all".to_string(),
            |instant| instant.with_timezone(tz).date_naive().to_string(),
        )
    };
    let start = DateTime::parse_from_rfc3339(&meta.start).ok();
    let end = DateTime::parse_from_rfc3339(&meta.end).ok();
    let last = match (start, end) {
        (Some(start), Some(end)) if end > start => Some(end - Duration::nanoseconds(1)),
        _ => start,
    };
    format!(
        "activity-{}-{}.{}",
        day(start),
        day(last),
        format.extension()
    )
}

/// What each connection contributed among `entries`, and how many Git rows absorbed host activity.
fn summary_of(entries: &[ActivityEntry]) -> CollectedActivitySummary {
    let mut counts = BTreeMap::<ConnectionId, usize>::new();
    // Entries read from a request always name their connection.
    for (source, name) in entries
        .iter()
        .filter_map(|entry| Some((entry.source(), entry.connection()?)))
    {
        *counts.entry(ConnectionId::new(source, name)).or_default() += 1;
    }
    CollectedActivitySummary {
        connections: counts
            .into_iter()
            .map(|(connection, count)| ConnectionCount { connection, count })
            .collect(),
        merged_count: entries
            .iter()
            .filter(|entry| matches!(entry, ActivityEntry::Git(git) if git.has_host_event()))
            .count(),
    }
}
