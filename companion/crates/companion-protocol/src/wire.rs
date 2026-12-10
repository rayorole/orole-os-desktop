//! What all message types share.

use std::{fmt, time::Duration};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{DeserializeOwned, IgnoredAny},
};
use serde_json::Value;

/// One method of the daemon.
pub trait Method {
    const NAME: &'static str;
    /// How long to wait for the answer.
    const TIMEOUT: Duration = Duration::from_secs(30);
    type Params: Serialize;
    type Result: DeserializeOwned;

    /// Reads the result of a reply. Use this instead of serde: Go sends an empty list as null.
    fn decode(result: Value) -> Result<Self::Result, serde_json::Error> {
        serde_json::from_value(result)
    }
}

/// For calls that first wait for an approval (five minutes) or a sign-in, as in `internal/app/bridge.go`.
pub(crate) const SLOW: Duration = Duration::from_secs(16 * 60);

/// No parameters, or a result without content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "IgnoredAny")]
pub struct Empty {}

impl From<IgnoredAny> for Empty {
    fn from(_: IgnoredAny) -> Self {
        Self {}
    }
}

/// Text that must never reach a log.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for Secret {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl From<&str> for Secret {
    fn from(text: &str) -> Self {
        Self(text.into())
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<secret>")
    }
}

pub(crate) fn null_is_default<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(
    d: D,
) -> Result<T, D::Error> {
    Option::deserialize(d).map(Option::unwrap_or_default)
}

pub(crate) fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// Structs as the daemon writes them. Go leaves the fields in `omit` out when they are empty.
/// `keep` collects the fields this version does not know, so that saving a value does not drop them.
macro_rules! wire {
    ($(
        $(#[$meta:meta])*
        struct $name:ident { $($(#[$m:meta])* $field:ident: $type:ty,)* }
        $(omit { $($(#[$om:meta])* $omitted:ident: $omitted_type:ty,)* })?
        $(keep $extra:ident)?
    )*) => {$(
        $(#[$meta])*
        #[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        pub struct $name {
            $(
                $(#[$m])*
                #[serde(deserialize_with = "crate::wire::null_is_default")]
                pub $field: $type,
            )*
            $($(
                $(#[$om])*
                #[serde(
                    deserialize_with = "crate::wire::null_is_default",
                    skip_serializing_if = "crate::wire::is_default"
                )]
                pub $omitted: $omitted_type,
            )*)?
            $(
                /// Fields this version does not know; sent back unchanged.
                #[serde(flatten)]
                pub $extra: serde_json::Map<String, serde_json::Value>,
            )?
        }
    )*};
}

/// Text with a fixed set of values; a value of a newer daemon is kept in `Other`.
macro_rules! text_enum {
    ($(
        $(#[$meta:meta])*
        enum $name:ident { $($(#[$m:meta])* $variant:ident $text:literal,)* }
    )*) => {$(
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        #[serde(from = "String", into = "String")]
        pub enum $name {
            $($(#[$m])* $variant,)*
            Other(String),
        }

        impl $name {
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $text,)*
                    Self::Other(text) => text,
                }
            }
        }

        impl From<String> for $name {
            fn from(text: String) -> Self {
                match text.as_str() {
                    $($text => Self::$variant,)*
                    _ => Self::Other(text),
                }
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                match value {
                    $name::Other(text) => text,
                    known => known.as_str().into(),
                }
            }
        }

        impl Default for $name {
            fn default() -> Self {
                String::new().into()
            }
        }
    )*};
}

/// `Name "daemon.method" Params => Result;`, with `[T]` for a list and `slow` for a long [`Method::TIMEOUT`].
macro_rules! methods {
    (@slow) => { const TIMEOUT: std::time::Duration = crate::wire::SLOW; };
    (@result [$item:ident]) => {
        type Result = Vec<$item>;

        fn decode(result: serde_json::Value) -> Result<Self::Result, serde_json::Error> {
            crate::wire::null_is_default(result)
        }
    };
    (@result $result:ident) => { type Result = $result; };
    ($($name:ident $method:literal $params:ty => $result:tt $($slow:ident)?;)*) => {$(
        #[derive(Clone, Copy, Debug)]
        pub struct $name;

        impl crate::Method for $name {
            const NAME: &'static str = $method;
            type Params = $params;
            $(methods!(@$slow);)?
            methods!(@result $result);
        }
    )*};
}

wire! {
    /// Points at one thing: a bot, a task, a file, depending on the method or event.
    struct Id { id: String, }
}

impl Id {
    pub fn new(id: impl Into<String>) -> Self {
        Self { id: id.into() }
    }
}
