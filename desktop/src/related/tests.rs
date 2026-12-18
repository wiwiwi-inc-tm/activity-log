use std::time::{Duration, Instant};

use activity_log_core::model::BackendErrorKind;
use serde_json::json;
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};
use tokio::sync::oneshot;

use super::*;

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
        json!({"query":"a", "titles":[]}),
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
    let app = mock_builder()
        .manage(Related::default())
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
        call(&main, json!({"request":request()})).unwrap(),
        json!({"indices":[1]})
    );
}

#[tokio::test]
async fn a_cancelled_waiter_cannot_free_the_worker_or_cache_a_failed_load() {
    let service = Related::default();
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
    let busy = tokio::time::timeout(
        Duration::from_secs(1),
        service.search(request(), model::load),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(busy.kind, BackendErrorKind::Busy);
    release.send(()).unwrap();
    assert!(service.0.lock().await.is_none());
    let error = service
        .search(request(), || {
            model::verified_model(b"private-value", &[], &[])
        })
        .await
        .unwrap_err();
    assert_eq!(error.kind, BackendErrorKind::Internal);
    assert!(!error.message.contains("private-value"));
    assert_eq!(
        service
            .search(request(), model::load)
            .await
            .unwrap()
            .indices,
        [1]
    );
    let cached = service
        .search(request(), || panic!("successful load was not cached"))
        .await
        .unwrap();
    assert_eq!(cached.indices, [1]);
}

#[test]
fn embedded_model_ranks_in_both_languages_keeps_ties_and_can_return_nothing() {
    let start = Instant::now();
    let model = model::load().unwrap();
    let cold = start.elapsed();
    let rank = |query: &str, titles: &[&str]| {
        model::rank(
            &model,
            &RelatedRequest {
                query: query.into(),
                titles: titles.iter().map(|t| t.to_string()).collect(),
            },
        )
        .indices
    };
    let german = "Texterkennung für eingescannte Dokumente einrichten";
    let english = "recognize text in scanned documents";
    assert_eq!(
        rank(english, &[german, english, german, german, german, german]),
        [1, 0, 2, 3, 4]
    );
    assert_eq!(model::rank(&model, &request()).indices, [1]);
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
    assert_eq!(model::rank(&model, &batch).indices, [0, 1, 2, 3, 4]);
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
