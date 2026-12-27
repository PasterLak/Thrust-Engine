use crate::component::{Component, ComponentId};
use crate::family::Family;
use crate::resource::Resource;
use crate::sparse::SparseSet;
use crate::wire::corrupt;
use crate::world::World;
use std::any::{TypeId, type_name};
use std::sync::Arc;
use thrust_core::{Error, Result};

type EncodeValue = Box<dyn Fn(*const u8, &mut Vec<u8>) + Send + Sync>;
type DecodeValue = Box<dyn Fn(&mut &[u8], *mut u8) -> Result<()> + Send + Sync>;
type DecodeSparse = Box<dyn Fn(&mut SparseSet, u32, &mut &[u8], u64) -> Result<()> + Send + Sync>;
type AdaptComponent = Box<dyn Fn(&str) -> Result<Decoders> + Send + Sync>;
type AdaptResource = Box<dyn Fn(&str) -> Result<DecodeResource> + Send + Sync>;
type EncodeResource = Box<dyn Fn(&World, &mut Vec<u8>) -> bool + Send + Sync>;
type DecodeResource = Box<dyn Fn(&mut World, &mut &[u8]) -> Result<()> + Send + Sync>;

pub type Adapted<T> = Arc<dyn Fn(&mut &[u8]) -> Result<T> + Send + Sync>;

pub struct Layout<T> {
    pub text: String,
    pub adapt: fn(&str) -> Result<Adapted<T>>,
}

impl<T> Default for Layout<T> {
    fn default() -> Self {
        Self {
            text: String::new(),
            adapt: |_| {
                Err(Error::new(
                    "ecs.changed_type",
                    "it has no way to read an older layout",
                ))
            },
        }
    }
}

pub(crate) struct Decoders {
    pub(crate) value: DecodeValue,
    pub(crate) sparse: DecodeSparse,
}

impl Decoders {
    fn new<T: Component>(decode: impl Fn(&mut &[u8]) -> Result<T> + Clone + Send + Sync + 'static) -> Self {
        let again = decode.clone();
        Self {
            value: Box::new(move |input, target| {
                let value = decode(input)?;
                unsafe { target.cast::<T>().write(value) };
                Ok(())
            }),
            sparse: Box::new(move |set, entity, input, tick| {
                let value = again(input)?;
                unsafe { set.insert(entity, value, tick) };
                Ok(())
            }),
        }
    }
}

pub(crate) struct ComponentCodec {
    pub(crate) kind: TypeId,
    pub(crate) name: &'static str,
    pub(crate) layout: String,
    pub(crate) register: fn(&mut World) -> ComponentId,
    pub(crate) encode: EncodeValue,
    pub(crate) decode: Decoders,
    pub(crate) adapt: AdaptComponent,
}

pub(crate) struct ResourceCodec {
    pub(crate) kind: TypeId,
    pub(crate) name: &'static str,
    pub(crate) layout: String,
    pub(crate) encode: EncodeResource,
    pub(crate) decode: DecodeResource,
    pub(crate) adapt: AdaptResource,
    pub(crate) remove: fn(&mut World),
}

fn insert_decoded<T: Resource>(
    decode: impl Fn(&mut &[u8]) -> Result<T> + Send + Sync + 'static,
) -> DecodeResource {
    Box::new(move |world, input| {
        let value = decode(input)?;
        world.insert_resource(value);
        Ok(())
    })
}

pub(crate) struct SavedType<'a> {
    pub(crate) codec: &'a ComponentCodec,
    adapted: Option<Decoders>,
}

impl<'a> SavedType<'a> {
    pub(crate) fn find(codecs: &'a Codecs, name: &str, layout: &str) -> Result<Self> {
        let codec = codecs.components.iter().find(|codec| codec.name == name);
        let codec = codec.ok_or_else(|| unknown(name))?;
        let changed = codec.layout != layout;
        let adapted = changed.then(|| (codec.adapt)(layout)).transpose();
        Ok(Self {
            codec,
            adapted: adapted.map_err(|error| in_type(name, &error))?,
        })
    }

    pub(crate) fn decoders(&self) -> &Decoders {
        self.adapted.as_ref().unwrap_or(&self.codec.decode)
    }
}

pub(crate) fn in_type(name: &str, error: &Error) -> Error {
    Error::new(error.code, format_args!("{name}: {}", error.message))
}

pub(crate) fn known<'a, 'b>(types: &'b [Result<SavedType<'a>>], index: u32) -> Result<&'b SavedType<'a>> {
    let found = types
        .get(index as usize)
        .ok_or_else(|| corrupt("a type is missing"))?;
    found.as_ref().map_err(Clone::clone)
}

pub struct Codecs {
    pub(crate) components: Vec<ComponentCodec>,
    pub(crate) resources: Vec<ResourceCodec>,
}

impl Default for Codecs {
    fn default() -> Self {
        let mut codecs = Self {
            components: Vec::new(),
            resources: Vec::new(),
        };
        codecs.component(Family::encode, Family::decode);
        codecs
    }
}

impl Codecs {
    pub fn component<T: Component>(
        &mut self,
        encode: fn(&T, &mut Vec<u8>),
        decode: fn(&mut &[u8]) -> Result<T>,
    ) {
        self.component_with(Layout::default(), encode, decode);
    }

    pub fn component_with<T: Component>(
        &mut self,
        layout: Layout<T>,
        encode: fn(&T, &mut Vec<u8>),
        decode: fn(&mut &[u8]) -> Result<T>,
    ) {
        let kind = TypeId::of::<T>();
        if self.components.iter().any(|codec| codec.kind == kind) {
            return;
        }
        self.components.push(ComponentCodec {
            kind,
            name: type_name::<T>(),
            layout: layout.text,
            register: World::component::<T>,
            encode: Box::new(move |value, out| encode(unsafe { &*value.cast::<T>() }, out)),
            decode: Decoders::new(decode),
            adapt: Box::new(move |old| {
                let read = (layout.adapt)(old)?;
                Ok(Decoders::new(move |input: &mut &[u8]| read(input)))
            }),
        });
    }

    pub fn resource<T: Resource>(
        &mut self,
        encode: fn(&T, &mut Vec<u8>),
        decode: fn(&mut &[u8]) -> Result<T>,
    ) {
        self.resource_with(Layout::default(), encode, decode);
    }

    pub fn resource_with<T: Resource>(
        &mut self,
        layout: Layout<T>,
        encode: fn(&T, &mut Vec<u8>),
        decode: fn(&mut &[u8]) -> Result<T>,
    ) {
        let kind = TypeId::of::<T>();
        if self.resources.iter().any(|codec| codec.kind == kind) {
            return;
        }
        self.resources.push(ResourceCodec {
            kind,
            name: type_name::<T>(),
            layout: layout.text,
            encode: Box::new(move |world, out| {
                world.resource::<T>().map(|value| encode(value, out)).is_some()
            }),
            decode: insert_decoded(decode),
            adapt: Box::new(move |old| {
                let read = (layout.adapt)(old)?;
                Ok(insert_decoded(move |input: &mut &[u8]| read(input)))
            }),
            remove: |world| {
                world.remove_resource::<T>();
            },
        });
    }

    pub(crate) fn by_component(&self, world: &World) -> Vec<Option<&ComponentCodec>> {
        let mut table = vec![None; world.components.len()];
        for codec in &self.components {
            if let Some(id) = world.component_ids.get(&codec.kind) {
                table[id.0 as usize] = Some(codec);
            }
        }
        table
    }
}

pub(crate) fn unknown(name: &str) -> Error {
    Error::new(
        "ecs.unknown_type",
        format_args!("the snapshot holds {name}, which is not registered here"),
    )
}
