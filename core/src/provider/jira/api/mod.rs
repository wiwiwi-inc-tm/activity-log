//! The Jira REST client used by the startup check and the collector: Jira Data Center (REST v2,
//! a personal access token as `Bearer`) and Jira Cloud (REST v3, `Basic` with the account email
//! and an API token), as [`JiraAccess`] decides.

use std::fmt;

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{
    StatusCode, Url,
    header::{self, HeaderMap, HeaderValue},
};
use serde_json::Value;

use crate::{
    model::{
        RemoteIdentity,
        jira::{
            jira_cloud_search_response::JiraCloudSearchResponse,
            jira_search_response::JiraSearchResponse,
        },
    },
    provider::{
        jira::{
            JiraConfig,
            access::{JiraAccess, JiraModeProblem},
        },
        provider_check_result::ProviderCheckResult,
        remote_api::{IdField, RemoteClient, Retry, SetupError, identity_from},
        remote_error::ApiError,
    },
};

/// Issue fields the collector reads; Cloud's search sends only ids unless asked.
const SEARCH_FIELDS: &str = "summary,status,issuetype,created,updated";
pub(crate) const PAGE_SIZE: usize = 50;

#[derive(Debug)]
pub(crate) enum JiraResponseError {
    Remote(ApiError),
    Anonymous,
}

impl From<ApiError> for JiraResponseError {
    fn from(error: ApiError) -> Self {
        Self::Remote(error)
    }
}

impl fmt::Display for JiraResponseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Remote(error) => f.write_str(&error.message(JiraApi::SERVICE)),
            Self::Anonymous => f.write_str("Jira did not authenticate the token."),
        }
    }
}

impl std::error::Error for JiraResponseError {}

/// Why no client was set up: the values name no Jira to sign in to, or the client could not be
/// built from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JiraSetupError {
    Mode(JiraModeProblem),
    Client(SetupError),
}

impl JiraSetupError {
    pub(crate) fn check_result(self) -> ProviderCheckResult {
        match self {
            Self::Mode(problem) => ProviderCheckResult::unavailable_as(
                crate::model::ProviderProblem::NotConfigured,
                problem.message(),
            ),
            Self::Client(error) => error.check_result(JiraApi::SERVICE),
        }
    }

    pub(crate) fn into_error(self) -> anyhow::Error {
        match self {
            Self::Mode(problem) => anyhow::Error::new(problem),
            Self::Client(error) => anyhow::anyhow!(error.reason(JiraApi::SERVICE)),
        }
    }
}

/// Which REST API the connection speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JiraDeployment {
    DataCenter,
    Cloud,
}

/// What `/myself` said about the token's owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Myself {
    Account(RemoteIdentity),
    /// No account id of the deployment's kind.
    Nobody,
    /// Data Center mode, and the answer names a Jira Cloud account (`accountId`, no `key`):
    /// the connection lacks the email Cloud signs in with.
    CloudAccount,
}

/// A Jira Cloud search page as it arrived: the account Jira says it read it as, and its body,
/// which is decoded only once the account has been compared, so a page of another account is a
/// change of account whatever its body holds.
pub(crate) struct CloudPage {
    /// `X-AAccountId`, when present and not blank.
    pub account: Option<String>,
    body: Value,
}

impl CloudPage {
    pub(crate) fn decode(self) -> Result<JiraCloudSearchResponse, ApiError> {
        serde_json::from_value(self.body).map_err(|_| ApiError::Decode)
    }
}

pub(crate) struct JiraApi {
    remote: RemoteClient,
    deployment: JiraDeployment,
}

impl JiraApi {
    pub(crate) const SERVICE: &'static str = "Jira";

    pub(crate) fn new(config: &JiraConfig) -> Result<Self, JiraSetupError> {
        Self::with_client(config, crate::provider::http_client_builder())
    }

    /// [`Self::new`] on `builder` (the tests' trusts their loopback certificate).
    pub(crate) fn with_client(
        config: &JiraConfig,
        builder: reqwest::ClientBuilder,
    ) -> Result<Self, JiraSetupError> {
        let access = JiraAccess::of(config).map_err(JiraSetupError::Mode)?;
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let builder = builder
            .default_headers(headers)
            .danger_accept_invalid_certs(config.insecure);
        let (deployment, remote) = match &access {
            JiraAccess::DataCenter { token } => {
                let bearer = format!("Bearer {token}");
                let remote =
                    RemoteClient::new(&config.url, header::AUTHORIZATION, &bearer, token, builder);
                (JiraDeployment::DataCenter, remote)
            }
            JiraAccess::Cloud { email, token } => {
                let credentials = STANDARD.encode(format!("{email}:{token}"));
                let basic = format!("Basic {credentials}");
                let remote =
                    RemoteClient::new(&config.url, header::AUTHORIZATION, &basic, token, builder)
                        .map(|remote| remote.redacting(&credentials));
                (JiraDeployment::Cloud, remote)
            }
        };
        let remote = remote.map_err(JiraSetupError::Client)?;
        Ok(Self { remote, deployment })
    }

    pub(crate) fn deployment(&self) -> JiraDeployment {
        self.deployment
    }

    /// `{base}/rest/api/{2 on Data Center, 3 on Cloud}/{segments…}`
    pub(crate) fn endpoint(&self, segments: &[&str]) -> Url {
        let version = match self.deployment {
            JiraDeployment::DataCenter => "2",
            JiraDeployment::Cloud => "3",
        };
        let mut path = vec!["rest", "api", version];
        path.extend_from_slice(segments);
        self.remote.endpoint(&path)
    }

    async fn get_json(&self, url: Url) -> Result<(Value, HeaderMap), JiraResponseError> {
        // Check the header before decoding the endpoint's schema. An anonymous response
        // may omit fields the endpoint normally sends.
        let (value, headers) = self
            .remote
            .get_json_with_headers(url, Retry::OnceShort)
            .await?;
        if headers
            .get("x-ausername")
            .is_some_and(|user| user == "anonymous")
        {
            return Err(JiraResponseError::Anonymous);
        }
        Ok((value, headers))
    }

    /// One Data Center search page from `start_at`.
    pub(crate) async fn search_data_center(
        &self,
        jql: &str,
        start_at: usize,
    ) -> Result<JiraSearchResponse, JiraResponseError> {
        let mut url = self.endpoint(&["search"]);
        url.query_pairs_mut()
            .append_pair("jql", jql)
            .append_pair("startAt", &start_at.to_string())
            .append_pair("maxResults", &PAGE_SIZE.to_string())
            .append_pair("fields", SEARCH_FIELDS)
            .append_pair("expand", "changelog");
        let (value, _) = self.get_json(url).await?;
        serde_json::from_value(value).map_err(|_| ApiError::Decode.into())
    }

    /// One Jira Cloud search page: the first without a token, then each by the token the page
    /// before named.
    pub(crate) async fn search_cloud(
        &self,
        jql: &str,
        token: Option<&str>,
    ) -> Result<CloudPage, JiraResponseError> {
        let mut url = self.endpoint(&["search", "jql"]);
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("jql", jql)
                .append_pair("maxResults", &PAGE_SIZE.to_string())
                .append_pair("fields", SEARCH_FIELDS)
                .append_pair("expand", "changelog");
            if let Some(token) = token {
                query.append_pair("nextPageToken", token);
            }
        }
        let (value, headers) = self.get_json(url).await?;
        let account = headers
            .get("x-aaccountid")
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|account| !account.is_empty())
            .map(str::to_string);
        Ok(CloudPage {
            account,
            body: value,
        })
    }

    /// Who the token belongs to: Data Center's `key` and `name`, Cloud's `accountId` (Cloud
    /// names no user name).
    pub(crate) async fn myself(&self) -> Result<Myself, JiraResponseError> {
        let (value, _) = self.get_json(self.endpoint(&["myself"])).await?;
        let (id, username) = match self.deployment {
            JiraDeployment::DataCenter => (IdField::Text("key"), Some("name")),
            JiraDeployment::Cloud => (IdField::Text("accountId"), None),
        };
        let cloud_account = self.deployment == JiraDeployment::DataCenter
            && value
                .get("accountId")
                .and_then(Value::as_str)
                .is_some_and(|account| !account.trim().is_empty());
        Ok(match identity_from(Ok(value), id, username)? {
            Some(identity) => Myself::Account(identity),
            None if cloud_account => Myself::CloudAccount,
            None => Myself::Nobody,
        })
    }

    /// Cloud mode against a server without Cloud's REST v3 `/myself`: a Data Center site.
    pub(crate) fn lacks_cloud_api(&self, error: &ApiError) -> bool {
        self.deployment == JiraDeployment::Cloud
            && matches!(error, ApiError::Status { status, .. } if *status == StatusCode::NOT_FOUND)
    }
}

#[cfg(test)]
mod tests;
