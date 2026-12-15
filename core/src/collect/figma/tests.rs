use std::{cell::RefCell, collections::BTreeMap, path::Path, time::Duration};

use chrono::TimeDelta;
use serde_json::{Value, json};

use crate::{
    cache::{CachePolicy, collect_with_day_cache_at},
    model::{
        ActivityEntry, CollectMode, ConnectionId, IntoActivityEntries, LogLevel, ProviderProblem,
        RemoteIdentity,
    },
    provider::{
        remote_api::test_server::{Reply, TestServer},
        source_failure::{ClassifiedProblem, problem_of},
    },
    runtime::CollectFailure,
};

use super::*;
use crate::provider::figma::api::EXTRA_VERSION_PAGES;
use CollectMode::{Force, Normal};

const START: &str = "2020-11-23T08:00:00Z";
const END: &str = "2020-11-23T10:00:00Z";
const OLDER: &str = "2020-11-23T07:59:59Z";
const MINE: &str = "1001";
const OTHER: &str = "2002";

// Open live check: verify all three v2 envelopes, top-level-only team folders, pagination,
// rate tier, and responses without folders:read, without nested folders, and for deleted
// or invite-only folders. Check /meta, /versions and /comments for each listed editor,
// whether comments change last_modified, and request counts and duration. See ADR 0008.

fn team_config() -> FigmaConfig {
    let mut config = config(&[]);
    config.teams = Some(vec!["100001".into()]);
    config
}

async fn seed_folder(run: &ConnectionRun) {
    let team = FigmaScope::of(&team_config()).unwrap().teams[0].1.clone();
    let seen = Utc::now() - TimeDelta::hours(1);
    run.book
        .remember_team(
            team,
            Some(file_book::TeamFolders {
                discovered_at: seen,
                folders: [serde_json::from_value(json!("200001")).unwrap()].into(),
            }),
            BTreeMap::new(),
            seen,
        )
        .await
        .unwrap();
}

fn team_server(start: DateTime<Utc>) -> TestServer {
    let modified = (start + TimeDelta::hours(10)).to_rfc3339();
    let before = (start - TimeDelta::seconds(1)).to_rfc3339();
    TestServer::start(move |request| match request.path() {
        "/v2/folders/200001/files" => reply(json!({"name":"Drafts", "files":[
            {"key":"NewFile","last_modified":&modified}
        ]})),
        "/v1/files/NewFile/meta" => meta(
            "Draft",
            "figma",
            &modified,
            "https://www.figma.com/design/NewFile",
        ),
        "/v1/files/NewFile/versions" => reply(json!({"versions":[
            version("14", OTHER, &modified, Some("Other")),
            version("13", MINE, &modified, Some("Mine")),
            version("12", MINE, &before, Some("Before")),
        ], "pagination":{}})),
        "/v1/files/NewFile/comments" => reply(json!({"comments":[]})),
        "/v1/files/TabOnly/meta" => meta(
            "Tab",
            "figma",
            &before,
            "https://www.figma.com/design/TabOnly",
        ),
        "/v1/files/TabOnly/comments" => reply(json!({"comments":[comment("88", MINE, &modified)]})),
        _ => Reply::json(500, "{}"),
    })
}

async fn cached_team(
    dir: &Path,
    server: &TestServer,
    request: CollectOptions,
    mode: CollectMode,
    now: DateTime<Utc>,
    calls: &RefCell<Vec<(CollectOptions, usize)>>,
) -> Result<Vec<ActivityEntry>> {
    let id = ConnectionId::new(Source::Figma, "design");
    let config = team_config();
    let api = FigmaApi::at(&server.url, &config).unwrap();
    let run = FigmaCollection::default().run(Some(&id), Some(&dir.join("design.files.json")));
    let tabs = tabs_for(&[]);
    let policy = CachePolicy {
        recent_ttl: Duration::from_secs(300),
        ..CachePolicy::api()
    };
    let prepare = ProviderContext::default().prepare_collection(None, request, now.date_naive());
    collect_with_day_cache_at(
        &dir.join("days.json"),
        &id,
        &request,
        mode,
        policy,
        || now,
        |chunks| {
            let recent = prepare(chunks).fetches_recent_days().unwrap();
            let (api, config, run, tabs) = (&api, &config, &run, &tabs);
            move |span: CollectOptions| async move {
                let (entries, omissions) =
                    collect_files(&span, api, FigmaScope::of(config)?, MINE, run, tabs, recent)
                        .await?;
                let mut entries = entries.into_activity_entries();
                calls.borrow_mut().push((span, server.requests().len()));
                for entry in &mut entries {
                    entry.set_connection(&"design".into());
                }
                Ok(crate::model::CollectedBatch { entries, omissions })
            }
        },
    )
    .await
    .map(|batch| batch.entries)
}

#[tokio::test]
async fn a_future_first_chunk_does_not_hide_a_new_file_on_a_recent_day() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("design.files.json");
    seed_folder(&FigmaCollection::default().run(None, Some(&book))).await;
    let start = Timestamp::from("2026-06-01T00:00:00Z").utc();
    let server = team_server(start);
    let now = start + TimeDelta::hours(12);
    let end = start + TimeDelta::days(94);
    let split = start + TimeDelta::days(2);
    let request = CollectOptions { start, end };
    let calls = RefCell::new(Vec::new());
    let entries = cached_team(dir.path(), &server, request, Normal, now, &calls)
        .await
        .unwrap();
    assert_eq!(
        *calls.borrow(),
        [
            (CollectOptions { start: split, end }, 1),
            (CollectOptions { start, end: split }, 4),
        ]
    );
    assert_eq!(
        server
            .requests()
            .iter()
            .map(|r| r.path())
            .collect::<Vec<_>>(),
        [
            "/v2/folders/200001/files",
            "/v1/files/NewFile/meta",
            "/v1/files/NewFile/versions",
            "/v1/files/NewFile/comments",
        ]
    );
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id(), "NewFile:version:13");
    assert_eq!(entries[0].connection(), Some("design"));
    assert_eq!(entries[0].timestamp().utc(), start + TimeDelta::hours(10));
    let saved: Value = serde_json::from_slice(&std::fs::read(book).unwrap()).unwrap();
    let file = &saved["files"]["NewFile"];
    assert!(file["team_sightings"]["100001"]["last_modified"].is_string());
    assert!(file["last_contribution"].is_string());

    calls.borrow_mut().clear();
    let warm = cached_team(
        dir.path(),
        &server,
        request,
        Normal,
        now + TimeDelta::seconds(1),
        &calls,
    )
    .await
    .unwrap();
    assert!(calls.borrow().is_empty());
    assert_eq!(server.requests().len(), 4);
    assert_eq!(warm.len(), 1);
    assert_eq!(warm[0].id(), entries[0].id());

    let refreshed = cached_team(
        dir.path(),
        &server,
        request,
        Force,
        now + TimeDelta::seconds(2),
        &calls,
    )
    .await
    .unwrap();
    assert_eq!(refreshed[0].id(), entries[0].id());
    assert_eq!(calls.borrow().len(), 2);
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.path() == "/v2/folders/200001/files")
            .count(),
        2
    );
}

#[tokio::test]
async fn warm_recent_days_between_misses_do_not_refresh_a_known_folder() {
    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("design.files.json");
    seed_folder(&FigmaCollection::default().run(None, Some(&book))).await;
    let server = TestServer::start(|request| match request.path() {
        "/v2/folders/200001/files" => reply(json!({"name":"Drafts", "files":[]})),
        _ => Reply::json(500, "{}"),
    });
    let day = Timestamp::from("2026-06-01T00:00:00Z").utc();
    let now = day + TimeDelta::hours(12);
    let range = |first, end| CollectOptions {
        start: day + TimeDelta::days(first),
        end: day + TimeDelta::days(end),
    };
    let calls = RefCell::new(Vec::new());
    for (request, expected) in [
        (range(5, 6), 0),
        (range(0, 1), 1),
        (range(-1, 2), 2), // Yesterday is still missing, after a future miss.
        (range(-2, 1), 2),
        (range(-3, 3), 2),
    ] {
        cached_team(dir.path(), &server, request, Normal, now, &calls)
            .await
            .unwrap();
        assert_eq!(server.requests().len(), expected);
    }
    assert_eq!(
        *calls.borrow(),
        [
            (range(5, 6), 0),
            (range(0, 1), 1),
            (range(1, 2), 2),
            (range(-1, 0), 2),
            (range(-2, -1), 2),
            (range(2, 3), 2),
            (range(-3, -2), 2),
        ]
    );
}

#[tokio::test]
async fn a_paged_first_listing_keeps_the_book_and_leaves_the_range_retryable() {
    use super::team_discovery::{TeamDiscoveryError, TeamFailure};

    let dir = tempfile::tempdir().unwrap();
    let book = dir.path().join("design.files.json");
    seed_folder(&FigmaCollection::default().run(None, Some(&book))).await;
    let before = std::fs::read(&book).unwrap();
    let server = TestServer::start(|request| match request.path() {
        "/v2/folders/200001/files" => reply(json!({"name":"Drafts", "next_cursor":"more",
            "files":[{"key":"Partial","last_modified":START}]})),
        _ => Reply::json(500, "{}"),
    });
    let start = Timestamp::from("2026-06-01T00:00:00Z").utc();
    let now = start + TimeDelta::hours(12);
    let request = CollectOptions {
        start,
        end: start + TimeDelta::days(94),
    };
    let calls = RefCell::new(Vec::new());
    let error = cached_team(dir.path(), &server, request, Normal, now, &calls)
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<TeamDiscoveryError>(),
        Some(TeamDiscoveryError {
            position: 1,
            cause: TeamFailure::Paginated,
        })
    ));
    assert_eq!(server.requests().len(), 1);
    assert_eq!(std::fs::read(&book).unwrap(), before);
    assert!(!dir.path().join("days.json").exists());
    let retry = cached_team(
        dir.path(),
        &team_server(start),
        request,
        Normal,
        now,
        &calls,
    )
    .await
    .unwrap();
    assert_eq!(calls.borrow().len(), 2);
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].id(), "NewFile:version:13");
}

#[tokio::test]
async fn two_connections_share_tabs_but_list_the_same_folder_for_their_own_accounts() {
    let dir = tempfile::tempdir().unwrap();
    let start = Timestamp::from("2026-06-01T00:00:00Z").utc();
    let request = CollectOptions {
        start,
        end: start + TimeDelta::days(1),
    };
    let state = FigmaCollection::default();
    let tabs = tabs_for(&["TabOnly"]);
    let config = team_config();
    for (principal, name, expected) in [
        (
            MINE,
            "work",
            &["NewFile:version:13", "TabOnly:comment:88"][..],
        ),
        (OTHER, "home", &["NewFile:version:14"][..]),
    ] {
        let id = ConnectionId::new(Source::Figma, name);
        let path = dir.path().join(format!("{name}.files.json"));
        let run = state.run(Some(&id), Some(&path));
        seed_folder(&run).await;
        let server = team_server(start);
        let api = FigmaApi::at(&server.url, &config).unwrap();
        let (entries, _) = collect_files(
            &request,
            &api,
            FigmaScope::of(&config).unwrap(),
            principal,
            &run,
            &tabs,
            true,
        )
        .await
        .unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        let saved: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(saved["files"].get("TabOnly").is_some(), principal == MINE);
        let requests = server.requests();
        assert_eq!(
            requests
                .iter()
                .filter(|r| r.path() == "/v2/folders/200001/files")
                .count(),
            1
        );
        assert_eq!(
            requests
                .iter()
                .any(|r| r.path() == "/v1/files/TabOnly/meta"),
            principal == MINE
        );
    }
}

#[tokio::test]
async fn figma_refuses_a_verified_context_without_a_fetch_decision() {
    let mut context = ProviderContext::default();
    context.set_identity(IdentityEvidence::Verified(RemoteIdentity {
        id: MINE.into(),
        username: None,
    }));
    let error = collect_figma(&options(), &context).await.unwrap_err();
    assert!(matches!(
        error.downcast_ref::<FigmaCollectError>(),
        Some(FigmaCollectError::MissingFetchPlan)
    ));
}

#[tokio::test]
async fn historical_ranges_discover_missing_teams_and_recent_runs_skip_unchanged_files() {
    let server = TestServer::start(|request| match request.path() {
        "/v2/teams/100001/folders" => reply(json!({
            "name": "Design",
            "folders": [{"id":"200001","name":"Examples","parent_folder_id":null}]
        })),
        "/v2/folders/200001/folders" => reply(json!({
            "name": "Examples",
            "folders": [{"id":"200002","name":"Drafts","parent_folder_id":"200001"}]
        })),
        "/v2/folders/200002/folders" => reply(json!({"name":"Drafts","folders":[]})),
        "/v2/folders/200001/files" => reply(json!({"name":"Examples","files":[]})),
        "/v2/folders/200002/files" => reply(json!({
            "name": "Drafts",
            "files": [{"key":"TeamFile","name":"Draft","last_modified":START}]
        })),
        "/v1/files/TeamFile/meta" => meta(
            "Draft",
            "figma",
            OLDER,
            "https://www.figma.com/design/TeamFile/Draft",
        ),
        "/v1/files/TeamFile/comments" => reply(json!({"comments":[comment("50", MINE, START)]})),
        _ => Reply::json(500, "{}"),
    });
    let config = team_config();
    let api = FigmaApi::at(&server.url, &config).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("figma-design.files.json");
    let state = FigmaCollection::default();
    let run = state.run(None, Some(&path));
    let tabs = tabs_for(&[]);
    let recent = CollectOptions {
        start: Timestamp::from("2026-06-01T10:00:00Z").utc(),
        end: Timestamp::from("2026-06-01T11:00:00Z").utc(),
    };
    let fetch = |range, run, fetches_recent_days| {
        collect_files(
            range,
            &api,
            FigmaScope::of(&config).unwrap(),
            MINE,
            run,
            &tabs,
            fetches_recent_days,
        )
    };

    let historical = options();
    assert_eq!(
        fetch(&historical, &run, false).await.unwrap().0[0].id,
        "TeamFile:comment:50"
    );
    let historical_run = state.run(None, Some(&path));
    assert_eq!(
        fetch(&historical, &historical_run, false)
            .await
            .unwrap()
            .0
            .len(),
        1
    );

    let recent_run = state.run(None, Some(&path));
    for _ in 0..2 {
        let (entries, omissions) = fetch(&recent, &recent_run, true).await.unwrap();
        assert!(entries.is_empty());
        assert!(omissions.0.is_empty());
    }
    let requests = server.requests();
    let listing_paths: Vec<_> = requests
        .iter()
        .map(|request| request.path())
        .filter(|path| path.starts_with("/v2"))
        .collect();
    assert_eq!(
        listing_paths,
        [
            "/v2/teams/100001/folders",
            "/v2/folders/200001/folders",
            "/v2/folders/200002/folders",
            "/v2/folders/200001/files",
            "/v2/folders/200002/files",
            "/v2/folders/200001/files",
            "/v2/folders/200002/files",
        ]
    );
    assert_eq!(
        requests
            .iter()
            .filter(|request| request.path() == "/v1/files/TeamFile/comments")
            .count(),
        2
    );
}

#[tokio::test]
async fn partial_folder_discovery_keeps_the_previous_complete_set() {
    use super::{
        file_book::TeamFolders,
        team_discovery::{TeamDiscoveryError, TeamFailure},
    };
    use crate::model::figma::FigmaFolderId;

    let config = team_config();
    let scope = FigmaScope::of(&config).unwrap();
    let team = scope.teams[0].1.clone();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("figma-design.files.json");
    let state = FigmaCollection::default();
    let run = state.run(None, Some(&path));
    let previous = Utc::now() - TimeDelta::days(2);
    let folder: FigmaFolderId = serde_json::from_value(json!("399999")).unwrap();
    run.book
        .remember_team(
            team,
            Some(TeamFolders {
                discovered_at: previous,
                folders: [folder].into(),
            }),
            BTreeMap::new(),
            previous,
        )
        .await
        .unwrap();
    let before = std::fs::read(&path).unwrap();

    let server = TestServer::start(|request| match request.path() {
        "/v2/teams/100001/folders" => reply(json!({
            "name": "Design",
            "folders":[{"id":"200001","name":"Root","parent_folder_id":null}]
        })),
        "/v2/folders/200001/folders" => Reply::json(403, r#"{"status":403,"err":"No access"}"#),
        "/v1/me" => Reply::json(200, r#"{"id":"1001","handle":"ada"}"#),
        _ => Reply::json(500, "{}"),
    });
    let api = FigmaApi::at(&server.url, &config).unwrap();
    let error = team_discovery::refresh(&api, &run, MINE, &scope.teams, true)
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<TeamDiscoveryError>(),
        Some(TeamDiscoveryError { position: 1, cause: TeamFailure::Request(failure) })
            if matches!(failure.error, ApiError::Status { status: reqwest::StatusCode::FORBIDDEN, .. })
    ));
    assert_eq!(
        problem_of(&error),
        Some(ClassifiedProblem::plain(ProviderProblem::Refused))
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(server.requests().len(), 3);
}

#[tokio::test]
async fn pagination_on_any_folder_endpoint_refuses_the_listing_without_saving_it() {
    use super::team_discovery::{TeamDiscoveryError, TeamFailure};

    for (endpoint, requests, header) in [
        ("/v2/teams/100001/folders", 1, None),
        ("/v2/folders/200001/folders", 2, None),
        (
            "/v2/folders/200001/files",
            3,
            Some(("x-next-cursor", "following")),
        ),
        ("/v2/folders/200001/files", 3, Some(("x-next-page", "2"))),
        (
            "/v2/folders/200001/files",
            3,
            Some(("link", r#"<https://example.org/next>; REL="NeXt prev""#)),
        ),
    ] {
        let server = TestServer::start(move |request| {
            let mut body = match request.path() {
                "/v2/teams/100001/folders" => json!({
                    "name": "Design",
                    "folders":[{"id":"200001","name":"Root","parent_folder_id":null}]
                }),
                "/v2/folders/200001/folders" => json!({"name":"Root","folders":[]}),
                "/v2/folders/200001/files" => json!({"name":"Root","files":[]}),
                _ => panic!("unexpected folder request"),
            };
            if request.path() == endpoint {
                if let Some((name, value)) = header {
                    return reply(body).with_header(name, value);
                }
                match requests {
                    1 => body["pagination"] = json!({"next_page": "https://example.org/next"}),
                    _ => body["cursor"] = json!("following"),
                }
            }
            reply(body)
        });
        let config = team_config();
        let scope = FigmaScope::of(&config).unwrap();
        let api = FigmaApi::at(&server.url, &config).unwrap();
        let state = FigmaCollection::default();
        let run = state.run(None, None);
        let error = team_discovery::refresh(&api, &run, MINE, &scope.teams, true)
            .await
            .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<TeamDiscoveryError>(),
            Some(TeamDiscoveryError {
                position: 1,
                cause: TeamFailure::Paginated
            })
        ));
        assert_eq!(server.requests().len(), requests);
        assert!(
            run.book
                .team_folders(scope.teams[0].1.clone(), Utc::now())
                .await
                .unwrap()
                .is_none()
        );
    }
}

#[tokio::test]
async fn an_unreadable_saved_folder_triggers_one_rediscovery() {
    use super::{
        file_book::TeamFolders,
        team_discovery::{TeamDiscoveryError, TeamFailure},
    };
    use crate::model::figma::FigmaFolderId;

    for still_listed in [false, true] {
        let server = TestServer::start(move |request| match request.path() {
            "/v2/teams/100001/folders" if still_listed => reply(json!({
                "name":"Design","folders":[{"id":"200001","name":"Root","parent_folder_id":null}]
            })),
            "/v2/teams/100001/folders" | "/v2/folders/200001/folders" => {
                reply(json!({"name":"Root","folders":[]}))
            }
            "/v2/folders/200001/files" => Reply::json(404, r#"{"err":"Folder unavailable"}"#),
            _ => panic!("unexpected folder request"),
        });
        let config = team_config();
        let scope = FigmaScope::of(&config).unwrap();
        let api = FigmaApi::at(&server.url, &config).unwrap();
        let state = FigmaCollection::default();
        let run = state.run(None, None);
        let before = Utc::now() - TimeDelta::minutes(5);
        let folder: FigmaFolderId = serde_json::from_value(json!("200001")).unwrap();
        let team = scope.teams[0].1.clone();
        run.book
            .remember_team(
                team.clone(),
                Some(TeamFolders {
                    folders: [folder.clone()].into(),
                    discovered_at: before,
                }),
                BTreeMap::new(),
                before,
            )
            .await
            .unwrap();

        let result = team_discovery::refresh(&api, &run, MINE, &scope.teams, true).await;
        let stored = run
            .book
            .team_folders(team, Utc::now())
            .await
            .unwrap()
            .unwrap();
        let requests = server.requests();
        let paths: Vec<_> = requests.iter().map(|request| request.path()).collect();
        if still_listed {
            let error = result.unwrap_err();
            assert!(matches!(
                error.downcast_ref::<TeamDiscoveryError>(),
                Some(TeamDiscoveryError { position: 1, cause: TeamFailure::Request(failure) })
                    if matches!(failure.error, ApiError::Status { status: reqwest::StatusCode::NOT_FOUND, .. })
            ));
            assert_eq!(stored.discovered_at, before);
            assert_eq!(stored.folders, [folder].into());
            assert_eq!(
                paths,
                [
                    "/v2/folders/200001/files",
                    "/v2/teams/100001/folders",
                    "/v2/folders/200001/folders",
                    "/v2/folders/200001/files",
                ]
            );
        } else {
            result.unwrap();
            assert!(stored.discovered_at > before);
            assert!(stored.folders.is_empty());
            assert_eq!(
                paths,
                ["/v2/folders/200001/files", "/v2/teams/100001/folders"]
            );
        }
    }
}

#[tokio::test]
async fn a_duplicate_team_link_warns_and_lists_the_team_once() {
    let server = TestServer::start(|request| {
        assert_eq!(request.path(), "/v2/teams/100001/folders");
        reply(json!({"name":"Design","folders":[]}))
    });
    let mut config = config(&[]);
    config.teams = Some(vec![
        "100001".into(),
        "https://www.figma.com/files/team/100001/Design".into(),
    ]);
    let api = FigmaApi::at(&server.url, &config).unwrap();
    let scope = FigmaScope::of(&config).unwrap();
    let state = FigmaCollection::default();
    let id = ConnectionId::new(Source::Figma, "duplicate-team-link");
    let run = state.run(Some(&id), None);
    let (entries, omissions) = diagnostics::in_connection(
        id.clone(),
        collect_files(&options(), &api, scope, MINE, &run, &tabs_for(&[]), false),
    )
    .await
    .unwrap();
    assert!(entries.is_empty());
    assert!(omissions.0.is_empty());
    assert_eq!(server.requests().len(), 1);
    let warnings: Vec<_> = diagnostics::entries()
        .into_iter()
        .filter(|line| line.scope == id.to_string() && line.level == LogLevel::Warn)
        .map(|line| line.message)
        .collect();
    assert_eq!(
        warnings,
        ["The Figma team list contained duplicate items (1 ignored)"]
    );
}

#[tokio::test]
async fn invalid_team_file_keys_are_skipped_with_one_warning() {
    let server = TestServer::start(|request| match request.path() {
        "/v2/teams/100001/folders" => reply(json!({
            "name":"Design","folders":[{"id":"200001","name":"Root","parent_folder_id":null}]
        })),
        "/v2/folders/200001/folders" => reply(json!({"name":"Root","folders":[]})),
        "/v2/folders/200001/files" => reply(json!({"name":"Root","files":[
            {"key":"../Invalid","last_modified":START},
            {"key":null,"last_modified":START},
            {"key":"TeamFile","last_modified":START},
        ]})),
        "/v1/files/TeamFile/meta" => meta(
            "Draft",
            "figma",
            OLDER,
            "https://www.figma.com/file/TeamFile",
        ),
        "/v1/files/TeamFile/comments" => reply(json!({"comments":[comment("50", MINE, START)]})),
        _ => panic!("unexpected file request"),
    });
    let config = team_config();
    let scope = FigmaScope::of(&config).unwrap();
    let api = FigmaApi::at(&server.url, &config).unwrap();
    let state = FigmaCollection::default();
    let id = ConnectionId::new(Source::Figma, "invalid-team-file-keys");
    let run = state.run(Some(&id), None);
    let (entries, omissions) = diagnostics::in_connection(
        id.clone(),
        collect_files(&options(), &api, scope, MINE, &run, &tabs_for(&[]), false),
    )
    .await
    .unwrap();
    assert_eq!(
        omissions.0[&options().start.date_naive()],
        [IncompleteReason::Unreadable].into()
    );
    assert_eq!(entries[0].id, "TeamFile:comment:50");
    let warnings: Vec<_> = diagnostics::entries()
        .into_iter()
        .filter(|line| line.scope == id.to_string() && line.level == LogLevel::Warn)
        .collect();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].message.contains("2 affected"));
}

#[tokio::test]
async fn inaccessible_and_throttled_teams_fail_collection_with_the_original_list_position() {
    use super::team_discovery::{TeamDiscoveryError, TeamFailure};

    for (status, problem) in [(404, None), (429, Some(ProviderProblem::Throttled))] {
        let server = TestServer::start(move |request| match request.path() {
            "/v2/teams/100001/folders" => reply(json!({"name":"Design","folders":[]})),
            "/v2/teams/200002/folders" => Reply::json(status, r#"{"err":"Test listing error"}"#),
            _ => Reply::json(500, "{}"),
        });
        let mut config = config(&[]);
        config.teams = Some(vec!["100001".into(), "100001".into(), "200002".into()]);
        let api = FigmaApi::at(&server.url, &config).unwrap();
        let state = FigmaCollection::default();
        let run = state.run(None, None);
        let now = Utc::now();
        let range = CollectOptions {
            start: now - TimeDelta::minutes(15),
            end: now,
        };
        let error = collect_files(
            &range,
            &api,
            FigmaScope::of(&config).unwrap(),
            MINE,
            &run,
            &tabs_for(&[]),
            true,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<TeamDiscoveryError>(),
            Some(TeamDiscoveryError { position: 3, cause: TeamFailure::Request(failure) })
                if matches!(failure.error, ApiError::Status { status: actual, .. } if actual.as_u16() == status)
        ));
        assert_eq!(problem_of(&error), problem.map(ClassifiedProblem::plain));
    }
}

fn options() -> CollectOptions {
    CollectOptions {
        start: Timestamp::from(START).utc(),
        end: Timestamp::from(END).utc(),
    }
}

fn config(files: &[&str]) -> FigmaConfig {
    FigmaConfig {
        token: "example-token".into(),
        files: Some(files.iter().map(|file| (*file).into()).collect()),
        teams: None,
    }
}

async fn collect(server: &TestServer, files: &[&str]) -> Result<Vec<FigmaEntry>> {
    let config = config(files);
    let scope = FigmaScope::of(&config).unwrap();
    let api = FigmaApi::at(&server.url, &config).unwrap();
    let state = FigmaCollection::default();
    let run = state.run(None, None);
    let tabs = TabSnapshot {
        outcome: local_tabs::Outcome::Absent,
        seen_at: Utc::now(),
    };
    collect_files(&options(), &api, scope, MINE, &run, &tabs, false)
        .await
        .map(|(entries, _)| entries)
}

fn reply(body: Value) -> Reply {
    Reply::json(200, body.to_string())
}

fn meta(name: &str, editor: &str, last_touched: &str, url: &str) -> Reply {
    reply(meta_body(name, editor, last_touched, url))
}

fn meta_body(name: &str, editor: &str, last_touched: &str, url: &str) -> Value {
    json!({"file": {
        "name": name, "editorType": editor, "last_touched_at": last_touched, "url": url
    }})
}

fn version(id: &str, user: &str, time: &str, label: Option<&str>) -> Value {
    json!({"id": id, "user": {"id": user}, "created_at": time, "label": label, "description": " "})
}

fn comment(id: &str, user: &str, time: &str) -> Value {
    json!({
        "id": id, "user": {"id": user}, "created_at": time,
        "message": "Checked the title", "client_meta": {"x":1,"y":2}
    })
}

#[tokio::test]
async fn keeps_the_owners_entries_in_range_and_resolves_replies_against_root_comments() {
    let server = TestServer::start(|request| match request.path() {
        "/v1/files/ZRecent/meta" => {
            let mut reply_body = meta_body(
                "Checkout",
                "figma",
                END,
                "https://www.figma.com/design/ZRecent/Checkout?node-id=9%3A9&mode=design#history",
            );
            reply_body["file"]["folder_name"] = json!("Shop");
            reply(reply_body)
        }
        "/v1/files/ZRecent/versions" => reply(json!({"versions": [
            version("16", MINE, END, Some("End boundary")),
            version("15", OTHER, "2020-11-23T09:00:00Z", Some("Another author's version")),
            version("14", MINE, "2020-11-23T08:05:00Z", Some("\t")),
            version("13", MINE, START, Some("Checkout v2")),
        ], "pagination": {}})),
        "/v1/files/ZRecent/comments" => {
            let mut root = comment("10", OTHER, OLDER);
            root["parent_id"] = json!("");
            root["client_meta"] = json!({"node_id": "3:4"});
            root["order_id"] = json!("7");
            let mut reply_row = comment("12", MINE, "2020-11-23T08:15:00.123Z");
            reply_row["parent_id"] = json!("10");
            reply_row["message"] = json!("  ");
            reply_row["client_meta"] = Value::Null;
            reply_row["order_id"] = Value::Null;
            let mut resolved = comment("11", MINE, "2020-11-23T08:15:00.123Z");
            resolved["resolved_at"] = json!(END);
            resolved["order_id"] = json!(3);
            resolved.as_object_mut().unwrap().remove("client_meta");
            reply(json!({"comments": [
                reply_row, comment("40", MINE, END), resolved, root,
                comment("41", OTHER, START), comment("42", MINE, OLDER),
            ]}))
        }
        "/v1/files/AOld/meta" => meta(
            "Draft",
            "unfamiliar",
            OLDER,
            "https://different.example.org/file/AOld",
        ),
        "/v1/files/AOld/comments" => reply(json!({"comments":[comment("50", MINE, START)]})),
        _ => Reply::json(500, "{}"),
    });

    let entries = collect(&server, &["ZRecent", "AOld"]).await.unwrap();
    let keys: Vec<_> = entries.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(
        keys,
        [
            "ZRecent:version:13",
            "ZRecent:version:14",
            "ZRecent:comment:11",
            "ZRecent:comment:12",
            "AOld:comment:50",
        ]
    );
    assert!(matches!(&entries[0].activity, FigmaActivity::VersionSaved {
        version_id, label, description: None
    } if version_id == "13" && label == "Checkout v2"));
    assert_eq!(entries[0].timestamp, START);
    assert_eq!(entries[0].editor, Some(FigmaEditor::Figma));
    let base_url = "https://www.figma.com/design/ZRecent/Checkout";
    assert_eq!(entries[0].file_url, base_url);
    assert_eq!(entries[1].file_url, base_url);
    assert!(
        matches!(&entries[1].activity, FigmaActivity::Edited { version_id, run_start: Some(FigmaRunStart::AfterVersion { version_id: start }) } if version_id == "14" && start == "13")
    );
    assert!(matches!(
        &entries[2].activity,
        FigmaActivity::Commented {
            resolved: true,
            node_id: None,
            number: Some(3),
            ..
        }
    ));
    assert!(matches!(&entries[3].activity, FigmaActivity::Replied {
        parent_id, message: None, node_id: Some(node), thread_number: Some(7), ..
    } if parent_id == "10" && node == "3:4"));
    assert!(
        entries[..4]
            .iter()
            .all(|entry| entry.project.as_deref() == Some("Shop"))
    );
    assert_eq!(entries[3].timestamp, "2020-11-23T08:15:00.123Z");
    assert_eq!(
        entries[3].file_url,
        "https://www.figma.com/design/ZRecent/Checkout?node-id=3%3A4"
    );
    assert_eq!(entries[4].editor, None);
    assert_eq!(entries[4].project, None);
    assert_eq!(entries[4].file_url, "https://www.figma.com/file/AOld");

    let requests = server.requests();
    let old_paths: Vec<_> = requests
        .iter()
        .map(|req| req.path())
        .filter(|path| path.contains("/AOld/"))
        .collect();
    assert_eq!(
        old_paths,
        ["/v1/files/AOld/meta", "/v1/files/AOld/comments"]
    );
    assert!(requests.iter().all(|req| req.path() != "/v1/me"));
}

#[tokio::test]
async fn file_warnings_are_grouped_by_kind_and_name_the_unexpected_origin() {
    let server = TestServer::start(|request| match request.path() {
        "/v1/files/Keep/meta" => meta("Keep", "unfamiliar", OLDER, "https://example.org/file/Keep"),
        "/v1/files/Keep/comments" => reply(json!({"comments":[comment("11", MINE, START)]})),
        _ => Reply::json(404, "{}"),
    });

    let id = ConnectionId::new(Source::Figma, "warning-test");
    let entries = diagnostics::in_connection(
        id.clone(),
        collect(&server, &["Keep", "https://www.figma.com/file/Keep"]),
    )
    .await
    .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].file_key, "Keep");

    let lines: Vec<_> = diagnostics::entries()
        .into_iter()
        .filter(|line| line.scope == id.to_string() && line.level == LogLevel::Warn)
        .map(|line| line.message)
        .collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines
            .iter()
            .any(|line| line.contains("https://example.org"))
    );
}

#[tokio::test]
async fn a_file_request_failure_keeps_the_original_position_and_remote_problem() {
    for (status, expected) in [
        (403, Some(ProviderProblem::Refused)),
        (404, None),
        (429, Some(ProviderProblem::Throttled)),
    ] {
        let server = TestServer::start(move |request| match request.path() {
            "/v1/files/Keep/meta" => {
                meta("Keep", "figma", OLDER, "https://www.figma.com/file/Keep")
            }
            "/v1/files/Keep/comments" => reply(json!({"comments":[comment("11", MINE, START)]})),
            "/v1/files/Unreadable/meta" => meta(
                "File",
                "figma",
                END,
                "https://www.figma.com/file/Unreadable",
            ),
            "/v1/files/Unreadable/versions" => reply(json!({
                "versions": [version("13", MINE, START, None)], "pagination": {}
            })),
            "/v1/me" => Reply::json(200, r#"{"id":"1001","handle":"ada"}"#),
            _ => Reply::json(status, r#"{"err":"File unavailable"}"#),
        });
        let error = collect(
            &server,
            &["Keep", "https://www.figma.com/file/Keep", "Unreadable"],
        )
        .await
        .unwrap_err();
        assert_eq!(problem_of(&error), expected.map(ClassifiedProblem::plain));
        assert_eq!(
            CollectFailure::of(&error).identity(),
            &IdentityEvidence::None
        );
        assert!(matches!(
            error.downcast_ref::<FigmaCollectError>(),
            Some(FigmaCollectError::FileRequest {
                file: FilePlace::Pasted(3),
                failure: RemoteFailure { error: ApiError::Status { status: got, .. }, .. },
            }) if got.as_u16() == status
        ));
    }
}

#[tokio::test]
async fn a_revoked_token_on_a_pasted_only_connection_probes_the_account_once() {
    let server = TestServer::start(|request| match request.path() {
        "/v1/files/Pasted/meta" | "/v1/me" => Reply::json(403, r#"{"err":"Invalid token"}"#),
        _ => panic!("unexpected request"),
    });
    let config = config(&["Pasted"]);
    let api = FigmaApi::at(&server.url, &config).unwrap();
    let state = FigmaCollection::default();
    let run = state.run(None, None);
    let tabs = tabs_for(&[]);
    for _ in 0..2 {
        let error = collect_files(
            &options(),
            &api,
            FigmaScope::of(&config).unwrap(),
            MINE,
            &run,
            &tabs,
            false,
        )
        .await
        .unwrap_err();
        let failure = CollectFailure::of(&error);
        assert_eq!(failure.problem(), ProviderProblem::Refused);
        assert_eq!(failure.identity(), &IdentityEvidence::Denied);
    }
    assert_eq!(
        server
            .requests()
            .iter()
            .map(|request| request.path())
            .collect::<Vec<_>>(),
        ["/v1/files/Pasted/meta", "/v1/me", "/v1/files/Pasted/meta"]
    );
}

#[tokio::test]
async fn a_revoked_token_on_a_team_only_connection_is_checked_before_rediscovery() {
    use super::{
        file_book::TeamFolders,
        team_discovery::{TeamDiscoveryError, TeamFailure},
    };

    for cached in [false, true] {
        let listing = if cached {
            "/v2/folders/200001/files"
        } else {
            "/v2/teams/100001/folders"
        };
        let server = TestServer::start(move |request| match request.path() {
            path if path == listing || path == "/v1/me" => {
                Reply::json(403, r#"{"err":"Invalid token"}"#)
            }
            _ => panic!("unexpected listing request"),
        });
        let config = team_config();
        let scope = FigmaScope::of(&config).unwrap();
        let api = FigmaApi::at(&server.url, &config).unwrap();
        let state = FigmaCollection::default();
        let run = state.run(None, None);
        let now = Utc::now();
        if cached {
            let folder = serde_json::from_value(json!("200001")).unwrap();
            run.book
                .remember_team(
                    scope.teams[0].1.clone(),
                    Some(TeamFolders {
                        folders: [folder].into(),
                        discovered_at: now,
                    }),
                    BTreeMap::new(),
                    now,
                )
                .await
                .unwrap();
        }
        let range = CollectOptions {
            start: now - TimeDelta::minutes(15),
            end: now,
        };
        let error = collect_files(&range, &api, scope, MINE, &run, &tabs_for(&[]), true)
            .await
            .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<TeamDiscoveryError>(),
            Some(TeamDiscoveryError {
                position: 1,
                cause: TeamFailure::Account(_),
            })
        ));
        let failure = CollectFailure::of(&error);
        assert_eq!(failure.problem(), ProviderProblem::Refused);
        assert_eq!(failure.identity(), &IdentityEvidence::Denied);
        assert_eq!(
            server
                .requests()
                .iter()
                .map(|request| request.path())
                .collect::<Vec<_>>(),
            [listing, "/v1/me"]
        );
    }
}

#[tokio::test]
async fn collection_requires_a_verified_identity() {
    for identity in [IdentityEvidence::None, IdentityEvidence::Denied] {
        let mut context = ProviderContext::default();
        context.set_identity(identity);
        let error = collect_figma(&options(), &context).await.unwrap_err();
        assert!(matches!(
            error.downcast_ref::<FigmaCollectError>(),
            Some(FigmaCollectError::NoIdentity)
        ));
    }
}

fn tabs_for(files: &[&str]) -> TabSnapshot {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("settings.json");
    let tabs: Vec<_> = files
        .iter()
        .map(|file| json!({"path": format!("/design/{file}"), "userId": MINE}))
        .collect();
    std::fs::write(&path, json!({"lastOpenWindow":{"tabs":tabs}}).to_string()).unwrap();
    TabSnapshot {
        outcome: local_tabs::read(&path),
        seen_at: Utc::now(),
    }
}

#[tokio::test]
async fn discovered_denials_share_one_identity_check_and_one_warning() {
    let connection = ConnectionId::new(Source::Figma, "discovered-denial-test");
    diagnostics::in_connection(connection.clone(), async {
        let server = TestServer::start(|req| match req.path() {
            "/v1/me" => Reply::json(200, r#"{"id":"1001","handle":"ada"}"#),
            "/v1/files/Gone/meta" => Reply::json(404, "{}"),
            _ => Reply::json(403, "{}"),
        });
        let config = config(&[]);
        let api = FigmaApi::at(&server.url, &config).unwrap();
        let state = FigmaCollection::default();
        let run = state.run(Some(&connection), None);
        let tabs = tabs_for(&["First", "Second", "Gone"]);
        for _ in 0..2 {
            let (entries, omissions) = collect_files(
                &options(),
                &api,
                FigmaScope::of(&config).unwrap(),
                MINE,
                &run,
                &tabs,
                false,
            )
            .await
            .unwrap();
            assert!(entries.is_empty());
            assert_eq!(
                omissions.0[&options().start.date_naive()],
                [IncompleteReason::AccessRestricted].into()
            );
        }
        let requests = server.requests();
        assert_eq!(
            requests.iter().filter(|req| req.path() == "/v1/me").count(),
            1
        );
        assert_eq!(requests.len(), 4);
    })
    .await;
    assert_eq!(
        diagnostics::entries()
            .iter()
            .filter(|line| { line.scope == connection.to_string() && line.level == LogLevel::Warn })
            .count(),
        1
    );
}

#[tokio::test]
async fn the_discovered_file_probe_preserves_only_definite_account_evidence() {
    for (status, body, problem, identity) in [
        (
            200,
            r#"{"id":"2002","handle":"bea"}"#,
            ProviderProblem::Refused,
            IdentityEvidence::Verified(RemoteIdentity {
                id: OTHER.into(),
                username: Some("bea".into()),
            }),
        ),
        (200, "{}", ProviderProblem::Refused, IdentityEvidence::None),
        (
            403,
            "{}",
            ProviderProblem::Refused,
            IdentityEvidence::Denied,
        ),
        (
            429,
            "{}",
            ProviderProblem::Throttled,
            IdentityEvidence::None,
        ),
    ] {
        let server = TestServer::start(move |req| match req.path() {
            "/v1/me" => Reply::json(status, body),
            _ => Reply::json(403, "{}"),
        });
        let config = config(&[]);
        let api = FigmaApi::at(&server.url, &config).unwrap();
        let state = FigmaCollection::default();
        let run = state.run(None, None);
        let error = collect_files(
            &options(),
            &api,
            FigmaScope::of(&config).unwrap(),
            MINE,
            &run,
            &tabs_for(&["Discovered"]),
            false,
        )
        .await
        .unwrap_err();
        let failure = CollectFailure::of(&error);
        assert_eq!(failure.problem(), problem);
        assert_eq!(failure.identity(), &identity);
        assert_eq!(
            server
                .requests()
                .iter()
                .map(|request| request.path())
                .collect::<Vec<_>>(),
            ["/v1/files/Discovered/meta", "/v1/me"]
        );
    }
}

#[tokio::test]
async fn a_busy_discovered_403_fails_the_chunk_without_an_identity_probe() {
    let server =
        TestServer::start(|_| Reply::json(403, "{}").with_header("X-RateLimit-Remaining", "0"));
    let config = config(&[]);
    let api = FigmaApi::at(&server.url, &config).unwrap();
    let state = FigmaCollection::default();
    let run = state.run(None, None);
    let error = collect_files(
        &options(),
        &api,
        FigmaScope::of(&config).unwrap(),
        MINE,
        &run,
        &tabs_for(&["Busy"]),
        false,
    )
    .await
    .unwrap_err();
    assert_eq!(
        problem_of(&error),
        Some(ClassifiedProblem::plain(ProviderProblem::Throttled))
    );
    assert!(matches!(
        error.downcast_ref::<FigmaCollectError>(),
        Some(FigmaCollectError::FileRequest {
            file: FilePlace::Discovered(key),
            ..
        }) if key.as_str() == "Busy"
    ));
    assert_eq!(server.requests().len(), 1);
    assert_eq!(server.requests()[0].path(), "/v1/files/Busy/meta");
}

#[tokio::test]
async fn a_typed_token_refusal_keeps_the_discovered_file_and_skips_the_identity_probe() {
    for (body, problem, identity) in [
        (
            r#"{"error":"insufficient_scope"}"#,
            ProviderProblem::ScopeMissing,
            IdentityEvidence::None,
        ),
        (
            r#"{"error":"invalid_token"}"#,
            ProviderProblem::Refused,
            IdentityEvidence::Denied,
        ),
    ] {
        let server = TestServer::start(move |_| Reply::json(403, body));
        let config = config(&[]);
        let api = FigmaApi::at(&server.url, &config).unwrap();
        let state = FigmaCollection::default();
        let run = state.run(None, None);
        let tabs = tabs_for(&["Example"]);
        for _ in 0..2 {
            let error = collect_files(
                &options(),
                &api,
                FigmaScope::of(&config).unwrap(),
                MINE,
                &run,
                &tabs,
                false,
            )
            .await
            .unwrap_err();
            let failure = CollectFailure::of(&error);
            assert_eq!(failure.problem(), problem);
            assert_eq!(failure.identity(), &identity);
        }
        assert_eq!(
            server
                .requests()
                .iter()
                .map(|request| request.path())
                .collect::<Vec<_>>(),
            ["/v1/files/Example/meta"; 2]
        );
    }
}

#[tokio::test]
async fn sightings_are_saved_before_a_request_and_contributions_before_returning_entries() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("figma-design-0123456789abcdef.files.json");
    let seen = path.clone();
    let server = TestServer::start(move |req| match req.path() {
        "/v1/files/Example/meta" if seen.exists() => meta(
            "Example",
            "figma",
            OLDER,
            "https://www.figma.com/file/Example",
        ),
        "/v1/files/Example/comments" => reply(json!({"comments":[comment("11", MINE, START)]})),
        _ => Reply::json(500, "{}"),
    });
    let config = config(&[]);
    let api = FigmaApi::at(&server.url, &config).unwrap();
    let state = FigmaCollection::default();
    let run = state.run(None, Some(&path));
    let (entries, _) = collect_files(
        &options(),
        &api,
        FigmaScope::of(&config).unwrap(),
        MINE,
        &run,
        &tabs_for(&["Example"]),
        false,
    )
    .await
    .unwrap();
    assert_eq!(entries.len(), 1);
    let saved = serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap();
    assert!(saved["files"]["Example"]["last_contribution"].is_string());
    assert_eq!(server.requests().len(), 2);
}

#[tokio::test]
async fn a_comment_number_of_another_shape_fails_the_file_and_a_blank_project_is_absent() {
    for (order_id, readable) in [
        (json!(12), true),
        (json!("12"), true),
        (Value::Null, true),
        (json!("twelve"), false),
        (json!(""), false),
        (json!(-1), false),
        (json!(1.5), false),
        (json!({"id": 12}), false),
    ] {
        let row = order_id.clone();
        let server = TestServer::start(move |request| match request.path() {
            "/v1/files/Keep/meta" => {
                let mut body = meta_body("Keep", "figma", OLDER, "https://www.figma.com/file/Keep");
                body["file"]["folder_name"] = json!("  ");
                reply(body)
            }
            "/v1/files/Keep/comments" => {
                let mut comment = comment("11", MINE, START);
                comment["order_id"] = row.clone();
                reply(json!({"comments": [comment]}))
            }
            _ => Reply::json(500, "{}"),
        });
        let result = collect(&server, &["Keep"]).await;
        assert_eq!(result.is_ok(), readable, "order_id {order_id}");
        if let Ok(entries) = result {
            assert_eq!(entries[0].project, None);
            let FigmaActivity::Commented { number, .. } = &entries[0].activity else {
                panic!("expected a comment")
            };
            assert_eq!(*number, (!order_id.is_null()).then_some(12));
        } else {
            let error = result.unwrap_err();
            assert!(matches!(
                error.downcast_ref::<FigmaCollectError>(),
                Some(FigmaCollectError::FileRequest {
                    failure: RemoteFailure {
                        error: ApiError::Decode,
                        ..
                    },
                    ..
                })
            ));
        }
    }
}

fn after(version: &str) -> Option<FigmaRunStart> {
    Some(FigmaRunStart::AfterVersion {
        version_id: version.into(),
    })
}

async fn run_starts_in(
    server: &TestServer,
    range: &CollectOptions,
) -> Vec<(String, Option<FigmaRunStart>)> {
    let config = config(&["Keep"]);
    let api = FigmaApi::at(&server.url, &config).unwrap();
    let state = FigmaCollection::default();
    let run = state.run(None, None);
    let tabs = TabSnapshot {
        outcome: local_tabs::Outcome::Absent,
        seen_at: Utc::now(),
    };
    collect_files(
        range,
        &api,
        FigmaScope::of(&config).unwrap(),
        MINE,
        &run,
        &tabs,
        false,
    )
    .await
    .unwrap()
    .0
    .into_iter()
    .map(|entry| match entry.activity {
        FigmaActivity::Edited {
            version_id,
            run_start,
        } => (version_id, run_start),
        other => panic!("expected autosaves only, got {other:?}"),
    })
    .collect()
}

fn keep_file(versions: Vec<Value>, more: bool) -> TestServer {
    let touched = "2020-11-24T03:00:00Z";
    TestServer::start(move |request| match request.path() {
        "/v1/files/Keep/meta" => meta("Keep", "figma", touched, "https://www.figma.com/file/Keep"),
        "/v1/files/Keep/versions" => {
            // Older pages hold the rows below the cursor; `more` says Figma has older ones.
            let before = request
                .query("before")
                .map(|cursor| cursor.parse::<u64>().unwrap());
            let rows: Vec<_> = versions
                .iter()
                .filter(|row| {
                    before.is_none_or(|before| {
                        row["id"].as_str().unwrap().parse::<u64>().unwrap() < before
                    })
                })
                .cloned()
                .collect();
            let pagination = if more && !rows.is_empty() {
                json!({"next_page": "https://api.figma.com/next"})
            } else {
                json!({})
            };
            reply(json!({"versions": rows, "pagination": pagination}))
        }
        "/v1/files/Keep/comments" => reply(json!({"comments": []})),
        _ => Reply::json(500, "{}"),
    })
}

#[tokio::test]
async fn an_autosave_runs_from_the_named_version_before_it_by_anyone_or_the_files_start() {
    let server = keep_file(
        vec![
            version("30", OTHER, "2020-11-23T11:00:00Z", Some("Release")),
            version("29", MINE, "2020-11-23T09:50:00Z", None),
            version("28", MINE, "2020-11-23T09:40:00Z", None),
            version("27", OTHER, "2020-11-23T09:00:00Z", Some("Review")),
            version("26", MINE, "2020-11-23T08:30:00Z", None),
            version("25", MINE, "2020-11-23T08:20:00Z", Some(" ")),
        ],
        false,
    );

    let starts = run_starts_in(&server, &options()).await;
    let file_start = Some(FigmaRunStart::FileStart);
    assert_eq!(
        starts,
        [
            ("25".into(), file_start.clone()),
            ("26".into(), file_start),
            ("28".into(), after("27")),
            ("29".into(), after("27")),
        ]
    );
}

/// Two autosaves either side of UTC midnight on one New York evening, the first one's day
/// collected and cached before a named version was saved between them. The run start of the
/// cached autosave is still true later, so the two never share one: they show as two runs, as a
/// fresh read of both would.
#[tokio::test]
async fn a_day_cached_before_a_later_named_version_keeps_its_autosave_in_another_run() {
    let range = |start: &str, end: &str| CollectOptions {
        start: Timestamp::from(start).utc(),
        end: Timestamp::from(end).utc(),
    };
    let first_day = range("2020-11-23T00:00:00Z", "2020-11-24T00:00:00Z");
    let second_day = range("2020-11-24T00:00:00Z", "2020-11-25T00:00:00Z");
    let named_before = version("10", OTHER, "2020-11-23T20:00:00Z", Some("Draft"));
    let evening = version("11", MINE, "2020-11-23T23:50:00Z", None);
    let night = version("13", MINE, "2020-11-24T02:30:00Z", None);
    let named_between = version("12", OTHER, "2020-11-24T02:00:00Z", Some("Review"));

    // 01:10Z: the evening's day is collected and cached; the named version is still to come.
    let cached = keep_file(vec![evening.clone(), named_before.clone()], true);
    let cached = run_starts_in(&cached, &first_day).await;
    // Later: only the night's day is collected again.
    let fresh = keep_file(vec![night, named_between, evening, named_before], true);
    let fresh = run_starts_in(&fresh, &second_day).await;

    assert_eq!(cached, [("11".into(), after("10"))]);
    assert_eq!(fresh, [("13".into(), after("12"))]);
}

#[tokio::test]
async fn an_autosave_with_no_named_version_within_reach_joins_no_run() {
    let server = TestServer::start(|request| match request.path() {
        "/v1/files/Keep/meta" => meta("Keep", "figma", END, "https://www.figma.com/file/Keep"),
        "/v1/files/Keep/versions" => {
            let before: u64 = request
                .query("before")
                .map_or(100, |cursor| cursor.parse().unwrap());
            let id = (before - 1).to_string();
            let time = if before == 100 { START } else { OLDER };
            reply(json!({
                "versions": [version(&id, MINE, time, None)],
                "pagination": {"next_page": "https://api.figma.com/next"}
            }))
        }
        "/v1/files/Keep/comments" => reply(json!({"comments": []})),
        _ => Reply::json(500, "{}"),
    });

    let starts = run_starts_in(&server, &options()).await;
    assert_eq!(starts, [("99".into(), None)]);
    let version_pages = server
        .requests()
        .iter()
        .filter(|request| request.path() == "/v1/files/Keep/versions")
        .count();
    assert_eq!(version_pages, 2 + EXTRA_VERSION_PAGES);
}

/// A file with the principal's comment and an autosave in range whose run start lies on an older
/// page, which fails. `own` says whose autosave it is.
fn file_with_a_failing_older_page(own: bool) -> TestServer {
    let author = if own { MINE } else { OTHER };
    TestServer::start(move |request| match request.path() {
        "/v1/files/Keep/meta" => meta("Keep", "figma", END, "https://www.figma.com/file/Keep"),
        "/v1/files/Keep/versions" if request.query("before").is_none() => reply(json!({
            "versions": [
                version("21", author, START, None),
                version("20", OTHER, OLDER, None),
            ],
            "pagination": {"next_page": "https://api.figma.com/next"}
        })),
        "/v1/files/Keep/versions" => Reply::json(500, "{}"),
        "/v1/files/Keep/comments" => reply(json!({"comments": [comment("50", MINE, START)]})),
        _ => Reply::json(404, "{}"),
    })
}

fn version_requests(server: &TestServer) -> usize {
    server
        .requests()
        .iter()
        .filter(|request| request.path() == "/v1/files/Keep/versions")
        .count()
}

#[tokio::test]
async fn another_authors_autosave_asks_for_no_older_versions() {
    let server = file_with_a_failing_older_page(false);

    let entries = collect(&server, &["Keep"]).await.unwrap();
    let ids: Vec<_> = entries.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(ids, ["Keep:comment:50"]);
    assert_eq!(version_requests(&server), 1);
}

#[tokio::test]
async fn an_older_page_that_fails_leaves_the_run_start_unknown_and_keeps_every_entry() {
    let server = file_with_a_failing_older_page(true);

    let id = ConnectionId::new(Source::Figma, "boundary-failure-test");
    let entries = diagnostics::in_connection(id.clone(), collect(&server, &["Keep"]))
        .await
        .unwrap();
    let ids: Vec<_> = entries.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(ids, ["Keep:comment:50", "Keep:version:21"]);
    assert!(matches!(
        &entries[1].activity,
        FigmaActivity::Edited {
            run_start: None,
            ..
        }
    ));
    assert_eq!(version_requests(&server), 2);
    let warnings = diagnostics::entries()
        .into_iter()
        .filter(|line| line.scope == id.to_string() && line.level == LogLevel::Warn)
        .count();
    assert_eq!(warnings, 1);
}

fn history(rows: Value, end: HistoryEnd) -> VersionHistory {
    VersionHistory {
        rows: serde_json::from_value(rows).unwrap(),
        end,
    }
}

#[test]
fn versions_saved_in_one_instant_follow_the_number_their_ids_name() {
    // `00142` names 142: after autosave 141 and before autosave 143, whatever the spelling.
    let starts = run_starts(&history(
        json!([
            version("143", MINE, START, None),
            version("00142", OTHER, START, Some("Review")),
            version("141", MINE, START, None),
        ]),
        HistoryEnd::Reached,
    ));
    assert_eq!(starts["141"], Some(FigmaRunStart::FileStart));
    assert_eq!(starts["143"], after("00142"));
}

#[test]
fn only_a_walk_that_reached_the_files_first_version_starts_a_run_there() {
    let rows = || json!([version("31", MINE, START, None)]);
    for (end, start) in [
        (HistoryEnd::Reached, Some(FigmaRunStart::FileStart)),
        (HistoryEnd::Stopped(StopReason::EmptyPage), None),
        (HistoryEnd::Stopped(StopReason::Allowance), None),
        (
            HistoryEnd::Stopped(StopReason::Failed(VersionsError::Repeated)),
            None,
        ),
    ] {
        assert_eq!(run_starts(&history(rows(), end))["31"], start);
    }
}
