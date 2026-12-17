pub(crate) mod access;
pub(crate) mod api;
mod config;

pub use config::*;

use crate::{
    collect::jira::collect_with_omissions,
    model::{CollectedBatch, IntoActivityEntries, ProviderProblem, Source, SupportedOs},
    provider::{
        provider_check_result::ProviderCheckResult,
        provider_config::{ConfigSource, ProviderConfigKey},
        remote_api::identity_check,
    },
};
use api::{JiraApi, JiraResponseError, Myself};

crate::provider! {
    JiraProvider(Source::Jira, &[SupportedOs::Windows, SupportedOs::Macos, SupportedOs::Linux], config: JiraConfig, cache: crate::cache::CachePolicy::api().without_run_chunks()) {
        async fn startup_check(&self, _context, config) {
            let api = match JiraApi::new(config) {
                Ok(api) => api,
                Err(err) => return err.check_result(),
            };
            check(&api).await
        }

        async fn collect(&self, options, context) {
            let (entries, omissions) = collect_with_omissions(&options, &context).await?;
            Ok(CollectedBatch { entries: entries.into_activity_entries(), omissions })
        }

        fn credential_setup(
            &self,
            values: &dyn ConfigSource,
        ) -> Option<&'static crate::provider::CredentialSetup> {
            let cloud = values
                .get(JIRA_EMAIL.name)
                .is_some_and(|email| !email.trim().is_empty());
            Some(if cloud {
                &config::CLOUD_CREDENTIAL_SETUP
            } else {
                &config::DATA_CENTER_CREDENTIAL_SETUP
            })
        }

        fn config_issues(&self, values: &dyn ConfigSource) -> Vec<(ProviderConfigKey, &'static str)> {
            access::mode_problems(values)
                .into_iter()
                .map(|problem| (problem.field(), problem.message()))
                .collect()
        }

        fn description(&self) -> &'static str {
            "Issues assigned to or reported by you"
        }

        fn instances(&self) -> crate::provider::connection::Instances {
            crate::provider::connection::Instances::Multiple
        }
    }
}

/// The startup check on a client: whose token it is, by the deployment's own account id.
pub(crate) async fn check(api: &JiraApi) -> ProviderCheckResult {
    match api.myself().await {
        Ok(Myself::Account(identity)) => identity_check(JiraApi::SERVICE, Ok(Some(identity))),
        Ok(Myself::Nobody) => ProviderCheckResult::unavailable_as(
            ProviderProblem::Refused,
            "Jira did not identify an account for the token.",
        ),
        Ok(Myself::CloudAccount) => ProviderCheckResult::unavailable_as(
            ProviderProblem::NotConfigured,
            "This Jira is Jira Cloud: enter your Atlassian account email in Atlassian Email and use an API token.",
        ),
        Err(error @ JiraResponseError::Anonymous) => {
            ProviderCheckResult::unavailable_as(ProviderProblem::Refused, error.to_string())
        }
        Err(JiraResponseError::Remote(error)) if api.lacks_cloud_api(&error) => {
            ProviderCheckResult::unavailable_as(
                ProviderProblem::NotConfigured,
                "This Jira has no Jira Cloud API: for Jira Data Center, leave Atlassian Email empty and use a personal access token.",
            )
        }
        Err(JiraResponseError::Remote(error)) => identity_check(JiraApi::SERVICE, Err(error)),
    }
}
