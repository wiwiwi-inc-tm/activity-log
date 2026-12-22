use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Barrier},
    time::Duration,
};

use chrono::{DateTime, Datelike, NaiveDate, Utc};

use super::{CachePolicy, collect_with_day_cache_at, recent_ttl};
use crate::model::{
    ActivityEntry, CollectMode, CollectOptions, CollectedBatch, ConnectionId, IncompleteReason,
    Source, SystemEntry, SystemEntryType,
};

const POLICY: CachePolicy = CachePolicy {
    recent_ttl: Duration::from_secs(5 * 60),
    settled_ttl: Duration::from_secs(7 * 24 * 60 * 60),
    max_run_days: Some(super::DEFAULT_MAX_RUN_DAYS),
};

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, d).unwrap()
}

fn at(d: u32, hour: u32) -> DateTime<Utc> {
    day(d).and_hms_opt(hour, 0, 0).unwrap().and_utc()
}

/// Whole UTC days `since..=until`.
fn range(since: u32, until: u32) -> CollectOptions {
    CollectOptions {
        start: at(since, 0),
        end: at(until + 1, 0),
    }
}

fn entry(d: u32) -> ActivityEntry {
    ActivityEntry::System(SystemEntry {
        source: crate::model::SystemTag,
        connection: "default".into(),
        id: format!("day {d}"),
        entry_type: SystemEntryType::Boot,
        timestamp: at(d, 12).into(),
        label: format!("day {d}"),
    })
}

fn labels(batch: &CollectedBatch) -> Vec<String> {
    batch
        .entries
        .iter()
        .map(|entry| match entry {
            ActivityEntry::System(entry) => entry.label.clone(),
            other => panic!("unexpected entry {other:?}"),
        })
        .collect()
}

/// A fetch that needs no setup across spans.
fn per_span<F, Fut>(fetch: F) -> impl FnOnce(&[(NaiveDate, NaiveDate)]) -> F
where
    F: Fn(CollectOptions) -> Fut,
{
    |_| fetch
}

/// Runs a cached collect whose fetch returns one entry at noon per day it was asked for and
/// records those days, first and last inclusive.
async fn collect(
    path: &Path,
    options: CollectOptions,
    now: DateTime<Utc>,
    calls: &RefCell<Vec<(NaiveDate, NaiveDate)>>,
) -> CollectedBatch {
    collect_with_day_cache_at(
        path,
        &ConnectionId::new(Source::Jira, "default"),
        &options,
        CollectMode::Normal,
        POLICY,
        move || now,
        per_span(|span| async move {
            calls.borrow_mut().push(span.utc_days());
            Ok(tagged(span, "day"))
        }),
    )
    .await
    .unwrap()
}

fn cache_path() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("jira-test.json");
    (dir, path)
}

#[tokio::test]
async fn serves_a_repeated_range_from_disk_without_fetching() {
    let (_dir, path) = cache_path();
    let calls = RefCell::new(Vec::new());

    let first = collect(&path, range(10, 12), at(20, 9), &calls).await;
    let second = collect(&path, range(10, 12), at(20, 9), &calls).await;

    assert_eq!(labels(&first), ["day 10", "day 11", "day 12"]);
    assert_eq!(labels(&second), labels(&first));
    assert_eq!(calls.borrow().len(), 1, "second collect must not fetch");
}

#[tokio::test]
async fn an_existing_day_without_omissions_keeps_its_normal_expiry() {
    let (_dir, path) = cache_path();
    let started = at(20, 9);
    let old = serde_json::json!({
        "version": super::FILE_VERSION,
        "days": {"2026-10-10": {
            "fetched_at": started.timestamp_millis(),
            "entries": [labelled("old", 10)]
        }}
    })
    .to_string();
    fs::write(&path, &old).unwrap();
    let calls = RefCell::new(Vec::new());
    let expires = started + POLICY.settled_ttl;
    let warm = collect(&path, range(10, 10), expires, &calls).await;
    assert_eq!(labels(&warm), ["old 10"]);
    assert!(warm.omissions.0.is_empty());
    assert!(calls.borrow().is_empty());
    assert_eq!(fs::read_to_string(&path).unwrap(), old);

    let fresh = collect(
        &path,
        range(10, 10),
        expires + Duration::from_millis(1),
        &calls,
    )
    .await;
    assert_eq!(labels(&fresh), ["day 10"]);
    assert_eq!(*calls.borrow(), [(day(10), day(10))]);
    let file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(file["version"], super::FILE_VERSION);
    assert!(file["days"]["2026-10-10"].get("partial").is_none());
}

#[tokio::test]
async fn cached_omissions_survive_restart_and_only_transient_days_retry_early() {
    use IncompleteReason::{AccessRestricted, PartialResponse, SourceLimit, Unreadable};

    let (_dir, path) = cache_path();
    let started = at(20, 9);
    let request = range(10, 15);
    let cold = collect_with_day_cache_at(
        &path,
        &ConnectionId::new(Source::Jira, "default"),
        &request,
        CollectMode::Normal,
        POLICY,
        || started,
        per_span(|span| async move {
            assert_eq!(span, request);
            let mut batch = CollectedBatch::from(vec![entry(10), labelled("old", 13)]);
            batch.omissions.record_day(day(10), AccessRestricted);
            batch.omissions.record_day(day(11), Unreadable);
            batch.omissions.record_day(day(12), SourceLimit);
            batch.omissions.record(&range(13, 14), PartialResponse);
            batch.omissions.record_day(day(13), AccessRestricted);
            Ok(batch)
        }),
    )
    .await
    .unwrap();
    assert_eq!(labels(&cold), ["day 10", "old 13"]);
    assert_eq!(
        cold.omissions.0,
        [
            (day(10), [AccessRestricted].into()),
            (day(11), [Unreadable].into()),
            (day(12), [SourceLimit].into()),
            (day(13), [PartialResponse, AccessRestricted].into()),
            (day(14), [PartialResponse].into()),
        ]
        .into()
    );
    let file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(file["version"], super::FILE_VERSION);
    assert_eq!(
        file["days"]["2026-10-13"]["partial"],
        serde_json::json!(["partialResponse", "accessRestricted"])
    );

    let calls = RefCell::new(Vec::new());
    let expires = started + Duration::from_secs(15 * 60);
    let tick = Duration::from_millis(1);
    for now in [expires - tick, expires] {
        let warm = collect(&path, request, now, &calls).await;
        assert_eq!(labels(&warm), labels(&cold));
        assert_eq!(warm.omissions, cold.omissions);
    }
    assert!(calls.borrow().is_empty());

    let recovered = collect(&path, request, expires + tick, &calls).await;
    assert_eq!(labels(&recovered), ["day 10", "day 13", "day 14"]);
    assert_eq!(
        recovered.omissions.0,
        [
            (day(10), [AccessRestricted].into()),
            (day(11), [Unreadable].into()),
            (day(12), [SourceLimit].into()),
        ]
        .into()
    );
    let warm = collect(&path, range(11, 14), at(20, 10), &calls).await;
    assert_eq!(
        warm.omissions.0,
        [
            (day(11), [Unreadable].into()),
            (day(12), [SourceLimit].into()),
        ]
        .into()
    );
    assert_eq!(labels(&warm), ["day 13", "day 14"]);
    assert_eq!(*calls.borrow(), [(day(13), day(14))]);
}

#[tokio::test]
async fn jira_fetches_one_run_while_gitlab_chunks_the_same_range() {
    let start = at(1, 0);
    let options = CollectOptions {
        start,
        end: start + chrono::Days::new(200),
    };
    let now = start + chrono::Days::new(300);

    for (source, expected) in [
        (Source::Jira, &[(0, 200)][..]),
        (Source::Gitlab, &[(108, 200), (16, 108), (0, 16)][..]),
    ] {
        let (_dir, path) = cache_path();
        let policy = crate::provider::adapter(&source).cache_policy().unwrap();
        let connection = ConnectionId::new(source, "default");
        let calls = RefCell::new(Vec::new());
        collect_with_day_cache_at(
            &path,
            &connection,
            &options,
            CollectMode::Normal,
            policy,
            || now,
            per_span(|span| {
                calls.borrow_mut().push((
                    (span.start - start).num_days(),
                    (span.end - start).num_days(),
                ));
                async { Ok(CollectedBatch::default()) }
            }),
        )
        .await
        .unwrap();
        assert_eq!(*calls.borrow(), expected, "{connection}");
    }
}

#[tokio::test]
async fn force_fetches_whole_requested_days_and_only_replaces_those_days() {
    let (_dir, path) = cache_path();
    let now = at(20, 9);
    collect_tagged_with(&path, range(10, 14), POLICY, now, "old")
        .await
        .unwrap();
    let request = CollectOptions {
        start: at(11, 13),
        end: at(14, 0),
    };
    let calls = RefCell::new(Vec::new());
    // Judge freshness at age zero. Start each fetch later so it wins the merge.
    let clock = Cell::new(now);
    let batch = collect_with_day_cache_at(
        &path,
        &ConnectionId::new(Source::Jira, "default"),
        &request,
        CollectMode::Force,
        CachePolicy {
            max_run_days: std::num::NonZeroUsize::new(2),
            ..POLICY
        },
        || clock.replace(now + Duration::from_millis(1)),
        per_span(|span| {
            calls.borrow_mut().push(span);
            async move { Ok(tagged(span, "new")) }
        }),
    )
    .await
    .unwrap();
    assert_eq!(*calls.borrow(), [range(12, 13), range(11, 11)]);
    assert_eq!(labels(&batch), ["new 12", "new 13"]);
    assert_eq!(
        stored(&path, range(10, 14)).await,
        ["old 10", "new 11", "new 12", "new 13", "old 14"]
    );
}

#[tokio::test]
async fn fetches_only_the_missing_days() {
    let (_dir, path) = cache_path();
    let calls = RefCell::new(Vec::new());

    collect(&path, range(10, 12), at(20, 9), &calls).await;
    let widened = collect(&path, range(10, 15), at(20, 9), &calls).await;

    assert_eq!(
        labels(&widened),
        ["day 10", "day 11", "day 12", "day 13", "day 14", "day 15"]
    );
    assert_eq!(calls.borrow()[1], (day(13), day(15)));
}

#[test]
fn freshness_includes_the_ttl_and_uses_settlement_at_fetch_time() {
    let tick = Duration::from_millis(1);
    let settled = at(11, 1);
    let zero = CachePolicy {
        recent_ttl: Duration::ZERO,
        ..POLICY
    };
    let partial = Some(IncompleteReason::PartialResponse);
    for (started, policy, reason, ttl) in [
        (settled - tick, POLICY, None, POLICY.recent_ttl),
        (settled, POLICY, None, POLICY.settled_ttl),
        (settled + tick, POLICY, None, POLICY.settled_ttl),
        (settled - tick, zero, None, Duration::ZERO),
        (settled, zero, None, POLICY.settled_ttl),
        (settled - tick, POLICY, partial, POLICY.recent_ttl),
        (settled - tick, zero, partial, Duration::ZERO),
        (settled, POLICY, partial, Duration::from_secs(15 * 60)),
        (
            settled,
            POLICY,
            Some(IncompleteReason::Unreadable),
            POLICY.settled_ttl,
        ),
    ] {
        let mut file = super::CacheFile::default();
        let mut batch = CollectedBatch::from(vec![entry(10)]);
        if let Some(reason) = reason {
            batch.omissions.record_day(day(10), reason);
        }
        let fetched = super::fetched_days(day(10), day(10), batch, started);
        assert!(file.merge(fetched, started));
        let expires = started + ttl;
        for (now, fresh) in [
            (expires - tick, ttl != Duration::ZERO),
            (expires, true),
            (expires + tick, false),
        ] {
            assert_eq!(
                file.is_fresh(day(10), policy, now),
                fresh,
                "started {started}, ttl {ttl:?}, now {now}"
            );
        }
    }
}

#[test]
fn a_newer_empty_day_wins_in_either_order_and_resists_a_tied_writer() {
    let early = at(20, 9);
    let late = early + Duration::from_millis(1);
    let wall = at(20, 10);
    let populated = |at| {
        let mut batch = CollectedBatch::from(vec![entry(10)]);
        batch
            .omissions
            .record_day(day(10), IncompleteReason::PartialResponse);
        super::fetched_days(day(10), day(10), batch, at)
    };
    let empty = || {
        let mut batch = CollectedBatch::default();
        batch
            .omissions
            .record_day(day(10), IncompleteReason::AccessRestricted);
        super::fetched_days(day(10), day(10), batch, late)
    };

    for empty_first in [false, true] {
        let mut file = super::CacheFile::default();
        if empty_first {
            assert!(file.merge(empty(), wall));
            assert!(!file.merge(populated(early), wall));
        } else {
            assert!(file.merge(populated(early), wall));
            assert_eq!(labels(&file.batch_for(&range(10, 10))), ["day 10"]);
            assert!(file.merge(empty(), wall));
        }
        assert!(!file.merge(populated(late), wall));
        assert_eq!(file.days[&day(10)].fetched_at, late.timestamp_millis());
        let batch = file.batch_for(&range(10, 10));
        assert!(batch.entries.is_empty());
        assert_eq!(
            batch.omissions.0[&day(10)],
            [IncompleteReason::AccessRestricted].into()
        );
    }
}

#[tokio::test]
async fn refreshes_recent_days_but_keeps_settled_ones() {
    let (_dir, path) = cache_path();
    let calls = RefCell::new(Vec::new());

    // Fetched on the 20th at 09:00: days 10..19 are settled, the 20th is still running.
    collect(&path, range(10, 20), at(20, 9), &calls).await;
    collect(&path, range(10, 20), at(20, 10), &calls).await;

    assert_eq!(calls.borrow()[1], (day(20), day(20)));
}

#[tokio::test]
async fn a_day_fetched_before_it_ended_is_not_treated_as_settled() {
    let (_dir, path) = cache_path();
    let calls = RefCell::new(Vec::new());

    collect(&path, range(20, 20), at(20, 9), &calls).await;
    // A week later the 20th is long over, but the cached copy only covers its morning.
    collect(&path, range(20, 20), at(27, 9), &calls).await;

    assert_eq!(calls.borrow().len(), 2);
}

#[tokio::test]
async fn cuts_cached_days_to_the_requested_instants() {
    let (_dir, path) = cache_path();
    let calls = RefCell::new(Vec::new());

    // From 13:00 on the 10th to noon on the 12th: the noon entries of the 10th (too early) and
    // the 12th (the end is exclusive) fall outside, although both days are fetched.
    let options = CollectOptions {
        start: at(10, 13),
        end: at(12, 12),
    };
    let entries = collect(&path, options, at(20, 9), &calls).await;

    assert_eq!(labels(&entries), ["day 11"]);
    assert_eq!(calls.borrow()[0], (day(10), day(12)));
}

#[tokio::test]
async fn ignores_a_corrupt_cache_file() {
    let (_dir, path) = cache_path();
    fs::write(&path, "{not json").unwrap();
    let calls = RefCell::new(Vec::new());

    let entries = collect(&path, range(10, 10), at(20, 9), &calls).await;

    assert_eq!(labels(&entries), ["day 10"]);
}

#[tokio::test]
async fn a_failed_cache_write_does_not_fail_the_collection() {
    let dir = tempfile::tempdir().unwrap();
    // The parent "directory" is a file, so creating the cache dir fails.
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "").unwrap();
    let path = blocker.join("jira.json");
    let calls = RefCell::new(Vec::new());

    let entries = collect(&path, range(10, 10), at(20, 9), &calls).await;

    assert_eq!(labels(&entries), ["day 10"]);
}

#[tokio::test]
async fn propagates_fetch_errors() {
    let (_dir, path) = cache_path();

    let result = collect_with_day_cache_at(
        &path,
        &ConnectionId::new(Source::Jira, "default"),
        &range(10, 10),
        CollectMode::Normal,
        POLICY,
        || at(20, 9),
        per_span(|_| async { Err(anyhow::anyhow!("offline")) }),
    )
    .await;

    assert_eq!(result.unwrap_err().to_string(), "offline");
}

/// A file of an older version holds entries in an older shape (here each wrapped in a
/// `{ kind, entry }` tag): its days are read again from the API and the file is replaced,
/// without a warning that it is unreadable.
#[tokio::test]
async fn refetches_days_from_a_file_of_an_older_version() {
    let (_dir, path) = cache_path();
    let calls = RefCell::new(Vec::new());
    collect(&path, range(10, 10), at(20, 9), &calls).await;
    let current: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let mut older = current.clone();
    older["version"] = serde_json::json!(4);
    for day in older["days"].as_object_mut().unwrap().values_mut() {
        for entry in day["entries"].as_array_mut().unwrap() {
            let kind = entry["source"].clone();
            *entry = serde_json::json!({ "kind": kind, "entry": entry.clone() });
        }
    }
    assert_ne!(older, current);
    fs::write(&path, older.to_string()).unwrap();

    let entries = collect(&path, range(10, 10), at(20, 9), &calls).await;

    assert_eq!(labels(&entries), ["day 10"]);
    assert_eq!(calls.borrow().len(), 2, "the older file must not be served");
    let rewritten: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(rewritten["version"], serde_json::json!(super::FILE_VERSION));
    let scope = ConnectionId::new(Source::Jira, "default").to_string();
    assert!(
        !crate::diagnostics::entries().iter().any(
            |entry| entry.scope == scope && entry.message.contains(&path.display().to_string())
        )
    );
}

/// B11: a value too large for a duration of minutes no longer overflows.
#[test]
fn the_recent_ttl_override_is_checked() {
    assert_eq!(recent_ttl(Some("30")), Duration::from_secs(30 * 60));
    assert_eq!(recent_ttl(Some(" 0 ")), Duration::ZERO);
    for fallback in [None, Some("soon"), Some("-1"), Some("18446744073709551615")] {
        assert_eq!(
            recent_ttl(fallback),
            Duration::from_secs(5 * 60),
            "{fallback:?}"
        );
    }
}

fn labelled(tag: &str, d: u32) -> ActivityEntry {
    let ActivityEntry::System(mut entry) = entry(d) else {
        unreachable!()
    };
    entry.label = format!("{tag} {d}");
    ActivityEntry::System(entry)
}

fn tagged(span: CollectOptions, tag: &str) -> CollectedBatch {
    let (first, last) = span.utc_days();
    super::days(first, last)
        .map(|d| labelled(tag, d.day()))
        .collect::<Vec<_>>()
        .into()
}

/// A cached collect of `options` judged at `now`, whose fetch labels its entries with `tag`.
async fn collect_tagged(
    path: &Path,
    options: CollectOptions,
    now: DateTime<Utc>,
    tag: &str,
) -> anyhow::Result<CollectedBatch> {
    collect_tagged_with(path, options, POLICY, now, tag).await
}

async fn collect_tagged_with(
    path: &Path,
    options: CollectOptions,
    policy: CachePolicy,
    now: DateTime<Utc>,
    tag: &str,
) -> anyhow::Result<CollectedBatch> {
    collect_with_day_cache_at(
        path,
        &ConnectionId::new(Source::Jira, "default"),
        &options,
        CollectMode::Normal,
        policy,
        move || now,
        per_span(|span| async move { Ok(tagged(span, tag)) }),
    )
    .await
}

/// What the file holds for `options`, read without fetching (a fetch would panic).
async fn stored(path: &Path, options: CollectOptions) -> Vec<String> {
    let prepared = Cell::new(false);
    let entries = collect_with_day_cache_at(
        path,
        &ConnectionId::new(Source::Jira, "default"),
        &options,
        CollectMode::Normal,
        CachePolicy {
            recent_ttl: Duration::MAX,
            settled_ttl: Duration::MAX,
            ..POLICY
        },
        || at(28, 0),
        |_| {
            prepared.set(true);
            |_| async { panic!("a stored day was fetched") }
        },
    )
    .await
    .unwrap();
    assert!(!prepared.get());
    assert!(entries.omissions.0.is_empty());
    labels(&entries)
}

/// B8: a day refreshed meanwhile sits between stale ones. Only the runs around it are fetched,
/// and its newer copy is kept.
#[tokio::test]
async fn a_fresh_middle_day_is_neither_fetched_nor_rewritten() {
    let (_dir, path) = cache_path();
    let short = CachePolicy {
        recent_ttl: Duration::from_secs(5 * 60),
        settled_ttl: Duration::from_secs(5 * 60),
        ..POLICY
    };
    let first = at(20, 9);
    let refreshed = first + Duration::from_secs(10 * 60);
    let later = refreshed + Duration::from_secs(60);
    collect_tagged_with(&path, range(10, 14), short, first, "old")
        .await
        .unwrap();
    collect_tagged_with(&path, range(12, 12), short, refreshed, "updated")
        .await
        .unwrap();

    let calls = RefCell::new(Vec::new());
    let entries = collect_with_day_cache_at(
        &path,
        &ConnectionId::new(Source::Jira, "default"),
        &range(10, 14),
        CollectMode::Normal,
        short,
        move || later,
        per_span(|span| {
            let calls = &calls;
            async move {
                calls.borrow_mut().push(span.utc_days());
                Ok(tagged(span, "new"))
            }
        }),
    )
    .await
    .unwrap();

    assert_eq!(*calls.borrow(), [(day(13), day(14)), (day(10), day(11))]);
    assert_eq!(
        labels(&entries),
        ["new 10", "new 11", "updated 12", "new 13", "new 14"]
    );
    assert_eq!(
        stored(&path, range(10, 14)).await,
        ["new 10", "new 11", "updated 12", "new 13", "new 14"]
    );
}

/// B7: a writer that fetched earlier and writes later keeps the other writer's days, and the
/// days both fetched stay as the later-started fetch saw them.
#[tokio::test]
async fn parallel_writers_keep_both_days_and_the_later_started_fetch_wins() {
    let (_dir, path) = cache_path();
    let b_done = tokio::sync::Notify::new();
    let early = at(20, 9);
    let late = early + Duration::from_secs(1);
    let (connection, a_range) = (ConnectionId::new(Source::Jira, "default"), range(10, 12));

    let a = collect_with_day_cache_at(
        &path,
        &connection,
        &a_range,
        CollectMode::Normal,
        POLICY,
        move || early,
        per_span(|span| {
            let b_done = &b_done;
            async move {
                // Started first, finishes after B has written.
                b_done.notified().await;
                Ok(tagged(span, "a"))
            }
        }),
    );
    let b = async {
        let entries = collect_tagged(&path, range(11, 13), late, "b").await;
        b_done.notify_one();
        entries
    };
    let (a, b) = tokio::join!(a, b);

    assert_eq!(labels(&a.unwrap()), ["a 10", "a 11", "a 12"]);
    assert_eq!(labels(&b.unwrap()), ["b 11", "b 12", "b 13"]);
    assert_eq!(
        stored(&path, range(10, 13)).await,
        ["a 10", "b 11", "b 12", "b 13"]
    );
}

/// B7: writers in parallel threads (one runtime each, as separate processes would be) each
/// add a day; none is lost to another's rename.
#[test]
fn writers_at_the_same_time_lose_no_day() {
    let (_dir, path) = cache_path();
    let barrier = Arc::new(Barrier::new(6));
    let writers: Vec<_> = (10..16)
        .map(|d| {
            let (path, barrier) = (path.clone(), barrier.clone());
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                barrier.wait();
                runtime
                    .block_on(collect_tagged(&path, range(d, d), at(20, 9), "w"))
                    .unwrap();
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }

    let runtime = tokio::runtime::Runtime::new().unwrap();
    assert_eq!(
        runtime.block_on(stored(&path, range(10, 15))),
        ["w 10", "w 11", "w 12", "w 13", "w 14", "w 15"]
    );
}

/// A later run of days that fails fails the collection, but the run before it is kept.
#[tokio::test]
async fn a_failed_later_run_still_writes_the_earlier_one() {
    let (_dir, path) = cache_path();
    // Day 12 is fresh, so the fetches are 13..14, then 10..11.
    collect_tagged(&path, range(12, 12), at(20, 9), "cached")
        .await
        .unwrap();

    let result = collect_with_day_cache_at(
        &path,
        &ConnectionId::new(Source::Jira, "default"),
        &range(10, 14),
        CollectMode::Normal,
        POLICY,
        || at(20, 9),
        per_span(|span| async move {
            if span.utc_days().0 == day(10) {
                return Err(std::io::Error::from(std::io::ErrorKind::NotConnected).into());
            }
            Ok(tagged(span, "first run"))
        }),
    )
    .await;

    let error = result.unwrap_err().downcast::<std::io::Error>().unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::NotConnected);
    assert_eq!(
        stored(&path, range(12, 14)).await,
        ["cached 12", "first run 13", "first run 14"]
    );
}

/// The next collection can resume after the newest chunk was written and its successor stopped.
#[tokio::test]
async fn cancelled_collection_keeps_its_finished_newest_chunk() {
    let (_dir, path) = cache_path();
    let options = range(10, 15);
    let connection = ConnectionId::new(Source::Jira, "default");
    let now = at(20, 9);
    let policy = CachePolicy {
        max_run_days: std::num::NonZeroUsize::new(2),
        ..POLICY
    };
    let second_chunk_started = tokio::sync::Notify::new();

    // Dropping the collection while the second fetch is pending is how a timeout stops it.
    tokio::select! {
        result = collect_with_day_cache_at(
            &path,
            &connection,
            &options,
            CollectMode::Normal,
            policy,
            || now,
            per_span(|span| {
                let second_chunk_started = &second_chunk_started;
                async move {
                    let (first, last) = span.utc_days();
                    if first == day(12) {
                        assert_eq!(last, day(13));
                        second_chunk_started.notify_one();
                        return std::future::pending().await;
                    }
                    assert_eq!((first, last), (day(14), day(15)));
                    Ok(vec![labelled("first", 14), labelled("first", 15)].into())
                }
            }),
        ) => panic!("collection finished before cancellation: {result:?}"),
        () = second_chunk_started.notified() => {},
    }

    let entries = collect_tagged_with(&path, options, policy, now, "resumed")
        .await
        .unwrap();
    assert_eq!(
        labels(&entries),
        [
            "resumed 10",
            "resumed 11",
            "resumed 12",
            "resumed 13",
            "first 14",
            "first 15",
        ]
    );
}

#[tokio::test]
async fn a_provider_can_keep_settled_days_fresh_for_longer() {
    assert_eq!(
        CachePolicy::api_with_settled_ttl(Duration::MAX).settled_ttl,
        super::PRUNE_AFTER
    );
    let (_dir, path) = cache_path();
    let options = range(10, 10);
    let now = at(20, 9);
    let policy = CachePolicy::api_with_settled_ttl(Duration::from_secs(30 * 24 * 60 * 60));
    collect_tagged_with(&path, options, policy, now, "first")
        .await
        .unwrap();

    for (days_passed, expected) in [(8, "first 10"), (31, "refetched 10")] {
        let then = now + chrono::TimeDelta::days(days_passed);
        let entries = collect_tagged_with(&path, options, policy, then, "refetched")
            .await
            .unwrap();
        assert_eq!(labels(&entries), [expected]);
    }
}

/// Each run's days carry the instant that run's fetch started, not the collection's start:
/// a writer that started between A's two runs wins A's first run's overlapping day and loses
/// A's second run's.
#[tokio::test]
async fn each_run_is_dated_by_the_start_of_its_own_fetch() {
    let (_dir, path) = cache_path();
    let t0 = at(20, 9);
    let (t1, t2, t3) = (
        t0 + Duration::from_secs(1),
        t0 + Duration::from_secs(2),
        t0 + Duration::from_secs(3),
    );
    collect_tagged(&path, range(12, 12), t0, "cached")
        .await
        .unwrap();
    // A's clock: the collection's start, then the start of each run.
    let a_clock = std::sync::Mutex::new(vec![t3, t1, t0]);
    let zero_ttl = CachePolicy {
        recent_ttl: Duration::ZERO,
        settled_ttl: Duration::ZERO,
        ..POLICY
    };

    let path_ref = &path;
    let a = collect_with_day_cache_at(
        &path,
        &ConnectionId::new(Source::Jira, "default"),
        &range(10, 14),
        CollectMode::Normal,
        POLICY,
        || a_clock.lock().unwrap().pop().unwrap(),
        per_span(|span| async move {
            if span.utc_days().0 == day(10) {
                // B starts at t2 and writes days 11 to 13 before A's second run returns.
                collect_tagged_with(path_ref, range(11, 13), zero_ttl, t2, "b")
                    .await
                    .unwrap();
            }
            Ok(tagged(span, "a"))
        }),
    )
    .await
    .unwrap();

    assert_eq!(labels(&a), ["a 10", "a 11", "cached 12", "a 13", "a 14"]);
    assert_eq!(
        stored(&path, range(10, 14)).await,
        ["a 10", "a 11", "b 12", "b 13", "a 14"]
    );
}

/// A day fetched at the same instant as the stored copy keeps the stored copy.
#[tokio::test]
async fn a_tie_keeps_the_stored_day() {
    let (_dir, path) = cache_path();
    let path_ref = &path;
    let a = collect_with_day_cache_at(
        &path,
        &ConnectionId::new(Source::Jira, "default"),
        &range(10, 10),
        CollectMode::Normal,
        POLICY,
        || at(20, 9),
        per_span(|span| async move {
            // B, started at the same instant, stores day 10 first.
            collect_tagged(path_ref, range(10, 10), at(20, 9), "b")
                .await
                .unwrap();
            let mut batch = tagged(span, "a");
            batch
                .omissions
                .record(&span, IncompleteReason::PartialResponse);
            Ok(batch)
        }),
    )
    .await
    .unwrap();

    assert_eq!(labels(&a), ["a 10"]);
    assert_eq!(
        a.omissions.0[&day(10)],
        [IncompleteReason::PartialResponse].into()
    );
    assert_eq!(stored(&path, range(10, 10)).await, ["b 10"]);
}

/// A stored day dated where no fetch can have started (out of range, or after now) is never
/// fresh; the next fetch of it replaces it.
#[tokio::test]
async fn an_impossible_stored_date_is_replaced() {
    let year_2100 = chrono::NaiveDate::from_ymd_opt(2100, 1, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis();
    for impossible in [i64::MAX, year_2100] {
        let (_dir, path) = cache_path();
        collect_tagged(&path, range(10, 10), at(20, 9), "old")
            .await
            .unwrap();
        let mut file: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        file["days"]["2026-10-10"]["fetched_at"] = serde_json::json!(impossible);
        fs::write(&path, file.to_string()).unwrap();

        let fetched = collect_tagged(&path, range(10, 10), at(20, 9), "new")
            .await
            .unwrap();

        assert_eq!(labels(&fetched), ["new 10"], "{impossible}");
        assert_eq!(
            stored(&path, range(10, 10)).await,
            ["new 10"],
            "{impossible}"
        );
    }
}

/// Serde's message for a bad file can quote the file; the warning gives only where it broke.
#[tokio::test]
async fn an_unreadable_file_is_reported_without_its_content() {
    let (_dir, path) = cache_path();
    fs::write(
        &path,
        format!(
            r#"{{"version":{},"days":{{"2026-10-10":{{"fetched_at":1,"entries":[{{"kind":"private meeting title","entry":{{}}}}]}}}}}}"#,
            super::FILE_VERSION
        ),
    )
    .unwrap();

    collect_tagged(&path, range(10, 10), at(20, 9), "x")
        .await
        .unwrap();

    let warnings: Vec<String> = crate::diagnostics::entries()
        .into_iter()
        .map(|entry| entry.message)
        .filter(|message| message.contains(&path.display().to_string()))
        .collect();
    assert!(!warnings.is_empty());
    assert!(
        warnings
            .iter()
            .all(|message| !message.contains("private meeting title")),
        "{warnings:?}"
    );
}

/// Under the lock, only a missing file or one of an older version is replaced. A file that
/// does not decode, or one of a newer version, may hold days this writer cannot see: it is
/// left as it is.
#[tokio::test]
async fn a_file_that_does_not_decode_under_the_lock_is_left_as_it_is() {
    let undecodable = format!(
        r#"{{"version":{},"days":{{"2026-10-20":{{"fetched_at":1,"entries":[{{"kind":"bogus","entry":{{}}}}]}}}}}}"#,
        super::FILE_VERSION
    );
    let newer = format!(
        r#"{{"version":{},"days":{{"2026-10-20":{{"fetched_at":1,"layout":"new"}}}}}}"#,
        super::FILE_VERSION + 1
    );
    for found in [undecodable, newer, "{not json".to_string()] {
        let (_dir, path) = cache_path();
        let entries = collect_with_day_cache_at(
            &path,
            &ConnectionId::new(Source::Jira, "default"),
            &range(10, 10),
            CollectMode::Normal,
            POLICY,
            || at(20, 9),
            per_span(|span| {
                let (path, found) = (&path, &found);
                async move {
                    // Another writer leaves this file after the first read.
                    fs::write(path, found).unwrap();
                    Ok(tagged(span, "mine"))
                }
            }),
        )
        .await
        .unwrap();

        assert_eq!(labels(&entries), ["mine 10"]);
        assert_eq!(fs::read_to_string(&path).unwrap(), found);
    }
}

/// A file of a later version is reported by every collection that finds it, also one whose
/// fetch fails; once per collection, however many runs it writes.
#[tokio::test]
async fn a_later_version_file_is_reported_once_per_collection() {
    let (_dir, path) = cache_path();
    let newer = format!(r#"{{"version":{},"days":{{}}}}"#, super::FILE_VERSION + 1);
    fs::write(&path, &newer).unwrap();
    let count = || {
        crate::diagnostics::entries()
            .into_iter()
            .filter(|entry| {
                entry.message.contains(&path.display().to_string())
                    && entry.message.contains("later version")
            })
            .count()
    };

    let failed = collect_with_day_cache_at(
        &path,
        &ConnectionId::new(Source::Jira, "default"),
        &range(10, 10),
        CollectMode::Normal,
        POLICY,
        || at(20, 9),
        per_span(|_| async { Err(anyhow::anyhow!("offline")) }),
    )
    .await;
    assert!(failed.is_err());
    assert_eq!(count(), 1);

    // Days 10 and 12 are two runs: still one warning.
    let calls = RefCell::new(Vec::new());
    let options = range(10, 12);
    let path_ref = &path;
    collect_with_day_cache_at(
        path_ref,
        &ConnectionId::new(Source::Jira, "default"),
        &options,
        CollectMode::Normal,
        POLICY,
        || at(20, 9),
        per_span(|span| {
            let calls = &calls;
            async move {
                calls.borrow_mut().push(span.utc_days());
                Ok(CollectedBatch::default())
            }
        }),
    )
    .await
    .unwrap();
    assert_eq!(count(), 2);
    assert_eq!(fs::read_to_string(&path).unwrap(), newer);
}

#[cfg(unix)]
mod unix {
    use std::{fs, os::unix::fs::PermissionsExt, path::Path};

    use super::{at, cache_path, collect_tagged, labels, per_span, range, stored, tagged};
    use crate::{
        diagnostics,
        model::{CollectMode, CollectOptions},
    };

    fn set_mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    /// The file cannot be read again under the lock after another writer added a day: nothing
    /// is published, that day stays, and the request still gets its whole range.
    #[tokio::test]
    async fn a_file_unreadable_under_the_lock_is_left_as_it_is() {
        if rustix::process::geteuid().is_root() {
            eprintln!("skipped: root reads a file of mode 000");
            return;
        }
        let (dir, path) = cache_path();
        // What the other writer leaves: its own day 20.
        let other = dir.path().join("other.json");
        collect_tagged(&other, range(20, 20), at(20, 9), "other")
            .await
            .unwrap();
        let written = fs::read(&other).unwrap();

        let entries = super::collect_with_day_cache_at(
            &path,
            &crate::model::ConnectionId::new(crate::model::Source::Jira, "default"),
            &range(10, 11),
            CollectMode::Normal,
            super::POLICY,
            || at(20, 9),
            per_span(|span: CollectOptions| {
                let (path, written) = (&path, &written);
                async move {
                    fs::write(path, written).unwrap();
                    set_mode(path, 0o000);
                    Ok(tagged(span, "mine"))
                }
            }),
        )
        .await
        .unwrap();
        set_mode(&path, 0o600);

        assert_eq!(labels(&entries), ["mine 10", "mine 11"]);
        assert_eq!(fs::read(&path).unwrap(), written);
        assert_eq!(stored(&path, range(20, 20)).await, ["other 20"]);
    }

    #[tokio::test]
    async fn an_unprotectable_cache_prepares_and_fetches_the_original_range() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("shared");
        fs::create_dir(&shared).unwrap();
        set_mode(&shared, 0o777);
        let request = CollectOptions {
            start: at(10, 9),
            end: at(12, 14),
        };
        let entries = super::collect_with_day_cache_at(
            &shared.join("jira-default.json"),
            &crate::model::ConnectionId::new(crate::model::Source::Jira, "default"),
            &request,
            CollectMode::Normal,
            super::POLICY,
            || at(20, 9),
            |chunks| {
                assert_eq!(chunks, &[request.utc_days()]);
                move |span: CollectOptions| {
                    assert_eq!(span, request);
                    async { Ok(vec![super::entry(11)].into()) }
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(labels(&entries), ["day 11"]);
        assert_eq!(fs::read_dir(shared).unwrap().count(), 0);
    }

    /// A folder other accounts may write to gets no cache file; the warning is given once and
    /// later collections there skip the cache.
    #[tokio::test]
    async fn a_folder_that_cannot_keep_files_private_gets_no_cache_file() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("shared");
        fs::create_dir(&shared).unwrap();
        set_mode(&shared, 0o777);
        let path = shared.join("jira-default.json");

        for _ in 0..2 {
            let entries = collect_tagged(&path, range(10, 10), at(20, 9), "x")
                .await
                .unwrap();
            assert_eq!(labels(&entries), ["x 10"]);
        }

        let names: Vec<_> = fs::read_dir(&shared)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert!(names.is_empty(), "{names:?}");
        let location = fs::canonicalize(&shared).unwrap().display().to_string();
        let warnings = diagnostics::entries()
            .into_iter()
            .filter(|entry| {
                entry.message
                    == format!(
                        "{location} cannot keep cached activity private; collecting without a cache"
                    )
            })
            .count();
        assert_eq!(warnings, 1);
    }

    /// A cache file in a folder that stopped being private is not trusted, even when all of
    /// its days are fresh: the range is fetched and nothing is written.
    #[tokio::test]
    async fn a_cache_file_in_a_folder_that_became_shared_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("cache");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("jira-default.json");
        collect_tagged(&path, range(10, 10), at(20, 9), "old")
            .await
            .unwrap();
        let before = fs::read(&path).unwrap();
        set_mode(&folder, 0o777);

        let entries = collect_tagged(&path, range(10, 10), at(20, 9), "new")
            .await
            .unwrap();

        assert_eq!(labels(&entries), ["new 10"]);
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    /// The verdict is not kept: once the folder is private again, collections are cached.
    #[tokio::test]
    async fn a_repaired_folder_is_cached_again() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("cache");
        fs::create_dir(&folder).unwrap();
        set_mode(&folder, 0o777);
        let path = folder.join("jira-default.json");
        collect_tagged(&path, range(10, 10), at(20, 9), "x")
            .await
            .unwrap();
        assert!(!path.exists());

        set_mode(&folder, 0o700);
        collect_tagged(&path, range(10, 10), at(20, 9), "x")
            .await
            .unwrap();

        assert!(path.exists());
    }

    /// A writer whose days all lose to the stored ones publishes nothing.
    #[tokio::test]
    async fn a_writer_that_changes_nothing_leaves_the_file_alone() {
        use std::os::unix::fs::MetadataExt;

        let (_dir, path) = cache_path();
        let path_ref = &path;
        let inode = std::cell::Cell::new(0);
        super::collect_with_day_cache_at(
            &path,
            &crate::model::ConnectionId::new(crate::model::Source::Jira, "default"),
            &range(10, 10),
            CollectMode::Normal,
            super::POLICY,
            || at(20, 9),
            per_span(|span: CollectOptions| {
                let inode = &inode;
                async move {
                    collect_tagged(path_ref, range(10, 10), at(20, 9), "b")
                        .await
                        .unwrap();
                    inode.set(fs::metadata(path_ref).unwrap().ino());
                    Ok(tagged(span, "a"))
                }
            }),
        )
        .await
        .unwrap();

        assert_eq!(fs::metadata(&path).unwrap().ino(), inode.get());
    }

    /// A folder made shared while the writer waits for the lock is not read or written once the
    /// writer has the lock.
    #[tokio::test]
    async fn a_folder_made_shared_during_the_lock_wait_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("cache");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("jira-default.json");
        let held = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(folder.join("jira-default.json.lock"))
            .unwrap();
        held.lock().unwrap();
        let fetched = std::sync::atomic::AtomicBool::new(false);
        let planted = r#"{"version":"planted"}"#;

        let connection = crate::model::ConnectionId::new(crate::model::Source::Jira, "default");
        let options = range(10, 10);
        let collect = super::collect_with_day_cache_at(
            &path,
            &connection,
            &options,
            CollectMode::Normal,
            super::POLICY,
            || at(20, 9),
            per_span(|span: CollectOptions| {
                let fetched = &fetched;
                async move {
                    fetched.store(true, std::sync::atomic::Ordering::SeqCst);
                    Ok(tagged(span, "mine"))
                }
            }),
        );
        let other_writer = async {
            while !fetched.load(std::sync::atomic::Ordering::SeqCst) {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            // The writer has checked the folder and waits for the lock.
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            set_mode(&folder, 0o777);
            fs::write(&path, planted).unwrap();
            held.unlock().unwrap();
        };
        let (entries, ()) = tokio::join!(collect, other_writer);

        assert_eq!(labels(&entries.unwrap()), ["mine 10"]);
        assert_eq!(fs::read_to_string(&path).unwrap(), planted);
        let read = diagnostics::entries().into_iter().any(|entry| {
            entry.message.contains(&path.display().to_string())
                && entry.message.contains("cannot be read")
        });
        assert!(!read, "the planted file was read");
    }
}

/// The cache file gets no ACL entry from a folder whose ACL grants everyone read to what is
/// created inside (step 1's effective-ACL test, for the cache).
#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_cache_file_inherits_no_acl_entry_on_macos() {
    use std::os::unix::fs::PermissionsExt;

    use crate::platform::private_file::{acl_entry_count, readable_by_others};

    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("cache");
    fs::create_dir(&folder).unwrap();
    let status = std::process::Command::new("/bin/chmod")
        .arg("+a")
        .arg("everyone allow read,file_inherit,directory_inherit")
        .arg(&folder)
        .status()
        .unwrap();
    assert!(status.success());
    let path = folder.join("jira-default.json");

    collect_tagged(&path, range(10, 10), at(20, 9), "x")
        .await
        .unwrap();

    assert_eq!(acl_entry_count(&path).unwrap(), 0);
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(!readable_by_others(&path).unwrap());
}
