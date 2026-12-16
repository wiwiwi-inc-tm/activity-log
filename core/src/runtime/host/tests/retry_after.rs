use super::*;
use crate::model::CollectMode;
use crate::provider::remote_api::{
    IdField, RemoteClient, identity_check, identity_from,
    test_server::{Reply, TestServer},
};
use std::time::Duration;

pub(super) async fn identity(url: &str) -> ProviderCheckResult {
    let client = RemoteClient::new(
        url,
        reqwest::header::AUTHORIZATION,
        "synthetic",
        "synthetic",
        reqwest::Client::builder().no_proxy(),
    )
    .unwrap();
    let answer = client.get_json(client.endpoint(&["identity"])).await;
    identity_check("Example", identity_from(answer, IdField::Text("id"), None))
}

async fn settle(spawned: &mut Spawned) {
    crate::provider::backoff::tests::frozen(spawned.end()).await;
}

async fn release_retry(host: &Host) {
    // The client has received the first busy response and parked the retry.
    while !host.lock().checks[0].issued.observed() {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_millis(1001)).await;
}

async fn terminal_busy(short: bool) {
    let sent = AtomicUsize::new(0);
    let server = TestServer::start(
        move |_| match (sent.fetch_add(1, Ordering::SeqCst), short) {
            (1, true) => Reply::json(429, "{}").with_header("Retry-After", "1"),
            (1, false) | (2, true) => Reply::json(429, r#"{"message":"terminal busy"}"#),
            _ => Reply::json(200, r#"{"id":"A"}"#),
        },
    );
    let id = jira();
    let (world, host, mut spawned) = with_identity(&server);
    host.collect(march());
    settle(&mut spawned).await;
    assert_eq!(labels(&host.activity()), ["work as A"]);
    let key = host.lock().keys.key(&id);
    host.recheck(&id).unwrap();
    if short {
        release_retry(&host).await;
    }
    settle(&mut spawned).await;
    let info = &host.providers_response().providers[0];
    assert_eq!(info.problem, Some(ProviderProblem::Throttled));
    assert!(info.reason.as_deref().unwrap().contains("terminal busy"));
    assert_eq!(host.lock().keys.key(&id), key);
    assert_eq!(server.requests().len(), if short { 3 } else { 2 });
    assert_eq!(world.collected().len(), 1);
    let carried = labels(&host.activity());
    host.collect(march());
    host.collect(march());
    settle(&mut spawned).await;
    assert_eq!(server.requests().len(), if short { 4 } else { 2 });
    assert_eq!(world.collected().len(), if short { 2 } else { 1 });
    if short {
        assert_eq!(carried, ["work as A"]);
        assert_eq!(status(&host, &id), ProviderStatus::Available);
    } else {
        assert_eq!(status(&host, &id), ProviderStatus::Unavailable);
    }
}

#[tokio::test(start_paused = true)]
async fn short_then_bare_rechecks_once_before_the_next_collection() {
    terminal_busy(true).await;
}

#[tokio::test(start_paused = true)]
async fn bare_alone_does_not_schedule_a_recheck() {
    terminal_busy(false).await;
}

fn with_identity(server: &TestServer) -> (Arc<World>, Host, Spawned) {
    let world = Arc::new(World {
        identity_url: Some(server.url.clone()),
        ..World::default()
    });
    let (host, spawned) = host_of(&world, &[connection(&jira(), &[])]);
    (world, host, spawned)
}

#[tokio::test(start_paused = true)]
async fn retry_verification_denial_and_inconclusive_results_override_the_wait() {
    for terminal in ["A", "B", "denial", "inconclusive"] {
        let sent = AtomicUsize::new(0);
        let server = TestServer::start(move |_| match sent.fetch_add(1, Ordering::SeqCst) {
            0 => Reply::json(200, r#"{"id":"A"}"#),
            1 => Reply::json(429, "{}").with_header("Retry-After", "1"),
            _ => match terminal {
                "denial" => Reply::json(401, "{}"),
                "inconclusive" => Reply::json(200, "{}"),
                id => Reply::json(200, serde_json::json!({"id":id}).to_string()),
            },
        });
        let (world, host, mut spawned) = with_identity(&server);
        host.collect(march());
        settle(&mut spawned).await;
        let old = host.lock().keys.key(&jira());
        let gate = world.hold_collections(&jira());
        host.recheck(&jira()).unwrap();
        release_retry(&host).await;
        while status(&host, &jira()) == ProviderStatus::Checking {
            tokio::task::yield_now().await;
        }
        let changed = matches!(terminal, "B" | "denial");
        assert_eq!(host.lock().keys.key(&jira()) != old, changed);
        if changed {
            assert!(labels(&host.activity()).is_empty());
        }
        gate.add_permits(2);
        settle(&mut spawned).await;
        host.collect(march());
        settle(&mut spawned).await;
        assert_eq!(server.requests().len(), 3);
        assert!(!host.lock().checks[0].recheck_after_wait);
        if matches!(terminal, "A" | "B") {
            assert_eq!(labels(&host.activity()), [format!("work as {terminal}")]);
            assert_eq!(world.collected().len(), 3);
        } else {
            assert_eq!(world.collected().len(), 1);
            assert_eq!(status(&host, &jira()), ProviderStatus::Unavailable);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn overlapping_checks_keep_only_same_key_fallback_and_recover_once_at_expiry() {
    let sent = AtomicUsize::new(0);
    let server = TestServer::start(move |_| match sent.fetch_add(1, Ordering::SeqCst) {
        0 => Reply::json(200, r#"{"id":"A"}"#),
        1 => Reply::json(503, "{}").with_header("Retry-After", "30"),
        _ => Reply::json(200, r#"{"id":"B"}"#),
    });
    let (world, host, mut spawned) = with_identity(&server);
    host.collect(march());
    settle(&mut spawned).await;
    let gate = world.hold_checks(&jira());
    host.recheck(&jira()).unwrap();
    host.recheck(&jira()).unwrap();
    gate.add_permits(2);
    settle(&mut spawned).await;
    settle(&mut spawned).await;
    assert_eq!(server.requests().len(), 2);
    assert_eq!(labels(&host.activity()), ["work as A"]);
    let mut renamed = connection(&jira(), &[]);
    renamed.label = "Current".into();
    host.install(vec![renamed], None);
    gate.add_permits(1);
    until(&host, checked).await;
    let info = &host.providers_response().providers[0];
    assert_eq!(info.label, "Current");
    assert_eq!(info.problem, Some(ProviderProblem::Throttled));
    assert!(info.usable);
    tokio::time::advance(Duration::from_millis(29999)).await;
    host.collect(march());
    gate.add_permits(1);
    settle(&mut spawned).await;
    assert_eq!(server.requests().len(), 2);
    assert_eq!(world.collected().len(), 1);
    assert_eq!(labels(&host.activity()), ["work as A"]);
    tokio::time::advance(Duration::from_millis(1)).await;
    let data = world.hold_collections(&jira());
    host.collect(march());
    host.collect(march());
    gate.add_permits(1);
    while status(&host, &jira()) == ProviderStatus::Checking {
        tokio::task::yield_now().await;
    }
    assert!(labels(&host.activity()).is_empty());
    assert_eq!(server.requests().len(), 3);
    data.add_permits(1);
    settle(&mut spawned).await;
    assert_eq!(labels(&host.activity()), ["work as B"]);
    assert_eq!(world.collected().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_failed_initial_check_has_no_fallback_and_a_replacement_cannot_carry() {
    let sent = AtomicUsize::new(0);
    let server = TestServer::start(move |_| match sent.fetch_add(1, Ordering::SeqCst) {
        0 | 2 => Reply::json(403, "{}").with_header("Retry-After", "60"),
        _ => Reply::json(200, r#"{"id":"A"}"#),
    });
    let (world, host, mut spawned) = with_identity(&server);
    host.collect(march());
    settle(&mut spawned).await;
    host.recheck(&jira()).unwrap();
    settle(&mut spawned).await;
    assert_eq!(status(&host, &jira()), ProviderStatus::Unavailable);
    assert_eq!(server.requests().len(), 1);
    tokio::time::advance(Duration::from_secs(60)).await;
    host.collect(march());
    settle(&mut spawned).await;
    assert_eq!(labels(&host.activity()), ["work as A"]);
    host.recheck(&jira()).unwrap();
    settle(&mut spawned).await;
    assert_eq!(labels(&host.activity()), ["work as A"]);
    host.install(
        vec![connection(&jira(), &[("JIRA_TOKEN", "changed")])],
        None,
    );
    assert!(labels(&host.activity()).is_empty());
    settle(&mut spawned).await;
    assert_eq!(server.requests().len(), 4);
    assert_eq!(world.collected().len(), 1);
    assert!(labels(&host.activity()).is_empty());
    assert_eq!(
        host.providers_response().providers[0].problem,
        Some(ProviderProblem::Throttled)
    );
    let (_, second, mut second_runs) = with_identity(&server);
    second.collect(march());
    settle(&mut second_runs).await;
    assert_eq!(server.requests().len(), 5);
    assert_eq!(labels(&second.activity()), ["work as A"]);
}

#[tokio::test(start_paused = true)]
async fn fallback_stays_offline_after_expiry_even_for_cache_miss_or_bypass() {
    use crate::{cache::CachePolicy, runtime::CollectFailure};
    let sent = AtomicUsize::new(0);
    let server = TestServer::start(move |_| match sent.fetch_add(1, Ordering::SeqCst) {
        0 => Reply::json(200, r#"{"id":"A"}"#),
        _ => Reply::json(429, "{}").with_header("Retry-After", "60"),
    });
    let (world, host, mut spawned) = with_identity(&server);
    host.collect(march());
    settle(&mut spawned).await;
    let dir = tempfile::tempdir().unwrap();
    let online = host.lock().checks[0]
        .usable_fallback()
        .unwrap()
        .runtime
        .clone();
    *world.cached.lock().unwrap() = Some(CachePolicy::api());
    let today = Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    let options = CollectOptions {
        start: today,
        end: today + chrono::Duration::days(1),
    };
    let mut batch = CollectedBatch::default();
    batch
        .omissions
        .record(&options, crate::model::IncompleteReason::PartialResponse);
    world.batches.lock().unwrap().insert(jira(), batch.clone());
    online
        .collect_in(dir.path(), options, CollectMode::Normal, None)
        .await
        .unwrap();
    let path = dir.path().join(crate::cache::file_name(
        &jira(),
        online.cache_scope().unwrap(),
    ));
    let before = std::fs::read(&path).unwrap();
    *world.cached.lock().unwrap() = None;
    host.recheck(&jira()).unwrap();
    settle(&mut spawned).await;
    let offline = host.lock().checks[0]
        .usable_fallback()
        .unwrap()
        .runtime
        .clone();
    assert!(offline.offline());
    let calls = world.collected().len();
    let annotations = world.annotation_calls.load(Ordering::SeqCst);
    *world.cached.lock().unwrap() = Some(CachePolicy::api());
    let warm = offline
        .collect_in(dir.path(), options, CollectMode::Force, None)
        .await
        .unwrap();
    assert_eq!(warm.omissions, batch.omissions);
    let gate = Semaphore::new(0);
    let read = async {
        gate.acquire().await.unwrap().forget();
        offline
            .collect_in(dir.path(), options, CollectMode::Force, None)
            .await
    };
    tokio::pin!(read);
    assert!(futures::poll!(&mut read).is_pending());
    tokio::time::advance(Duration::from_secs(60)).await;
    gate.add_permits(1);
    assert_eq!(read.await.unwrap().omissions, batch.omissions);
    let normal = offline
        .collect_in(dir.path(), options, CollectMode::Normal, None)
        .await
        .unwrap();
    assert_eq!(normal.omissions, batch.omissions);
    offline.annotate(&mut []).await;
    let missing = CollectOptions {
        start: today - chrono::Duration::days(1),
        end: today,
    };
    for (policy, range) in [(Some(CachePolicy::api()), missing), (None, options)] {
        *world.cached.lock().unwrap() = policy;
        let err = offline
            .collect_in(dir.path(), range, CollectMode::Normal, None)
            .await
            .unwrap_err();
        assert_eq!(
            CollectFailure::of(&err).problem(),
            ProviderProblem::Throttled
        );
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let mut stale: serde_json::Value = serde_json::from_slice(&before).unwrap();
    stale["days"][today.date_naive().to_string()]["fetched_at"] = 0.into();
    let stale = serde_json::to_vec(&stale).unwrap();
    std::fs::write(&path, &stale).unwrap();
    *world.cached.lock().unwrap() = Some(CachePolicy::api());
    let err = offline
        .collect_in(dir.path(), options, CollectMode::Normal, None)
        .await
        .unwrap_err();
    assert_eq!(
        CollectFailure::of(&err).problem(),
        ProviderProblem::Throttled
    );
    assert_eq!(std::fs::read(path).unwrap(), stale);
    assert_eq!(world.collected().len(), calls);
    assert_eq!(world.annotation_calls.load(Ordering::SeqCst), annotations);
    assert_eq!(server.requests().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn retry_timeout_keeps_the_first_busy_answer_and_requests_verification_next_time() {
    use crate::provider::backoff::tests::frozen;
    use std::sync::mpsc::channel;
    let (release, gate) = channel();
    let arrived = Arc::new(tokio::sync::Notify::new());
    let signal = arrived.clone();
    let sent = AtomicUsize::new(0);
    let server = TestServer::start(move |_| match sent.fetch_add(1, Ordering::SeqCst) {
        1 => Reply::json(503, "{}").with_header("Retry-After", "1"),
        2 => {
            signal.notify_one();
            gate.recv().unwrap();
            Reply::json(200, r#"{"id":"B"}"#)
        }
        _ => Reply::json(200, r#"{"id":"A"}"#),
    });
    let (world, host, mut spawned) = with_identity(&server);
    host.collect(march());
    settle(&mut spawned).await;
    host.recheck(&jira()).unwrap();
    release_retry(&host).await;
    frozen(arrived.notified()).await;
    tokio::time::advance(Duration::from_millis(13950)).await;
    settle(&mut spawned).await;
    release.send(()).unwrap();
    assert_eq!(server.requests().len(), 3);
    assert_eq!(world.collected().len(), 1);
    assert_eq!(
        host.providers_response().providers[0].problem,
        Some(ProviderProblem::Throttled)
    );
    host.collect(march());
    settle(&mut spawned).await;
    assert_eq!(world.collected().len(), 2);
    assert_eq!(server.requests().len(), 4);
    assert_eq!(labels(&host.activity()), ["work as A"]);
}

#[tokio::test(start_paused = true)]
async fn a_warm_result_keeps_a_live_collection_throttle_visible_until_recovery() {
    use crate::provider::backoff::tests::busy;
    let world = World::shared();
    world.name(&jira(), "A");
    let (host, mut spawned) = host_of(&world, &[connection(&jira(), &[])]);
    host.collect(march());
    settle(&mut spawned).await;
    let key = host.lock().keys.key(&jira()).unwrap();
    let issued = host.lock().checks[0].issued.clone();
    let runtime = issued.verified(&IdentityEvidence::Verified(RemoteIdentity {
        id: "A".into(),
        username: Some("A".into()),
    }));
    busy(&runtime, "60");
    host.collect(march());
    settle(&mut spawned).await;
    assert_eq!(world.collected().len(), 1);
    host.collect(march());
    let run = shown_run(&host).unwrap();
    let warm = RunReport {
        slots: vec![(
            jira(),
            Slot::Settled(Outcome::Collected(Stored {
                key,
                batch: Default::default(),
            })),
        )],
    };
    host.finish(run, march(), Ok(warm));
    settle(&mut spawned).await;
    assert_eq!(
        host.providers_response().providers[0].problem,
        Some(ProviderProblem::Throttled)
    );
    tokio::time::advance(Duration::from_secs(60)).await;
    host.collect(march());
    settle(&mut spawned).await;
    assert_eq!(status(&host, &jira()), ProviderStatus::Available);
}

#[tokio::test(start_paused = true)]
async fn unpolled_checks_are_retired_at_issue_removal_and_shutdown() {
    use crate::provider::backoff::tests::frozen;
    for action in ["recheck", "edit", "remove", "shutdown"] {
        let logs = crate::diagnostics::LocalLog::start();
        let server = TestServer::start(|_| Reply::json(200, r#"{"id":"A"}"#));
        let (world, host, mut spawned) = with_identity(&server);
        host.collect(march());
        settle(&mut spawned).await;
        let gate = world.hold_checks(&jira());
        host.recheck(&jira()).unwrap();
        let old = host.lock().checks[0].checked();
        match action {
            "recheck" => {
                host.recheck(&jira()).unwrap();
            }
            "edit" => host.install(
                vec![connection(&jira(), &[("JIRA_TOKEN", "changed")])],
                None,
            ),
            "remove" => host.install(vec![], None),
            _ => host.shutdown(),
        }
        gate.add_permits(2);
        assert!(frozen(old).await.is_err());
        if matches!(action, "recheck" | "edit") {
            frozen(until(&host, checked)).await;
            assert_eq!(server.requests().len(), 2);
        } else {
            assert_eq!(server.requests().len(), 1);
        }
        assert_retired(&logs);
        host.shutdown();
    }
}

fn assert_retired(logs: &crate::diagnostics::LocalLog) {
    let entries = logs.entries();
    assert!(
        entries
            .iter()
            .all(|line| !line.message.contains("Could not reach"))
    );
    assert!(
        entries
            .iter()
            .any(|line| line.level == crate::model::LogLevel::Info
                && line.message.contains("superseded"))
    );
}

#[tokio::test(start_paused = true)]
async fn retry_redirect_keeps_the_observation_only_for_its_generation() {
    let count = AtomicUsize::new(0);
    let server = TestServer::start(move |_| match count.fetch_add(1, Ordering::SeqCst) {
        1 => Reply::json(429, "{}").with_header("Retry-After", "1"),
        2 => Reply::redirect("/terminal"),
        3 | 4 => Reply::json(429, "{}"),
        _ => Reply::json(200, r#"{"id":"A"}"#),
    });
    let (world, host, mut spawned) = with_identity(&server);
    host.collect(march());
    settle(&mut spawned).await;
    host.recheck(&jira()).unwrap();
    release_retry(&host).await;
    settle(&mut spawned).await;
    assert_eq!(server.requests()[3].path(), "/terminal");
    assert_eq!(labels(&host.activity()), ["work as A"]);
    host.collect(march());
    settle(&mut spawned).await;
    assert_eq!(status(&host, &jira()), ProviderStatus::Unavailable);
    host.collect(march());
    settle(&mut spawned).await;
    assert_eq!(server.requests().len(), 5);
    assert_eq!(world.collected().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn verified_recovery_on_a_label_edit_clears_the_check_failure_without_fetching() {
    use crate::provider::backoff::tests::frozen;
    let sent = AtomicUsize::new(0);
    let server = TestServer::start(move |_| match sent.fetch_add(1, Ordering::SeqCst) {
        1 => Reply::json(429, "{}").with_header("Retry-After", "30"),
        _ => Reply::json(200, r#"{"id":"A"}"#),
    });
    let (world, host, mut spawned) = with_identity(&server);
    host.collect(march());
    settle(&mut spawned).await;
    host.recheck(&jira()).unwrap();
    settle(&mut spawned).await;
    assert_eq!(status(&host, &jira()), ProviderStatus::Degraded);
    tokio::time::advance(Duration::from_secs(30)).await;
    let mut renamed = connection(&jira(), &[]);
    renamed.label = "Current".into();
    host.install(vec![renamed], None);
    frozen(until(&host, checked)).await;
    assert_eq!(status(&host, &jira()), ProviderStatus::Available);
    assert_eq!(server.requests().len(), 3);
    assert_eq!(world.collected().len(), 1);
    assert_eq!(labels(&host.activity()), ["work as A"]);
}

#[tokio::test(start_paused = true)]
async fn recovery_evicts_a_before_b_fetches_and_only_writes_b_to_its_own_scope() {
    use crate::runtime::report::Plan;
    use crate::{
        cache::{TEST_CACHE, TestCache, file_name},
        provider::{backoff::tests::frozen, start_check},
        vault::Secrets,
    };
    use serde_json::{Value, json};
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let stores = Arc::new(Mutex::new(Vec::new()));
    let cache = TestCache {
        dir: dir.path().to_owned(),
        stores: stores.clone(),
    };
    // Use a settled day so the recent-day TTL cannot force a refresh.
    let start = (Utc::now().date_naive() - chrono::Duration::days(2))
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    let options = CollectOptions {
        start,
        end: start + chrono::Duration::days(1),
    };

    let checks = AtomicUsize::new(0);
    let events = AtomicUsize::new(0);
    let server = TestServer::start(move |request| match request.path() {
        "/api/v4/user" => match checks.fetch_add(1, Ordering::SeqCst) {
            0 => Reply::json(200, r#"{"id":1}"#),
            1 => Reply::json(429, "{}").with_header("Retry-After", "30"),
            _ => Reply::json(200, r#"{"id":2}"#),
        },
        "/api/v4/users/test/events" => {
            let id = match events.fetch_add(1, Ordering::SeqCst) {
                0 => 101,
                1 => 202,
                _ => return Reply::json(500, "{}"),
            };
            let event = json!([{
                "id": id, "created_at": start.to_rfc3339(),
                "action_name": "opened", "project_id": id
            }]);
            Reply::json(200, event.to_string())
        }
        "/api/v4/projects/101" => Reply::json(200, r#"{"id":101,"path_with_namespace":"group/A"}"#),
        "/api/v4/projects/202" => Reply::json(200, r#"{"id":202,"path_with_namespace":"group/B"}"#),
        _ => Reply::json(404, "{}"),
    });
    let (spawn, mut spawned) = spawner();
    // Hold B after the host records the check and before the collector
    // receives it. At this barrier no online work for B can have begun.
    let ready = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(Semaphore::new(0));
    let collector: Collector = {
        let signal = ready.clone();
        let gate = release.clone();
        Arc::new(move |options, plans, progress| {
            let plans = plans
                .into_iter()
                .map(|(id, plan)| {
                    let Plan::Collect {
                        mode,
                        check,
                        carried,
                    } = plan
                    else {
                        return (id, plan);
                    };
                    let signal = signal.clone();
                    let gate = gate.clone();
                    let check = async move {
                        let checked = check.await?;
                        if matches!(checked.runtime.identity(),
                        IdentityEvidence::Verified(account) if account.id == "2")
                        {
                            signal.notify_one();
                            gate.acquire().await.unwrap().forget();
                        }
                        Ok(checked)
                    }
                    .boxed();
                    (
                        id,
                        Plan::Collect {
                            mode,
                            check,
                            carried,
                        },
                    )
                })
                .collect();
            planned_collector()(options, plans, progress)
        })
    };
    let host = Host::build_with(
        None,
        Secrets::none(),
        Arc::new(|connection| start_check(connection, &Secrets::none())),
        collector,
        Arc::new(move |work| spawn(TEST_CACHE.scope(cache.clone(), work).boxed())),
        FixSurface::Web,
        current_os(),
    );
    let id = gitlab();
    host.install(
        vec![connection(
            &id,
            &[
                ("GITLAB_URL", &server.url),
                ("GITLAB_TOKEN", "synthetic"),
                ("GITLAB_USER", "test"),
            ],
        )],
        None,
    );
    let current_file = || {
        let state = host.lock();
        let checked = state.checks[0].usable_fallback().unwrap();
        dir.path()
            .join(file_name(&id, checked.runtime.cache_scope().unwrap()))
    };
    let persisted = |path: &Path| {
        let file: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(file["days"].as_object().unwrap().len(), 1);
        let entries = file["days"][start.date_naive().to_string()]["entries"].clone();
        let entries: Vec<ActivityEntry> = serde_json::from_value(entries).unwrap();
        entries
    };
    let rows = |entries: &[ActivityEntry]| {
        entries
            .iter()
            .map(|row| {
                let ActivityEntry::GitLab(event) = row else {
                    panic!("expected a GitLab event")
                };
                (event.id.clone(), event.project.clone())
            })
            .collect::<Vec<_>>()
    };
    let published = host.subscribe();
    let shown = || match published.borrow().activity.value.as_ref() {
        ActivityState::Running { log } | ActivityState::Ready { log } => rows(&log.entries),
        _ => panic!("expected a collection"),
    };
    let paths = || {
        server
            .requests()
            .iter()
            .map(|request| request.path().to_owned())
            .collect::<Vec<_>>()
    };
    let user = "/api/v4/user";
    let data = "/api/v4/users/test/events";
    let project_a = "/api/v4/projects/101";
    let project_b = "/api/v4/projects/202";
    host.collect(options);
    settle(&mut spawned).await;
    let a = current_file();
    let original = fs::read(&a).unwrap();
    assert_eq!(rows(&persisted(&a)), [("101".into(), None)]);
    assert_eq!(shown(), [("101".into(), Some("group/A".into()))]);
    assert_eq!(paths(), [user, data, project_a]);

    host.recheck(&id).unwrap();
    settle(&mut spawned).await;
    assert_eq!(
        host.providers_response().providers[0].problem,
        Some(ProviderProblem::Throttled)
    );
    assert_eq!(shown(), [("101".into(), None)]);
    host.collect_with_mode(options, CollectMode::Force);
    settle(&mut spawned).await;
    assert_eq!(shown(), [("101".into(), None)]);
    assert_eq!(
        host.providers_response().providers[0].problem,
        Some(ProviderProblem::Throttled)
    );
    assert_eq!(paths(), [user, data, project_a, user]);
    assert_eq!(fs::read(&a).unwrap(), original);
    assert_eq!(stores.lock().unwrap().as_slice(), std::slice::from_ref(&a));
    let authority = published.borrow().authority;
    tokio::time::advance(Duration::from_secs(30)).await;
    host.collect(options);
    host.collect(options);
    frozen(ready.notified()).await;
    let b = current_file();
    assert_ne!(a, b);
    assert_eq!(published.borrow().authority, authority + 1);
    assert_eq!(
        published.borrow().providers.value.providers[0].status,
        ProviderStatus::Available
    );
    assert_eq!(stores.lock().unwrap().as_slice(), std::slice::from_ref(&a));
    assert!(shown().is_empty());
    assert!(!b.exists());
    assert_eq!(fs::read(&a).unwrap(), original);
    assert_eq!(paths(), [user, data, project_a, user, user]);
    release.add_permits(1);
    settle(&mut spawned).await;
    assert_eq!(shown(), [("202".into(), Some("group/B".into()))]);
    assert_eq!(rows(&persisted(&b)), [("202".into(), None)]);
    assert_eq!(
        paths(),
        [user, data, project_a, user, user, data, project_b]
    );
    assert_eq!(fs::read(&a).unwrap(), original);
    assert_eq!(*stores.lock().unwrap(), [a, b]);
    host.shutdown();
}

#[tokio::test(start_paused = true)]
async fn superseded_retry_and_redirect_log_cancellation_without_sending_again() {
    use crate::provider::backoff::tests::{frozen, held_reply};
    for redirect in [false, true] {
        let logs = crate::diagnostics::LocalLog::start();
        let (server, arrived) = held_reply(move || {
            if redirect {
                Reply::redirect("/next")
            } else {
                Reply::json(429, "{}").with_header("Retry-After", "1")
            }
        });
        let (_world, host, _spawned) = with_identity(&server);
        let old = host.lock().checks[0].checked();
        let release = frozen(arrived).await;
        if redirect {
            host.shutdown();
            release.send(()).unwrap();
        } else {
            release.send(()).unwrap();
            while !host.lock().checks[0].issued.observed() {
                tokio::task::yield_now().await;
            }
            host.shutdown();
            tokio::time::advance(Duration::from_secs(2)).await;
        }
        assert!(frozen(old).await.is_err());
        assert_retired(&logs);
        assert_eq!(server.requests().len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn retired_collection_is_logged_without_fabricating_a_server_failure() {
    let logs = crate::diagnostics::LocalLog::start();
    let server = TestServer::start(|_| Reply::json(200, r#"{"id":"A"}"#));
    let (world, host, mut spawned) = with_identity(&server);
    host.collect(march());
    settle(&mut spawned).await;
    let runtime = host.lock().checks[0]
        .usable_fallback()
        .unwrap()
        .runtime
        .clone();
    host.shutdown();
    let report = crate::collect_runtimes(march(), &[runtime]).await;
    let Slot::Settled(Outcome::Failed { failure, .. }) = &report.slots[0].1 else {
        panic!("expected local cancellation");
    };
    assert!(failure.message().contains("superseded"));
    assert_retired(&logs);
    assert!(
        logs.entries()
            .iter()
            .any(|entry| entry.message == "Collection superseded")
    );
    assert_eq!(world.collected().len(), 1);
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn check_again_reports_a_local_wait_and_only_a_real_denial_evicts() {
    for delay in ["30", "18446744073709551615", "18446744073709551616"] {
        let logs = crate::diagnostics::LocalLog::start();
        let sent = AtomicUsize::new(0);
        let server = TestServer::start(move |_| match sent.fetch_add(1, Ordering::SeqCst) {
            0 => Reply::json(200, r#"{"id":"A"}"#),
            1 => Reply::json(429, "{}").with_header("Retry-After", delay),
            _ => Reply::json(401, "{}"),
        });
        let (world, host, mut spawned) = with_identity(&server);
        host.collect(march());
        settle(&mut spawned).await;
        for _ in 0..2 {
            host.recheck(&jira()).unwrap();
            settle(&mut spawned).await;
            assert_eq!(server.requests().len(), 2);
            assert_eq!(labels(&host.activity()), ["work as A"]);
            assert_eq!(
                host.providers_response().providers[0].problem,
                Some(ProviderProblem::Throttled)
            );
        }
        let entries = logs.entries();
        assert_eq!(
            entries
                .iter()
                .filter(|line| line.message.contains("answered 429"))
                .count(),
            1
        );
        assert_eq!(
            entries
                .iter()
                .filter(|line| line.message.contains("Request to Example not sent"))
                .count(),
            1
        );
        assert!(
            entries
                .iter()
                .all(|line| !line.message.contains("Could not reach"))
        );
        tokio::time::advance(Duration::from_secs(999999)).await;
        host.recheck(&jira()).unwrap();
        settle(&mut spawned).await;
        assert_eq!(world.collected().len(), 1);
        if delay == "30" {
            assert_eq!(server.requests().len(), 3);
            assert!(labels(&host.activity()).is_empty());
            assert_eq!(
                host.providers_response().providers[0].problem,
                Some(ProviderProblem::Refused)
            );
            assert!(
                logs.entries()
                    .iter()
                    .any(|line| line.message.contains("Example credentials invalid"))
            );
        } else {
            assert_eq!(server.requests().len(), 2);
            assert_eq!(labels(&host.activity()), ["work as A"]);
            assert_eq!(
                host.providers_response().providers[0].problem,
                Some(ProviderProblem::Throttled)
            );
        }
        host.shutdown();
    }
}

#[tokio::test(start_paused = true)]
async fn a_distinct_offline_failure_is_visible_without_canceling_due_verification() {
    use crate::runtime::CollectFailure;
    let sent = AtomicUsize::new(0);
    let server = TestServer::start(move |_| match sent.fetch_add(1, Ordering::SeqCst) {
        1 => Reply::json(429, "{}").with_header("Retry-After", "30"),
        _ => Reply::json(200, r#"{"id":"A"}"#),
    });
    let world = Arc::new(World {
        identity_url: Some(server.url.clone()),
        ..World::default()
    });
    let (spawn, mut spawned) = spawner();
    // Inject a separate local error only after the actual offline run has
    // resolved its check. The host must record it alongside the due recheck.
    let collector: Collector = Arc::new(|options, plans, progress| {
        async move {
            let mut report = planned_collector()(options, plans, progress).await;
            if let Slot::Settled(Outcome::Failed { failure, .. }) = &mut report.slots[0].1 {
                assert_eq!(failure.problem(), ProviderProblem::Throttled);
                *failure = CollectFailure::of(&anyhow::anyhow!("local read failed"));
            }
            report
        }
        .boxed()
    });
    let host = Host::build_with(
        None,
        crate::vault::Secrets::none(),
        world.starter(),
        collector,
        spawn,
        FixSurface::Web,
        current_os(),
    );
    host.install(vec![connection(&jira(), &[])], None);
    host.collect(march());
    settle(&mut spawned).await;
    host.recheck(&jira()).unwrap();
    settle(&mut spawned).await;
    let info = &host.providers_response().providers[0];
    assert_eq!(info.problem, Some(ProviderProblem::CollectionFailed));
    assert!(
        info.reason
            .as_deref()
            .unwrap()
            .contains("local read failed")
    );
    assert!(host.lock().checks[0].recheck_after_wait);
    assert_eq!(world.collected().len(), 1);
    tokio::time::advance(Duration::from_secs(30)).await;
    host.collect(march());
    settle(&mut spawned).await;
    assert_eq!(server.requests().len(), 3);
    assert_eq!(status(&host, &jira()), ProviderStatus::Available);
    assert_eq!(world.collected().len(), 2);
}
