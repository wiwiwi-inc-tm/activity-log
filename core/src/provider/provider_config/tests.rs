use std::num::{IntErrorKind, ParseIntError};

use super::{ProviderConfigShape, ProviderConfigValueType, RawValue};
use crate::provider::{
    connection::{ConnectionValues, StoredValue},
    provider_context::ProviderContext,
};

crate::provider_config! {
    struct ExampleConfig {
        token => EXAMPLE_TOKEN "Token": Password [account],
        files => EXAMPLE_FILES "Files": [String],
    }
}

crate::provider_config! {
    struct DefaultedConfig {
        url => DEFAULTED_URL "Server": Url = "https://server.example.test" [account, binds],
        hinted => HINTED_URL "Hinted": Url = "https://hinted.example.test" placeholder "https://your.server",
        plain => PLAIN_URL "Plain": Url,
        limit => DEFAULTED_LIMIT "Limit": Int = 30,
    }
}

fn values(pairs: &[(&str, Option<&str>)]) -> ConnectionValues {
    ConnectionValues::new(
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.map(str::to_owned)))
            .collect(),
    )
}

#[test]
fn a_default_makes_its_key_optional_and_is_its_placeholder() {
    const { assert!(!DEFAULTED_URL.required) };
    assert_eq!(DEFAULTED_URL.default, Some("https://server.example.test"));
    assert_eq!(
        DEFAULTED_URL.placeholder,
        Some("https://server.example.test")
    );
    assert_eq!(HINTED_URL.placeholder, Some("https://your.server"));
    assert_eq!(HINTED_URL.default, Some("https://hinted.example.test"));
    const { assert!(PLAIN_URL.required && PLAIN_URL.default.is_none()) };
}

#[test]
fn effective_fills_the_default_in_only_where_a_key_has_one() {
    assert_eq!(
        DEFAULTED_URL.effective(RawValue::Unset),
        Some("https://server.example.test")
    );
    assert_eq!(
        DEFAULTED_URL.effective(RawValue::Text("  ")),
        Some("https://server.example.test")
    );
    assert_eq!(
        DEFAULTED_URL.effective(RawValue::Text("https://other.example.test")),
        Some("https://other.example.test")
    );
    assert_eq!(PLAIN_URL.effective(RawValue::Unset), None);
    assert_eq!(PLAIN_URL.effective(RawValue::Text("")), Some(""));
}

/// A value the file holds but no reader takes is not unset: the address written there is not
/// the default's, so the default never stands in for it.
#[test]
fn a_default_never_stands_in_for_an_unreadable_value() {
    assert!(!DEFAULTED_URL.falls_back(RawValue::Unreadable));
    assert_eq!(DEFAULTED_URL.effective(RawValue::Unreadable), None);
    assert_eq!(PLAIN_URL.effective(RawValue::Unreadable), None);
}

#[test]
fn a_defaulted_key_that_does_not_read_leaves_the_connection_not_configured() {
    let requirements = DefaultedConfig::binding().requirements;
    let values = ConnectionValues::read(
        [(
            "PLAIN_URL".to_owned(),
            Some(StoredValue::Text("https://plain.example.test".to_owned())),
        )]
        .into(),
        ["DEFAULTED_URL".to_owned()].into(),
    );
    let mut context = ProviderContext::resolve(&values, requirements);
    assert_eq!(
        context.missing_required_keys(requirements),
        vec!["DEFAULTED_URL"]
    );
    assert!((DefaultedConfig::binding().resolve)(&mut context).is_err());
}

#[test]
fn a_defaulted_key_resolves_and_fingerprints_as_its_default() {
    let requirements = DefaultedConfig::binding().requirements;
    let resolved = |stored: Option<&str>| {
        let values = values(&[
            ("DEFAULTED_URL", stored),
            ("PLAIN_URL", Some("https://plain.example.test")),
        ]);
        let mut context = ProviderContext::resolve(&values, requirements);
        assert!(context.missing_required_keys(requirements).is_empty());
        let fingerprint = context.fingerprint(requirements).unwrap();
        (DefaultedConfig::binding().resolve)(&mut context).unwrap();
        let config = context.config::<DefaultedConfig>().unwrap();
        (config.url.clone(), config.hinted.clone(), fingerprint)
    };
    let (unset_url, hinted, unset_print) = resolved(None);
    assert_eq!(unset_url, "https://server.example.test");
    assert_eq!(hinted, "https://hinted.example.test");
    let (blank_url, _, blank_print) = resolved(Some(""));
    assert_eq!(blank_url, "https://server.example.test");
    let (_, _, explicit_print) = resolved(Some("https://server.example.test/"));
    assert_eq!(unset_print, explicit_print);
    assert_eq!(blank_print, explicit_print);
    let (_, _, other_print) = resolved(Some("https://other.example.test"));
    assert_ne!(other_print, explicit_print);
}

#[test]
fn a_key_without_a_default_is_still_missing_when_unset() {
    let requirements = DefaultedConfig::binding().requirements;
    let context = ProviderContext::resolve(&values(&[]), requirements);
    assert_eq!(
        context.missing_required_keys(requirements),
        vec!["PLAIN_URL"]
    );
}

#[test]
fn macro_string_lists_preserve_unset_and_empty_values() {
    let binding = ExampleConfig::binding();
    let [token, files] = binding.requirements else {
        panic!("expected a token and a file list");
    };
    assert!(token.is_secret() && token.account);
    assert!(!files.required);
    assert_eq!(
        files.shape,
        ProviderConfigShape::List(ProviderConfigValueType::String)
    );

    for (stored, expected) in [
        (None, None),
        (Some("[]"), Some(vec![])),
        (Some(r#"["first","second"]"#), Some(vec!["first", "second"])),
    ] {
        let values = ConnectionValues::new(
            [
                (token.name.to_owned(), Some("test-secret".to_owned())),
                (files.name.to_owned(), stored.map(str::to_owned)),
            ]
            .into(),
        );
        let mut context = ProviderContext::resolve(&values, binding.requirements);
        assert!(
            context
                .missing_required_keys(binding.requirements)
                .is_empty()
        );
        (binding.resolve)(&mut context).unwrap();
        let parsed = context.config::<ExampleConfig>().unwrap();
        assert_eq!(parsed.token, "test-secret");
        assert_eq!(
            parsed.files,
            expected.map(|items| { items.into_iter().map(str::to_owned).collect() })
        );
        assert!(!format!("{parsed:?}").contains("test-secret"));
    }
}

/// An `Int` key's default stands in only where the value is unset or blank: a value that is no
/// number fails to resolve, never read as the default.
#[test]
fn an_int_default_stands_in_only_for_an_unset_value() {
    const { assert!(!DEFAULTED_LIMIT.required) };
    assert_eq!(DEFAULTED_LIMIT.default, Some("30"));
    let requirements = DefaultedConfig::binding().requirements;
    let resolved = |limit: Option<&str>| {
        let values = values(&[
            ("PLAIN_URL", Some("https://plain.example.test")),
            ("DEFAULTED_LIMIT", limit),
        ]);
        let mut context = ProviderContext::resolve(&values, requirements);
        (DefaultedConfig::binding().resolve)(&mut context)
            .map(|()| context.config::<DefaultedConfig>().unwrap().limit)
    };
    assert_eq!(resolved(None).unwrap(), 30);
    assert_eq!(resolved(Some(" ")).unwrap(), 30);
    assert_eq!(resolved(Some("12")).unwrap(), 12);
    let error = resolved(Some("many")).unwrap_err();
    let cause = error
        .downcast_ref::<ParseIntError>()
        .expect("a value that is no number fails as one");
    assert_eq!(cause.kind(), &IntErrorKind::InvalidDigit);
}

crate::provider_config! {
    struct OptionalConfig {
        url => OPTIONAL_URL "Url": Url,
        email => OPTIONAL_EMAIL "Email": Email [account, optional],
    }
}

#[test]
fn an_optional_value_is_an_option_and_never_a_blank_string() {
    let binding = OptionalConfig::binding();
    let [url, email] = binding.requirements else {
        panic!("expected a url and an email");
    };
    assert!(url.required && !url.optional);
    assert!(!email.required && email.optional && email.account && !email.binds);
    assert_eq!(
        email.shape,
        ProviderConfigShape::Single(ProviderConfigValueType::Email)
    );
    for (stored, expected) in [
        (None, None),
        (Some(""), None),
        (Some("  "), None),
        (Some(" someone@example.com "), Some("someone@example.com")),
    ] {
        let values = ConnectionValues::new(
            [
                (url.name.to_owned(), Some("https://example.org".to_owned())),
                (email.name.to_owned(), stored.map(str::to_owned)),
            ]
            .into(),
        );
        let mut context = ProviderContext::resolve(&values, binding.requirements);
        assert!(
            context
                .missing_required_keys(binding.requirements)
                .is_empty()
        );
        (binding.resolve)(&mut context).unwrap();
        let parsed = context.config::<OptionalConfig>().unwrap();
        assert_eq!(parsed.email.as_deref(), expected, "{stored:?}");
    }
}
