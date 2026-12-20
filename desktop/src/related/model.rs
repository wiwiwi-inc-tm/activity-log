use activity_log_core::model::{BackendError, FindIntent, RelatedRequest, RelatedResponse};
use model2vec_rs::model::StaticModel;
use sha2::{Digest, Sha256};

pub(super) fn verified_model(
    tokenizer: &[u8],
    weights: &[u8],
    config: &[u8],
) -> Result<StaticModel, BackendError> {
    for (bytes, expected) in [
        (
            tokenizer,
            "88d69c30a2a4395cf169631e47f3c4fbb95d300650028d541ec531ed18eb0ff1",
        ),
        (
            weights,
            "73e3c5e5496b5ddf9070238139b701839d763a479ab8023ec25bc951f780b6fc",
        ),
        (
            config,
            "78f117ff0287650054a2a596313e72fe2e3dec4e4cc0d6348985a6e50cc19028",
        ),
    ] {
        if hex::encode(Sha256::digest(bytes)) != expected {
            return Err(BackendError::internal(
                "Related activity model failed verification",
            ));
        }
    }
    StaticModel::from_bytes(tokenizer, weights, config, Some(true))
        .map_err(|_| BackendError::internal("Related activity model could not be loaded"))
}

// Four linear scores fitted by examples/train_find.rs. The last column is the intercept.
// These are scores, not probabilities. Leave ambiguous requests with title search.
fn classify(model: &StaticModel, query: &str) -> Option<FindIntent> {
    const COEFFICIENTS: [[f32; 129]; 4] = include!("weights.in");
    let text = query
        .trim()
        .trim_end_matches(['?', '!', '.', ','])
        .to_lowercase();
    let embedding = model.encode_single(&text);
    let [overview, person, greeting, search] = COEFFICIENTS
        .map(|row| row[128] + embedding.iter().zip(row).map(|(x, w)| x * w).sum::<f32>());
    let words = text.split_whitespace().count();
    if words <= 3 && greeting >= 0.60 && greeting - search.max(overview).max(person) >= 0.10 {
        return Some(FindIntent::Greeting);
    }
    if words < 2 {
        return None;
    }
    let (intent, best, other) = if overview > person {
        (FindIntent::Overview, overview, person)
    } else {
        (FindIntent::Person, person, overview)
    };
    (best >= 0.52 && best - search.max(greeting).max(other) >= 0.10).then_some(intent)
}

pub(super) fn rank(model: &StaticModel, request: &RelatedRequest) -> RelatedResponse {
    if let Some(intent) = classify(model, &request.query) {
        return RelatedResponse::Intent { intent };
    }
    let query = model.encode_single(&request.query);
    // Encode one title at a time to keep this bounded batch on its blocking worker.
    let mut scores: Vec<_> = request
        .titles
        .iter()
        .enumerate()
        .filter_map(|(index, title)| {
            let vector = model.encode_single(title);
            let score: f32 = query.iter().zip(vector).map(|(a, b)| a * b).sum();
            (score >= 0.55).then_some((index, score))
        })
        .collect();
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    RelatedResponse::Matches {
        indices: scores
            .into_iter()
            .take(RelatedResponse::MAX_RESULTS)
            .map(|(index, _)| index)
            .collect(),
    }
}
