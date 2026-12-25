use std::borrow::Cow;

pub const MOST_SURFACE_SHADERS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurfaceShader {
    pub name: Cow<'static, str>,
    pub source: Cow<'static, str>,
}

impl SurfaceShader {
    pub const fn new(name: &'static str, source: &'static str) -> Self {
        Self {
            name: Cow::Borrowed(name),
            source: Cow::Borrowed(source),
        }
    }
}
