use super::*;
use crate::{
    cache::{CachePolicy, TEST_CACHE, TestCache},
    model::{CollectMode, CollectRequest, IncompleteReason, PartStamp},
    runtime::answer_collect,
};

fn cached_host(world: &Arc<World>) -> (tempfile::TempDir, Host, Spawned) {
    world.name(&jira(), "A");
    *world.cached.lock().unwrap() = Some(CachePolicy {
        recent_ttl: std::time::Duration::from_secs(300),
        ..CachePolicy::api()
    });
    let dir = tempfile::tempdir().unwrap();
    let cache = TestCache {
        dir: dir.path().to_owned(),
        stores: Default::default(),
    };
    let (spawn, spawned) = spawner();
    let host = host_with_spawner(
        world,
        &[connection(&jira(), &[])],
        Arc::new(move |work| spawn(TEST_CACHE.scope(cache.clone(), work).boxed())),
    );
    (dir, host, spawned)
}

fn refresh(host: &Host) -> PartStamp {
    answer_collect(
        host,
        &CollectRequest {
            start: march().start.to_rfc3339(),
            end: march().end.to_rfc3339(),
            mode: CollectMode::Force,
        },
    )
    .unwrap()
    .stamp
}

async fn assert_replaced(spawned: &mut Spawned) {
    let mut ends = [spawned.end().await, spawned.end().await];
    ends.sort_by_key(|end| end.run);
    assert_eq!(ends[0].outcome, RunOutcome::Stopped);
    assert!(matches!(ends[1].outcome, RunOutcome::Ready { .. }));
}

#[tokio::test]
async fn force_upgrades_once_and_both_modes_join_until_another_range_supersedes_it() {
    let world = World::shared();
    let (_dir, host, mut spawned) = cached_host(&world);
    let ordinary = host.collect(march()).stamp;
    let forced = refresh(&host);
    assert!(forced.revision > ordinary.revision);
    assert_eq!(refresh(&host), forced);
    assert_eq!(host.collect(march()).stamp, forced);
    assert_replaced(&mut spawned).await;
    assert_eq!(world.collected(), [(jira(), march())]);

    host.collect(march());
    spawned.end().await;
    assert_eq!(world.collected().len(), 1);
    refresh(&host);
    host.collect(april());
    assert_replaced(&mut spawned).await;
    assert_eq!(world.collected(), [(jira(), march()), (jira(), april())]);
}

#[tokio::test]
async fn simultaneous_warm_refreshes_fetch_each_chunk_once() {
    let world = World::shared();
    let (_dir, host, mut spawned) = cached_host(&world);
    world.cached.lock().unwrap().as_mut().unwrap().max_run_days = std::num::NonZeroUsize::new(16);
    host.collect(march());
    spawned.end().await;
    let cold = world.collected();
    assert_eq!(cold.len(), 2);

    let running = refresh(&host);
    assert_eq!(refresh(&host), running);
    assert_eq!(host.collect(march()).stamp, running);
    spawned.end().await;
    assert_eq!(&world.collected()[cold.len()..], cold);
    assert_eq!(world.annotation_calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn force_survives_recheck_and_config_restarts_only_while_active() {
    let world = World::shared();
    let (_dir, host, mut spawned) = cached_host(&world);
    host.collect(march());
    spawned.end().await;
    for install in [false, true] {
        let before = world.collected().len();
        let original = refresh(&host);
        if install {
            host.install(vec![connection(&jira(), &[])], None);
        } else {
            host.recheck(&jira()).unwrap();
        }
        let restarted = host.collect(march()).stamp;
        assert!(restarted.revision > original.revision);
        assert_eq!(refresh(&host), restarted);
        assert_replaced(&mut spawned).await;
        assert_eq!(world.collected().len(), before + 1);

        host.recheck(&jira()).unwrap();
        spawned.end().await;
        assert_eq!(world.collected().len(), before + 1);
    }
}

#[tokio::test]
async fn force_keeps_safe_carry_on_failure_and_recovery_is_visible_after_a_lost_reply() {
    let world = World::shared();
    let (_dir, host, mut spawned) = cached_host(&world);
    let mut limited = CollectedBatch::from(vec![entry("visible")]);
    limited
        .omissions
        .record(&march(), IncompleteReason::AccessRestricted);
    world.batches.lock().unwrap().insert(jira(), limited);
    refresh(&host);
    spawned.end().await;
    let warning = shown_log(&host.activity()).meta.incomplete.clone();
    assert_eq!(warning.len(), 1);
    world
        .remote_failures
        .lock()
        .unwrap()
        .insert(jira(), ApiError::Decode);
    refresh(&host);
    spawned.end().await;
    assert_eq!(status(&host, &jira()), ProviderStatus::Degraded);
    assert_eq!(labels(&host.activity()), ["visible"]);
    assert_eq!(shown_log(&host.activity()).meta.incomplete, warning);

    world.remote_failures.lock().unwrap().clear();
    world
        .batches
        .lock()
        .unwrap()
        .insert(jira(), vec![entry("visible"), entry("restored")].into());
    refresh(&host);
    spawned.end().await;
    let state = host.runtime_state();
    assert_eq!(labels(&state.activity.state), ["restored", "visible"]);
    assert!(shown_log(&state.activity.state).meta.incomplete.is_empty());
    assert_eq!(world.collected().len(), 3);
}
