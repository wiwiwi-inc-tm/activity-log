//! Offline suggestions for the visible titles in one Find request. Only the model survives a call.

use std::{path::PathBuf, sync::Arc};

use activity_log_core::model::{BackendError, BackendErrorKind, RelatedRequest, RelatedResponse};
use model2vec_rs::model::StaticModel;
use serde::Deserialize;
use tauri::{
    Runtime, State, WebviewWindow,
    ipc::{InvokeBody, Request},
};
use tokio::sync::Mutex;

use crate::deep_link::MAIN_WINDOW;

mod install;
mod model;
#[cfg(test)]
mod tests;

pub(crate) struct Related {
    path: Option<PathBuf>,
    model: Arc<Mutex<Option<StaticModel>>>,
}

fn main_window<R: Runtime>(window: &WebviewWindow<R>) -> Result<(), BackendError> {
    if window.label() != MAIN_WINDOW {
        return Err(BackendError::invalid_request(
            "Use the main Activity Log window",
        ));
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn smart_suggestions_enabled<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Related>,
) -> Result<bool, BackendError> {
    main_window(&window)?;
    let path = state.path()?;
    // A reloaded dashboard must see the outcome of an installation already underway.
    let _guard = state.model.lock().await;
    Ok(install::installed(&path))
}

#[tauri::command]
pub(crate) async fn set_smart_suggestions<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, Related>,
    request: bool,
) -> Result<bool, BackendError> {
    main_window(&window)?;
    let path = state.path()?;
    let mut slot = state.model.lock().await;
    if request {
        if !install::installed(&path) {
            *slot = Some(install::download(path).await?);
        }
    } else {
        *slot = None;
        install::remove(&path)?;
    }
    Ok(request)
}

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
    if titles.len() > RelatedRequest::MAX_TITLES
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
    main_window(&window)?;
    let path = state.path()?;
    state
        .search(decode(request.body())?, move || install::load(&path))
        .await
}

impl Related {
    pub(crate) fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            model: Arc::default(),
        }
    }

    fn path(&self) -> Result<PathBuf, BackendError> {
        self.path.clone().ok_or_else(|| {
            BackendError::new(
                BackendErrorKind::NoLocation,
                "No local folder for smart suggestions",
            )
        })
    }

    async fn search(
        &self,
        request: RelatedRequest,
        load: impl FnOnce() -> Result<StaticModel, BackendError> + Send + 'static,
    ) -> Result<RelatedResponse, BackendError> {
        // The worker owns the guard even if the caller times out and drops the future.
        let mut slot = self.model.clone().try_lock_owned().map_err(|_| {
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
