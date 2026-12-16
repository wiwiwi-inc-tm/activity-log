use std::sync::Arc;

use super::super::{commit_in, hosted_github_commit, id, march, meeting_in, push_in};
use super::{GENERATED, row_counts, settle};
use crate::{
    model::{
        ActivityEntry, ActivityLog, ActivityState, CollectedBatch, ConnectionId, IdentityEvidence,
        OsStoreState, ProviderInfo, ProviderStatus, ProvidersResponse, RemoteIdentity,
        SecretStoreInfo, Source, SupportedOs,
    },
    provider::{connection::Connection, provider_check_result::CheckOutcome},
    runtime::{
        CollectFailure, Forwarder, Outcome, Part, Published, RunReport, RuntimeMessage, Slot,
        Stored,
        keys::{KeyChange, KeyTable},
        result_store::{Candidate, ResultStore, Scope, Seed, evict},
    },
};

fn sha(n: u8) -> String {
    format!("{n:040x}")
}

fn github(account: &str) -> Vec<ActivityEntry> {
    [2, 3, 8]
        .into_iter()
        .map(|n| {
            hosted_github_commit(
                &sha(n),
                "oss",
                &format!("{account}-{n}"),
                "2026-03-10T10:05:00Z",
            )
        })
        .collect()
}

fn identity(account: &str) -> IdentityEvidence {
    IdentityEvidence::Verified(RemoteIdentity {
        id: account.into(),
        username: None,
    })
}

pub(super) struct Replay {
    keys: KeyTable,
    report: RunReport,
    refreshed: Arc<CollectedBatch>,
}

pub(super) fn input() -> Replay {
    let rows = [
        (
            id(Source::Git, "laptop"),
            (1..=6)
                .map(|n| {
                    let at = if n == 1 {
                        "2026-03-10T11:00:00+01:00"
                    } else {
                        "2026-03-10T10:00:00Z"
                    };
                    commit_in("laptop", &sha(n), at)
                })
                .collect(),
        ),
        (
            id(Source::Gitlab, "work"),
            [1, 2, 7]
                .into_iter()
                .map(|n| push_in("work", &sha(n), "2026-03-10T10:05:00Z"))
                .collect(),
        ),
        (id(Source::Github, "oss"), github("old")),
        (
            id(Source::Calendar, "team"),
            [9, 11, 13, 15]
                .into_iter()
                .map(|hour| meeting_in("team", &format!("2026-03-10T{hour:02}:00:00Z")))
                .collect(),
        ),
    ];
    let connections = rows.each_ref().map(|(id, _)| {
        Connection::new(id.clone(), &id.name, Default::default(), Default::default())
    });
    let mut keys = KeyTable::default();
    keys.install(&connections);
    assert_eq!(
        keys.record(&rows[2].0, &identity("old")).unwrap().1,
        KeyChange::First
    );
    let candidates = rows.each_ref().map(|(id, _)| Candidate {
        id: id.clone(),
        listable: true,
    });
    let slots = rows
        .into_iter()
        .map(|(id, entries)| {
            let stored = Stored {
                key: keys.key(&id).unwrap(),
                batch: Arc::new(entries.into()),
            };
            (id, Slot::Settled(Outcome::Collected(stored)))
        })
        .collect();
    let previous = ResultStore::new(march(), RunReport { slots });
    let slots = previous
        .plan(march(), &candidates, &Scope::All, &keys)
        .into_iter()
        .map(|(id, seed)| {
            let Seed::Collect { carried } = seed else {
                panic!("expected a full refresh")
            };
            (id, Slot::Pending { carried })
        })
        .collect();
    Replay {
        keys,
        report: RunReport { slots },
        refreshed: Arc::new(github("new").into()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Start,
    Git,
    GitLab,
    Checked,
    Discarded,
    Timeout,
    Ready,
}

impl Replay {
    pub(super) fn run(self, mut visit: impl FnMut(Phase, &RunReport, ActivityLog)) {
        let Self {
            mut keys,
            mut report,
            refreshed,
        } = self;
        let mut project =
            |phase, report: &RunReport| visit(phase, report, report.project(march()).log);
        project(Phase::Start, &report);
        settle(&mut report.slots[0].1);
        project(Phase::Git, &report);
        assert!(!evict(&mut report, &keys));
        settle(&mut report.slots[1].1);
        project(Phase::GitLab, &report);
        assert!(!evict(&mut report, &keys));

        // record_check evicts from the shown store immediately. The collector still owns
        // the carry it received when this run started.
        let (key, change) = keys.record(&report.slots[2].0, &identity("new")).unwrap();
        assert_eq!(change, KeyChange::Replaced);
        let mut shown = report.clone();
        assert!(evict(&mut shown, &keys));
        project(Phase::Checked, &shown);

        let Slot::Pending {
            carried: Some(calendar),
        } = &report.slots[3].1
        else {
            unreachable!()
        };
        report.slots[3].1 = Slot::Settled(Outcome::Failed {
            key: calendar.key,
            failure: CollectFailure::timed_out(crate::COLLECT_TIMEOUT),
            carried: Some(calendar.batch.clone()),
        });
        // Host::progress projects before taking the state lock, then again on eviction.
        project(Phase::Discarded, &report);
        assert!(evict(&mut report, &keys));
        project(Phase::Timeout, &report);

        report.slots[2].1 = Slot::Settled(Outcome::Collected(Stored {
            key,
            batch: refreshed,
        }));
        project(Phase::Ready, &report);
        assert!(!evict(&mut report, &keys));
    }
}

fn provider(id: &ConnectionId) -> ProviderInfo {
    let checking = id.source == Source::Github;
    ProviderInfo {
        connection: id.clone(),
        label: id.name.clone(),
        wsl_distro: None,
        status: if checking {
            ProviderStatus::Checking
        } else {
            ProviderStatus::Available
        },
        usable: !checking,
        supported_os: vec![SupportedOs::Linux],
        reason: None,
        problem: None,
        recheckable: false,
        checked_at: GENERATED.into(),
        fix_action: None,
    }
}

pub(super) fn messages() -> Vec<RuntimeMessage> {
    use Phase::*;
    let replay = input();
    let mut providers = Part {
        revision: 1,
        value: Arc::new(ProvidersResponse {
            current_os: SupportedOs::Linux,
            providers: replay
                .report
                .slots
                .iter()
                .map(|(id, _)| provider(id))
                .collect(),
            secret_store: SecretStoreInfo::Os {
                state: OsStoreState::Ready,
            },
        }),
    };
    let mut authority = 1;
    let mut revision = 0;
    let mut forwarder = Forwarder::default();
    let mut messages = Vec::new();
    let mut work = Vec::new();
    replay.run(|phase, report, mut log| {
        let (entries, nested) = row_counts(report, &log);
        let counts = log
            .summary
            .connections
            .iter()
            .map(|row| row.count)
            .collect::<Vec<_>>();
        work.push((
            phase,
            entries,
            nested,
            log.entries.len(),
            log.meta.pending.len(),
            log.summary.merged_count,
            counts,
        ));
        if phase == Discarded {
            return;
        }
        revision += 1;
        if phase == Checked {
            authority += 1;
            providers.revision = revision;
            CheckOutcome::Available.apply_to(&mut Arc::make_mut(&mut providers.value).providers[2]);
        }
        log.meta.generated = GENERATED.into();
        let log = Arc::new(log);
        let state = if phase == Ready {
            let Slot::Settled(Outcome::Failed { failure, .. }) = &report.slots[3].1 else {
                unreachable!()
            };
            providers.revision = revision;
            CheckOutcome::Degraded {
                problem: failure.classification(),
                reason: format!("Collection failed: {}", failure.message()),
            }
            .apply_to(&mut Arc::make_mut(&mut providers.value).providers[3]);
            ActivityState::Ready { log }
        } else {
            ActivityState::Running { log }
        };
        messages.extend(forwarder.take(&Published {
            epoch: "0000000000000001".into(),
            authority,
            activity: Part {
                revision,
                value: Arc::new(state),
            },
            providers: providers.clone(),
        }));
    });
    // Phase, input rows, nested host events, visible, pending, merged, counts in connection order.
    assert_eq!(
        work,
        [
            (Start, 16, 4, 12, 4, 0, vec![]),
            (Git, 16, 4, 12, 3, 3, vec![6]),
            (GitLab, 16, 4, 12, 2, 3, vec![6, 1]),
            (Checked, 13, 2, 11, 2, 2, vec![6, 1]),
            (Discarded, 16, 4, 12, 1, 3, vec![6, 1, 4]),
            (Timeout, 13, 2, 11, 1, 2, vec![6, 1, 4]),
            (Ready, 16, 4, 12, 0, 3, vec![6, 1, 1, 4]),
        ]
    );
    messages
}
