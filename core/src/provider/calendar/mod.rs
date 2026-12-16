//! Calendars published as ICS feeds: Outlook, Google, iCloud and others, or a local `.ics`.

use crate::{
    collect::calendar::{check_feed, collect_with_omissions},
    model::{CollectedBatch, IntoActivityEntries, Source, SupportedOs, WebFixAction},
    provider::{
        connection::Instances, fix_action::calendar::field_help,
        provider_check_result::ProviderCheckResult, provider_config::ProviderConfigKey,
    },
};

crate::provider_config! {
    pub struct CalendarConfig {
        pub ics_url => CALENDAR_ICS_URL "Calendar ICS URL": Password,
    }
}

crate::provider! {
    CalendarProvider(Source::Calendar, &[SupportedOs::Windows, SupportedOs::Macos, SupportedOs::Linux], config: CalendarConfig) {
        async fn startup_check(&self, _context, config) {
            match check_feed(&config.ics_url).await {
                Ok(_) => ProviderCheckResult::available(),
                Err(err) => ProviderCheckResult::unavailable_from(&err),
            }
        }

        async fn collect(&self, options, context) {
            let config = context.config::<CalendarConfig>()?;
            let (entries, omissions) = collect_with_omissions(&config.ics_url, &options).await?;
            Ok(CollectedBatch { entries: entries.into_activity_entries(), omissions })
        }

        fn description(&self) -> &'static str {
            "Events from an ICS calendar link or .ics file"
        }

        fn field_help(&self) -> Option<(ProviderConfigKey, WebFixAction)> {
            Some((CALENDAR_ICS_URL, field_help()))
        }

        fn instances(&self) -> Instances {
            Instances::Multiple
        }
    }
}
