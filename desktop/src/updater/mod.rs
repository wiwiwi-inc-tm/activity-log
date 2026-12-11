use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use activity_log_core::{
    diagnostics,
    ipc::UPDATE_EVENT,
    model::{
        BackendError, InstallUpdateAnswer, InstallUpdateOutcome, InstallUpdateRequest, Timestamp,
        UpdateDelivery, UpdateFailure, UpdateInfo, UpdateOffer, UpdateState, UpdatesOff,
    },
    profile::{self, Profile},
    update::{self, Bundle, Manifest, UpdateCommandError},
};
use chrono::Utc;
use futures::future::BoxFuture;
use semver::Version;
use tauri::{AppHandle, Emitter, Manager, Runtime, State, utils::config::BundleType};
use tauri_plugin_updater::Update;
use tokio::{
    sync::{oneshot, watch},
    time::Instant,
};

use crate::deep_link::MAIN_WINDOW;

mod confirm;
mod install;

#[cfg(test)]
mod tests;

use confirm::{Confirm, NativeConfirm};
use install::{Install, InstallError, NativeInstall};

const FIRST_CHECK: Duration = Duration::from_secs(5);
const CHECK_POLL: Duration = Duration::from_secs(60 * 60);
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

enum Offer {
    InPlace {
        version: Version,
        update: Box<Update>,
    },
    SystemPackage {
        version: Version,
        update: Box<Update>,
    },
    ReleasePage {
        version: Version,
    },
}

impl Offer {
    fn version(&self) -> &Version {
        match self {
            Self::InPlace { version, .. }
            | Self::SystemPackage { version, .. }
            | Self::ReleasePage { version } => version,
        }
    }

    fn info(&self) -> UpdateOffer {
        let version = self.version();
        UpdateOffer {
            version: version.to_string(),
            release_page: update::release_page(version),
            delivery: match self {
                Self::InPlace { .. } => UpdateDelivery::InPlace,
                Self::SystemPackage { .. } => UpdateDelivery::SystemPackage,
                Self::ReleasePage { .. } => UpdateDelivery::ReleasePage,
            },
        }
    }

    fn update(&self) -> Result<&Update, UpdateCommandError> {
        match self {
            Self::InPlace { update, .. } | Self::SystemPackage { update, .. } => Ok(update),
            Self::ReleasePage { .. } => Err(UpdateCommandError::NotInstallable),
        }
    }
}

type CheckResult = watch::Sender<Option<UpdateInfo>>;

enum Phase {
    Off(UpdatesOff),
    // The enabled app waits a few seconds before sending its first request.
    Ready,
    Checking {
        offer: Option<Arc<Offer>>,
        result: CheckResult,
    },
    UpToDate,
    Available(Arc<Offer>),
    CheckFailed {
        failure: UpdateFailure,
        offer: Option<Arc<Offer>>,
    },
    Confirming(Arc<Offer>),
    Downloading {
        offer: Arc<Offer>,
        received: u64,
        total: Option<u64>,
    },
    Installing(Arc<Offer>),
    InstallFailed {
        failure: UpdateFailure,
        offer: Arc<Offer>,
    },
}

impl Phase {
    fn offer_for_check(&self) -> Option<Arc<Offer>> {
        match self {
            Self::Available(offer) | Self::InstallFailed { offer, .. } => Some(offer.clone()),
            Self::CheckFailed { offer, .. } => offer.clone(),
            _ => None,
        }
    }

    fn offer_for_install(&self, version: &str) -> Result<Arc<Offer>, UpdateCommandError> {
        let offer = match self {
            Self::Off(_) => return Err(UpdateCommandError::NotInstallable),
            Self::Checking { .. }
            | Self::Confirming(_)
            | Self::Downloading { .. }
            | Self::Installing(_) => return Err(UpdateCommandError::Busy),
            phase => phase
                .offer_for_check()
                .ok_or(UpdateCommandError::NotOffered)?,
        };
        offer.update()?;
        if offer.version().to_string() != version {
            return Err(UpdateCommandError::NotOffered);
        }
        Ok(offer)
    }
}

struct Snapshot {
    revision: u64,
    phase: Phase,
    last_check: Option<Timestamp>,
}

impl Snapshot {
    fn info(&self, installed: &Version) -> UpdateInfo {
        let checked_at = || self.last_check.clone().expect("a check has finished");
        let state = match &self.phase {
            Phase::Off(reason) => UpdateState::Off { reason: *reason },
            Phase::Ready => UpdateState::Checking { offer: None },
            Phase::Checking { offer, .. } => UpdateState::Checking {
                offer: offer.as_deref().map(Offer::info),
            },
            Phase::UpToDate => UpdateState::UpToDate {
                checked_at: checked_at(),
            },
            Phase::Available(offer) => UpdateState::Available {
                offer: offer.info(),
                checked_at: checked_at(),
            },
            Phase::CheckFailed { failure, offer } => UpdateState::CheckFailed {
                failure: *failure,
                offer: offer.as_deref().map(Offer::info),
                at: checked_at(),
            },
            Phase::Confirming(offer) => UpdateState::Confirming {
                offer: offer.info(),
            },
            Phase::Downloading {
                offer,
                received,
                total,
            } => UpdateState::Downloading {
                offer: offer.info(),
                received_bytes: *received,
                total_bytes: *total,
            },
            Phase::Installing(offer) => UpdateState::Installing {
                offer: offer.info(),
            },
            Phase::InstallFailed { failure, offer } => UpdateState::InstallFailed {
                failure: *failure,
                offer: offer.info(),
            },
        };
        UpdateInfo {
            installed: installed.to_string(),
            revision: self.revision,
            state,
        }
    }

    fn change(&mut self, phase: Phase, installed: &Version) -> UpdateInfo {
        self.phase = phase;
        self.revision += 1;
        self.info(installed)
    }
}

type Progress<'a> = dyn FnMut(u64, Option<u64>) + Send + 'a;

trait ReleaseSource: Send + Sync {
    fn manifest(&self) -> BoxFuture<'_, Result<Manifest, UpdateFailure>>;
    fn download<'a>(
        &'a self,
        update: &'a Update,
        version: &'a Version,
        progress: &'a mut Progress<'_>,
    ) -> BoxFuture<'a, Result<Vec<u8>, UpdateFailure>>;
}

struct GitHubReleases;

impl ReleaseSource for GitHubReleases {
    fn manifest(&self) -> BoxFuture<'_, Result<Manifest, UpdateFailure>> {
        Box::pin(update::fetch_manifest())
    }

    fn download<'a>(
        &'a self,
        update: &'a Update,
        version: &'a Version,
        progress: &'a mut Progress<'_>,
    ) -> BoxFuture<'a, Result<Vec<u8>, UpdateFailure>> {
        Box::pin(update::download(&update.download_url, version, progress))
    }
}

struct Services<R: Runtime> {
    source: Box<dyn ReleaseSource>,
    confirm: Box<dyn Confirm<R>>,
    install: Box<dyn Install>,
}

struct Channel {
    bundle: Bundle,
    delivery: UpdateDelivery,
}

pub(crate) struct Updates<R: Runtime> {
    installed: Version,
    channel: Result<Channel, UpdatesOff>,
    services: Services<R>,
    snapshot: Mutex<Snapshot>,
}

impl<R: Runtime> Updates<R> {
    fn new(
        app: &AppHandle<R>,
        profile: Profile,
        bundle: Option<Bundle>,
        path: Option<PathBuf>,
        services: Services<R>,
    ) -> Arc<Self> {
        let channel =
            update::install_location(path.as_deref(), bundle, profile).map(|delivery| Channel {
                bundle: bundle.expect("enabled for a supported bundle"),
                delivery,
            });
        let phase = match channel {
            Ok(_) => Phase::Ready,
            Err(reason) => Phase::Off(reason),
        };
        Arc::new(Self {
            installed: app.package_info().version.clone(),
            channel,
            services,
            snapshot: Mutex::new(Snapshot {
                revision: 0,
                phase,
                last_check: None,
            }),
        })
    }

    fn info(&self) -> UpdateInfo {
        self.snapshot.lock().unwrap().info(&self.installed)
    }

    fn publish(&self, app: &AppHandle<R>, phase: Phase) -> UpdateInfo {
        let info = self.snapshot.lock().unwrap().change(phase, &self.installed);
        emit(app, &info);
        info
    }

    async fn schedule(self: Arc<Self>, app: AppHandle<R>, first: Instant) {
        if self.channel.is_err() {
            return;
        }
        tokio::time::sleep_until(first).await;
        self.check(&app).await;
        loop {
            tokio::time::sleep(CHECK_POLL).await;
            let due = self
                .snapshot
                .lock()
                .unwrap()
                .last_check
                .as_ref()
                .is_none_or(|last| {
                    (Utc::now() - last.utc())
                        .to_std()
                        .is_ok_and(|age| age >= CHECK_INTERVAL)
                });
            if due {
                self.check(&app).await;
            }
        }
    }

    async fn check(self: &Arc<Self>, app: &AppHandle<R>) -> UpdateInfo {
        let mut result = {
            let mut snapshot = self.snapshot.lock().unwrap();
            match &snapshot.phase {
                Phase::Off(_)
                | Phase::Confirming(_)
                | Phase::Downloading { .. }
                | Phase::Installing(_) => {
                    return snapshot.info(&self.installed);
                }
                Phase::Checking { result, .. } => result.subscribe(),
                phase => {
                    let offer = phase.offer_for_check();
                    let (result, listener) = watch::channel(None);
                    let checking = snapshot.change(
                        Phase::Checking {
                            offer: offer.clone(),
                            result: result.clone(),
                        },
                        &self.installed,
                    );
                    drop(snapshot);
                    emit(app, &checking);
                    let (this, app) = (self.clone(), app.clone());
                    tokio::spawn(async move {
                        let outcome = this.find_offer(&app).await;
                        let phase = match outcome {
                            Ok(Some(found)) => {
                                diagnostics::warn(
                                    "updater",
                                    format!("Update {} is available", found.version()),
                                );
                                Phase::Available(Arc::new(found))
                            }
                            Ok(None) => {
                                diagnostics::warn(
                                    "updater",
                                    format!("Activity Log {} is up to date", this.installed),
                                );
                                Phase::UpToDate
                            }
                            Err(failure) => {
                                diagnostics::warn(
                                    "updater",
                                    format!("Update check failed: {failure:?}"),
                                );
                                Phase::CheckFailed { failure, offer }
                            }
                        };
                        let info = {
                            let mut snapshot = this.snapshot.lock().unwrap();
                            snapshot.last_check = Some(Utc::now().into());
                            snapshot.change(phase, &this.installed)
                        };
                        emit(&app, &info);
                        result.send_replace(Some(info));
                    });
                    listener
                }
            }
        };
        result
            .wait_for(Option::is_some)
            .await
            .expect("the check sends an answer")
            .clone()
            .expect("the check has settled")
    }

    async fn find_offer(&self, app: &AppHandle<R>) -> Result<Option<Offer>, UpdateFailure> {
        let channel = self.channel.as_ref().expect("only enabled updaters check");
        let manifest = self.services.source.manifest().await?;
        let Some(version) = update::offer_for(&self.installed, &manifest) else {
            return Ok(None);
        };
        if channel.delivery == UpdateDelivery::ReleasePage {
            return Ok(Some(Offer::ReleasePage { version }));
        }
        let pubkey = app
            .config()
            .plugins
            .0
            .get("updater")
            .and_then(|config| config["pubkey"].as_str())
            .ok_or(UpdateFailure::Failed)?;
        let key = update::key_id(pubkey).map_err(|_| UpdateFailure::Failed)?;
        let base = tauri_plugin_updater::target().ok_or(UpdateFailure::Failed)?;
        let (os, arch) = base.split_once('-').ok_or(UpdateFailure::Failed)?;
        let target = update::target(os, arch, channel.bundle, key);
        manifest.require_target(&target)?;
        let updater = install::builder(app, target).map_err(|_| UpdateFailure::Failed)?;
        let update = updater
            .restore_update(manifest.raw)
            .map_err(|error| match error {
                tauri_plugin_updater::Error::TargetNotFound(_) => UpdateFailure::MissingAsset,
                _ => UpdateFailure::BadManifest,
            })?;
        Ok(update.map(|update| match channel.delivery {
            UpdateDelivery::InPlace => Offer::InPlace {
                version,
                update: Box::new(update),
            },
            UpdateDelivery::SystemPackage => Offer::SystemPackage {
                version,
                update: Box::new(update),
            },
            UpdateDelivery::ReleasePage => unreachable!("release-page offers have no payload"),
        }))
    }

    async fn install(
        self: &Arc<Self>,
        app: &AppHandle<R>,
        version: &str,
    ) -> Result<InstallUpdateAnswer, UpdateCommandError> {
        let (offer, info) = {
            let mut snapshot = self.snapshot.lock().unwrap();
            let offer = snapshot.phase.offer_for_install(version)?;
            let info = snapshot.change(Phase::Confirming(offer.clone()), &self.installed);
            (offer, info)
        };
        emit(app, &info);

        let (answer, listener) = oneshot::channel();
        let (this, app) = (self.clone(), app.clone());
        tokio::spawn(async move {
            if !this.services.confirm.ask(&app, &offer.info()).await {
                let info = this.publish(&app, Phase::Available(offer));
                let _ = answer.send(InstallUpdateAnswer {
                    outcome: InstallUpdateOutcome::Cancelled,
                    info,
                });
                return;
            }

            let info = this.publish(
                &app,
                Phase::Downloading {
                    offer: offer.clone(),
                    received: 0,
                    total: None,
                },
            );
            let _ = answer.send(InstallUpdateAnswer {
                outcome: InstallUpdateOutcome::Started,
                info,
            });
            this.apply(&app, offer).await;
        });
        Ok(listener.await.expect("the confirmation sends an answer"))
    }

    async fn apply(self: &Arc<Self>, app: &AppHandle<R>, offer: Arc<Offer>) {
        let update = offer.update().expect("install has an installable offer");
        let mut last_progress = Instant::now();
        let bytes = self
            .services
            .source
            .download(update, offer.version(), &mut |received, total| {
                let now = Instant::now();
                if now.duration_since(last_progress) >= PROGRESS_INTERVAL {
                    last_progress = now;
                    self.publish(
                        app,
                        Phase::Downloading {
                            offer: offer.clone(),
                            received,
                            total,
                        },
                    );
                }
            })
            .await;
        let failure = match bytes {
            Ok(bytes) => {
                self.publish(app, Phase::Installing(offer.clone()));
                let this = self.clone();
                let pending = offer.clone();
                let result = tokio::task::spawn_blocking(move || {
                    let update = pending.update().expect("install has an installable offer");
                    update.verify(&bytes).map_err(InstallError::from)?;
                    this.services.install.install(update, &bytes)
                })
                .await;
                match result {
                    Ok(Ok(())) => {
                        #[cfg(not(windows))]
                        app.request_restart();
                        return;
                    }
                    Ok(Err(error)) => error.log(),
                    Err(error) => {
                        diagnostics::warn(
                            "updater",
                            format!("Update install task failed: {error}"),
                        );
                        UpdateFailure::InstallFailed
                    }
                }
            }
            Err(failure) => {
                diagnostics::warn("updater", format!("Update download failed: {failure:?}"));
                failure
            }
        };
        self.publish(app, Phase::InstallFailed { failure, offer });
    }
}

fn emit<R: Runtime>(app: &AppHandle<R>, info: &UpdateInfo) {
    let json = serde_json::to_string(info).expect("update state serializes");
    if let Err(error) = app.emit_str_to(MAIN_WINDOW, UPDATE_EVENT, json) {
        diagnostics::warn("updater", format!("Sending update state failed: {error}"));
    }
}

fn bundle_of(bundle: BundleType) -> Option<Bundle> {
    match bundle {
        BundleType::Nsis => Some(Bundle::Nsis),
        BundleType::AppImage => Some(Bundle::AppImage),
        BundleType::Deb => Some(Bundle::Deb),
        BundleType::Rpm => Some(Bundle::Rpm),
        BundleType::App => Some(Bundle::App),
        _ => None,
    }
}

fn plugin_path(env: &tauri::Env, bundle: Option<Bundle>) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    if bundle == Some(Bundle::AppImage) {
        return env.appimage.as_ref().map(PathBuf::from);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (env, bundle);
    tauri::utils::platform::current_exe().ok()
}

pub(crate) fn start<R: Runtime>(app: &AppHandle<R>) {
    let bundle = tauri::utils::platform::bundle_type().and_then(bundle_of);
    let updates = Updates::new(
        app,
        profile::current(),
        bundle,
        plugin_path(&app.env(), bundle),
        Services {
            source: Box::new(GitHubReleases),
            confirm: Box::new(NativeConfirm),
            install: Box::new(NativeInstall),
        },
    );
    app.manage(updates.clone());
    if updates.channel.is_ok() {
        let first = Instant::now() + FIRST_CHECK;
        tauri::async_runtime::spawn(updates.schedule(app.clone(), first));
    }
}

#[tauri::command]
pub(crate) fn get_update_state<R: Runtime>(
    _app: AppHandle<R>,
    updates: State<'_, Arc<Updates<R>>>,
) -> UpdateInfo {
    updates.info()
}

#[tauri::command]
pub(crate) async fn check_for_update<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Arc<Updates<R>>>,
) -> Result<UpdateInfo, ()> {
    Ok(updates.inner().check(&app).await)
}

#[tauri::command]
pub(crate) async fn install_update<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Arc<Updates<R>>>,
    request: InstallUpdateRequest,
) -> Result<InstallUpdateAnswer, BackendError> {
    Ok(updates.inner().install(&app, &request.version).await?)
}
