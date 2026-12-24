use crate::Reflect;
use serde_json::{Map, Value};
use thrust_core::{Error, Fnv, Result};

pub fn object() -> Map<String, Value> {
    Map::new()
}

pub fn kind_of<S, T: Reflect>(_: fn(&S) -> &T) -> String {
    T::kind()
}

pub fn name_hash(name: &str) -> u64 {
    Fnv::default().write(name.as_bytes()).finish()
}

pub fn shape_of<S, T: Reflect>(_: fn(&S) -> &T) -> u64 {
    T::shape()
}

pub fn shape_with<T: Reflect>(parts: &[u64]) -> u64 {
    let own = [size_of::<T>() as u64, align_of::<T>() as u64];
    let hash = Fnv::default().write(T::kind().as_bytes());
    let parts = own.iter().chain(parts);
    parts
        .fold(hash, |hash, part| hash.write(&part.to_le_bytes()))
        .finish()
}

pub fn adapt_field<T: Reflect>(value: Option<&Value>, name: &str) -> Result<T> {
    T::adapt(value.and_then(|value| value.get(name)))
        .map_err(|error| Error::new(error.code, format_args!("{name}: {}", error.message)))
}

pub(crate) fn mismatch(wanted: &str, value: &Value) -> Error {
    Error::new("reflect.mismatch", format_args!("expected {wanted}, got {value}"))
}

pub fn field<T: Reflect>(value: &Value, name: &'static str) -> Result<T> {
    let found = value.get(name).ok_or_else(|| {
        Error::new(
            "reflect.missing_field",
            format_args!("the field {name} is missing, it holds {}", T::kind()),
        )
    })?;
    T::parse(found).map_err(|error| Error::new(error.code, format_args!("{name}: {}", error.message)))
}

pub fn patch_fields(
    value: &Value,
    known: &[&'static str],
    mut apply: impl FnMut(&str, &Value) -> Result<()>,
) -> Result<()> {
    let Value::Object(fields) = value else {
        return Err(mismatch(&format!("an object with {}", known.join(", ")), value));
    };
    for (name, value) in fields {
        if !known.contains(&name.as_str()) {
            return Err(Error::new(
                "reflect.unknown_field",
                format_args!("there is no field {name}, only {}", known.join(", ")),
            ));
        }
        apply(name, value)
            .map_err(|error| Error::new(error.code, format_args!("{name}: {}", error.message)))?;
    }
    Ok(())
}

pub fn choice(value: &Value, known: &[&'static str]) -> Result<usize> {
    let name = value.as_str();
    known
        .iter()
        .position(|choice| Some(*choice) == name)
        .ok_or_else(|| mismatch(&format!("one of {}", known.join(", ")), value))
}

pub fn unknown_choice() -> Error {
    Error::new("reflect.damaged", "the data names a choice that does not exist")
}
