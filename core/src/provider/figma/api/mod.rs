//! The Figma REST calls used by the check and collector. Response shapes use Figma's
//! OpenAPI spec (`figma/rest-api-spec` v0.47.0) as their reference.

use chrono::{DateTime, Utc};
use reqwest::{
    Url,
    header::{HeaderName, LINK},
};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{
    config::FigmaConfig,
    scope::{FigmaFileKey, FigmaTeamId},
};
use crate::{
    model::{
        RemoteIdentity,
        figma::{
            FigmaComment, FigmaCommentsPage, FigmaFileMeta, FigmaFileMetaResponse, FigmaFolder,
            FigmaFolderFiles, FigmaFolderId, FigmaFolders, FigmaVersion, FigmaVersionsPage,
        },
    },
    provider::{
        http_client_builder,
        remote_api::{IdField, RemoteClient, Retry, SetupError, identity_from, paging::PageGuard},
        remote_error::ApiError,
    },
};

pub(crate) struct FigmaApi {
    remote: RemoteClient,
}

/// How many pages `versions_since` reads past `start` while its caller asks for older rows.
pub(crate) const EXTRA_VERSION_PAGES: usize = 3;

/// Every version read, newest first, also those older than the start that were on the pages read,
/// and how the walk ended.
pub(crate) struct VersionHistory {
    pub(crate) rows: Vec<FigmaVersion>,
    pub(crate) end: HistoryEnd,
}

/// How a walk of a file's versions ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HistoryEnd {
    /// Figma named no older page: the file's first version is among the rows.
    Reached,
    /// Older versions may exist that were not read.
    Stopped(StopReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StopReason {
    /// Past the start, the caller asked for no older rows.
    Enough,
    /// Past the start, `EXTRA_VERSION_PAGES` were read.
    Allowance,
    /// A page held no rows, so there is no cursor to go on with, whatever it said of a next page.
    EmptyPage,
    /// A page past the start could not be read; the rows before it are kept.
    Failed(VersionsError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VersionsError {
    Request(ApiError),
    Repeated,
}

pub(crate) enum FolderListingError {
    Request(ApiError),
    Paginated,
}

impl FigmaApi {
    pub(crate) const SERVICE: &str = "Figma";
    const ORIGIN: &str = "https://api.figma.com";

    pub(crate) fn new(config: &FigmaConfig) -> Result<Self, SetupError> {
        Self::with_base(Self::ORIGIN, config)
    }

    fn with_base(base: &str, config: &FigmaConfig) -> Result<Self, SetupError> {
        RemoteClient::new(
            base,
            HeaderName::from_static("x-figma-token"),
            &config.token,
            &config.token,
            http_client_builder(),
        )
        .map(|remote| Self { remote })
    }

    #[cfg(test)]
    pub(crate) fn at(base: &str, config: &FigmaConfig) -> Result<Self, SetupError> {
        Self::with_base(base, config)
    }

    fn file_endpoint(&self, file: &FigmaFileKey, operation: &str) -> Url {
        self.remote
            .endpoint(&["v1", "files", file.as_str(), operation])
    }

    pub(crate) async fn me(&self) -> Result<Option<RemoteIdentity>, ApiError> {
        let url = self.remote.endpoint(&["v1", "me"]);
        identity_from(
            self.remote.get_json(url).await,
            IdField::Text("id"),
            Some("handle"),
        )
    }

    pub(crate) async fn team_folders(
        &self,
        team: &FigmaTeamId,
    ) -> Result<Vec<FigmaFolder>, FolderListingError> {
        self.folders("teams", team.as_str()).await
    }

    pub(crate) async fn subfolders(
        &self,
        folder: &FigmaFolderId,
    ) -> Result<Vec<FigmaFolder>, FolderListingError> {
        self.folders("folders", folder.as_str()).await
    }

    async fn folders(&self, route: &str, id: &str) -> Result<Vec<FigmaFolder>, FolderListingError> {
        let url = self.remote.endpoint(&["v2", route, id, "folders"]);
        let response: FigmaFolders = self.complete_folder_listing(url).await?;
        Ok(response.folders)
    }

    pub(crate) async fn folder_files(
        &self,
        folder: &FigmaFolderId,
    ) -> Result<FigmaFolderFiles, FolderListingError> {
        let url = self
            .remote
            .endpoint(&["v2", "folders", folder.as_str(), "files"]);
        self.complete_folder_listing(url).await
    }

    async fn complete_folder_listing<T: DeserializeOwned>(
        &self,
        url: Url,
    ) -> Result<T, FolderListingError> {
        let (answer, headers): (Value, _) = self
            .remote
            .get_json_with_headers(url, Retry::OnceShort)
            .await
            .map_err(FolderListingError::Request)?;
        let continuation = |page: &Value| {
            [
                "cursor",
                "next_cursor",
                "next_page",
                "nextCursor",
                "nextPage",
            ]
            .into_iter()
            .any(|field| page.get(field).is_some_and(|value| !value.is_null()))
        };
        let next_header = ["x-next-page", "x-next-cursor"].into_iter().any(|name| {
            headers
                .get_all(name)
                .iter()
                .any(|value| !value.as_bytes().is_empty())
        });
        let next_link = headers.get_all(LINK).iter().any(|link| {
            link.to_str().is_ok_and(|link| {
                link.split(';').skip(1).any(|parameter| {
                    let relation = parameter.split(',').next().unwrap_or_default().trim();
                    relation.split_once('=').is_some_and(|(name, value)| {
                        name.trim().eq_ignore_ascii_case("rel")
                            && value
                                .trim()
                                .trim_matches('"')
                                .split_ascii_whitespace()
                                .any(|kind| kind.eq_ignore_ascii_case("next"))
                    })
                })
            })
        });
        if continuation(&answer) || continuation(&answer["pagination"]) || next_header || next_link
        {
            return Err(FolderListingError::Paginated);
        }
        serde_json::from_value(answer).map_err(|_| FolderListingError::Request(ApiError::Decode))
    }

    pub(crate) async fn file_meta(&self, file: &FigmaFileKey) -> Result<FigmaFileMeta, ApiError> {
        let response: FigmaFileMetaResponse = self
            .remote
            .get_json(self.file_endpoint(file, "meta"))
            .await?;
        Ok(response.file)
    }

    pub(crate) async fn comments(
        &self,
        file: &FigmaFileKey,
    ) -> Result<Vec<FigmaComment>, ApiError> {
        let response: FigmaCommentsPage = self
            .remote
            .get_json(self.file_endpoint(file, "comments"))
            .await?;
        Ok(response.comments)
    }

    /// Reads versions back to `start`, then on while `more` asks for older rows, at most
    /// `EXTRA_VERSION_PAGES` pages past the one that crossed `start`. A page up to the start
    /// that fails fails the walk; one past it ends the walk with what was read
    /// (`StopReason::Failed`), since only the caller's extra question needed it. The next-page URL
    /// is only a signal to continue.
    pub(crate) async fn versions_since(
        &self,
        file: &FigmaFileKey,
        start: DateTime<Utc>,
        more: impl Fn(&[FigmaVersion]) -> bool,
    ) -> Result<VersionHistory, VersionsError> {
        let mut guard = PageGuard::new();
        let mut before = None;
        let mut rows = Vec::new();
        let mut extra = None;
        loop {
            let stopped = |rows, reason| VersionHistory {
                rows,
                end: HistoryEnd::Stopped(reason),
            };
            let page = match self
                .next_version_page(file, &mut guard, before.as_deref())
                .await
            {
                Ok(page) => page,
                Err(error) if extra.is_some() => {
                    return Ok(stopped(rows, StopReason::Failed(error)));
                }
                Err(error) => return Err(error),
            };
            let reached = page.pagination.next_page.is_none();
            let Some(oldest) = page
                .versions
                .iter()
                .rev()
                .min_by_key(|row| row.created_at.utc())
            else {
                let end = if reached {
                    HistoryEnd::Reached
                } else {
                    HistoryEnd::Stopped(StopReason::EmptyPage)
                };
                return Ok(VersionHistory { rows, end });
            };
            let crossed = oldest.created_at.utc() < start;
            before = Some(oldest.id.as_str().to_owned());
            let new_rows = guard
                .new_rows(page.versions, |row| row.id.as_str().to_owned())
                .map_err(|_| VersionsError::Repeated);
            match new_rows {
                Ok(new_rows) => rows.extend(new_rows),
                Err(error) if extra.is_some() => {
                    return Ok(stopped(rows, StopReason::Failed(error)));
                }
                Err(error) => return Err(error),
            }
            if reached {
                return Ok(VersionHistory {
                    rows,
                    end: HistoryEnd::Reached,
                });
            }
            if crossed || extra.is_some() {
                let read = extra.unwrap_or(0);
                if !more(&rows) {
                    return Ok(stopped(rows, StopReason::Enough));
                }
                if read == EXTRA_VERSION_PAGES {
                    return Ok(stopped(rows, StopReason::Allowance));
                }
                extra = Some(read + 1);
            }
        }
    }

    async fn next_version_page(
        &self,
        file: &FigmaFileKey,
        guard: &mut PageGuard<Option<String>, String>,
        before: Option<&str>,
    ) -> Result<FigmaVersionsPage, VersionsError> {
        guard
            .begin(before.map(str::to_owned))
            .map_err(|_| VersionsError::Repeated)?;
        self.version_page(file, before)
            .await
            .map_err(VersionsError::Request)
    }

    async fn version_page(
        &self,
        file: &FigmaFileKey,
        before: Option<&str>,
    ) -> Result<FigmaVersionsPage, ApiError> {
        let mut url = self.file_endpoint(file, "versions");
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("page_size", "50");
            if let Some(before) = before {
                query.append_pair("before", before);
            }
        }
        self.remote.get_json(url).await
    }
}

#[cfg(test)]
mod tests;
