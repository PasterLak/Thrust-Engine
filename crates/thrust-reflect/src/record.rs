use crate::shape_with;
use serde_json::Value;
use thrust_core::{Error, Result};

pub trait Reflect: Sized + 'static {
    fn kind() -> String;
    fn show(&self) -> Value;
    fn parse(value: &Value) -> Result<Self>;
    fn encode(&self, out: &mut Vec<u8>);
    fn decode(input: &mut &[u8]) -> Result<Self>;

    fn shape() -> u64 {
        shape_with::<Self>(&[])
    }

    fn adapt(old: Option<&Value>) -> Result<Self> {
        old.and_then(|old| Self::parse(old).ok()).ok_or_else(|| {
            Error::new(
                "reflect.no_default",
                format_args!("no old value fits {} and it has no default", Self::kind()),
            )
        })
    }

    fn pick(&self, path: &[&str]) -> Option<Value> {
        let mut value = self.show();
        for step in path {
            value = match &mut value {
                Value::Array(items) => items.get_mut(step.parse::<usize>().ok()?)?.take(),
                Value::Object(fields) => fields.get_mut(*step)?.take(),
                _ => return None,
            };
        }
        Some(value)
    }

    fn patch(&mut self, value: &Value) -> Result<()> {
        *self = Self::parse(value)?;
        Ok(())
    }
}

#[macro_export]
macro_rules! reflect {
    (struct $name:ident { $($field:ident),+ $(,)? }) => {
        impl $crate::Reflect for $name {
            fn kind() -> String {
                let fields = [$(format!(
                    "{}: {}",
                    stringify!($field),
                    $crate::kind_of(|value: &Self| &value.$field)
                )),+];
                format!("{{{}}}", fields.join(", "))
            }

            fn show(&self) -> $crate::Value {
                let mut fields = $crate::object();
                $(fields.insert(stringify!($field).into(), $crate::Reflect::show(&self.$field));)+
                $crate::Value::Object(fields)
            }

            fn parse(value: &$crate::Value) -> $crate::Result<Self> {
                $crate::patch_fields(value, &[$(stringify!($field)),+], |_, _| Ok(()))?;
                Ok(Self { $($field: $crate::field(value, stringify!($field))?),+ })
            }

            fn encode(&self, out: &mut Vec<u8>) {
                $($crate::Reflect::encode(&self.$field, out);)+
            }

            fn decode(input: &mut &[u8]) -> $crate::Result<Self> {
                Ok(Self { $($field: $crate::Reflect::decode(input)?),+ })
            }

            fn shape() -> u64 {
                $crate::shape_with::<Self>(&[$(
                    $crate::name_hash(stringify!($field)),
                    ::std::mem::offset_of!(Self, $field) as u64,
                    $crate::shape_of(|value: &Self| &value.$field)
                ),+])
            }

            fn adapt(old: Option<&$crate::Value>) -> $crate::Result<Self> {
                Ok(Self { $($field: $crate::adapt_field(old, stringify!($field))?),+ })
            }

            fn pick(&self, path: &[&str]) -> Option<$crate::Value> {
                let Some((first, rest)) = path.split_first() else {
                    return Some($crate::Reflect::show(self));
                };
                $(if *first == stringify!($field) {
                    return $crate::Reflect::pick(&self.$field, rest);
                })+
                None
            }

            fn patch(&mut self, value: &$crate::Value) -> $crate::Result<()> {
                let known = [$(stringify!($field)),+];
                if value.as_object().is_some_and(|fields| fields.len() == 1) {
                    return $crate::patch_fields(value, &known, |name, value| {
                        $(if name == stringify!($field) {
                            return $crate::Reflect::patch(&mut self.$field, value);
                        })+
                        Ok(())
                    });
                }
                $crate::patch_fields(value, &known, |_, _| Ok(()))?;
                let mut bytes = Vec::new();
                $crate::Reflect::encode(self, &mut bytes);
                let mut next: Self = $crate::Reflect::decode(&mut bytes.as_slice())?;
                $crate::patch_fields(value, &known, |name, value| {
                    $(if name == stringify!($field) {
                        return $crate::Reflect::patch(&mut next.$field, value);
                    })+
                    Ok(())
                })?;
                *self = next;
                Ok(())
            }
        }
    };
    (struct $name:ident($field:ident)) => {
        impl $crate::Reflect for $name {
            fn kind() -> String {
                $crate::kind_of(|Self($field): &Self| $field)
            }

            fn show(&self) -> $crate::Value {
                $crate::Reflect::show(&self.0)
            }

            fn parse(value: &$crate::Value) -> $crate::Result<Self> {
                $crate::Reflect::parse(value).map(Self)
            }

            fn encode(&self, out: &mut Vec<u8>) {
                $crate::Reflect::encode(&self.0, out);
            }

            fn decode(input: &mut &[u8]) -> $crate::Result<Self> {
                $crate::Reflect::decode(input).map(Self)
            }

            fn shape() -> u64 {
                $crate::shape_with::<Self>(&[$crate::shape_of(|Self($field): &Self| $field)])
            }

            fn adapt(old: Option<&$crate::Value>) -> $crate::Result<Self> {
                $crate::Reflect::adapt(old).map(Self)
            }

            fn pick(&self, path: &[&str]) -> Option<$crate::Value> {
                $crate::Reflect::pick(&self.0, path)
            }

            fn patch(&mut self, value: &$crate::Value) -> $crate::Result<()> {
                $crate::Reflect::patch(&mut self.0, value)
            }
        }
    };
    (struct $name:ident) => {
        impl $crate::Reflect for $name {
            fn kind() -> String {
                "{}".into()
            }

            fn show(&self) -> $crate::Value {
                $crate::Value::Object($crate::object())
            }

            fn parse(value: &$crate::Value) -> $crate::Result<Self> {
                $crate::patch_fields(value, &[], |_, _| Ok(()))?;
                Ok(Self)
            }

            fn encode(&self, _: &mut Vec<u8>) {}

            fn decode(_: &mut &[u8]) -> $crate::Result<Self> {
                Ok(Self)
            }

            fn adapt(_: Option<&$crate::Value>) -> $crate::Result<Self> {
                Ok(Self)
            }
        }
    };
    (enum $name:ident { $($choice:ident),+ $(,)? }) => {
        impl $crate::Reflect for $name {
            fn kind() -> String {
                [$(stringify!($choice)),+].join("|")
            }

            fn show(&self) -> $crate::Value {
                match self {
                    $(Self::$choice => stringify!($choice).into(),)+
                }
            }

            fn parse(value: &$crate::Value) -> $crate::Result<Self> {
                let known = [$(stringify!($choice)),+];
                let choices = [$(|| Self::$choice),+];
                $crate::choice(value, &known).map(|index| choices[index]())
            }

            fn encode(&self, out: &mut Vec<u8>) {
                let known = [$(stringify!($choice)),+];
                let name = match self {
                    $(Self::$choice => stringify!($choice),)+
                };
                let index = known.iter().position(|choice| *choice == name).unwrap_or(0);
                $crate::Reflect::encode(&(index as u32), out);
            }

            fn decode(input: &mut &[u8]) -> $crate::Result<Self> {
                let choices = [$(|| Self::$choice),+];
                let index: u32 = $crate::Reflect::decode(input)?;
                choices
                    .get(index as usize)
                    .map(|choice| choice())
                    .ok_or_else($crate::unknown_choice)
            }

            fn shape() -> u64 {
                $crate::shape_with::<Self>(&[$(Self::$choice as u64),+])
            }

            fn adapt(old: Option<&$crate::Value>) -> $crate::Result<Self> {
                let first = [$(|| Self::$choice),+][0];
                Ok(old.and_then(|old| Self::parse(old).ok()).unwrap_or_else(first))
            }
        }
    };
}
