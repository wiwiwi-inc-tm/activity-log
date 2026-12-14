//! Synthetic, in-memory projection workloads. No collectors, cache, or installed profile.
use std::{hint::black_box, io::Write, path::Path, sync::Arc, time::Instant};

use sha2::{Digest, Sha256};

use super::make_ids_unique;
use crate::{
    model::{ActivityEntry, ActivityLog, ActivityState, ActivityUpdate, CollectOptions},
    runtime::{Outcome, RunReport, RuntimeMessage, Slot},
};

mod large;
mod small;

const GENERATED: &str = "2026-05-06T00:00:00Z";

fn settle(slot: &mut Slot) {
    let Slot::Pending {
        carried: Some(stored),
    } = slot
    else {
        panic!("expected carry")
    };
    *slot = Slot::Settled(Outcome::Collected(stored.clone()));
}

// Source accounting for these workloads (no duplicate carried Git commits). project
// copies settled rows, carried_for clones pending rows, attach_to clones nested events.
// Recheck these sites on a candidate that changes how rows are owned.
fn copies(report: &RunReport, log: &ActivityLog) -> (usize, usize) {
    let entries = report
        .slots
        .iter()
        .map(|(_, slot)| match slot {
            Slot::Settled(outcome) | Slot::Kept(outcome) => {
                outcome.entries().map_or(0, |v| v.len())
            }
            Slot::Pending {
                carried: Some(stored),
            } => stored.entries.len(),
            _ => 0,
        })
        .sum();
    let nested = log
        .entries
        .iter()
        .filter_map(|row| match row {
            ActivityEntry::Git(git) => git.commit(),
            _ => None,
        })
        .map(|commit| {
            usize::from(commit.gitlab_event.is_some()) + usize::from(commit.github_event.is_some())
        })
        .sum();
    (entries, nested)
}

fn large_message(mut log: ActivityLog, revision: u64) -> RuntimeMessage {
    log.meta.generated = GENERATED.into();
    let state = if log.meta.pending.is_empty() {
        ActivityState::Ready { log: Arc::new(log) }
    } else {
        ActivityState::Running { log: Arc::new(log) }
    };
    RuntimeMessage::Activity(ActivityUpdate {
        epoch: "0000000000000002".into(),
        authority: "1".into(),
        revision,
        state: Arc::new(state),
    })
}

// Progress reports are complete snapshots. Share the same sequence between the
// wire fixtures and timing runs, keeping only one large projection alive at a time.
fn large_snapshots(mut visit: impl FnMut(&RunReport, CollectOptions, u64, RuntimeMessage)) {
    let (mut report, options) = large::input();
    for revision in 1..=5 {
        let log = report.project(options).log;
        check_large(&report, &log, 5 - revision);
        visit(
            &report,
            options,
            revision as u64,
            large_message(log, revision as u64),
        );
        if let Some((_, slot)) = report
            .slots
            .iter_mut()
            .find(|(_, slot)| matches!(slot, Slot::Pending { .. }))
        {
            settle(slot);
        }
    }
}

fn check_large(report: &RunReport, log: &ActivityLog, pending: usize) {
    assert_eq!(report.slots.len(), 28);
    assert_eq!(copies(report, log), (44_000, 5_000));
    assert_eq!(log.entries.len(), 39_000);
    assert_eq!(log.summary.merged_count, 5_000);
    assert_eq!(
        log.meta.pending,
        report.slots[28 - pending..]
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(log.summary.connections.len(), 28 - pending);
    for (i, row) in log.summary.connections.iter().enumerate() {
        assert_eq!(row.connection, report.slots[i].0);
        assert_eq!(
            row.count,
            match i {
                0 => 10_000,
                1 => 3_000,
                _ => 1_000,
            }
        );
    }
}

#[test]
fn check_repeated() {
    let mut entries = large::repeated();
    assert_eq!(make_ids_unique(&mut entries), 2_998);
    assert_eq!(entries[0].id(), "0");
    for (i, entry) in entries.iter().enumerate().skip(1) {
        assert_eq!(entry.id(), format!("0#{}", i + 1));
    }
}

#[test]
fn small_projection_replay() {
    let messages = small::messages();
    assert_eq!(
        messages
            .iter()
            .map(RuntimeMessage::event)
            .collect::<Vec<_>>(),
        [
            "state",
            "activity",
            "activity",
            "state",
            "activity",
            "activity",
            "providers"
        ]
    );
    for (i, message) in messages.iter().enumerate() {
        let activity = match message {
            RuntimeMessage::State(pair) => {
                assert_eq!(pair.providers.revision, pair.activity.revision);
                assert_eq!(pair.providers.authority, pair.activity.authority);
                assert_eq!(pair.providers.providers.providers[2].usable, i == 3);
                &pair.activity
            }
            RuntimeMessage::Activity(activity) => activity,
            RuntimeMessage::Providers(update) => {
                assert_eq!(update.revision, 6);
                assert_eq!(update.authority, "2");
                assert_eq!(
                    update.providers.providers[3].problem,
                    Some(crate::model::ProviderProblem::TimedOut)
                );
                continue;
            }
            RuntimeMessage::Ping(_) => unreachable!(),
        };
        assert_eq!(activity.revision, i as u64 + 1);
        assert_eq!(activity.authority, if i < 3 { "1" } else { "2" });
        let log = match activity.state.as_ref() {
            ActivityState::Running { log } if i < 5 => log,
            ActivityState::Ready { log } if i == 5 => log,
            _ => panic!("unexpected activity at {i}"),
        };
        let mut github = Vec::new();
        let mut commits = Vec::new();
        for entry in &log.entries {
            match entry {
                ActivityEntry::Git(git) => {
                    let commit = git.commit().unwrap();
                    let n = u8::from_str_radix(&commit.hash, 16).unwrap();
                    commits.push(n);
                    assert_eq!(commit.gitlab_event.is_some(), matches!(n, 1 | 2));
                    if let Some(host) = &commit.github_event {
                        assert!(matches!(n, 2 | 3));
                        assert_eq!(
                            host.id,
                            format!("{}-{n}", if i < 3 { "old" } else { "new" })
                        );
                        github.push(host.id.as_str());
                    }
                }
                ActivityEntry::GitHub(host) => github.push(host.id.as_str()),
                _ => {}
            }
        }
        assert_eq!(commits, [1, 2, 3, 4, 5, 6], "offset and stable ties");
        github.sort_unstable();
        let expected: &[&str] = match i {
            0..=2 => &["old-2", "old-3", "old-8"],
            3 | 4 => &[],
            _ => &["new-2", "new-3", "new-8"],
        };
        assert_eq!(github, expected);
    }
    assert_eq!(
        messages
            .iter()
            .map(RuntimeMessage::to_json)
            .collect::<Vec<_>>(),
        small::messages()
            .iter()
            .map(RuntimeMessage::to_json)
            .collect::<Vec<_>>()
    );
}

fn digest(json: &str) -> String {
    hex::encode(Sha256::digest(json.as_bytes()))
}

fn fixtures(directory: Option<&Path>) -> Vec<String> {
    let mut digests = Vec::new();
    let mut emit = |case: &str, index, message: RuntimeMessage| {
        let name = format!("{case}-{index}-{}.json", message.event());
        let json = message.to_json();
        if let Some(directory) = directory {
            std::fs::File::create_new(directory.join(&name))
                .unwrap()
                .write_all(json.as_bytes())
                .unwrap();
        }
        digests.push(format!("{name} {} {}", json.len(), digest(&json)));
    };
    for (i, message) in small::messages().into_iter().enumerate() {
        emit("small", i + 1, message);
    }
    large_snapshots(|_, _, revision, message| emit("large", revision as usize, message));
    digests
}

/// Run alone with --ignored --nocapture. Set ACTIVITY_LOG_PROJECTION_DIR to an
/// empty disposable directory to keep the K1 replay. Each file is one event payload.
#[test]
#[ignore]
fn projection_fixtures() {
    check_repeated();
    let directory = std::env::var_os("ACTIVITY_LOG_PROJECTION_DIR");
    let directory = directory.as_deref().map(Path::new);
    if let Some(path) = directory {
        assert!(path.is_absolute(), "use an absolute disposable directory");
    }
    let digests = fixtures(directory);
    assert_eq!(digests, fixtures(None));
    for digest in digests {
        println!("{digest}");
    }
}

fn samples(label: &str, mut run: impl FnMut() -> u128) {
    for _ in 0..2 {
        run();
    }
    let mut ns: [u128; 17] = std::array::from_fn(|_| run());
    ns.sort_unstable();
    println!(
        "{label} ns (n=17, 2 warmups): median {}, Q1 {}, Q3 {}, min {}, max {}",
        ns[8], ns[4], ns[12], ns[0], ns[16]
    );
}

fn time<T>(run: impl FnOnce() -> T) -> (u128, T) {
    let start = Instant::now();
    let result = black_box(run());
    (start.elapsed().as_nanos(), result)
}

fn serialize_small(messages: &[RuntimeMessage]) {
    for message in messages {
        black_box(message.to_json());
    }
}

fn replay(input: small::Replay) {
    input.run(|_, _, log| {
        black_box(log);
    });
}

pub(super) fn benchmark() {
    println!(
        "UTC seed 1777000000 + (71*i % 53999), synthetic warm in-memory reports, no day cache"
    );
    println!(
        "Source-derived row / nested copies: 44,000 / 5,000 per large projection, 106 / 24 per small replay"
    );
    check_repeated();
    let repeated = large::repeated();
    samples("3k entries with one id", || {
        let mut entries = repeated.clone();
        let (ns, renamed) = time(|| make_ids_unique(&mut entries));
        assert_eq!(renamed, 2_998);
        ns
    });

    let messages = small::messages();
    samples(
        "small replay (7 projections including discarded progress)",
        || {
            let input = small::input();
            time(|| replay(input)).0
        },
    );
    samples("small replay serialization (7 events)", || {
        time(|| serialize_small(&messages)).0
    });

    large_snapshots(|report, options, revision, message| {
        let label = format!("44k entries of 28 connections, {} pending", 5 - revision);
        let expected = digest(&message.to_json());
        samples(&format!("{label} serialization"), || {
            let (ns, json) = time(|| message.to_json());
            assert_eq!(digest(&json), expected);
            ns
        });
        drop(message);
        samples(&label, || {
            let (ns, projected) = time(|| report.project(options));
            assert_eq!(projected.log.entries.len(), 39_000);
            assert_eq!(
                digest(&large_message(projected.log, revision).to_json()),
                expected
            );
            ns
        });
    });
}

/// Profile only the exact ignored test in the release libtest executable. Attribute
/// allocation lifetimes to the named thread, excluding libtest and thread startup.
/// Reject a trace that loses the control allocation or cannot separate the threads.
fn profile<T: Send>(name: &str, run: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name(name.into())
            .spawn_scoped(scope, run)
            .unwrap()
            .join()
            .unwrap()
    })
}

#[test]
#[ignore]
fn profile_control() {
    let bytes = profile("p1-control", || black_box(vec![1u8; 1 << 20]));
    assert_eq!(bytes.len(), 1 << 20);
}

#[test]
#[ignore]
fn profile_large_projection() {
    let (report, options) = large::input();
    let result = profile("p1-project", || report.project(options));
    check_large(&report, &result.log, 4);
}

#[test]
#[ignore]
fn profile_large_serialization() {
    let (report, options) = large::input();
    let message = large_message(report.project(options).log, 1);
    let bytes = profile("p1-serialize", || message.to_json());
    assert_eq!(digest(&bytes), digest(&message.to_json()));
}

#[test]
#[ignore]
fn profile_small_replay() {
    let input = small::input();
    profile("p1-replay", || replay(input));
}

#[test]
#[ignore]
fn profile_repeated_ids() {
    let mut entries = large::repeated();
    assert_eq!(profile("p1-ids", || make_ids_unique(&mut entries)), 2_998);
}

#[test]
#[ignore]
fn profile_small_serialization() {
    let messages = small::messages();
    profile("p1-events", || serialize_small(&messages));
}
