use crate::{
    platform::macos::outlook_is_installed,
    provider::source_failure::{SourceFailure, SourceProblem},
};

/// Only checks that Outlook is installed: scripting it would launch Outlook at app start.
/// Whether it is running and signed in is decided per collection.
pub async fn check_outlook_ready() -> anyhow::Result<()> {
    if outlook_is_installed() {
        Ok(())
    } else {
        Err(SourceFailure::new(
            SourceProblem::NotInstalled,
            "Outlook is not installed. To include meetings without Outlook, add a Calendar source with your calendar's subscription (ICS) address.",
        )
        .into())
    }
}
