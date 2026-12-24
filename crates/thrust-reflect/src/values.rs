use crate::Reflect;
use crate::fields::{mismatch, shape_with};
use serde_json::Value;
use thrust_core::math::{Quat, Vec2, Vec3, Vec4};
use thrust_core::{Error, Result};
use thrust_ecs::Entity;

fn take<'a>(input: &mut &'a [u8], bytes: usize) -> Result<&'a [u8]> {
    input
        .split_off(..bytes)
        .ok_or_else(|| Error::new("reflect.damaged", "the data ends too early"))
}

macro_rules! bytes_of {
    ($name:ty) => {
        fn encode(&self, out: &mut Vec<u8>) {
            out.extend_from_slice(&self.to_le_bytes());
        }

        fn decode(input: &mut &[u8]) -> Result<Self> {
            let mut bytes = [0; size_of::<$name>()];
            bytes.copy_from_slice(take(input, size_of::<$name>())?);
            Ok(Self::from_le_bytes(bytes))
        }
    };
}

macro_rules! integers {
    ($($name:ident),*) => {$(
        impl Reflect for $name {
            fn kind() -> String {
                stringify!($name).into()
            }

            fn show(&self) -> Value {
                (*self).into()
            }

            fn parse(value: &Value) -> Result<Self> {
                let wide = value.as_i64().map(i128::from).or(value.as_u64().map(i128::from));
                wide.and_then(|wide| wide.try_into().ok())
                    .ok_or_else(|| mismatch(stringify!($name), value))
            }

            fn adapt(old: Option<&Value>) -> Result<Self> {
                let near = |old: &Value| {
                    Self::parse(old)
                        .ok()
                        .or_else(|| old.as_f64().map(|value| value as Self))
                };
                Ok(old.and_then(near).unwrap_or_default())
            }

            bytes_of!($name);
        }
    )*};
}

integers!(u8, u16, u32, u64, i8, i16, i32, i64);

macro_rules! decimals {
    ($($name:ident),*) => {$(
        impl Reflect for $name {
            fn kind() -> String {
                stringify!($name).into()
            }

            fn show(&self) -> Value {
                let text = self.to_string();
                match text.parse::<f64>() {
                    Ok(value) if value.is_finite() => value.into(),
                    _ => text.into(),
                }
            }

            fn parse(value: &Value) -> Result<Self> {
                let special = || match value.as_str()? {
                    "NaN" => Some(Self::NAN),
                    "inf" => Some(Self::INFINITY),
                    "-inf" => Some(Self::NEG_INFINITY),
                    _ => None,
                };
                value
                    .as_f64()
                    .map(|value| value as Self)
                    .or_else(special)
                    .ok_or_else(|| mismatch(stringify!($name), value))
            }

            fn adapt(old: Option<&Value>) -> Result<Self> {
                Ok(old.and_then(|old| Self::parse(old).ok()).unwrap_or_default())
            }

            bytes_of!($name);
        }
    )*};
}

decimals!(f32, f64);

impl Reflect for bool {
    fn kind() -> String {
        "bool".into()
    }

    fn show(&self) -> Value {
        (*self).into()
    }

    fn parse(value: &Value) -> Result<Self> {
        value.as_bool().ok_or_else(|| mismatch("bool", value))
    }

    fn adapt(old: Option<&Value>) -> Result<Self> {
        Ok(old.and_then(|old| Self::parse(old).ok()).unwrap_or_default())
    }

    fn encode(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }

    fn decode(input: &mut &[u8]) -> Result<Self> {
        Ok(take(input, 1)?[0] != 0)
    }
}

impl Reflect for String {
    fn kind() -> String {
        "text".into()
    }

    fn show(&self) -> Value {
        self.as_str().into()
    }

    fn parse(value: &Value) -> Result<Self> {
        value
            .as_str()
            .map(Into::into)
            .ok_or_else(|| mismatch("text", value))
    }

    fn adapt(old: Option<&Value>) -> Result<Self> {
        Ok(old.and_then(|old| Self::parse(old).ok()).unwrap_or_default())
    }

    fn encode(&self, out: &mut Vec<u8>) {
        (self.len() as u32).encode(out);
        out.extend_from_slice(self.as_bytes());
    }

    fn decode(input: &mut &[u8]) -> Result<Self> {
        let length = u32::decode(input)? as usize;
        Self::from_utf8(take(input, length)?.to_vec()).map_err(Error::wrap("reflect.damaged", "text"))
    }
}

impl Reflect for Entity {
    fn kind() -> String {
        "entity".into()
    }

    fn show(&self) -> Value {
        format!("{self:?}").into()
    }

    fn parse(value: &Value) -> Result<Self> {
        value
            .as_str()
            .ok_or_else(|| mismatch("an entity such as \"12v0\"", value))?
            .parse()
    }

    fn encode(&self, out: &mut Vec<u8>) {
        self.to_bits().encode(out);
    }

    fn decode(input: &mut &[u8]) -> Result<Self> {
        Self::from_bits(u64::decode(input)?)
            .ok_or_else(|| Error::new("reflect.damaged", "the data holds an impossible entity"))
    }
}

impl<T: Reflect> Reflect for Option<T> {
    fn kind() -> String {
        format!("{} or null", T::kind())
    }

    fn show(&self) -> Value {
        self.as_ref().map_or(Value::Null, Reflect::show)
    }

    fn parse(value: &Value) -> Result<Self> {
        (!value.is_null()).then(|| T::parse(value)).transpose()
    }

    fn shape() -> u64 {
        shape_with::<Self>(&[T::shape()])
    }

    fn adapt(old: Option<&Value>) -> Result<Self> {
        Ok(old
            .filter(|old| !old.is_null())
            .and_then(|old| T::adapt(Some(old)).ok()))
    }

    fn encode(&self, out: &mut Vec<u8>) {
        self.is_some().encode(out);
        if let Some(value) = self {
            value.encode(out);
        }
    }

    fn decode(input: &mut &[u8]) -> Result<Self> {
        bool::decode(input)?.then(|| T::decode(input)).transpose()
    }
}

impl<T: Reflect> Reflect for Vec<T> {
    fn kind() -> String {
        format!("[{}]", T::kind())
    }

    fn show(&self) -> Value {
        self.iter().map(Reflect::show).collect()
    }

    fn parse(value: &Value) -> Result<Self> {
        let items = value.as_array().ok_or_else(|| mismatch(&Self::kind(), value))?;
        items.iter().map(T::parse).collect()
    }

    fn shape() -> u64 {
        shape_with::<Self>(&[T::shape()])
    }

    fn adapt(old: Option<&Value>) -> Result<Self> {
        let items = old.and_then(Value::as_array).into_iter().flatten();
        items.map(|item| T::adapt(Some(item))).collect()
    }

    fn encode(&self, out: &mut Vec<u8>) {
        (self.len() as u32).encode(out);
        self.iter().for_each(|item| item.encode(out));
    }

    fn decode(input: &mut &[u8]) -> Result<Self> {
        (0..u32::decode(input)?).map(|_| T::decode(input)).collect()
    }

    fn pick(&self, path: &[&str]) -> Option<Value> {
        match path.split_first() {
            None => Some(self.show()),
            Some((first, rest)) => self.get(first.parse::<usize>().ok()?)?.pick(rest),
        }
    }
}

impl<T: Reflect, const N: usize> Reflect for [T; N] {
    fn kind() -> String {
        format!("[{}; {N}]", T::kind())
    }

    fn show(&self) -> Value {
        self.iter().map(Reflect::show).collect()
    }

    fn parse(value: &Value) -> Result<Self> {
        Vec::parse(value)?
            .try_into()
            .map_err(|_| mismatch(&Self::kind(), value))
    }

    fn shape() -> u64 {
        shape_with::<Self>(&[T::shape()])
    }

    fn adapt(old: Option<&Value>) -> Result<Self> {
        let items: Vec<T> = (0..N)
            .map(|index| T::adapt(old.and_then(|old| old.get(index))))
            .collect::<Result<_>>()?;
        items
            .try_into()
            .map_err(|_| Error::new("reflect.damaged", "an array changed its length"))
    }

    fn encode(&self, out: &mut Vec<u8>) {
        self.iter().for_each(|item| item.encode(out));
    }

    fn decode(input: &mut &[u8]) -> Result<Self> {
        let items: Vec<T> = (0..N).map(|_| T::decode(input)).collect::<Result<_>>()?;
        items
            .try_into()
            .map_err(|_| Error::new("reflect.damaged", "the data ends too early"))
    }
}

macro_rules! vectors {
    ($($name:ident: $size:literal),*) => {$(
        impl Reflect for $name {
            fn kind() -> String {
                stringify!($name).into()
            }

            fn show(&self) -> Value {
                self.to_array().show()
            }

            fn parse(value: &Value) -> Result<Self> {
                <[f32; $size]>::parse(value).map(Self::from_array)
            }

            fn adapt(old: Option<&Value>) -> Result<Self> {
                Ok(old.and_then(|old| Self::parse(old).ok()).unwrap_or_default())
            }

            fn encode(&self, out: &mut Vec<u8>) {
                self.to_array().encode(out);
            }

            fn decode(input: &mut &[u8]) -> Result<Self> {
                <[f32; $size]>::decode(input).map(Self::from_array)
            }

            fn pick(&self, path: &[&str]) -> Option<Value> {
                let Some((first, rest)) = path.split_first() else {
                    return Some(self.show());
                };
                let axis = "xyzw".find(first).or_else(|| first.parse().ok())?;
                self.to_array().get(axis)?.pick(rest)
            }
        }
    )*};
}

vectors!(Vec2: 2, Vec3: 3, Vec4: 4, Quat: 4);
