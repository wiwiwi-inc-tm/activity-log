use rfd::MessageDialogResult;

use super::{CONFIRM, DECLINE, approved};

#[test]
fn only_native_confirm_responses_approve() {
    assert!(approved(MessageDialogResult::Ok));
    assert!(approved(MessageDialogResult::Custom(CONFIRM.into())));
    assert!(!approved(MessageDialogResult::Cancel));
    assert!(!approved(MessageDialogResult::Custom(DECLINE.into())));
    assert!(!approved(MessageDialogResult::Custom("other".into())));
    assert!(!approved(MessageDialogResult::Yes));
}
