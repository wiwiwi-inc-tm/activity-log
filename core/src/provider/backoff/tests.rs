use super::*;
use crate::{
    model::{ConnectionId, ProviderProblem, RemoteIdentity},
    provider::{
        connection::ConnectionValues,
        remote_api::{
            PostJsonError, RemoteClient, Retry,
            test_server::{Reply, TestServer},
        },
        remote_error::{QueryAnswer, QueryErrorKind},
    },
};
use reqwest::header::{AUTHORIZATION, RETRY_AFTER};
use serde_json::{Value, json};
use tokio::time::advance;

pub(crate) async fn frozen<T>(work: impl Future<Output = T>) -> T {
    // Loopback I/O must not advance Tokio's paused clock to a request deadline.
    tokio::pin!(work);
    loop {
        tokio::select! {
            result = &mut work => return result,
            _ = tokio::task::yield_now() => {},
        }
    }
}

fn configured(source: Source, values: &[(&str, &str)]) -> Connection {
    Connection::new(
        ConnectionId::new(source, "synthetic"),
        "test",
        Default::default(),
        ConnectionValues::new(
            values
                .iter()
                .map(|(k, v)| (k.to_string(), Some(v.to_string())))
                .collect(),
        ),
    )
}

fn account(id: &str) -> IdentityEvidence {
    IdentityEvidence::Verified(RemoteIdentity {
        id: id.into(),
        username: None,
    })
}

fn headers(value: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(RETRY_AFTER, value.parse().unwrap());
    headers
}

pub(crate) fn busy(issued: &Issued, value: &str) {
    Receipt::headers(Some(issued), StatusCode::TOO_MANY_REQUESTS, &headers(value));
}

fn waiting(issued: &Issued) -> bool {
    matches!(issued.admit(), Err(Refusal::Waiting(_)))
}

async fn client(issued: &Issued, server: &TestServer) -> RemoteClient {
    issued
        .scope(async {
            RemoteClient::new(
                &server.url,
                AUTHORIZATION,
                "synthetic",
                "synthetic",
                reqwest::Client::builder().no_proxy(),
            )
            .unwrap()
        })
        .await
}

#[tokio::test(start_paused = true)]
async fn expire_exactly_and_only_extend_including_delayed_graphql() {
    let issued = Issued::default();
    let received = Receipt::headers(Some(&issued), StatusCode::OK, &headers("9"));
    assert!(!waiting(&issued));
    advance(Duration::from_secs(3)).await;
    busy(&issued, "4");
    let answer = QueryAnswer::read(json!({"errors":[{"type":"RATE_LIMITED"}]}), &[]).unwrap();
    received.query(Some(&issued), &answer);
    busy(&issued, "1");
    advance(Duration::from_millis(5999)).await;
    assert!(waiting(&issued));
    advance(Duration::from_millis(1)).await;
    assert!(!waiting(&issued));
    assert!(issued.shared.lock().unwrap().waits.is_empty());
    assert!(issued.observed());
    let config = configured(Source::Jira, &[]);
    let next = issued.replace(&config, &config);
    assert!(!next.observed());
    received.query(Some(&next), &answer);
    assert!(next.observed());
    assert!(!waiting(&next));
}

#[tokio::test(start_paused = true)]
async fn replies_charge_the_initial_account_and_drop_stale_unknown_or_address_tickets() {
    let old = configured(Source::Jira, &[("JIRA_URL", "https://example.test/a")]);
    let changed = configured(
        Source::Jira,
        &[
            ("JIRA_URL", "https://example.test/a"),
            ("JIRA_TOKEN", "new"),
        ],
    );
    let moved = configured(Source::Jira, &[("JIRA_URL", "https://example.test/b")]);
    let a = Issued::default().verified(&account("A"));
    let b = a.replace(&old, &old).verified(&account("B"));
    busy(&a, "60");
    assert!(!waiting(&b));
    let unknown = b.replace(&old, &changed);
    assert!(!waiting(&unknown));
    let current = unknown.verified(&account("A"));
    assert!(waiting(&current));
    assert!(matches!(a.admit(), Err(Refusal::Superseded)));
    let next = current.replace(&changed, &moved).verified(&account("A"));
    busy(&current, "60");
    assert!(!waiting(&next));
    let unknown = Issued::default();
    let known = unknown.verified(&account("A"));
    busy(&unknown, "60");
    assert!(waiting(&known));
    let unknown = Issued::default();
    let replacement = unknown.replace(&old, &changed).verified(&account("A"));
    busy(&unknown, "60");
    assert!(!waiting(&replacement));
    let first = Issued::default();
    busy(&first, "60");
    assert!(waiting(&first.verified(&account("A"))));
}

#[tokio::test(start_paused = true)]
async fn effective_endpoint_and_account_fields_decide_scope() {
    for (source, key, old, new, kept) in [
        (
            Source::Github,
            "GITHUB_URL",
            "https://github.com",
            "https://github.com/a/?q=1#x",
            true,
        ),
        (
            Source::Github,
            "GITHUB_URL",
            "https://host.test/sub",
            "https://host.test/sub///?q=1#x",
            true,
        ),
        (
            Source::Gitlab,
            "GITLAB_URL",
            "https://host.test/a",
            "https://host.test/b",
            false,
        ),
        (
            Source::Jira,
            "JIRA_URL",
            "https://host.test/a",
            "https://host.test/b",
            false,
        ),
        (Source::Gitlab, "GITLAB_USER", "one", "two", true),
        (Source::Jira, "JIRA_EMAIL", "one", "two", false),
        (Source::Figma, "FIGMA_FILES", "one", "two", true),
        (Source::Figma, "FIGMA_TOKEN", "one", "two", false),
        (Source::Calendar, "CALENDAR_ICS_URL", "one", "two", false),
    ] {
        let issued = Issued::default();
        busy(&issued, "60");
        let before = configured(source.clone(), &[(key, old)]);
        let after = configured(source, &[(key, new)]);
        let next = issued.replace(&before, &after);
        assert_eq!(waiting(&next), kept, "{key}");
        assert!(matches!(issued.admit(), Err(Refusal::Superseded)));
    }
}

#[tokio::test(start_paused = true)]
async fn digits_only_and_overflow_never_retries_or_becomes_denial() {
    for (value, expected) in [
        ("+3", None),
        ("-1", None),
        ("1 2", None),
        (" ", None),
        ("0", Some(Delay::Seconds(0))),
        ("\t 00003 \t", Some(Delay::Seconds(3))),
        ("18446744073709551615", Some(Delay::Seconds(u64::MAX))),
        ("18446744073709551616", Some(Delay::Unbounded)),
    ] {
        assert_eq!(Delay::read(&headers(value), Utc::now()), expected);
        let issued = Issued::default();
        busy(&issued, value);
        assert_eq!(
            issued.observed(),
            expected.is_some_and(|delay| delay != Delay::Seconds(0))
        );
    }
    for status in [403, 429, 503] {
        let server = TestServer::start(move |_| {
            Reply::json(status, r#"{"message":"original"}"#)
                .with_header("Retry-After", "18446744073709551616")
        });
        let issued = Issued::default();
        let api = client(&issued, &server).await;
        for first in [true, false] {
            let error = frozen(api.get_json::<Value>(api.endpoint(&["test"])))
                .await
                .unwrap_err();
            assert_eq!(error.problem(), Some(ProviderProblem::Throttled));
            assert!(
                matches!(error, ApiError::Status{ status:code, message, retry_after:None,.. }
                if code.as_u16()==status && message==if first {"original"} else {""})
            );
            advance(Duration::from_secs(999999)).await;
        }
        assert_eq!(server.requests().len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn both_graphql_paths_retain_only_typed_rate_evidence() {
    for partial in [true, false] {
        for delay in ["30", "18446744073709551616"] {
            let server = TestServer::start(move |_| {
                Reply::json(200,
                r#"{"data":{},"errors":[{"type":"RATE_LIMITED","message":"original","path":["private"]}]}"#)
                .with_header("Retry-After",delay)
            });
            let issued = Issued::default();
            let api = client(&issued, &server).await;
            let url = api.endpoint(&["graphql"]);
            let refusal = crate::provider::remote_api::test_server::BODY_DELAY
                .scope(Duration::from_secs(5), async {
                    if partial {
                        frozen(api.post_graphql_answer(url, &json!({}), Retry::OnceShort))
                            .await
                            .unwrap()
                            .into_parts()
                            .1
                            .unwrap()
                    } else {
                        let Err(PostJsonError::Remote(ApiError::Query(refusal))) =
                            frozen(api.post_graphql::<_, Value>(url, &json!({}), Retry::OnceShort))
                                .await
                        else {
                            panic!("expected a query refusal")
                        };
                        refusal
                    }
                })
                .await;
            assert!(refusal.errors()[0].path.is_some());
            let Err(ApiError::Query(saved)) =
                frozen(api.get_json::<Value>(api.endpoint(&["test"]))).await
            else {
                panic!("expected the previous limit")
            };
            assert!(saved.kinds().eq([QueryErrorKind::RateLimited]));
            assert!(saved.errors()[0].path.is_none());
            assert_eq!(
                ApiError::Query(saved).message("test"),
                "Request to test not sent. The server asked Activity Log to wait."
            );
            assert_eq!(server.requests().len(), 1);
            advance(Duration::from_millis(24999)).await;
            assert!(waiting(&issued));
            advance(Duration::from_millis(1)).await;
            assert_eq!(waiting(&issued), delay != "30");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_concurrent_extension_or_replacement_prevents_the_short_retry() {
    for replaced in [true, false] {
        let server = TestServer::start(|_| Reply::json(429, "{}").with_header("Retry-After", "1"));
        let issued = Issued::default();
        let api = client(&issued, &server).await;
        let (result, ()) = frozen(async {
            tokio::join!(api.get_json::<Value>(api.endpoint(&["test"])), async {
                while !issued.observed() {
                    tokio::task::yield_now().await;
                }
                if replaced {
                    let config = configured(Source::Jira, &[]);
                    issued.replace(&config, &config);
                } else {
                    busy(&issued, "60");
                }
                advance(Duration::from_secs(2)).await;
            })
        })
        .await;
        assert_eq!(result.unwrap_err().is_busy(), !replaced);
        assert_eq!(server.requests().len(), 1);
    }
}

/// Block the reply until the test has changed the account or retired the check.
/// No wall clock participates in the ordering.
pub(crate) fn held_reply(
    reply: impl Fn() -> Reply + Send + 'static,
) -> (
    TestServer,
    impl Future<Output = std::sync::mpsc::Sender<()>>,
) {
    let arrived = Arc::new(tokio::sync::Notify::new());
    let signal = arrived.clone();
    let (release, gate) = std::sync::mpsc::channel();
    let server = TestServer::start(move |request| {
        if request.path() == "/next" {
            return Reply::json(200, "{}");
        }
        signal.notify_one();
        gate.recv().unwrap();
        reply()
    });
    (server, async move {
        arrived.notified().await;
        release
    })
}

#[tokio::test(start_paused = true)]
async fn redirects_use_the_initial_charge_and_reject_superseded_hops() {
    for case in ["A", "B", "superseded", "retired"] {
        let (server, arrived) = held_reply(|| Reply::redirect("/next"));
        let issued = Issued::default().verified(&account("A"));
        let api = client(&issued, &server).await;
        let (result, ()) = frozen(async {
            tokio::join!(api.get_json::<Value>(api.endpoint(&["start"])), async {
                let gate = arrived.await;
                let b = issued.verified(&account("B"));
                match case {
                    "A" => busy(&issued, "60"),
                    "B" => busy(&b, "60"),
                    "retired" => issued.retire(),
                    _ => {
                        let same = configured(Source::Jira, &[]);
                        issued.replace(&same, &same);
                    }
                }
                gate.send(()).unwrap();
            })
        })
        .await;
        match case {
            "A" => assert!(result.unwrap_err().is_busy()),
            "B" => assert!(result.is_ok()),
            _ => assert_eq!(result, Err(ApiError::Unreachable)),
        }
        assert_eq!(server.requests().len(), if case == "B" { 2 } else { 1 });
    }
}

#[tokio::test(start_paused = true)]
async fn stale_checks_make_no_initial_send_after_any_edit_or_retirement() {
    let server = TestServer::start(|_| Reply::json(200, "{}"));
    for field in [
        None,
        Some("JIRA_URL"),
        Some("JIRA_TOKEN"),
        Some("label"),
        Some("instance"),
    ] {
        let issued = Issued::default();
        let original = configured(Source::Jira, &[]).with_instance(Some("first".into()));
        if let Some(key) = field {
            let new = configured(Source::Jira, &[(key, "https://example.test")]).with_instance(
                Some(if key == "instance" { "second" } else { "first" }.into()),
            );
            issued.replace(&original, &new);
        } else {
            issued.retire();
        }
        let api = client(&issued, &server).await;
        assert_eq!(
            frozen(api.get_json::<Value>(api.endpoint(&["start"]))).await,
            Err(ApiError::Unreachable)
        );
    }
    assert!(server.requests().is_empty());
}

#[tokio::test(start_paused = true)]
async fn cli_checks_are_independent_but_each_shares_waits_with_collection_and_annotation() {
    use crate::{
        model::{CollectMode, CollectOptions},
        provider::start_check,
        runtime::CollectFailure,
        vault::Secrets,
    };
    let start = Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    let options = CollectOptions {
        start,
        end: start + chrono::Duration::days(1),
    };
    let server = TestServer::start(move |request| match request.path() {
        "/api/v4/user" => Reply::json(200, r#"{"id":42}"#),
        "/api/v4/users/test/events" => Reply::json(
            200,
            json!([{
                "id":1, "action_name":"opened","created_at":start.to_rfc3339(),"project_id":5
            }])
            .to_string(),
        ),
        "/api/v4/projects/5" => Reply::json(429, "{}").with_header("Retry-After", "30"),
        _ => Reply::json(404, "{}"),
    });
    let config = configured(
        Source::Gitlab,
        &[
            ("GITLAB_URL", &server.url),
            ("GITLAB_USER", "test"),
            ("GITLAB_TOKEN", "synthetic"),
        ],
    );
    for run in 1..=2 {
        let (_, check) = start_check(&config, &Secrets::none());
        let runtime = frozen(check).await;
        assert!(runtime.usable());
        let dir = tempfile::tempdir().unwrap();
        let mut entries =
            frozen(runtime.collect_in(dir.path(), options, CollectMode::Normal, None))
                .await
                .unwrap()
                .entries;
        assert_eq!(entries.len(), 1);
        frozen(runtime.annotate(&mut entries)).await;
        assert!(runtime.waiting());
        for mode in [CollectMode::Normal, CollectMode::Force] {
            let mut warm = frozen(runtime.collect_in(dir.path(), options, mode, None))
                .await
                .unwrap()
                .entries;
            assert_eq!(warm.len(), 1);
            frozen(runtime.annotate(&mut warm)).await;
        }
        let bypass = tempfile::tempdir().unwrap();
        let err = frozen(runtime.collect_in(bypass.path(), options, CollectMode::Normal, None))
            .await
            .unwrap_err();
        assert_eq!(
            CollectFailure::of(&err).problem(),
            ProviderProblem::Throttled
        );
        assert_eq!(
            err.to_string(),
            "Request not sent. The server asked Activity Log to wait."
        );
        assert_eq!(server.requests().len(), run * 3);
    }
}
