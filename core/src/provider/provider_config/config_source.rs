use super::{ProviderConfigKey, RawValue};

pub trait ConfigSource: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;

    /// Whether `key` is in the source but holds nothing a reader takes, so [`Self::get`] has no
    /// value for it and no default may stand in for it either.
    fn unreadable(&self, _key: &str) -> bool {
        false
    }

    /// The value in effect for `key`: [`ProviderConfigKey::effective`] over [`Self::get`].
    fn effective(&self, key: ProviderConfigKey) -> Option<String> {
        let text = self.get(key.name);
        key.effective(raw(self.unreadable(key.name), text.as_deref()))
            .map(str::to_owned)
    }

    /// Whether `key`'s default stands in for its value here: [`ProviderConfigKey::falls_back`].
    fn falls_back(&self, key: ProviderConfigKey) -> bool {
        let text = self.get(key.name);
        key.falls_back(raw(self.unreadable(key.name), text.as_deref()))
    }
}

fn raw(unreadable: bool, text: Option<&str>) -> RawValue<'_> {
    if unreadable {
        RawValue::Unreadable
    } else {
        RawValue::from(text)
    }
}
