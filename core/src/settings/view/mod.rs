//! The settings pane's view of `config.toml`: every kind, each connection with its fields as
//! the pane shows them, and the one check and normalization of the values a writer submits
//! (the pane's saves, the CLI's `sources set`).

use crate::{
    model::{
        AddConnectionRequestDto, BackendError, ConnectionId, ProviderConfigCheckResponseDto,
        ProviderConfigConnectionStateDto, ProviderConfigFieldFixDto, ProviderConfigFieldIssueDto,
        ProviderConfigFieldRefDto, ProviderConfigFieldStateDto, ProviderConfigFieldValueDto,
        ProviderConfigIssueKindDto, ProviderConfigSaveRequestDto, ProviderConfigSnapshotDto,
        ProviderConfigValueDto, ProviderKindDto, SecretStoreKindDto, SecretStoredDto, Source,
        SupportedOs,
    },
    provider::{
        adapter,
        connection::{Connection, ConnectionLocation, Instances, StoredSecret, StoredValue},
        git::{GIT_DIRS, WSL_HOME, default_git_root},
        provider_config::{
            ConfigSource, ProviderConfigKey, ProviderConfigShape, ProviderConfigValueType,
            clean_config_list, encode_config_list, parse_bool, parse_config_list,
            url_with_credentials, value_problem,
        },
        provider_registry,
    },
    settings::{
        ConfigEditError, ConfigFile, Conflict, ConflictKind, EditBase, FieldId, Precondition,
        check_precondition, config_keys,
    },
    vault::{
        Secrets, StoreKind,
        sealed::{Binding, BindingError, KeyId, Malformed},
    },
};

#[cfg(test)]
mod tests;

/// A value as a writer submitted it.
#[derive(Clone, Copy)]
pub enum Submitted<'a> {
    /// A single value, or a list in its text form (a JSON array or comma-separated).
    Text(&'a str),
    /// A list as items; an empty list means "none", which differs from clearing.
    List(&'a [String]),
}

const ONE_VALUE: &str = "Enter one value, not a list.";
const NO_CREDENTIALS: &str = "Enter the address without a user name or password.";
const NO_SUCH_SETTING: &str = "This kind has no such setting.";
const NEEDS_LABEL: &str = "A connection needs a label.";
const CHANGED: &str = "Another program changed this since you started editing.";
const REMOVED: &str = "Another program removed this source.";
const REPLACED: &str = "Another program removed this source and added one of the same name.";
const UNKNOWN_BASE: &str = "The settings changed since they were read; read them again.";

/// The stored form of `value` for `key`, or what is wrong with it: `None` for a blank single
/// value, which clears the key. Items are trimmed and blank ones dropped; an issue about an
/// item names its place among the others.
pub fn normalize(
    key: ProviderConfigKey,
    value: Submitted<'_>,
) -> Result<Option<String>, Vec<ProviderConfigFieldIssueDto>> {
    let at_value = || ProviderConfigFieldRefDto::Value {
        key: key.name.to_string(),
    };
    match (key.shape, value) {
        (ProviderConfigShape::Single(_), Submitted::List(_)) => {
            Err(vec![issue(at_value(), ONE_VALUE)])
        }
        (ProviderConfigShape::Single(_), Submitted::Text(raw)) => {
            let raw = raw.trim();
            if raw.is_empty() {
                return Ok(None);
            }
            match new_value_problem(raw, key) {
                Some(message) => Err(vec![issue(at_value(), message)]),
                None => Ok(Some(raw.to_string())),
            }
        }
        (ProviderConfigShape::List(_), value) => {
            let items = match value {
                Submitted::List(items) => clean_config_list(items),
                Submitted::Text(raw) => parse_config_list(raw),
            };
            let issues = items
                .iter()
                .enumerate()
                .filter_map(|(index, item)| {
                    let message = new_value_problem(item, key)?;
                    let at = ProviderConfigFieldRefDto::Item {
                        key: key.name.to_string(),
                        index: u32::try_from(index).unwrap_or(u32::MAX),
                    };
                    Some(issue(at, message))
                })
                .collect::<Vec<_>>();
            if issues.is_empty() {
                Ok(Some(encode_config_list(&items)))
            } else {
                Err(issues)
            }
        }
    }
}

/// What a save or a removal was based on, as the writer's registry of the snapshots it handed
/// out knows the request's `basedOn`.
pub enum SaveBase {
    Known(EditBase),
    /// A snapshot no longer held, or one that did not have the connection.
    Unknown(ConnectionId),
}

impl SaveBase {
    /// The precondition the write checks under the lock; an unknown base is a conflict at once.
    pub fn precondition(self) -> Result<Precondition, Conflict> {
        match self {
            Self::Known(base) => Ok(Precondition::Unchanged(base)),
            Self::Unknown(connection) => Err(Conflict {
                connection,
                label: None,
                kind: ConflictKind::UnknownBase,
                fields: Vec::new(),
            }),
        }
    }
}

/// The fields a save changes, which its base must have seen as they are now.
pub fn touched_fields(request: &ProviderConfigSaveRequestDto) -> Vec<FieldId> {
    let keys = config_keys(&request.connection.source);
    let label = request.label.as_ref().map(|_| FieldId::Label);
    let values = request.values.iter().filter_map(|value| {
        keys.iter()
            .find(|key| key.name == value.key)
            .map(|key| FieldId::Value(key.name))
    });
    label.into_iter().chain(values).collect()
}

/// Every issue of a save, in request order: the label, then each value, items by index; then
/// what changed since its base, compared with `current`, the file as it is now (`None` without
/// a settings location). A check is advice: the file may change again before the save, whose
/// own precondition decides.
pub fn check_save(
    request: &ProviderConfigSaveRequestDto,
    base: SaveBase,
    current: Option<&ConfigFile>,
) -> ProviderConfigCheckResponseDto {
    let (changes, mut issues) = prepare_save(request);
    if issues.is_empty()
        && let Some(current) = current
    {
        issues = binding_issues(&changes, current);
        issues.extend(combined_issues(current, &changes));
    }
    let conflict = match (base.precondition(), current) {
        (Err(conflict), _) => Some(conflict),
        (Ok(precondition), Some(current)) => check_precondition(current, &precondition).err(),
        (Ok(_), None) => None,
    };
    let field_fix = current
        .filter(|_| conflict.is_none())
        .and_then(|current| draft_field_fix(current, &changes, &issues));
    issues.extend(conflict.iter().flat_map(conflict_issues));
    ProviderConfigCheckResponseDto { issues, field_fix }
}

fn draft_field_fix(
    current: &ConfigFile,
    changes: &SaveChanges,
    issues: &[ProviderConfigFieldIssueDto],
) -> Option<ProviderConfigFieldFixDto> {
    // The draft as it would be saved: which way of signing in, and the address, are read from
    // its values over the file's.
    let drafted = drafted_connection(current, changes)?;
    let setup = adapter(&changes.connection.source).credential_setup(drafted.values())?;
    let address = match setup.address_key() {
        Some(key)
            if issues.iter().any(|issue| {
                matches!(&issue.field, ProviderConfigFieldRefDto::Value { key: invalid } if invalid == key.name)
            }) =>
        {
            return None;
        }
        Some(key) => drafted.values().effective(key),
        None => None,
    };
    Some(ProviderConfigFieldFixDto {
        key: setup.token.name.to_owned(),
        action: setup.action(address.as_deref())?,
    })
}

/// The connection as `changes` would leave it in `current`; `None` when it is gone.
fn drafted_connection(current: &ConfigFile, changes: &SaveChanges) -> Option<Connection> {
    let mut drafted = current.clone();
    apply_save(&mut drafted, changes).ok()?;
    drafted
        .connections()
        .connections
        .into_iter()
        .find(|connection| connection.id == changes.connection)
}

/// What the kind finds wrong with the draft's values together, each at its setting.
fn combined_issues(
    current: &ConfigFile,
    changes: &SaveChanges,
) -> Vec<ProviderConfigFieldIssueDto> {
    let Some(drafted) = drafted_connection(current, changes) else {
        return Vec::new();
    };
    adapter(&changes.connection.source)
        .config_issues(drafted.values())
        .into_iter()
        .map(|(key, message)| {
            issue(
                ProviderConfigFieldRefDto::Value {
                    key: key.name.to_string(),
                },
                message,
            )
        })
        .collect()
}

/// A save that changes what a sealed secret is bound to (its server's address, Jira's TLS
/// setting) without the secret, or brings a secret its connection names no address for: the
/// issue sits at the secret's field, as the save would be refused for it.
fn binding_issues(changes: &SaveChanges, current: &ConfigFile) -> Vec<ProviderConfigFieldIssueDto> {
    let mut saved = current.clone();
    if apply_save(&mut saved, changes).is_err() {
        return Vec::new();
    }
    let issue = |secret: ProviderConfigKey, message: String| ProviderConfigFieldIssueDto {
        field: ProviderConfigFieldRefDto::Value {
            key: secret.name.to_string(),
        },
        problem: ProviderConfigIssueKindDto::Invalid,
        message,
    };
    let rebound = saved
        .rebound(current)
        .into_iter()
        .map(|(_, secret)| issue(secret, REBOUND.to_string()));
    let unbindable = saved.unbindable(current).map(|(id, secret, why)| {
        let address = match why {
            BindingError::NoOrigin { key } | BindingError::Unsupported { key } => {
                config_keys(&id.source)
                    .iter()
                    .find(|bound| bound.name == key)
                    .map_or(key, |bound| bound.label)
            }
        };
        issue(secret, format!("Set the {address} first."))
    });
    rebound.chain(unbindable).collect()
}

const REBOUND: &str = "Enter it again for the new address or TLS setting.";

/// A conflict as issues: one per changed field, or one for the connection as a whole.
pub fn conflict_issues(conflict: &Conflict) -> Vec<ProviderConfigFieldIssueDto> {
    let whole = |problem, message: &str| {
        vec![ProviderConfigFieldIssueDto {
            field: ProviderConfigFieldRefDto::Connection,
            problem,
            message: message.to_string(),
        }]
    };
    match conflict.kind {
        ConflictKind::Removed => whole(ProviderConfigIssueKindDto::Removed, REMOVED),
        ConflictKind::Replaced => whole(ProviderConfigIssueKindDto::Replaced, REPLACED),
        ConflictKind::UnknownBase => whole(ProviderConfigIssueKindDto::UnknownBase, UNKNOWN_BASE),
        ConflictKind::Changed => conflict
            .fields
            .iter()
            .map(|field| ProviderConfigFieldIssueDto {
                field: match field {
                    FieldId::Label => ProviderConfigFieldRefDto::Label,
                    FieldId::Value(key) => ProviderConfigFieldRefDto::Value {
                        key: (*key).to_string(),
                    },
                },
                problem: ProviderConfigIssueKindDto::Changed,
                message: CHANGED.to_string(),
            })
            .collect(),
    }
}

/// The pane's edits of one connection, checked against its kind's settings before the file is
/// read: the label, then each value in its stored form (`None` clears it).
pub struct SaveChanges {
    connection: ConnectionId,
    label: Option<String>,
    values: Vec<(ProviderConfigKey, Option<String>)>,
}

impl SaveChanges {
    /// Whether the save brings a secret, which needs the key read before the file is locked.
    pub fn brings_secret(&self) -> bool {
        self.values
            .iter()
            .any(|(key, value)| key.is_secret() && value.is_some())
    }
}

/// The edits of `request`, or `invalidRequest` with its first issue as `{field}: {message}`.
pub fn save_changes(request: &ProviderConfigSaveRequestDto) -> Result<SaveChanges, BackendError> {
    let (changes, issues) = prepare_save(request);
    if let Some(first) = issues.first() {
        let keys = config_keys(&request.connection.source);
        return Err(BackendError::invalid_request(format!(
            "{}: {}",
            field_label(&first.field, keys),
            first.message
        )));
    }
    Ok(changes)
}

/// One pass over `request`: valid edits in their stored form and every issue.
fn prepare_save(
    request: &ProviderConfigSaveRequestDto,
) -> (SaveChanges, Vec<ProviderConfigFieldIssueDto>) {
    let keys = config_keys(&request.connection.source);
    let mut issues = Vec::new();
    if request
        .label
        .as_deref()
        .is_some_and(|label| label.trim().is_empty())
    {
        issues.push(issue(ProviderConfigFieldRefDto::Label, NEEDS_LABEL));
    }
    let mut values = Vec::new();
    for value in &request.values {
        let Some(key) = keys.iter().copied().find(|key| key.name == value.key) else {
            let at = ProviderConfigFieldRefDto::Value {
                key: value.key.clone(),
            };
            issues.push(issue(at, NO_SUCH_SETTING));
            continue;
        };
        match value
            .value
            .as_ref()
            .map(|value| normalize(key, submitted(value)))
        {
            None => values.push((key, None)),
            Some(Ok(stored)) => values.push((key, stored)),
            Some(Err(found)) => issues.extend(found),
        }
    }
    (
        SaveChanges {
            connection: request.connection.clone(),
            label: request.label.clone(),
            values,
        },
        issues,
    )
}

/// Applies checked edits to the file as read under the config lock.
pub fn apply_save(file: &mut ConfigFile, changes: &SaveChanges) -> Result<(), ConfigEditError> {
    let id = &changes.connection;
    // Also when nothing changes: a save is no answer for a connection that is gone.
    file.require(id)?;
    if let Some(label) = &changes.label {
        file.rename(id, label)?;
    }
    for (key, raw) in &changes.values {
        file.set(id, *key, raw.as_deref())?;
    }
    Ok(())
}

pub fn apply_add(
    file: &mut ConfigFile,
    request: &AddConnectionRequestDto,
) -> Result<ConnectionId, ConfigEditError> {
    let location = match &request.wsl_distro {
        Some(distro) => ConnectionLocation::Wsl(distro.clone()),
        None => ConnectionLocation::Local,
    };
    file.add(&request.source, request.label.as_deref(), location)
}

/// Every kind, and `connections` with their fields as the settings show them, named by
/// `revision` (the writer's registry entry for the file they were read from).
/// `secrets` tells a secret sealed with another key than the one it holds; it is never asked
/// for a key.
pub fn build_snapshot(
    connections: &[Connection],
    current_os: &SupportedOs,
    revision: String,
    secrets: &Secrets,
) -> ProviderConfigSnapshotDto {
    let registry = provider_registry();
    let kinds = registry
        .iter()
        .map(|adapter| {
            let source = adapter.id();
            ProviderKindDto {
                label: source.label().to_string(),
                description: adapter.description().to_string(),
                multiple: adapter.instances() == Instances::Multiple,
                supported_os: adapter.supported_os().to_vec(),
                supported: adapter.supported_os().contains(current_os),
                wsl_distros: wsl_distros(&source, current_os),
                source,
            }
        })
        .collect();
    let connections = connections
        .iter()
        .filter_map(|connection| {
            let adapter = registry
                .iter()
                .find(|adapter| adapter.id() == *connection.source())?;
            let field_fix = adapter
                .credential_setup(connection.values())
                .and_then(|setup| Some((setup.token, setup.saved(connection)?)))
                .or_else(|| adapter.field_help());
            Some(ProviderConfigConnectionStateDto {
                connection: connection.id.clone(),
                label: connection.label.clone(),
                wsl_distro: connection.location.wsl_distro().map(str::to_string),
                fields: adapter
                    .config_requirements()
                    .iter()
                    .map(|key| ProviderConfigFieldStateDto {
                        key: key.name.to_string(),
                        label: key.label.to_string(),
                        placeholder: key.placeholder.map(str::to_owned),
                        required: key.required,
                        is_set: connection.values().get_stored(key.name).is_some(),
                        fix_action: field_fix
                            .as_ref()
                            .filter(|(token, _)| token == key)
                            .map(|(_, action)| action.clone()),
                        value: field_value(connection, *key, secrets),
                    })
                    .collect(),
            })
        })
        .collect();
    ProviderConfigSnapshotDto {
        revision,
        kinds,
        connections,
    }
}

/// A new value's problem: a value the file may hold, and for a URL no user name or password.
fn new_value_problem(raw: &str, key: ProviderConfigKey) -> Option<&'static str> {
    value_problem(raw, key).or_else(|| {
        (key.value_type() == ProviderConfigValueType::Url && url_with_credentials(raw))
            .then_some(NO_CREDENTIALS)
    })
}

fn submitted(value: &ProviderConfigValueDto) -> Submitted<'_> {
    match value {
        ProviderConfigValueDto::Text(text) => Submitted::Text(text),
        ProviderConfigValueDto::List(items) => Submitted::List(items),
    }
}

/// A value that does not fit its setting.
fn issue(field: ProviderConfigFieldRefDto, message: &str) -> ProviderConfigFieldIssueDto {
    ProviderConfigFieldIssueDto {
        field,
        problem: ProviderConfigIssueKindDto::Invalid,
        message: message.to_string(),
    }
}

/// The field as the settings name it, for a refused save's message.
fn field_label(field: &ProviderConfigFieldRefDto, keys: &[ProviderConfigKey]) -> String {
    let key_label = |name: &str| {
        keys.iter()
            .find(|key| key.name == name)
            .map_or_else(|| name.to_string(), |key| key.label.to_string())
    };
    match field {
        ProviderConfigFieldRefDto::Label => "Label".to_string(),
        ProviderConfigFieldRefDto::Value { key } => key_label(key),
        ProviderConfigFieldRefDto::Item { key, index } => {
            format!("{} item {}", key_label(key), index + 1)
        }
        ProviderConfigFieldRefDto::Connection => "Source".to_string(),
    }
}

fn wsl_distros(source: &Source, current_os: &SupportedOs) -> Vec<String> {
    if *source == Source::Git && *current_os == SupportedOs::Windows {
        return crate::provider::git::default_wsl_distros();
    }
    Vec::new()
}

/// The configured value with its type. An unset list shows the default the provider falls back
/// to, so the settings show what is actually used; a secret is never sent, only how it is
/// stored.
fn field_value(
    connection: &Connection,
    key: ProviderConfigKey,
    secrets: &Secrets,
) -> ProviderConfigFieldValueDto {
    let configured = connection
        .values()
        .get(key.name)
        .filter(|raw| !raw.trim().is_empty());
    match key.shape {
        ProviderConfigShape::Single(value_type) if key.is_secret() => {
            ProviderConfigFieldValueDto::Secret {
                value_type: value_type.into(),
                stored: stored_secret(connection, key, secrets),
            }
        }
        ProviderConfigShape::Single(ProviderConfigValueType::Bool) => {
            ProviderConfigFieldValueDto::Bool {
                reads_as: configured.as_deref().and_then(parse_bool),
                value: configured,
            }
        }
        ProviderConfigShape::Single(value_type) => ProviderConfigFieldValueDto::Single {
            value_type: value_type.into(),
            value: configured,
        },
        ProviderConfigShape::List(item_type) => ProviderConfigFieldValueDto::List {
            item_type: item_type.into(),
            items: match configured {
                Some(raw) => parse_config_list(&raw),
                None => default_list(connection, key),
            },
        },
    }
}

/// How a secret is stored, from the file and the key `secrets` already holds; a sealed value
/// that will not open for the table's current address says so (its binding tag, a hint only),
/// and one sealed with another key than the one held says that.
fn stored_secret(
    connection: &Connection,
    key: ProviderConfigKey,
    secrets: &Secrets,
) -> Option<SecretStoredDto> {
    let values = connection.values();
    let sealed = match values.get_stored(key.name)? {
        StoredValue::Text(text) if text.trim().is_empty() => return None,
        StoredValue::Text(_) => return Some(SecretStoredDto::PlainText),
        StoredValue::Sealed(StoredSecret::Unreadable {
            malformed: Malformed::Version,
            ..
        }) => return Some(SecretStoredDto::SavedByNewerVersion),
        StoredValue::Sealed(StoredSecret::Unreadable { .. }) => {
            return Some(SecretStoredDto::Unreadable);
        }
        StoredValue::Sealed(StoredSecret::Sealed(sealed)) => sealed,
    };
    let store = match sealed.store() {
        StoreKind::Os => SecretStoreKindDto::Os,
        StoreKind::File => SecretStoreKindDto::File,
    };
    let for_here =
        Binding::of(connection.source(), values).is_ok_and(|binding| sealed.sealed_for(&binding));
    let other_key = secrets
        .held(sealed.store())
        .is_some_and(|held| KeyId::of(&held) != sealed.key_id());
    Some(if !for_here {
        SecretStoredDto::SealedForOtherServer { store }
    } else if other_key {
        SecretStoredDto::SealedWithOtherKey { store }
    } else {
        SecretStoredDto::Sealed { store }
    })
}

fn default_list(connection: &Connection, key: ProviderConfigKey) -> Vec<String> {
    if *connection.source() != Source::Git || key != GIT_DIRS {
        return Vec::new();
    }
    match &connection.location {
        ConnectionLocation::Wsl(_) => vec![WSL_HOME.to_string()],
        ConnectionLocation::Local => default_git_root()
            .map(|root| vec![root.display().to_string()])
            .unwrap_or_default(),
    }
}
