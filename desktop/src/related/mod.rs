//! Offline suggestions for the visible titles in one Find request. Only the model survives a call.

use std::sync::Arc;

use activity_log_core::model::{BackendError, BackendErrorKind, RelatedRequest, RelatedResponse};
use model2vec_rs::model::StaticModel;
use serde::Deserialize;
use tauri::{
    Runtime, State, WebviewWindow,
    ipc::{InvokeBody, Request},
};
use tokio::sync::Mutex;

use crate::deep_link::MAIN_WINDOW;

mod model;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct Related(Arc<Mutex<Option<StaticModel>>>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    request: RelatedRequest,
}

fn decode(body: &InvokeBody) -> Result<RelatedRequest, BackendError> {
    let invalid = || BackendError::invalid_request("Invalid related activity request");
    let InvokeBody::Json(body) = body else {
        return Err(invalid());
    };
    // Bound the array and strings before serde copies them out of Tauri's JSON.
    let request = body.get("request").ok_or_else(invalid)?;
    let titles = request
        .get("titles")
        .and_then(|v| v.as_array())
        .ok_or_else(invalid)?;
    let valid = |value: &serde_json::Value| {
        value.as_str().is_some_and(|text| {
            text.len() <= RelatedRequest::MAX_TEXT_BYTES && !text.trim().is_empty()
        })
    };
    if !(1..=RelatedRequest::MAX_TITLES).contains(&titles.len())
        || !request.get("query").is_some_and(valid)
        || !titles.iter().all(valid)
    {
        return Err(invalid());
    }
    Ok(Payload::deserialize(body).map_err(|_| invalid())?.request)
}

#[tauri::command]
pub(crate) async fn find_related<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Related>,
    request: Request<'_>,
) -> Result<RelatedResponse, BackendError> {
    if window.label() != MAIN_WINDOW {
        return Err(BackendError::invalid_request(
            "Use the main Activity Log window",
        ));
    }
    state.search(decode(request.body())?, model::load).await
}

impl Related {
    async fn search(
        &self,
        request: RelatedRequest,
        load: impl FnOnce() -> Result<StaticModel, BackendError> + Send + 'static,
    ) -> Result<RelatedResponse, BackendError> {
        // The worker owns the guard even if the caller times out and drops the future.
        let mut slot = self.0.clone().try_lock_owned().map_err(|_| {
            BackendError::new(
                BackendErrorKind::Busy,
                "A related activity search is running",
            )
        })?;
        tauri::async_runtime::spawn_blocking(move || {
            let model = match slot.as_ref() {
                Some(model) => model,
                None => slot.insert(load()?),
            };
            Ok(model::rank(model, &request))
        })
        .await
        .map_err(|_| BackendError::internal("Related activity search failed"))?
    }
}
