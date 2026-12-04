use anyhow::Result;

use super::{ProviderConfig, ProviderConfigKey};
use crate::provider::provider_context::ProviderContext;

pub trait ProviderConfigResolve: Sized + Send + Sync + Clone + std::fmt::Debug + 'static {
    fn requirements() -> &'static [ProviderConfigKey];
    fn from_config(config: &ProviderConfig) -> Result<Self>;
}

#[derive(Clone, Copy)]
pub struct ConfigBinding {
    pub requirements: &'static [ProviderConfigKey],
    pub resolve: fn(&mut ProviderContext) -> Result<()>,
}

impl ConfigBinding {
    pub fn of<T: ProviderConfigResolve>() -> Self {
        fn resolve_typed<T: ProviderConfigResolve>(ctx: &mut ProviderContext) -> Result<()> {
            ctx.with_typed::<T>()
        }
        Self {
            requirements: T::requirements(),
            resolve: resolve_typed::<T>,
        }
    }
}

/// `value` for a `Debug` print, or `<redacted>` when `key` is a secret (`provider_config!`).
#[doc(hidden)]
pub fn shown_unless_secret(
    key: ProviderConfigKey,
    value: &dyn std::fmt::Debug,
) -> &dyn std::fmt::Debug {
    if key.is_secret() {
        &"<redacted>"
    } else {
        value
    }
}

/// Declares a kind's settings: each a key with its wire name, label, type and marks.
///
/// `= "default"` is the value an unset or blank key stands for (`ProviderConfigKey::effective`):
/// the key is not required, the default is its placeholder unless one is given, and it is never
/// written into the file:
///
/// ```
/// activity_log_core::provider_config! {
///     struct Example {
///         url => EXAMPLE_URL "Url": Url = "https://example.org" [binds],
///     }
/// }
/// ```
///
/// `[optional]` is for a single `String` or `Email` without a default, read as an `Option`:
///
/// ```
/// activity_log_core::provider_config! {
///     struct Example {
///         note => EXAMPLE_NOTE "Note": String [optional],
///     }
/// }
/// ```
///
/// Any other type it cannot build, and the macro refuses it:
///
/// ```compile_fail
/// activity_log_core::provider_config! {
///     struct Example {
///         url => EXAMPLE_URL "Url": Url [optional],
///     }
/// }
/// ```
///
/// A default makes a value that is never unset, so `[optional]` with one is refused too:
///
/// ```compile_fail
/// activity_log_core::provider_config! {
///     struct Example {
///         note => EXAMPLE_NOTE "Note": String = "none" [optional],
///     }
/// }
/// ```
///
/// A `Bool` has no default: unset reads as `false` everywhere, and the settings' switch shows
/// what a value reads as, so a default would make the switch and the connection disagree:
///
/// ```compile_fail
/// activity_log_core::provider_config! {
///     struct Example {
///         insecure => EXAMPLE_INSECURE "Insecure": Bool = "true",
///     }
/// }
/// ```
#[macro_export]
macro_rules! provider_config {
    (
        $vis:vis struct $name:ident {
            $(
                $field_vis:vis $field:ident => $key:ident $label:literal : $vtype:tt
                    $( = $default:literal )? $( [ $( $mark:ident ),+ ] )?
                    $( placeholder $placeholder:literal )?
                    $( check $check:ident )?
            ),* $(,)?
        }
    ) => {
        $(
            pub const $key: $crate::provider::provider_config::ProviderConfigKey =
                $crate::provider::provider_config::ProviderConfigKey {
                    name: stringify!($key),
                    label: $label,
                    placeholder: $crate::provider_config!(@placeholder [$( $placeholder )?] [$( $default )?]),
                    default: $crate::provider_config!(@default $( $default )?),
                    check: $crate::provider_config!(@check $( $check )?),
                    required: $crate::provider_config!(@required $vtype $( , $default )? ; $( $( $mark )+ )?),
                    shape: $crate::provider_config!(@shape $vtype),
                    account: $crate::provider_config!(@account $( $( $mark )+ )?),
                    binds: $crate::provider_config!(@binds $( $( $mark )+ )?),
                    optional: $crate::provider_config!(@optional $( $( $mark )+ )?),
                };
            $( $( $crate::provider_config!(@mark $mark); )+ )?
        )*

        #[derive(Clone)]
        $vis struct $name {
            $( $field_vis $field: $crate::provider_config!(@field_type $vtype $( , $default )? ; $( $( $mark )+ )?), )*
        }

        impl ::std::fmt::Debug for $name {
            // Secrets are never printed.
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.debug_struct(stringify!($name))
                    $(
                        .field(
                            stringify!($field),
                            $crate::provider::provider_config::shown_unless_secret(
                                $key,
                                $crate::provider_config!(@debug self.$field, $vtype),
                            ),
                        )
                    )*
                    .finish()
            }
        }

        impl $crate::provider::provider_config::ProviderConfigResolve for $name {
            fn requirements() -> &'static [$crate::provider::provider_config::ProviderConfigKey] {
                &[ $( $key ),* ]
            }

            fn from_config(
                config: &$crate::provider::provider_config::ProviderConfig,
            ) -> ::anyhow::Result<Self> {
                Ok(Self {
                    $( $field: $crate::provider_config!(@resolve config, $key, $vtype $( , $default )? ; $( $( $mark )+ )?), )*
                })
            }
        }

        impl $name {
            pub fn binding() -> $crate::provider::provider_config::ConfigBinding {
                $crate::provider::provider_config::ConfigBinding::of::<Self>()
            }
        }
    };

    // ── Key shape and value type ──────────────────────────────────────────
    (@shape [String]) => {
        $crate::provider::provider_config::ProviderConfigShape::List(
            $crate::provider_config!(@value_type String),
        )
    };
    (@shape $vtype:ident) => {
        $crate::provider::provider_config::ProviderConfigShape::Single(
            $crate::provider_config!(@value_type $vtype),
        )
    };
    (@value_type String)   => { $crate::provider::provider_config::ProviderConfigValueType::String };
    (@value_type Url)      => { $crate::provider::provider_config::ProviderConfigValueType::Url };
    (@value_type Password) => { $crate::provider::provider_config::ProviderConfigValueType::Password };
    (@value_type Email)    => { $crate::provider::provider_config::ProviderConfigValueType::Email };
    (@value_type Int)      => { $crate::provider::provider_config::ProviderConfigValueType::Int };
    (@value_type Bool)     => { $crate::provider::provider_config::ProviderConfigValueType::Bool };

    // ── Marks: `url => GITLAB_URL: Url [account, binds]` ─────────────────
    // Each mark is one of these; another does not compile.
    (@mark account) => {};
    (@mark binds) => {};
    (@mark optional) => {};
    // An explicit placeholder, else the default: the default is written once.
    (@placeholder [] []) => { None };
    (@placeholder [$value:literal] [$( $default:literal )?]) => { Some($value) };
    (@placeholder [] [$default:literal]) => { Some(concat!($default)) };
    (@default) => { None };
    (@default $default:literal) => { Some(concat!($default)) };
    (@check) => { None };
    (@check $value:ident) => { Some($crate::provider::provider_config::ConfigValueCheck::$value) };
    (@account) => { false };
    (@account account $( $rest:ident )*) => { true };
    (@account $other:ident $( $rest:ident )*) => { $crate::provider_config!(@account $( $rest )*) };
    (@binds) => { false };
    (@binds binds $( $rest:ident )*) => { true };
    (@binds $other:ident $( $rest:ident )*) => { $crate::provider_config!(@binds $( $rest )*) };
    (@optional) => { false };
    (@optional optional $( $rest:ident )*) => { true };
    (@optional $other:ident $( $rest:ident )*) => { $crate::provider_config!(@optional $( $rest )*) };

    // ── Required inference ────────────────────────────────────────────────
    // `[optional]` is for a single text or email value without a default: one `Option`.
    (@required String ; optional $( $rest:ident )*) => { false };
    (@required Email ; optional $( $rest:ident )*) => { false };
    (@required $vtype:tt $( , $default:literal )? ; optional $( $rest:ident )*) => {
        compile_error!("`optional` is for a single String or Email value without a default")
    };
    (@required $vtype:tt $( , $default:literal )? ; $other:ident $( $rest:ident )*) => {
        $crate::provider_config!(@required $vtype $( , $default )? ; $( $rest )*)
    };
    (@required $vtype:tt $( , $default:literal )? ;) => {
        $crate::provider_config!(@required $vtype $( , $default )?)
    };
    (@required Bool)                  => { false };
    // Unset reads as `false` everywhere a bool is read, so a default would make the settings'
    // switch show one value while the connection runs with another.
    (@required Bool , $default:literal) => {
        compile_error!("a `Bool` setting has no default: unset reads as `false`")
    };
    (@required [String])              => { false };
    (@required $vtype:ident , $default:literal) => { false };
    (@required $vtype:ident)          => { true };

    // ── Debug value (a secret's is never read: `is_secret` above) ────────
    (@debug $value:expr, Url) => { &$crate::provider::provider_config::url_for_debug(&$value) };
    (@debug $value:expr, $vtype:tt) => { &$value };

    // ── Rust field type ───────────────────────────────────────────────────
    (@field_type String ; optional $( $rest:ident )*) => { Option<String> };
    (@field_type Email ; optional $( $rest:ident )*) => { Option<String> };
    (@field_type $vtype:tt $( , $default:literal )? ; optional $( $rest:ident )*) => {
        compile_error!("`optional` is for a single String or Email value without a default")
    };
    (@field_type $vtype:tt $( , $default:literal )? ; $other:ident $( $rest:ident )*) => {
        $crate::provider_config!(@field_type $vtype $( , $default )? ; $( $rest )*)
    };
    // A default changes no field's type: the value in effect is read as one without.
    (@field_type $vtype:tt $( , $default:literal )? ;) => {
        $crate::provider_config!(@field_type $vtype)
    };
    (@field_type Bool)          => { bool };
    (@field_type [String])      => { Option<Vec<String>> };
    (@field_type Int)           => { i64 };
    (@field_type $vtype:ident)  => { String };

    // ── from_config resolution ────────────────────────────────────────────
    (@resolve $config:ident, $key:ident, $vtype:ident ; optional $( $rest:ident )*) => {
        $config.optional($key)
    };
    (@resolve $config:ident, $key:ident, $vtype:tt $( , $default:literal )? ; $other:ident $( $rest:ident )*) => {
        $crate::provider_config!(@resolve $config, $key, $vtype $( , $default )? ; $( $rest )*)
    };
    (@resolve $config:ident, $key:ident, $vtype:tt $( , $default:literal )? ;) => {
        $crate::provider_config!(@resolve $config, $key, $vtype)
    };
    (@resolve $config:ident, $key:ident, Bool) => {
        $config.bool($key)
    };
    (@resolve $config:ident, $key:ident, [String]) => {
        $config.list($key)
    };
    // A key with a default resolves as one without: `ProviderConfig::resolve` filled the
    // default in where the value is unset or blank (`ProviderConfigKey::effective`). A value
    // that is set stays as written, so an `Int` key whose value is no number fails to resolve
    // (the connection is not configured) rather than fall back to its default.
    (@resolve $config:ident, $key:ident, Int) => {
        $config.require($key)?.parse::<i64>()?
    };
    (@resolve $config:ident, $key:ident, $vtype:ident) => {
        $config.require($key)?.to_string()
    };
}
