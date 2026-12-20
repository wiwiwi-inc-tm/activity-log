use std::time::{Duration, Instant};

use activity_log_core::model::BackendErrorKind;
use serde_json::json;
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};
use tokio::sync::oneshot;

use super::*;

const TOKENIZER: &[u8] = include_bytes!("../../resources/univo/tokenizer.json");
const WEIGHTS: &[u8] = include_bytes!("../../resources/univo/model.safetensors");
const CONFIG: &[u8] = include_bytes!("../../resources/univo/config.json");

fn load() -> Result<StaticModel, BackendError> {
    model::verified_model(TOKENIZER, WEIGHTS, CONFIG)
}

fn request() -> RelatedRequest {
    RelatedRequest {
        query: "verdächtige IP Adressen sperren".into(),
        titles: vec![
            "Budget für den Messestand".into(),
            "Block suspicious IP addresses".into(),
        ],
    }
}

#[test]
fn bounds_are_utf8_bytes_and_checked_for_every_title() {
    let limit = "ü".repeat(256);
    let valid = json!({"request": {"query": limit, "titles": vec![&limit; 256]}});
    assert_eq!(decode(&InvokeBody::Json(valid)).unwrap().titles.len(), 256);
    for value in [
        json!({"query":"", "titles":["a"]}),
        json!({"query":" \t", "titles":["a"]}),
        json!({"query":"a", "titles":["b", "\u{2003}"]}),
        json!({"query":"a", "titles":vec!["b"; 257]}),
        json!({"query":format!("{limit}x"), "titles":["a"]}),
        json!({"query":"a", "titles":["b",format!("{limit}x")]}),
    ] {
        let body = InvokeBody::Json(json!({"request": value}));
        assert_eq!(
            decode(&body).err().unwrap().kind,
            BackendErrorKind::InvalidRequest
        );
    }
    assert!(decode(&InvokeBody::Raw(vec![])).is_err());
}

#[test]
fn ipc_only_accepts_the_main_windows_strict_envelope_and_returns_indices() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("model.bin");
    let app = mock_builder()
        .manage(Related::new(Some(path.clone())))
        .invoke_handler(crate::tests::handler())
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = |label| {
        tauri::WebviewWindowBuilder::<MockRuntime, _>::new(&app, label, Default::default())
            .build()
            .unwrap()
    };
    let main = window("main");
    let other = window("other");
    let call = |window: &WebviewWindow<MockRuntime>, body| {
        crate::tests::invoke_json(window, "find_related", body)
            .map(|r| r.deserialize::<serde_json::Value>().unwrap())
            .map_err(|e| serde_json::from_value::<BackendError>(e).unwrap())
    };
    let enabled = || {
        crate::tests::invoke_json(&main, "smart_suggestions_enabled", json!({}))
            .unwrap()
            .deserialize::<bool>()
            .unwrap()
    };
    let disable = |window| {
        crate::tests::invoke_json(window, "set_smart_suggestions", json!({"request":false}))
    };
    assert!(!enabled());
    assert!(call(&main, json!({"request":request()})).is_err());
    assert!(!path.exists());
    std::fs::write(&path, [TOKENIZER, WEIGHTS, CONFIG].concat()).unwrap();
    assert!(enabled());
    assert!(disable(&other).is_err());
    assert!(enabled());
    for (window, body) in [
        (&other, json!({"request":request()})),
        (&main, json!({"request":request(), "private-value":true})),
        (
            &main,
            json!({"request":{"query":"private-value", "titles":["a"], "extra":true}}),
        ),
        (
            &main,
            json!({"request":{"query":"private-value", "titles":[false]}}),
        ),
        (&main, json!(request())),
    ] {
        let err = call(window, body).unwrap_err();
        assert_eq!(err.kind, BackendErrorKind::InvalidRequest);
        assert!(!err.message.contains("private-value"));
    }
    assert_eq!(
        call(
            &main,
            json!({"request":{"query":"What kept me busy yesterday?", "titles":[]}})
        )
        .unwrap(),
        json!({"intent":"overview"})
    );
    assert_eq!(
        call(&main, json!({"request":request()})).unwrap(),
        json!({"indices":[1]})
    );
    disable(&main).unwrap();
    assert!(!enabled());
    assert!(!path.exists());
    assert!(call(&main, json!({"request":request()})).is_err());
}

#[tokio::test]
async fn a_cancelled_waiter_cannot_free_the_worker_or_cache_a_failed_load() {
    let service = Related::new(None);
    let (started, ready) = oneshot::channel();
    let (release, wait) = oneshot::channel();
    {
        let mut first = Box::pin(service.search(request(), move || {
            started.send(()).unwrap();
            wait.blocking_recv().unwrap();
            model::verified_model(b"private-value", &[], &[])
        }));
        tokio::select! {
            result = &mut first => panic!("worker ended early: {result:?}"),
            result = ready => result.unwrap(),
        }
    }
    let busy = tokio::time::timeout(Duration::from_secs(1), service.search(request(), load))
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(busy.kind, BackendErrorKind::Busy);
    release.send(()).unwrap();
    assert!(service.model.lock().await.is_none());
    let error = service
        .search(request(), || {
            model::verified_model(b"private-value", &[], &[])
        })
        .await
        .unwrap_err();
    assert_eq!(error.kind, BackendErrorKind::Internal);
    assert!(!error.message.contains("private-value"));
    assert_eq!(
        service.search(request(), load).await.unwrap(),
        RelatedResponse::Matches { indices: vec![1] }
    );
    let cached = service
        .search(request(), || panic!("successful load was not cached"))
        .await
        .unwrap();
    assert_eq!(cached, RelatedResponse::Matches { indices: vec![1] });
}

fn indices(result: RelatedResponse) -> Vec<usize> {
    let RelatedResponse::Matches { indices } = result else {
        panic!("expected title ranking, got {result:?}");
    };
    indices
}

#[test]
fn routes_unseen_questions_and_keeps_ordinary_topics_searchable() {
    use activity_log_core::model::FindIntent::{Greeting, Overview, Person};
    let model = load().unwrap();
    let route = |query: &str| {
        model::rank(
            &model,
            &RelatedRequest {
                query: query.into(),
                titles: vec![],
            },
        )
    };
    for (query, intent) in [
        ("What kept me busy", Overview),
        ("What did i work", Overview),
        ("What have I been up to recently?", Overview),
        ("What did I work on?", Overview),
        ("Show me my recent changes", Overview),
        ("Woran habe ich gearbeitet?", Overview),
        ("Was habe ich gestern gemacht?", Overview),
        ("What did I discuss with Kevin?", Person),
        ("Zeig mir alle Treffen mit Alex", Person),
        ("Hi everyone!", Greeting),
        ("Hello", Greeting),
    ] {
        assert_eq!(route(query), RelatedResponse::Intent { intent }, "{query}");
    }
    for query in [
        "login problems",
        "What caused the login failure?",
        "hello world",
        "Kev",
        "Arbeitszeit erfassen",
        "Anmeldung reparieren",
    ] {
        assert_eq!(
            route(query),
            RelatedResponse::Matches { indices: vec![] },
            "{query}"
        );
    }
}

#[test]
fn optional_model_ranks_in_both_languages_keeps_ties_and_can_return_nothing() {
    let start = Instant::now();
    let model = load().unwrap();
    let cold = start.elapsed();
    let rank = |query: &str, titles: &[&str]| {
        indices(model::rank(
            &model,
            &RelatedRequest {
                query: query.into(),
                titles: titles.iter().map(|t| t.to_string()).collect(),
            },
        ))
    };
    let german = "Texterkennung für eingescannte Dokumente einrichten";
    let english = "recognize text in scanned documents";
    assert_eq!(
        rank(english, &[german, english, german, german, german, german]),
        [1, 0, 2, 3, 4]
    );
    assert_eq!(indices(model::rank(&model, &request())), [1]);
    assert!(
        rank(
            "mountain hiking trail",
            &[german, "Block suspicious IP addresses"]
        )
        .is_empty()
    );

    // Calibration examples on opposite sides of the cutoff (0.533 and 0.569).
    assert!(
        rank(
            "switch health insurance provider",
            &["Add optional shipping insurance"]
        )
        .is_empty()
    );
    assert_eq!(
        rank(
            "change hourly rate for external consultants",
            &["Stundenlohn für externe Berater anpassen"]
        ),
        [0]
    );

    let batch = RelatedRequest {
        query: english.into(),
        titles: vec![german.into(); 256],
    };
    let start = Instant::now();
    assert_eq!(indices(model::rank(&model, &batch)), [0, 1, 2, 3, 4]);
    println!(
        "Related model load {cold:?}, warm 256 titles {:?}",
        start.elapsed()
    );
}

#[test]
fn dashboard_ships_model_attribution_conversion_and_license_texts() {
    let notices = include_str!("../../../dashboard/src/assets/third-party/related.txt");
    let attribution = include_str!("../../resources/univo/ATTRIBUTION.md");
    assert!(attribution.contains("ee7c2cb71e6948246b2bf45ef47083d215d69f2a"));
    assert!(attribution.contains("b68f4122911bcffcd6e1f695f2d99cd6788972d8"));
    assert!(attribution.contains("Quantization"));
    for text in [
        attribution,
        include_str!("../../resources/univo/LICENSE"),
        include_str!("../../resources/model2vec-rs-0.6.1-MIT.txt"),
    ] {
        assert!(!text.is_empty() && notices.contains(text));
    }
}
