use std::borrow::Cow;

pub const MOST_SURFACE_SHADERS: usize = 32;
pub const MOST_SCREEN_EFFECTS: usize = 8;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectStage {
    Light,
    Picture,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenEffect {
    pub name: Cow<'static, str>,
    pub source: Cow<'static, str>,
    pub stage: EffectStage,
}

impl ScreenEffect {
    pub const fn new(name: &'static str, stage: EffectStage, source: &'static str) -> Self {
        Self {
            name: Cow::Borrowed(name),
            source: Cow::Borrowed(source),
            stage,
        }
    }
}
