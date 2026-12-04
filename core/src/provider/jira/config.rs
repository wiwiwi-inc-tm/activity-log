use crate::provider::fix_action::credential::{CredentialAddress, CredentialSetup, TokenPage};

crate::provider_config! {
    pub struct JiraConfig {
        // No default: every Jira site, Cloud or Data Center, has an address of its own. The
        // placeholder suggests a Cloud site, the usual case.
        pub url => JIRA_URL "Jira URL": Url [account, binds]
            placeholder "https://your-site.atlassian.net",
        pub token => JIRA_TOKEN "Jira Token": Password [account],
        pub insecure => JIRA_INSECURE "Jira Insecure": Bool [binds],
        // Not `binds`: the token still goes only to `JIRA_URL`'s origin, and a new binding key
        // would leave every token already sealed for Jira unopened. Left empty, the connection
        // is Jira Data Center. Declared last, so `sources add` asks in the order it did before
        // the email came, and a script piping a Data Center connection's answers still fits.
        pub email => JIRA_EMAIL "Atlassian Email": Email [account, optional]
            placeholder "you@example.com" check BasicAuthUser,
    }
}

pub(super) const DATA_CENTER_CREDENTIAL_SETUP: CredentialSetup = CredentialSetup {
    token: JIRA_TOKEN,
    address: CredentialAddress::Installation(JIRA_URL),
    primary: TokenPage {
        path: &["secure", "ViewProfile.jspa"],
        parameters: &[],
        permissions: &[],
        expiry_days: None,
    },
    classic: None,
    instructions: "Open your Jira Data Center profile, select Personal access tokens, and choose Create token. The token uses your account permissions.",
};

pub(super) const CLOUD_CREDENTIAL_SETUP: CredentialSetup = CredentialSetup {
    token: JIRA_TOKEN,
    address: CredentialAddress::Fixed("https://id.atlassian.com"),
    primary: TokenPage {
        path: &["manage-profile", "security", "api-tokens"],
        parameters: &[],
        permissions: &[],
        expiry_days: None,
    },
    classic: None,
    instructions: "Choose Create API token (not the one with scopes), name it Activity Log, and copy it. The token uses your Atlassian account's permissions, and its account email goes in Atlassian Email.",
};
