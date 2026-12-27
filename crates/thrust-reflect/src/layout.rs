use crate::Reflect;
use serde_json::{Map, Value};
use std::sync::Arc;
use thrust_core::{Error, Result};
use thrust_ecs::{Adapted, Entity, Layout};

const DEEPEST: usize = 64;
const MOST_EMPTY: u32 = 1 << 16;

type ReadValue = fn(&mut &[u8]) -> Result<Value>;

enum Kind {
    Plain(ReadValue),
    Optional(Box<Kind>),
    List(Box<Kind>),
    Array(Box<Kind>, u32),
    Fields(Vec<(String, Kind)>),
    Choice(Vec<String>),
}

fn damaged(text: &str) -> Error {
    Error::new("reflect.damaged", text)
}

fn unreadable(rest: &str) -> Error {
    let start: String = rest.chars().take(40).collect();
    Error::new(
        "reflect.unknown_layout",
        format_args!("the old layout cannot be read at {start:?}"),
    )
}

fn plain<T: Reflect>(input: &mut &[u8]) -> Result<Value> {
    T::decode(input).map(|value| value.show())
}

fn plain_kind(name: &str) -> Option<ReadValue> {
    use thrust_core::math::{Quat, Vec2, Vec3, Vec4};
    Some(match name {
        "u8" => plain::<u8>,
        "u16" => plain::<u16>,
        "u32" => plain::<u32>,
        "u64" => plain::<u64>,
        "i8" => plain::<i8>,
        "i16" => plain::<i16>,
        "i32" => plain::<i32>,
        "i64" => plain::<i64>,
        "f32" => plain::<f32>,
        "f64" => plain::<f64>,
        "bool" => plain::<bool>,
        "text" => plain::<String>,
        "entity" => plain::<Entity>,
        "Vec2" => plain::<Vec2>,
        "Vec3" => plain::<Vec3>,
        "Vec4" => plain::<Vec4>,
        "Quat" => plain::<Quat>,
        _ => return None,
    })
}

fn expect(text: &mut &str, wanted: &str) -> Result<()> {
    *text = text.strip_prefix(wanted).ok_or_else(|| unreadable(text))?;
    Ok(())
}

fn accept(text: &mut &str, wanted: &str) -> bool {
    expect(text, wanted).is_ok()
}

fn word<'a>(text: &mut &'a str) -> &'a str {
    let end = text.find(|letter: char| !letter.is_alphanumeric() && letter != '_' && letter != '#');
    let (word, rest) = text.split_at(end.unwrap_or(text.len()));
    *text = rest;
    word
}

fn fields(text: &mut &str, depth: usize) -> Result<Kind> {
    let mut fields = Vec::new();
    while !accept(text, "}") {
        if !fields.is_empty() {
            expect(text, ", ")?;
        }
        let name = word(text).to_owned();
        expect(text, ": ")?;
        fields.push((name, kind(text, depth)?));
    }
    Ok(Kind::Fields(fields))
}

fn items(text: &mut &str, depth: usize) -> Result<Kind> {
    let item = Box::new(kind(text, depth)?);
    if accept(text, "]") {
        return Ok(Kind::List(item));
    }
    expect(text, "; ")?;
    let count = word(text);
    let count = count.parse().map_err(|_| unreadable(count))?;
    expect(text, "]")?;
    Ok(Kind::Array(item, count))
}

fn named(text: &mut &str) -> Result<Kind> {
    let whole = *text;
    let mut names = vec![word(text)];
    while accept(text, "|") {
        names.push(word(text));
    }
    match names[..] {
        [name] => plain_kind(name).map(Kind::Plain).ok_or_else(|| unreadable(whole)),
        _ => Ok(Kind::Choice(names.into_iter().map(Into::into).collect())),
    }
}

fn kind(text: &mut &str, depth: usize) -> Result<Kind> {
    if depth == DEEPEST {
        return Err(unreadable(text));
    }
    let mut found = if accept(text, "{") {
        fields(text, depth + 1)?
    } else if accept(text, "[") {
        items(text, depth + 1)?
    } else {
        named(text)?
    };
    for _ in depth..DEEPEST {
        if !accept(text, " or null") {
            return Ok(found);
        }
        found = Kind::Optional(Box::new(found));
    }
    Err(unreadable(text))
}

impl Kind {
    fn read(&self, input: &mut &[u8]) -> Result<Value> {
        match self {
            Self::Plain(read) => read(input),
            Self::Optional(kind) if bool::decode(input)? => kind.read(input),
            Self::Optional(_) => Ok(Value::Null),
            Self::List(kind) => {
                let count = u32::decode(input)?;
                kind.read_many(input, count)
            }
            Self::Array(kind, count) => kind.read_many(input, *count),
            Self::Fields(fields) => {
                let mut values = Map::new();
                for (name, kind) in fields {
                    values.insert(name.clone(), kind.read(input)?);
                }
                Ok(Value::Object(values))
            }
            Self::Choice(names) => names
                .get(u32::decode(input)? as usize)
                .map(|name| name.as_str().into())
                .ok_or_else(|| damaged("the data holds an unknown choice")),
        }
    }

    fn read_many(&self, input: &mut &[u8], count: u32) -> Result<Value> {
        let mut values = Vec::new();
        for index in 0..count {
            let before = input.len();
            values.push(self.read(input)?);
            if input.len() == before && index > MOST_EMPTY {
                return Err(damaged("a list of empty values is too long"));
            }
        }
        Ok(Value::Array(values))
    }
}

fn adapt<T: Reflect>(old: &str) -> Result<Adapted<T>> {
    let mut rest = old;
    let kind = kind(&mut rest, 0)?;
    if !rest.is_empty() {
        return Err(unreadable(rest));
    }
    Ok(Arc::new(move |input| T::adapt(Some(&kind.read(input)?))))
}

pub(crate) fn layout_of<T: Reflect>() -> Layout<T> {
    Layout {
        text: T::kind(),
        adapt: adapt::<T>,
    }
}
