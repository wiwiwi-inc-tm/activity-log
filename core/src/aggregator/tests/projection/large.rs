use chrono::{TimeZone, Utc};

use super::super::{gitlab_push, id, stored_batch};
use crate::{
    model::{
        ActivityEntry, CalendarEntry, CalendarTag, CollectOptions, GitEntry, MeetingBody,
        MeetingWeight, Source, Timestamp,
    },
    runtime::{Outcome, RunReport, Slot},
};

fn timestamp(i: usize) -> Timestamp {
    Utc.timestamp_opt(1_777_000_000 + (i * 71 % 53_999) as i64, 0)
        .unwrap()
        .into()
}

fn meeting(i: usize, connection: &str) -> ActivityEntry {
    ActivityEntry::Calendar(CalendarEntry {
        source: CalendarTag,
        connection: connection.into(),
        id: i.to_string(),
        timestamp: timestamp(i),
        title: Some("Planning and review".into()),
        location: None,
        organizer: None,
        meeting: MeetingBody {
            duration_minutes: 30,
            busy_status: None,
            meeting_weight: MeetingWeight::Busy,
            description: Some(
                "A recurring planning meeting with participants and agenda".repeat(4),
            ),
            description_blocks: vec![],
            join_url: None,
        },
    })
}

fn commit(i: usize) -> ActivityEntry {
    let mut entry = GitEntry::new(
        "repo".into(),
        i.to_string(),
        "A commit subject".into(),
        "dev@example.org".into(),
        Some("main".into()),
        timestamp(i),
    );
    entry.connection = "git".into();
    ActivityEntry::Git(entry)
}

fn push(i: usize) -> ActivityEntry {
    let mut push = gitlab_push(&(i * 2).to_string());
    push.connection = "gitlab".into();
    push.id = i.to_string();
    push.timestamp = timestamp(i + 1);
    ActivityEntry::GitLab(push)
}

pub(super) fn input() -> (RunReport, CollectOptions) {
    let mut slots = vec![
        (
            id(Source::Git, "git"),
            Slot::Settled(Outcome::Collected(stored_batch(
                (0..10_000).map(commit).collect(),
                None,
            ))),
        ),
        (
            id(Source::Gitlab, "gitlab"),
            Slot::Settled(Outcome::Collected(stored_batch(
                (0..8_000).map(push).collect(),
                None,
            ))),
        ),
    ];
    for n in 0..26 {
        let name = format!("team-{n}");
        let stored = stored_batch(
            (0..1_000).map(|i| meeting(i + 1000 * n, &name)).collect(),
            None,
        );
        let slot = if n < 22 {
            Slot::Settled(Outcome::Collected(stored))
        } else {
            Slot::Pending {
                carried: Some(stored),
            }
        };
        slots.push((id(Source::Calendar, &name), slot));
    }
    let report = RunReport { slots };
    let options = CollectOptions {
        start: Utc.timestamp_opt(1_776_000_000, 0).unwrap(),
        end: Utc.timestamp_opt(1_778_000_000, 0).unwrap(),
    };
    (report, options)
}

pub(super) fn repeated() -> Vec<ActivityEntry> {
    let mut entries = vec![meeting(0, "same"); 3_000];
    *entries[1].id_mut() = "0#2".into();
    entries
}
