use activity_log_core::{
    diagnostics,
    model::{UpdateDelivery, UpdateOffer},
};
use futures::future::BoxFuture;
use rfd::{AsyncMessageDialog, MessageButtons, MessageDialogResult};
use tauri::{AppHandle, Manager, Runtime};

use crate::deep_link::MAIN_WINDOW;

const CONFIRM: &str = "Update and restart";
const DECLINE: &str = "Not now";

pub(super) trait Confirm<R: Runtime>: Send + Sync {
    fn ask<'a>(&'a self, app: &'a AppHandle<R>, offer: &'a UpdateOffer) -> BoxFuture<'a, bool>;
}

pub(super) struct NativeConfirm;

impl<R: Runtime> Confirm<R> for NativeConfirm {
    fn ask<'a>(&'a self, app: &'a AppHandle<R>, offer: &'a UpdateOffer) -> BoxFuture<'a, bool> {
        let mut description = format!(
            "Activity Log {} is ready. Your settings, sources and cached activity stay.",
            offer.version
        );
        if offer.delivery == UpdateDelivery::SystemPackage {
            description.push_str("\n\nYour system will ask for your password.");
        }
        Box::pin(async move {
            let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
                diagnostics::warn(
                    "updater",
                    "The main window is unavailable for update confirmation",
                );
                return false;
            };
            let result = AsyncMessageDialog::new()
                .set_parent(&window)
                .set_title("Update Activity Log")
                .set_description(description)
                .set_buttons(MessageButtons::OkCancelCustom(
                    CONFIRM.into(),
                    DECLINE.into(),
                ))
                .show()
                .await;
            approved(result)
        })
    }
}

fn approved(result: MessageDialogResult) -> bool {
    match result {
        // rfd's async GTK3 dialog discards the confirm button's custom label.
        MessageDialogResult::Ok => true,
        MessageDialogResult::Custom(label) => label == CONFIRM,
        _ => false,
    }
}

#[cfg(test)]
#[test]
fn only_native_confirm_responses_approve() {
    assert!(approved(MessageDialogResult::Ok));
    assert!(approved(MessageDialogResult::Custom(CONFIRM.into())));
    assert!(!approved(MessageDialogResult::Cancel));
    assert!(!approved(MessageDialogResult::Custom(DECLINE.into())));
    assert!(!approved(MessageDialogResult::Custom("other".into())));
    assert!(!approved(MessageDialogResult::Yes));
}
