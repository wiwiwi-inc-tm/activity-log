pub(crate) mod file_book;
pub(crate) mod local_tabs;
mod run;
mod team_discovery;

use std::{collections::HashMap, fmt};

use chrono::{DateTime, FixedOffset, Utc};

use anyhow::{Context, Result};
use futures::{StreamExt, stream};
use reqwest::{StatusCode, Url};

use crate::{
    collect::web_link::{Unshown, web_link},
    diagnostics,
    model::{
        CollectOptions, FigmaActivity, FigmaEditor, FigmaEntry, FigmaRunStart, IdentityEvidence,
        IncompleteReason, Omissions, Source, Timestamp,
        figma::{FigmaComment, FigmaVersion},
    },
    provider::{
        figma::{
            FigmaConfig,
            api::{FigmaApi, HistoryEnd, StopReason, VersionHistory, VersionsError},
            scope::{FigmaFileKey, FigmaScope},
        },
        provider_context::ProviderContext,
        remote_api::SetupError,
        remote_error::{ApiError, RemoteFailure},
    },
};

use file_book::{DiscoveredFile, FileObservation, Observation};
pub(crate) use run::FigmaCollection;
use run::{ConnectionRun, TabSnapshot};

const FILE_CONCURRENCY: usize = 3;
const WEB_ORIGIN: &str = "https://www.figma.com";

#[derive(Debug)]
pub(crate) enum FigmaCollectError {
    NoIdentity,
    MissingFetchPlan,
    Setup(SetupError),
    FileRequest {
        file: FilePlace,
        failure: RemoteFailure,
    },
    RepeatedVersions {
        file: FilePlace,
    },
}

impl fmt::Display for FigmaCollectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoIdentity => f.write_str(
                "Figma did not say whose token this is. Activity Log cannot identify your versions or comments.",
            ),
            Self::MissingFetchPlan => f.write_str("The Figma collection is missing its fetch plan."),
            Self::Setup(error) => f.write_str(&error.reason(FigmaApi::SERVICE)),
            Self::FileRequest { file, .. } => write!(f, "Could not read {file}"),
            Self::RepeatedVersions { file } => {
                write!(f, "Figma repeated version history for {file}")
            }
        }
    }
}

impl std::error::Error for FigmaCollectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::FileRequest { failure, .. } => Some(failure),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub(crate) enum FilePlace {
    Pasted(usize),
    Discovered(FigmaFileKey),
}

impl fmt::Display for FilePlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pasted(position) => write!(f, "Figma file list item {position}"),
            Self::Discovered(key) => write!(f, "Discovered Figma file {}", key.as_str()),
        }
    }
}

pub(crate) async fn collect_figma(
    options: &CollectOptions,
    context: &ProviderContext,
) -> Result<(Vec<FigmaEntry>, Omissions)> {
    let IdentityEvidence::Verified(principal) = context.identity() else {
        return Err(FigmaCollectError::NoIdentity.into());
    };
    let fetches_recent_days = context
        .fetches_recent_days()
        .ok_or(FigmaCollectError::MissingFetchPlan)?;
    let config = context.config::<FigmaConfig>()?;
    let scope = FigmaScope::of(config)?;
    let api = FigmaApi::new(config).map_err(FigmaCollectError::Setup)?;
    let fallback = FigmaCollection::default();
    let state = context
        .collection_state::<FigmaCollection>()
        .unwrap_or(&fallback);
    let path = file_book::path(context, principal);
    let run = state.run(
        context.connection().map(|connection| &connection.id),
        path.as_deref(),
    );
    let tabs = state.tabs().await;
    collect_files(
        options,
        &api,
        scope,
        &principal.id,
        &run,
        tabs,
        fetches_recent_days,
    )
    .await
}

async fn collect_files(
    options: &CollectOptions,
    api: &FigmaApi,
    scope: FigmaScope,
    principal: &str,
    run: &ConnectionRun,
    tabs: &TabSnapshot,
    fetches_recent_days: bool,
) -> Result<(Vec<FigmaEntry>, Omissions)> {
    let FigmaScope {
        files,
        teams,
        duplicate_files,
        duplicate_teams,
    } = scope;
    let mut omissions = Omissions::default();
    if !teams.is_empty() {
        let latest_invalid = run
            .team_listing
            .get_or_try_init(|| {
                team_discovery::refresh(api, run, principal, &teams, fetches_recent_days)
            })
            .await?;
        if latest_invalid.is_some() {
            crate::collect::record_through(
                &mut omissions,
                options,
                *latest_invalid,
                IncompleteReason::Unreadable,
            );
        }
    }
    let pasted = files.iter().map(|(_, file)| file.clone()).collect();
    let configured_teams = teams.into_iter().map(|(_, team)| team).collect();
    let sightings = tabs.outcome.files_for(principal).cloned().collect();
    let seen_at = tabs.outcome.has_snapshot().then_some(tabs.seen_at);
    let from_book = run
        .book
        .begin_chunk(
            sightings,
            seen_at,
            pasted,
            configured_teams,
            options.start,
            Utc::now(),
        )
        .await?;
    let mut lost = !from_book.lost.is_empty();
    run.record_lost(from_book.lost);

    let files = files
        .into_iter()
        .map(|(position, key)| SelectedFile::Pasted { position, key })
        .chain(from_book.read.into_iter().map(SelectedFile::Discovered));
    // Keep the other requests polled during the identity probe and book writes.
    let mut reads = stream::iter(files.map(|file| async move {
        let result = collect_file(options, api, file.key(), principal).await;
        match (file, result) {
            (file, Ok(collected)) => Ok::<_, anyhow::Error>(Some((file, collected))),
            (file, Err(FileError::Request(error))) => {
                let same_account = run
                    .probe_account(api, principal, &error)
                    .await
                    .with_context(|| format!("Could not read {}", file.place()))?;
                let lost = same_account
                    || matches!(
                        error,
                        ApiError::Status {
                            status: StatusCode::NOT_FOUND,
                            ..
                        }
                    );
                match file {
                    SelectedFile::Discovered(file) if lost => {
                        let observed_at = Utc::now();
                        let key = file.key.clone();
                        run.book
                            .finish_chunk(
                                vec![FileObservation {
                                    file,
                                    outcome: Observation::Lost { observed_at },
                                }],
                                observed_at,
                            )
                            .await?;
                        run.record_lost([key]);
                        Ok(None)
                    }
                    file => Err(request_failure(file.place(), error).into()),
                }
            }
            (file, Err(FileError::RepeatedVersions)) => {
                Err(FigmaCollectError::RepeatedVersions { file: file.place() }.into())
            }
        }
    }))
    .buffered(FILE_CONCURRENCY);
    let mut observations = Vec::new();
    let mut entries = Vec::new();
    let mut unknown_editors = 0;
    let mut rejected_links = 0;
    let mut first_other_origin = None;
    let mut boundary_failures = 0;
    let mut first_boundary_failure = None;

    while let Some(result) = reads.next().await {
        let Some((selected, file)) = result? else {
            lost = true;
            continue;
        };
        if let SelectedFile::Discovered(selected) = selected {
            observations.push(FileObservation {
                file: selected,
                outcome: Observation::Read {
                    observed_at: file.observed_at,
                    contributed: !file.entries.is_empty(),
                },
            });
        }
        entries.extend(file.entries);
        unknown_editors += usize::from(file.unknown_editor);
        if let Some(failure) = file.boundary_failure {
            boundary_failures += 1;
            first_boundary_failure.get_or_insert(failure);
        }
        if let Some(rejection) = file.rejected_link {
            rejected_links += 1;
            if let Unshown::Elsewhere(origin) = rejection {
                first_other_origin.get_or_insert(origin);
            }
        }
    }
    // Only successful chunks can contribute entries to the day cache. Record these
    // contributions before returning the entries for that cache to write.
    run.book.finish_chunk(observations, Utc::now()).await?;
    let source = Source::Figma.as_ref();
    for (list, duplicates) in [("file", duplicate_files), ("team", duplicate_teams)] {
        if duplicates > 0 {
            diagnostics::warn(
                source,
                format!("The Figma {list} list contained duplicate items ({duplicates} ignored)"),
            );
        }
    }
    if unknown_editors > 0 {
        diagnostics::warn(
            source,
            format!("Figma returned unrecognized editor types ({unknown_editors} files affected)"),
        );
    }
    if let Some(failure) = first_boundary_failure {
        let cause = match failure {
            VersionsError::Request(error) => RemoteFailure {
                service: FigmaApi::SERVICE.into(),
                error,
            }
            .to_string(),
            VersionsError::Repeated => "Figma repeated a page of versions".to_owned(),
        };
        diagnostics::warn(
            source,
            format!(
                "Could not read older Figma versions to group autosaves into runs \
                 ({boundary_failures} files affected); their autosaves show one by one. \
                 The first failure: {cause}"
            ),
        );
    }
    if rejected_links > 0 {
        let mut message = format!(
            "Using default file links where Figma returned invalid links ({rejected_links} affected)."
        );
        if let Some(origin) = first_other_origin {
            message.push_str(&format!(
                " The first unexpected origin was {}.",
                origin.ascii_serialization()
            ));
        }
        diagnostics::warn(source, message);
    }
    if lost {
        omissions.record(options, IncompleteReason::AccessRestricted);
    }
    Ok((entries, omissions))
}

enum SelectedFile {
    Pasted { position: usize, key: FigmaFileKey },
    Discovered(DiscoveredFile),
}

impl SelectedFile {
    fn key(&self) -> &FigmaFileKey {
        match self {
            Self::Pasted { key, .. } => key,
            Self::Discovered(file) => &file.key,
        }
    }

    fn place(&self) -> FilePlace {
        match self {
            Self::Pasted { position, .. } => FilePlace::Pasted(*position),
            Self::Discovered(file) => FilePlace::Discovered(file.key.clone()),
        }
    }
}

fn request_failure(file: FilePlace, error: ApiError) -> FigmaCollectError {
    FigmaCollectError::FileRequest {
        file,
        failure: RemoteFailure {
            service: FigmaApi::SERVICE.into(),
            error,
        },
    }
}

enum FileError {
    Request(ApiError),
    RepeatedVersions,
}

impl From<ApiError> for FileError {
    fn from(error: ApiError) -> Self {
        Self::Request(error)
    }
}

struct CollectedFile {
    observed_at: chrono::DateTime<Utc>,
    entries: Vec<FigmaEntry>,
    unknown_editor: bool,
    rejected_link: Option<Unshown>,
    /// Older versions read only to place the principal's autosaves in runs could not be read;
    /// those autosaves keep no run start, and every entry is kept.
    boundary_failure: Option<VersionsError>,
}

async fn collect_file(
    options: &CollectOptions,
    api: &FigmaApi,
    key: &FigmaFileKey,
    principal: &str,
) -> Result<CollectedFile, FileError> {
    let meta = api.file_meta(key).await?;
    let versions = if meta.last_touched_at.utc() >= options.start {
        api.versions_since(key, options.start, |rows| {
            needs_older(rows, options.start, principal)
        })
        .await
        .map_err(|error| match error {
            VersionsError::Request(error) => FileError::Request(error),
            VersionsError::Repeated => FileError::RepeatedVersions,
        })?
    } else {
        VersionHistory {
            rows: Vec::new(),
            end: HistoryEnd::Stopped(StopReason::Enough),
        }
    };
    let boundary_failure = match &versions.end {
        HistoryEnd::Stopped(StopReason::Failed(error)) => Some(error.clone()),
        _ => None,
    };
    let comments = api.comments(key).await?;
    let editor = meta.editor_type.parse::<FigmaEditor>().ok();
    let (url, rejected_link) = file_link(key, meta.url.as_deref());
    let project = present(meta.folder_name.as_deref()).map(str::to_owned);
    let entry = |id, timestamp, activity, url: &Url| FigmaEntry {
        editor,
        project: project.clone(),
        ..FigmaEntry::new(
            id,
            timestamp,
            key.as_str(),
            &meta.name,
            url.as_str(),
            activity,
        )
    };

    let run_starts = run_starts(&versions);
    let mut entries: Vec<_> = versions
        .rows
        .into_iter()
        .filter(|row| row.user.id == principal && options.contains(row.created_at.utc()))
        .map(|version| {
            let id = format!("{}:version:{}", key.as_str(), version.id.as_str());
            let run_start = run_starts.get(version.id.as_str()).cloned().flatten();
            let (timestamp, activity) = version_activity(version, run_start);
            entry(id, timestamp, activity, &url)
        })
        .collect();
    let roots: HashMap<_, _> = comments
        .iter()
        .filter(|comment| present(comment.parent_id.as_deref()).is_none())
        .map(|comment| (comment.id.as_str(), comment))
        .collect();
    entries.extend(
        comments
            .iter()
            .filter(|row| row.user.id == principal && options.contains(row.created_at.utc()))
            .map(|comment| {
                let id = format!("{}:comment:{}", key.as_str(), comment.id);
                let (node, activity) = comment_activity(comment, &roots);
                let link = node.map(|node| comment_link(&url, node));
                entry(
                    id,
                    comment.created_at.clone(),
                    activity,
                    link.as_ref().unwrap_or(&url),
                )
            }),
    );
    entries.sort_by(|a, b| {
        a.timestamp
            .instant()
            .cmp(&b.timestamp.instant())
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(CollectedFile {
        observed_at: Utc::now(),
        entries,
        unknown_editor: editor.is_none(),
        rejected_link,
        boundary_failure,
    })
}

fn named(version: &FigmaVersion) -> bool {
    present(version.label.as_deref()).is_some()
}

/// Versions in the order they were saved (Figma orders them by creation); ids are numbers that
/// grow with time, so the number an id names orders versions saved in the same instant.
fn saved_order(version: &FigmaVersion) -> (DateTime<FixedOffset>, u64) {
    (version.created_at.instant(), version.id.number())
}

/// Whether one of the principal's own autosaves at or after `start`, which become entries, has no
/// named version before it among `rows`, so its run's start needs older pages. Other people's
/// autosaves ask for none; every author's named versions count as boundaries.
fn needs_older(rows: &[FigmaVersion], start: DateTime<Utc>, principal: &str) -> bool {
    let Some(oldest_autosave) = rows
        .iter()
        .filter(|row| !named(row) && row.user.id == principal && row.created_at.utc() >= start)
        .map(saved_order)
        .min()
    else {
        return false;
    };
    !rows
        .iter()
        .any(|row| named(row) && saved_order(row) < oldest_autosave)
}

/// For each autosave read, where its run starts: after the newest named version saved before it,
/// by anyone, or at the file's start once the walk reached it (`HistoryEnd::Reached`). A version
/// saved later does not change it, so a day cached before a later named version keeps a true
/// value, which a later autosave's run start then differs from. `None` where the pages read did
/// not reach that far: such an autosave joins no run.
fn run_starts(history: &VersionHistory) -> HashMap<String, Option<FigmaRunStart>> {
    let mut oldest_first: Vec<_> = history.rows.iter().collect();
    oldest_first.sort_by_key(|version| saved_order(version));
    let mut start = (history.end == HistoryEnd::Reached).then_some(FigmaRunStart::FileStart);
    let mut found = HashMap::new();
    for version in oldest_first {
        if named(version) {
            start = Some(FigmaRunStart::AfterVersion {
                version_id: version.id.as_str().to_owned(),
            });
        } else {
            found.insert(version.id.as_str().to_owned(), start.clone());
        }
    }
    found
}

fn version_activity(
    version: FigmaVersion,
    run_start: Option<FigmaRunStart>,
) -> (Timestamp, FigmaActivity) {
    let FigmaVersion {
        id,
        created_at,
        label,
        description,
        ..
    } = version;
    let activity = match label.filter(|label| present(Some(label)).is_some()) {
        Some(label) => FigmaActivity::VersionSaved {
            version_id: id.as_str().to_owned(),
            label,
            description: description.filter(|text| present(Some(text)).is_some()),
        },
        None => FigmaActivity::Edited {
            version_id: id.as_str().to_owned(),
            run_start,
        },
    };
    (created_at, activity)
}

/// A reply takes its thread's node and number from the root comment, when the answer holds it.
fn comment_activity<'a>(
    comment: &'a FigmaComment,
    roots: &HashMap<&str, &'a FigmaComment>,
) -> (Option<&'a str>, FigmaActivity) {
    let message = present(Some(&comment.message)).map(str::to_owned);
    if let Some(parent) = present(comment.parent_id.as_deref()) {
        let root = roots.get(parent);
        let node = root.and_then(|root| present(root.node_id()));
        (
            node,
            FigmaActivity::Replied {
                comment_id: comment.id.clone(),
                parent_id: parent.to_owned(),
                message,
                node_id: node.map(str::to_owned),
                thread_number: root.and_then(|root| root.order_id),
            },
        )
    } else {
        let node = present(comment.node_id());
        (
            node,
            FigmaActivity::Commented {
                comment_id: comment.id.clone(),
                message,
                node_id: node.map(str::to_owned),
                resolved: comment.resolved_at.is_some(),
                number: comment.order_id,
            },
        )
    }
}

fn present(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.trim().is_empty())
}

fn file_link(file: &FigmaFileKey, supplied: Option<&str>) -> (Url, Option<Unshown>) {
    let mut url = Url::parse(WEB_ORIGIN).expect("Figma's fixed web origin");
    let rejected = match supplied.map(|raw| web_link(raw, &url.origin())) {
        Some(Ok(link)) => {
            let mut url = Url::parse(link.as_str()).expect("validated Figma web URL");
            url.set_query(None);
            url.set_fragment(None);
            return (url, None);
        }
        Some(Err(reason)) => Some(reason),
        None => None,
    };
    url.path_segments_mut()
        .expect("Figma's web origin has a path")
        .extend(["file", file.as_str()]);
    (url, rejected)
}

fn comment_link(file_url: &Url, node: &str) -> Url {
    let mut url = file_url.clone();
    url.query_pairs_mut().append_pair("node-id", node);
    url
}

#[cfg(test)]
mod tests;
