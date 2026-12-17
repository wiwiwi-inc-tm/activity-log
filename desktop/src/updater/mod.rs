//! Check daily (hourly after an offline check). Download and install through the updater
//! plugin on request. The webview has these commands and the `update` event only.

use std::{
    mem,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use activity_log_core::{
    diagnostics,
    ipc::UPDATE_EVENT,
    model::{
        BackendError, Timestamp, UpdateDelivery, UpdateFailure, UpdateInfo, UpdateOffer,
        UpdateRequest, UpdateState, UpdatesOff,
    },
    profile,
    update::{self, UpdateCommandError},
};
use chrono::Utc;
use tauri::{AppHandle, Emitter, Manager, Runtime, State, Url};
use tauri_plugin_updater::Update;
use tokio::time::Instant;

use crate::deep_link::MAIN_WINDOW;

mod location;
mod plugin;

#[cfg(test)]
mod tests;

use plugin::Transport;

const FIRST_CHECK: Duration = Duration::from_secs(5);
const CHECK_POLL: Duration = Duration::from_secs(60);
const OFFLINE_RETRY: Duration = Duration::from_secs(60 * 60);
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

/// Hands verified bytes to the installer; production calls `Update::install`, which verifies
/// them again.
type InstallFn = Box<dyn Fn(&Update, &[u8]) -> tauri_plugin_updater::Result<()> + Send + Sync>;

struct Offer {
    update: Update,
    info: UpdateOffer,
}

enum Phase {
    Off(UpdatesOff),
    Idle,
    Checking {
        owner: Weak<()>,
        offer: Option<Arc<Offer>>,
    },
    Available(Arc<Offer>),
    Downloading {
        owner: Weak<()>,
        offer: Arc<Offer>,
        received: u64,
        total: Option<u64>,
    },
    /// Downloaded and verified; the bytes stay in memory until installed or the app quits.
    Ready {
        offer: Arc<Offer>,
        bytes: Vec<u8>,
    },
    Installing {
        owner: Weak<()>,
        offer: Arc<Offer>,
        entered: bool,
    },
    /// A worker can unwind after launching an installer. No later check may reopen admission.
    InstallUncertain,
    Failed {
        failure: UpdateFailure,
        offer: Option<Arc<Offer>>,
    },
}

impl Phase {
    /// The offer a check or a download starts from, or why neither may start now.
    fn offer(&self) -> Result<Option<&Arc<Offer>>, UpdateCommandError> {
        match self {
            Self::Off(_) => Err(UpdateCommandError::Off),
            Self::Checking { .. }
            | Self::Downloading { .. }
            | Self::Installing { .. }
            | Self::InstallUncertain => Err(UpdateCommandError::Busy),
            Self::Ready { .. } => Err(UpdateCommandError::Stale),
            Self::Idle => Ok(None),
            Self::Available(offer) => Ok(Some(offer)),
            Self::Failed { offer, .. } => Ok(offer.as_ref()),
        }
    }
}

struct CompletedCheck {
    at: Timestamp,
    instant: Instant,
    interval: Duration,
}

impl CompletedCheck {
    fn remaining(&self) -> Duration {
        // UTC includes suspend even when Instant stops. Instant bounds a backward UTC correction.
        let wall = (Utc::now() - self.at.utc()).to_std().unwrap_or_default();
        self.interval
            .saturating_sub(wall.max(self.instant.elapsed()))
    }
}

struct Snapshot {
    revision: u64,
    last_check: Option<CompletedCheck>,
    phase: Phase,
}

impl Snapshot {
    fn state(&self) -> UpdateState {
        let info = |offer: &Arc<Offer>| offer.info.clone();
        match &self.phase {
            Phase::Off(reason) => UpdateState::Off { reason: *reason },
            Phase::Idle => UpdateState::Idle {
                checked_at: self.last_check.as_ref().map(|last| last.at.clone()),
            },
            Phase::Checking { offer, .. } => UpdateState::Checking {
                offer: offer.as_ref().map(info),
            },
            Phase::Available(offer) => UpdateState::Available { offer: info(offer) },
            Phase::Downloading {
                offer,
                received,
                total,
                ..
            } => UpdateState::Downloading {
                offer: info(offer),
                received_bytes: *received,
                total_bytes: *total,
            },
            Phase::Ready { offer, .. } => UpdateState::Ready { offer: info(offer) },
            Phase::Installing { offer, .. } => UpdateState::Installing { offer: info(offer) },
            Phase::InstallUncertain => UpdateState::Failed {
                failure: UpdateFailure::InstallUncertain,
                offer: None,
            },
            Phase::Failed { failure, offer } => UpdateState::Failed {
                failure: *failure,
                offer: offer.as_ref().map(info),
            },
        }
    }
}

pub(crate) struct Updates {
    installed: String,
    delivery: Result<UpdateDelivery, UpdatesOff>,
    endpoint: Url,
    transport: Transport,
    install: InstallFn,
    snapshot: Mutex<Snapshot>,
}

impl Updates {
    fn new(
        installed: String,
        delivery: Result<UpdateDelivery, UpdatesOff>,
        endpoint: Url,
        transport: Transport,
        install: InstallFn,
    ) -> Arc<Self> {
        let phase = match delivery {
            Ok(_) => Phase::Idle,
            Err(reason) => Phase::Off(reason),
        };
        Arc::new(Self {
            installed,
            delivery,
            endpoint,
            transport,
            install,
            snapshot: Mutex::new(Snapshot {
                revision: 0,
                last_check: None,
                phase,
            }),
        })
    }

    fn info_of(&self, snapshot: &Snapshot) -> UpdateInfo {
        UpdateInfo {
            installed: self.installed.clone(),
            revision: snapshot.revision,
            state: snapshot.state(),
        }
    }

    fn snapshot(&self) -> MutexGuard<'_, Snapshot> {
        self.snapshot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn info(&self) -> UpdateInfo {
        self.info_of(&self.snapshot())
    }

    /// The worker owns the only strong token. Its identity stays fixed across progress revisions.
    fn publish<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        worker: &Weak<()>,
        change: impl FnOnce(&Phase) -> Phase,
    ) {
        let info = {
            let mut snapshot = self.snapshot();
            let owner = match &snapshot.phase {
                Phase::Checking { owner, .. }
                | Phase::Downloading { owner, .. }
                | Phase::Installing { owner, .. } => owner,
                _ => return,
            };
            if !owner.ptr_eq(worker) {
                return;
            }
            let next = change(&snapshot.phase);
            if matches!(snapshot.phase, Phase::Checking { .. }) {
                snapshot.last_check = Some(CompletedCheck {
                    at: Utc::now().into(),
                    instant: Instant::now(),
                    interval: if matches!(
                        next,
                        Phase::Failed {
                            failure: UpdateFailure::Offline,
                            ..
                        }
                    ) {
                        OFFLINE_RETRY
                    } else {
                        CHECK_INTERVAL
                    },
                });
            }
            snapshot.phase = next;
            snapshot.revision += 1;
            self.info_of(&snapshot)
        };
        emit(app, &info);
    }

    async fn observe<R: Runtime>(
        self: Arc<Self>,
        app: AppHandle<R>,
        owner: Weak<()>,
        task: tokio::task::JoinHandle<()>,
    ) {
        let Err(error) = task.await else { return };
        if owner.upgrade().is_some() {
            return;
        }
        self.publish(&app, &owner, |phase| {
            let offer = match phase {
                Phase::Checking { offer, .. } => offer.clone(),
                Phase::Downloading { offer, .. }
                | Phase::Installing {
                    offer,
                    entered: false,
                    ..
                } => Some(offer.clone()),
                Phase::Installing { entered: true, .. } => return Phase::InstallUncertain,
                _ => unreachable!("only the active worker can publish"),
            };
            Phase::Failed {
                failure: UpdateFailure::Failed,
                offer,
            }
        });
        diagnostics::warn(
            "updater",
            if error.is_cancelled() {
                "Update worker was cancelled"
            } else {
                "Update worker panicked"
            },
        );
    }

    async fn schedule<R: Runtime>(self: Arc<Self>, app: AppHandle<R>, first: Instant) {
        tokio::time::sleep_until(first).await;
        loop {
            let delay = self.poll(&app);
            tokio::time::sleep(delay).await;
        }
    }

    fn poll<R: Runtime>(self: &Arc<Self>, app: &AppHandle<R>) -> Duration {
        let snapshot = self.snapshot();
        if let Some(last) = &snapshot.last_check {
            let remaining = last.remaining();
            if !remaining.is_zero() {
                return remaining.min(CHECK_POLL);
            }
        }
        // Keep the lock through admission, so a manual check cannot reset the deadline between
        // the decision and the reservation. A refusal waits a full poll.
        let _ = self.begin_check(app, snapshot);
        CHECK_POLL
    }

    fn check<R: Runtime>(
        self: &Arc<Self>,
        app: &AppHandle<R>,
    ) -> Result<UpdateInfo, UpdateCommandError> {
        self.begin_check(app, self.snapshot())
    }

    fn begin_check<R: Runtime>(
        self: &Arc<Self>,
        app: &AppHandle<R>,
        mut snapshot: MutexGuard<'_, Snapshot>,
    ) -> Result<UpdateInfo, UpdateCommandError> {
        let known = snapshot.phase.offer()?.cloned();
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        snapshot.phase = Phase::Checking {
            owner: owner.clone(),
            offer: known.clone(),
        };
        snapshot.revision += 1;
        let info = self.info_of(&snapshot);
        drop(snapshot);
        emit(app, &info);
        let (this, handle) = (self.clone(), app.clone());
        let task = tokio::spawn(async move {
            let found = async {
                plugin::updater(&handle, this.endpoint.clone(), this.transport)?
                    .check()
                    .await
            }
            .await;
            let phase = match found {
                Ok(Some(update)) => {
                    diagnostics::info("updater", format!("Update {} is available", update.version));
                    Phase::Available(Arc::new(this.offer(update)))
                }
                Ok(None) => Phase::Idle,
                Err(error) => {
                    let failure = plugin::failure_of(&error);
                    plugin::log("Update check", error);
                    Phase::Failed {
                        failure,
                        offer: known,
                    }
                }
            };
            this.publish(&handle, &Arc::downgrade(&token), |_| phase);
        });
        tokio::spawn(self.clone().observe(app.clone(), owner, task));
        Ok(info)
    }

    fn offer(&self, update: Update) -> Offer {
        let delivery = self.delivery.expect("only an enabled updater checks");
        let notes = update.body.clone().filter(|notes| !notes.trim().is_empty());
        let info = UpdateOffer {
            release_page: update::release_page(&update.version),
            version: update.version.clone(),
            delivery,
            notes,
        };
        Offer { update, info }
    }

    /// Starts downloading the offered `version`; progress and the result follow as events.
    fn download<R: Runtime>(
        self: &Arc<Self>,
        app: &AppHandle<R>,
        version: &str,
    ) -> Result<UpdateInfo, UpdateCommandError> {
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        let (offer, info) = {
            let mut snapshot = self.snapshot();
            let offer = snapshot
                .phase
                .offer()?
                .filter(|offer| offer.info.version == version)
                .ok_or(UpdateCommandError::Stale)?
                .clone();
            snapshot.phase = Phase::Downloading {
                owner: owner.clone(),
                offer: offer.clone(),
                received: 0,
                total: None,
            };
            snapshot.revision += 1;
            (offer, self.info_of(&snapshot))
        };
        emit(app, &info);
        let (this, handle) = (self.clone(), app.clone());
        let task = tokio::spawn(async move {
            let mut received = 0u64;
            let mut shown = Instant::now();
            let bytes = offer
                .update
                .download(
                    |chunk, total| {
                        received += chunk as u64;
                        if shown.elapsed() >= PROGRESS_INTERVAL {
                            shown = Instant::now();
                            this.publish(&handle, &Arc::downgrade(&token), |_| {
                                Phase::Downloading {
                                    owner: Arc::downgrade(&token),
                                    offer: offer.clone(),
                                    received,
                                    total,
                                }
                            });
                        }
                    },
                    || {},
                )
                .await;
            // `download` verified the bytes against our key and the offered version.
            let phase = match bytes {
                Ok(bytes) => Phase::Ready { offer, bytes },
                Err(error) => {
                    let failure = plugin::failure_of(&error);
                    plugin::log("Update download", error);
                    Phase::Failed {
                        failure,
                        offer: Some(offer),
                    }
                }
            };
            this.publish(&handle, &Arc::downgrade(&token), |_| phase);
        });
        tokio::spawn(self.clone().observe(app.clone(), owner, task));
        Ok(info)
    }

    /// Installs the downloaded `version` and restarts; a failure follows as an event.
    fn install<R: Runtime>(
        self: &Arc<Self>,
        app: &AppHandle<R>,
        version: &str,
    ) -> Result<UpdateInfo, UpdateCommandError> {
        let token = Arc::new(());
        let owner = Arc::downgrade(&token);
        let (offer, bytes, info) = {
            let mut snapshot = self.snapshot();
            let offer = match &snapshot.phase {
                Phase::Ready { offer, .. } if offer.info.version == version => offer.clone(),
                Phase::Off(_) => return Err(UpdateCommandError::Off),
                Phase::Checking { .. }
                | Phase::Downloading { .. }
                | Phase::Installing { .. }
                | Phase::InstallUncertain => {
                    return Err(UpdateCommandError::Busy);
                }
                _ => return Err(UpdateCommandError::Stale),
            };
            let Phase::Ready { bytes, .. } = mem::replace(
                &mut snapshot.phase,
                Phase::Installing {
                    owner: owner.clone(),
                    offer: offer.clone(),
                    entered: false,
                },
            ) else {
                unreachable!("the phase was ready")
            };
            snapshot.revision += 1;
            (offer, bytes, self.info_of(&snapshot))
        };
        emit(app, &info);
        let (this, handle) = (self.clone(), app.clone());
        // Dropping an observer cannot cancel a running blocking closure. Only this closure owns
        // the install, including any time spent waiting for an administrator prompt.
        let task = tokio::task::spawn_blocking(move || {
            let worker = Arc::downgrade(&token);
            {
                let mut snapshot = this.snapshot();
                let Phase::Installing { owner, entered, .. } = &mut snapshot.phase else {
                    return;
                };
                if !owner.ptr_eq(&worker) {
                    return;
                }
                *entered = true;
            }
            match (this.install)(&offer.update, &bytes) {
                Ok(()) => {
                    // Windows exits inside the plugin. Keep admission closed through restart.
                    #[cfg(not(windows))]
                    handle.request_restart();
                }
                Err(error) => {
                    let failure = plugin::install_failure(offer.info.delivery, &error);
                    plugin::log("Update install", error);
                    this.publish(&handle, &worker, |_| {
                        if failure == UpdateFailure::InstallUncertain {
                            Phase::InstallUncertain
                        } else {
                            Phase::Failed {
                                failure,
                                offer: Some(offer),
                            }
                        }
                    });
                }
            }
        });
        tokio::spawn(self.clone().observe(app.clone(), owner, task));
        Ok(info)
    }
}

fn emit<R: Runtime>(app: &AppHandle<R>, info: &UpdateInfo) {
    let json = serde_json::to_string(info).expect("update state serializes");
    if let Err(error) = app.emit_str_to(MAIN_WINDOW, UPDATE_EVENT, json) {
        diagnostics::warn("updater", format!("Sending update state failed: {error}"));
    }
}

pub(crate) fn start<R: Runtime>(app: &AppHandle<R>) {
    let bundle = tauri::utils::platform::bundle_type();
    let delivery = location::delivery(
        location::plugin_path(&app.env(), bundle.as_ref()).as_deref(),
        bundle.as_ref(),
        profile::current(),
    );
    let updates = Updates::new(
        app.package_info().version.to_string(),
        delivery,
        update::manifest_url(),
        Transport::HttpsOnly,
        Box::new(|update, bytes| update.install(bytes)),
    );
    app.manage(updates.clone());
    if updates.delivery.is_ok() {
        let first = Instant::now() + FIRST_CHECK;
        tauri::async_runtime::spawn(updates.schedule(app.clone(), first));
    }
}

#[tauri::command]
pub(crate) fn get_update_state(updates: State<'_, Arc<Updates>>) -> UpdateInfo {
    updates.info()
}

#[tauri::command]
pub(crate) async fn check_for_update<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Arc<Updates>>,
) -> Result<UpdateInfo, BackendError> {
    Ok(updates.inner().check(&app)?)
}

#[tauri::command]
pub(crate) async fn download_update<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Arc<Updates>>,
    request: UpdateRequest,
) -> Result<UpdateInfo, BackendError> {
    Ok(updates.inner().download(&app, &request.version)?)
}

#[tauri::command]
pub(crate) async fn install_update<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Arc<Updates>>,
    request: UpdateRequest,
) -> Result<UpdateInfo, BackendError> {
    Ok(updates.inner().install(&app, &request.version)?)
}
