//! An explicit download is the only network path. The file is the three pinned
//! resources concatenated in loader order, with no executable or archive format.
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use activity_log_core::model::BackendError;
use model2vec_rs::model::StaticModel;
use reqwest::{Client, StatusCode, Url, redirect::Policy};
use tempfile::NamedTempFile;

use super::model;

#[cfg(test)]
mod tests;

const SOURCE: &str = "https://huggingface.co/univo-models/static-similarity-mrl-multilingual-int8-128/resolve/ee7c2cb71e6948246b2bf45ef47083d215d69f2a";
const TOKENIZER: usize = 1_715_270;
const WEIGHTS: usize = 13_552_600;
const CONFIG: usize = 79;
const TOTAL: usize = TOKENIZER + WEIGHTS + CONFIG;

fn download_error() -> BackendError {
    BackendError::internal(
        "Could not download the model from Hugging Face. Check your connection and try again.",
    )
}

fn file_error() -> BackendError {
    BackendError::internal(
        "Could not access the model file. Check free space and folder permissions.",
    )
}

fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some("huggingface.co" | "us.aws.cdn.hf.co" | "cas-bridge.xethub.hf.co")
        )
}

async fn fetch() -> Result<Vec<u8>, BackendError> {
    let client = Client::builder()
        .https_only(true)
        .referer(false)
        .connect_timeout(Duration::from_secs(10))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() <= 3 && allowed(attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|_| download_error())?;
    let mut bytes = Vec::with_capacity(TOTAL);
    for (name, size) in [
        ("tokenizer.json", TOKENIZER),
        ("model.safetensors", WEIGHTS),
        ("config.json", CONFIG),
    ] {
        let mut response = client
            .get(format!("{SOURCE}/{name}"))
            .send()
            .await
            .map_err(|_| download_error())?;
        if response.status() != StatusCode::OK {
            return Err(BackendError::internal(format!(
                "Model server returned HTTP {}",
                response.status().as_u16()
            )));
        }
        let wrong_size = || BackendError::internal("The model download has an unexpected size.");
        if response.content_length().is_some_and(|n| n != size as u64) {
            return Err(wrong_size());
        }
        let end = bytes.len() + size;
        while let Some(chunk) = response.chunk().await.map_err(|_| download_error())? {
            if chunk.len() > end - bytes.len() {
                return Err(wrong_size());
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() != end {
            return Err(wrong_size());
        }
    }
    Ok(bytes)
}

fn verify(bytes: &[u8]) -> Result<StaticModel, BackendError> {
    if bytes.len() != TOTAL {
        return Err(file_error());
    }
    let (tokenizer, rest) = bytes.split_at(TOKENIZER);
    let (weights, config) = rest.split_at(WEIGHTS);
    model::verified_model(tokenizer, weights, config)
}

fn stage(path: &Path, bytes: &[u8]) -> Result<(NamedTempFile, StaticModel), BackendError> {
    let model = verify(bytes)?;
    let dir = path.parent().ok_or_else(file_error)?;
    fs::create_dir_all(dir).map_err(|_| file_error())?;
    let mut file = NamedTempFile::new_in(dir).map_err(|_| file_error())?;
    file.write_all(bytes).map_err(|_| file_error())?;
    file.as_file().sync_all().map_err(|_| file_error())?;
    Ok((file, model))
}

pub(super) async fn download(path: PathBuf) -> Result<StaticModel, BackendError> {
    let bytes = tokio::time::timeout(Duration::from_secs(300), fetch())
        .await
        .map_err(|_| BackendError::internal("The model download timed out."))??;
    // Keep the rename in the waiting future. A cancelled download cannot activate
    // the file when its blocking worker eventually returns.
    let target = path.clone();
    let (file, model) = tokio::task::spawn_blocking(move || stage(&target, &bytes))
        .await
        .map_err(|_| file_error())??;
    file.persist(path).map_err(|_| file_error())?;
    Ok(model)
}

pub(super) fn installed(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
}

pub(super) fn load(path: &Path) -> Result<StaticModel, BackendError> {
    if !installed(path) {
        return Err(file_error());
    }
    let file = File::open(path).map_err(|_| file_error())?;
    let mut bytes = Vec::with_capacity(TOTAL + 1);
    file.take(TOTAL as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| file_error())?;
    verify(&bytes)
}

pub(super) fn remove(path: &Path) -> Result<(), BackendError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(file_error()),
    }
}
