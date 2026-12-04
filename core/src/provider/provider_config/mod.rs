mod config_source;
mod key;
mod resolve;
mod resolved_config;

#[cfg(test)]
mod tests;

pub use config_source::ConfigSource;
pub use key::{
    ConfigValueCheck, ProviderConfigKey, ProviderConfigShape, ProviderConfigValueType, RawValue,
};
pub use resolve::{ConfigBinding, ProviderConfigResolve, shown_unless_secret};
pub(crate) use resolved_config::parse_bool;
pub use resolved_config::{
    ProviderConfig, clean_config_list, encode_config_list, parse_config_list,
    provider_config_key_accepts, provider_config_value_matches_type, url_for_debug,
    url_with_credentials, value_problem,
};
