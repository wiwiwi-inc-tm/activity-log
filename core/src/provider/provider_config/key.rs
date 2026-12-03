use strum::{AsRefStr, Display, EnumString};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, AsRefStr, EnumString)]
#[strum(serialize_all = "lowercase", ascii_case_insensitive)]
pub enum ProviderConfigValueType {
    String,
    Bool,
    Int,
    Password,
    Email,
    Url,
}

/// What a key holds: one value, or a list of values of one type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderConfigShape {
    Single(ProviderConfigValueType),
    /// Several values, such as folders. Stored as a JSON array of strings; a plain value is read
    /// as a comma-separated list, so a list typed as text (`~/a, ~/b`) is read as two.
    List(ProviderConfigValueType),
}

impl ProviderConfigShape {
    /// The type of the value, or of every item of a list.
    pub const fn value_type(self) -> ProviderConfigValueType {
        match self {
            Self::Single(value_type) | Self::List(value_type) => value_type,
        }
    }
}

impl std::fmt::Display for ProviderConfigShape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Single(value_type) => write!(f, "{value_type}"),
            Self::List(value_type) => write!(f, "list of {value_type}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigValueCheck {
    GitHubWebUrl,
    /// The user name of HTTP Basic authentication, which a colon would end early.
    BasicAuthUser,
}

impl ConfigValueCheck {
    pub(super) fn problem(self, value: &str) -> Option<&'static str> {
        match self {
            Self::GitHubWebUrl => crate::provider::github::api::web_url_problem(value),
            Self::BasicAuthUser => value
                .contains(':')
                .then_some("Enter it without a colon; it signs in as user:token."),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderConfigKey {
    /// The wire name, as the settings save spells it: `GITLAB_URL` (`config.toml` drops the
    /// kind prefix: `url`, `settings::field_name`).
    pub name: &'static str,
    /// The field's name for people, as the settings show it: `GitLab URL`.
    pub label: &'static str,
    /// Suggested input shown in an empty settings field.
    pub placeholder: Option<&'static str>,
    /// Additional validation for a value of this key's declared type.
    pub check: Option<ConfigValueCheck>,
    pub required: bool,
    pub shape: ProviderConfigShape,
    /// Says which account a connection uses (a server address, a token): a settings save based
    /// on an older value of it is a conflict even when it does not touch it.
    pub account: bool,
    /// A secret of its kind opens only for this key's value as it was when the secret was
    /// entered (a token for its server's origin, Jira's `insecure` setting): `[binds]`.
    pub binds: bool,
    /// Declared `[optional]`: a single value that may stay unset, read as an `Option`. While
    /// unset it is left out of the cache fingerprint, so adding such a key to a kind keeps the
    /// cache of every connection that does not set it.
    pub optional: bool,
}

impl ProviderConfigKey {
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// The type of the value, or of every item of a list.
    pub const fn value_type(self) -> ProviderConfigValueType {
        self.shape.value_type()
    }

    /// Whether the key holds a secret (a token, a secret link): never printed, sent or hashed
    /// into a file name, and stored sealed. The one rule; nothing else compares value types to
    /// tell.
    pub const fn is_secret(self) -> bool {
        matches!(self.value_type(), ProviderConfigValueType::Password)
    }

    /// A required key labelled by its name; [`Self::labelled`] names it for people.
    pub const fn required(name: &'static str, value_type: ProviderConfigValueType) -> Self {
        Self {
            name,
            label: name,
            placeholder: None,
            check: None,
            required: true,
            shape: ProviderConfigShape::Single(value_type),
            account: false,
            binds: false,
            optional: false,
        }
    }

    /// An optional key labelled by its name; [`Self::labelled`] names it for people.
    pub const fn optional(name: &'static str, value_type: ProviderConfigValueType) -> Self {
        Self {
            name,
            label: name,
            placeholder: None,
            check: None,
            required: false,
            shape: ProviderConfigShape::Single(value_type),
            account: false,
            binds: false,
            optional: false,
        }
    }

    /// This key with `label` for people: `optional("GIT_DIRS", String).labelled("Git Dirs")`.
    pub const fn labelled(self, label: &'static str) -> Self {
        Self { label, ..self }
    }

    /// This key as a list of its value type: `optional("GIT_DIRS", String).list_of()`.
    pub const fn list_of(self) -> Self {
        Self {
            shape: ProviderConfigShape::List(self.value_type()),
            ..self
        }
    }
}
