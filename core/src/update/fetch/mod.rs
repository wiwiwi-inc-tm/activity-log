//! Bounded requests to GitHub Releases and its asset hosts.

use std::{error::Error, fmt, time::Duration};

use reqwest::{Client, Response, StatusCode, Url, redirect::Policy};
use semver::Version;
use serde_json::Value;

use crate::{diagnostics, model::UpdateFailure, provider::remote_error::ApiError};

use super::{asset_prefix, manifest_url};

#[cfg(test)]
mod tests;

const MANIFEST_CAP: usize = 64 * 1024;
const ASSET_CAP: usize = 256 * 1024 * 1024;
const REDIRECT_CAP: usize = 5;

#[derive(Debug)]
pub struct Manifest {
    pub raw: Value,
    pub version: Version,
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, UpdateFailure> {
        if bytes.len() > MANIFEST_CAP {
            return Err(UpdateFailure::TooLarge);
        }
        let raw: Value = serde_json::from_slice(bytes).map_err(|_| UpdateFailure::BadManifest)?;
        let version = raw
            .get("version")
            .and_then(Value::as_str)
            .and_then(|value| Version::parse(value).ok())
            .ok_or(UpdateFailure::BadManifest)?;
        if !raw.get("platforms").is_some_and(Value::is_object)
            || raw.get("url").is_some()
            || raw.get("signature").is_some()
        {
            return Err(UpdateFailure::BadManifest);
        }
        Ok(Self { raw, version })
    }

    /// Check the exact keyed entry before giving the static manifest to the installer.
    pub fn require_target(&self, target: &str) -> Result<(), UpdateFailure> {
        let asset = self.raw["platforms"]
            .get(target)
            .ok_or(UpdateFailure::MissingAsset)?;
        let url = asset
            .get("url")
            .and_then(Value::as_str)
            .ok_or(UpdateFailure::BadManifest)?;
        asset
            .get("signature")
            .and_then(Value::as_str)
            .filter(|signature| !signature.is_empty())
            .ok_or(UpdateFailure::BadManifest)?;
        validate_asset_url(url, &self.version)
    }
}

pub async fn fetch_manifest() -> Result<Manifest, UpdateFailure> {
    let response = request(&client()?, manifest_url(), Resource::Manifest).await?;
    let bytes = read_capped(response, MANIFEST_CAP, |_, _| {}).await?;
    Manifest::parse(&bytes)
}

pub async fn download(
    url: &Url,
    version: &Version,
    on_progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, UpdateFailure> {
    validate_asset_url(url.as_str(), version)?;
    let response = request(&client()?, url.clone(), Resource::Asset).await?;
    read_capped(response, ASSET_CAP, on_progress).await
}

fn validate_asset_url(raw: &str, version: &Version) -> Result<(), UpdateFailure> {
    let name = raw
        .strip_prefix(&asset_prefix(version))
        .ok_or(UpdateFailure::UnexpectedLocation)?;
    if name.is_empty()
        || name.contains(['/', '\\', '?', '#'])
        || name
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte == b' ')
    {
        return Err(UpdateFailure::UnexpectedLocation);
    }
    let decoded = urlencoding::decode(name).map_err(|_| UpdateFailure::UnexpectedLocation)?;
    if decoded == "."
        || decoded.contains("..")
        || decoded.contains(['/', '\\'])
        || decoded.bytes().any(|byte| byte.is_ascii_control())
    {
        return Err(UpdateFailure::UnexpectedLocation);
    }
    Ok(())
}

fn client() -> Result<Client, UpdateFailure> {
    Client::builder()
        .user_agent(concat!("activity-log/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .referer(false)
        .redirect(redirect_policy())
        .build()
        .map_err(|_| UpdateFailure::Failed)
}

fn redirect_policy() -> Policy {
    Policy::custom(|attempt| {
        if redirect_allowed(attempt.url(), attempt.previous().len()) {
            attempt.follow()
        } else {
            attempt.error(UnexpectedRedirect)
        }
    })
}

fn redirect_allowed(url: &Url, hop: usize) -> bool {
    hop <= REDIRECT_CAP
        && url.scheme() == "https"
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
            )
        )
        && url.username().is_empty()
        && url.password().is_none()
}

#[derive(Debug)]
struct UnexpectedRedirect;

impl fmt::Display for UnexpectedRedirect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Unexpected update redirect")
    }
}

impl Error for UnexpectedRedirect {}

#[derive(Clone, Copy)]
enum Resource {
    Manifest,
    Asset,
}

async fn request(client: &Client, url: Url, resource: Resource) -> Result<Response, UpdateFailure> {
    let response = client.get(url).send().await.map_err(transport_failure)?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let name = match resource {
        Resource::Manifest => "manifest",
        Resource::Asset => "asset",
    };
    diagnostics::info("updater", format!("GitHub update {name} answered {status}"));
    let error = ApiError::status_without_body(status, response.headers(), chrono::Utc::now());
    if error.is_busy() {
        Err(UpdateFailure::Busy)
    } else {
        Err(match (status, resource) {
            (StatusCode::NOT_FOUND, Resource::Manifest) => UpdateFailure::NoRelease,
            (StatusCode::NOT_FOUND, Resource::Asset) => UpdateFailure::MissingAsset,
            _ => UpdateFailure::Failed,
        })
    }
}

fn transport_failure(error: reqwest::Error) -> UpdateFailure {
    let mut source = error.source();
    while let Some(cause) = source {
        if cause.is::<UnexpectedRedirect>() {
            return UpdateFailure::UnexpectedLocation;
        }
        source = cause.source();
    }
    match ApiError::from_transport(&error) {
        ApiError::Timeout => UpdateFailure::TimedOut,
        ApiError::Unreachable if error.is_connect() => UpdateFailure::Offline,
        _ => UpdateFailure::Failed,
    }
}

async fn read_capped(
    mut response: Response,
    cap: usize,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, UpdateFailure> {
    let total = response.content_length();
    if total.is_some_and(|total| total > cap as u64) {
        return Err(UpdateFailure::TooLarge);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(transport_failure)? {
        if chunk.len() > cap - bytes.len() {
            return Err(UpdateFailure::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
        on_progress(bytes.len() as u64, total);
    }
    Ok(bytes)
}
