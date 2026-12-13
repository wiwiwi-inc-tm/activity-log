//! The app's own updates: a daily check, then download and install when the user asks, all
//! through the updater plugin. The webview has these commands and the `update` event only.

use std::{
    mem,
    sync::{Arc, Mutex},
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
const CHECK_POLL: Duration = Duration::from_secs(60 * 60);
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
    Checking(Option<Arc<Offer>>),
    Available(Arc<Offer>),
    Downloading {
        offer: Arc<Offer>,
        received: u64,
        total: Option<u64>,
    },
    /// Downloaded and verified; the bytes stay in memory until installed or the app quits.
    Ready {
        offer: Arc<Offer>,
        bytes: Vec<u8>,
    },
    Installing(Arc<Offer>),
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
            Self::Checking(_) | Self::Downloading { .. } | Self::Installing(_) => {
                Err(UpdateCommandError::Busy)
            }
            Self::Ready { .. } => Err(UpdateCommandError::Stale),
            Self::Idle => Ok(None),
            Self::Available(offer) => Ok(Some(offer)),
            Self::Failed { offer, .. } => Ok(offer.as_ref()),
        }
    }
}

struct Snapshot {
    revision: u64,
    last_check: Option<Timestamp>,
    phase: Phase,
}

impl Snapshot {
    fn state(&self) -> UpdateState {
        let info = |offer: &Arc<Offer>| offer.info.clone();
        match &self.phase {
            Phase::Off(reason) => UpdateState::Off { reason: *reason },
            Phase::Idle => UpdateState::Idle {
                checked_at: self.last_check.clone(),
            },
            Phase::Checking(offer) => UpdateState::Checking {
                offer: offer.as_ref().map(info),
            },
            Phase::Available(offer) => UpdateState::Available { offer: info(offer) },
            Phase::Downloading {
                offer,
                received,
                total,
            } => UpdateState::Downloading {
                offer: info(offer),
                received_bytes: *received,
                total_bytes: *total,
            },
            Phase::Ready { offer, .. } => UpdateState::Ready { offer: info(offer) },
            Phase::Installing(offer) => UpdateState::Installing { offer: info(offer) },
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

    fn info(&self) -> UpdateInfo {
        self.info_of(&self.snapshot.lock().unwrap())
    }

    /// Changes the snapshot, counts the change and sends it to the window.
    fn publish<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        change: impl FnOnce(&mut Snapshot),
    ) -> UpdateInfo {
        let info = {
            let mut snapshot = self.snapshot.lock().unwrap();
            change(&mut snapshot);
            snapshot.revision += 1;
            self.info_of(&snapshot)
        };
        emit(app, &info);
        info
    }

    fn set<R: Runtime>(&self, app: &AppHandle<R>, phase: Phase) -> UpdateInfo {
        self.publish(app, |snapshot| snapshot.phase = phase)
    }

    async fn schedule<R: Runtime>(self: Arc<Self>, app: AppHandle<R>, first: Instant) {
        tokio::time::sleep_until(first).await;
        let _ = self.check(&app);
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
            // A check refused here (one running, a download, verified bytes) waits for the
            // next poll, or the next launch.
            if due {
                let _ = self.check(&app);
            }
        }
    }

    /// Starts a check; its result follows as an event.
    fn check<R: Runtime>(
        self: &Arc<Self>,
        app: &AppHandle<R>,
    ) -> Result<UpdateInfo, UpdateCommandError> {
        let (known, info) = {
            let mut snapshot = self.snapshot.lock().unwrap();
            let known = snapshot.phase.offer()?.cloned();
            snapshot.phase = Phase::Checking(known.clone());
            snapshot.revision += 1;
            (known, self.info_of(&snapshot))
        };
        emit(app, &info);
        let (this, app) = (self.clone(), app.clone());
        tokio::spawn(async move {
            let found = async {
                plugin::updater(&app, this.endpoint.clone(), this.transport)?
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
            this.publish(&app, |snapshot| {
                snapshot.last_check = Some(Utc::now().into());
                snapshot.phase = phase;
            });
        });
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
        let (offer, info) = {
            let mut snapshot = self.snapshot.lock().unwrap();
            let offer = snapshot
                .phase
                .offer()?
                .filter(|offer| offer.info.version == version)
                .ok_or(UpdateCommandError::Stale)?
                .clone();
            snapshot.phase = Phase::Downloading {
                offer: offer.clone(),
                received: 0,
                total: None,
            };
            snapshot.revision += 1;
            (offer, self.info_of(&snapshot))
        };
        emit(app, &info);
        let (this, app) = (self.clone(), app.clone());
        tokio::spawn(async move {
            let mut received = 0u64;
            let mut shown = Instant::now();
            let bytes = offer
                .update
                .download(
                    |chunk, total| {
                        received += chunk as u64;
                        if shown.elapsed() >= PROGRESS_INTERVAL {
                            shown = Instant::now();
                            this.set(
                                &app,
                                Phase::Downloading {
                                    offer: offer.clone(),
                                    received,
                                    total,
                                },
                            );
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
            this.set(&app, phase);
        });
        Ok(info)
    }

    /// Installs the downloaded `version` and restarts; a failure follows as an event.
    fn install<R: Runtime>(
        self: &Arc<Self>,
        app: &AppHandle<R>,
        version: &str,
    ) -> Result<UpdateInfo, UpdateCommandError> {
        let (offer, bytes, info) = {
            let mut snapshot = self.snapshot.lock().unwrap();
            let offer = match &snapshot.phase {
                Phase::Ready { offer, .. } if offer.info.version == version => offer.clone(),
                Phase::Off(_) => return Err(UpdateCommandError::Off),
                Phase::Checking(_) | Phase::Downloading { .. } | Phase::Installing(_) => {
                    return Err(UpdateCommandError::Busy);
                }
                _ => return Err(UpdateCommandError::Stale),
            };
            let Phase::Ready { bytes, .. } =
                mem::replace(&mut snapshot.phase, Phase::Installing(offer.clone()))
            else {
                unreachable!("the phase was ready")
            };
            snapshot.revision += 1;
            (offer, bytes, self.info_of(&snapshot))
        };
        emit(app, &info);
        let (this, app) = (self.clone(), app.clone());
        tokio::spawn(async move {
            // pkexec, sudo and the macOS admin prompt block while they wait for a person.
            let installing = this.clone();
            let pending = offer.clone();
            let result =
                tokio::task::spawn_blocking(move || (installing.install)(&pending.update, &bytes))
                    .await
                    .expect("the install task does not panic");
            match result {
                Ok(()) => {
                    // On Windows the plugin has already exited to run the installer.
                    #[cfg(not(windows))]
                    app.request_restart();
                }
                Err(error) => {
                    let failure = plugin::failure_of(&error);
                    plugin::log("Update install", error);
                    this.set(
                        &app,
                        Phase::Failed {
                            failure,
                            offer: Some(offer),
                        },
                    );
                }
            }
        });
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
