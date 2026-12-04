use super::ProviderConfigKey;

pub trait ConfigSource: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;

    /// The value in effect for `key`: [`ProviderConfigKey::effective`] over [`Self::get`].
    fn effective(&self, key: ProviderConfigKey) -> Option<String> {
        let raw = self.get(key.name);
        key.effective(raw.as_deref()).map(str::to_owned)
    }
}
