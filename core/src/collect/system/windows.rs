use anyhow::Result;
use chrono::{DateTime, Utc};

use crate::model::{
    CollectOptions, IncompleteReason, Omissions, system::raw_system_event::RawSystemEvent,
};

#[cfg(target_os = "windows")]
use crate::{model::SystemEntry, platform::query_windows_event_log};

#[cfg(target_os = "windows")]
use super::{WINDOWS_SYSTEM_EVENTS, map_windows_events};

#[cfg(target_os = "windows")]
pub(crate) async fn collect_with_omissions(
    options: &CollectOptions,
) -> Result<(Vec<SystemEntry>, Omissions)> {
    let ids = WINDOWS_SYSTEM_EVENTS
        .iter()
        .map(|(id, _, _)| *id)
        .collect::<Vec<_>>();
    let options = *options;
    let (system_raw, omissions) =
        crate::platform::blocking::blocking_until_dropped("System collection", move |cancelled| {
            query_log("System", &ids, &options, cancelled)
        })
        .await??;

    Ok((
        map_windows_events(&system_raw, WINDOWS_SYSTEM_EVENTS),
        omissions,
    ))
}

#[cfg(target_os = "windows")]
fn query_log(
    log_name: &str,
    ids: &[i32],
    options: &CollectOptions,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<(Vec<RawSystemEvent>, Omissions)> {
    let query = build_event_query(ids, options.start, options.end);
    let xml_events = query_windows_event_log(log_name, &query, cancelled)?;
    parse_log(xml_events, options)
}

pub(super) fn parse_log(
    xml_events: Vec<String>,
    options: &CollectOptions,
) -> Result<(Vec<RawSystemEvent>, Omissions)> {
    let mut omissions = Omissions::default();
    let mut events = Vec::with_capacity(xml_events.len());

    for xml in xml_events {
        if let Some(event) = parse_event_xml(&xml)? {
            events.push(event);
        } else if let Some(at) = extract_xml_attribute(&xml, "SystemTime")
            .and_then(|time| DateTime::parse_from_rfc3339(&time).ok())
        {
            // The query selected a boot or shutdown, even if its ID is missing.
            if options.contains(at.to_utc()) {
                omissions.record_day(at.to_utc().date_naive(), IncompleteReason::Unreadable);
            }
        } else {
            omissions.record(options, IncompleteReason::Unreadable);
        }
    }

    Ok((events, omissions))
}

pub(crate) fn build_event_query(ids: &[i32], start: DateTime<Utc>, end: DateTime<Utc>) -> String {
    let ids = ids
        .iter()
        .map(|id| format!("EventID={id}"))
        .collect::<Vec<_>>()
        .join(" or ");

    format!(
        "*[System[({ids}) and TimeCreated[@SystemTime >= '{start}' and @SystemTime < '{end}']]]",
        start = start.format("%Y-%m-%dT%H:%M:%SZ"),
        end = end.format("%Y-%m-%dT%H:%M:%SZ")
    )
}

pub(crate) fn parse_event_xml(xml: &str) -> Result<Option<RawSystemEvent>> {
    let Some(id) = extract_xml_value(xml, "<EventID", "</EventID>") else {
        return Ok(None);
    };
    let Some(timestamp) = extract_xml_attribute(xml, "SystemTime") else {
        return Ok(None);
    };

    let id = id.trim().parse::<i32>()?;
    let timestamp = chrono::DateTime::parse_from_rfc3339(&timestamp)?
        .with_timezone(&Utc)
        .to_rfc3339();

    Ok(Some(RawSystemEvent { id, ts: timestamp }))
}

fn extract_xml_value(xml: &str, open_tag: &str, close_tag: &str) -> Option<String> {
    let start = xml.find(open_tag)?;
    let content_start = xml[start..].find('>')? + start + 1;
    let content_end = xml[content_start..].find(close_tag)? + content_start;
    Some(xml[content_start..content_end].to_string())
}

fn extract_xml_attribute(xml: &str, attribute: &str) -> Option<String> {
    let single = format!("{attribute}='");
    if let Some(start) = xml.find(&single) {
        let start = start + single.len();
        let end = xml[start..].find('\'')? + start;
        return Some(xml[start..end].to_string());
    }

    let double = format!(r#"{attribute}=""#);
    let start = xml.find(&double)? + double.len();
    let end = xml[start..].find('"')? + start;
    Some(xml[start..end].to_string())
}
