use crate::painter::{Canvas, Quad};
use crate::quality::Quality;
use crate::renderer::RendererConfig;
use thrust_asset::{TextureCoding, TextureKind};
use thrust_core::math::Mat4;
use thrust_core::{Error, HostLayer, Result};

pub use crate::decals::{Paint, overlap};
pub use crate::flight::Speck;
pub use crate::frame::{CASCADES, FAR, Frame, FrameData, NEAR};
pub use crate::lamps::{CELLS, LampData};
pub use crate::materials::{Layer, Look, SurfaceData};
pub use crate::meshes::{Batch, INDEX, INFLUENCE, Part, VERTEX};
pub use crate::packing::pack_color;
pub use crate::particles::KindData;
pub use crate::passes::{Step, Target};
pub use crate::soil::{FAR_SHADE_SIDE, reversed};
pub use crate::splats::ShownSplats;
pub use thrust_scene::GlobeData;
pub use thrust_scene::GroundVertex;
use thrust_scene::SurfaceShader;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BufferKind {
    Vertices,
    Indices,
    Uniforms,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BufferUse {
    Fixed,
    Patched,
    PerFrame,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pixels {
    Rgba8,
    Coverage,
    Rows,
    Splats,
    Sky,
    Bright,
    Cells,
    Depth16,
    Depth24,
    Material(TextureCoding, TextureKind),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    Exact,
    Smooth,
    Repeating,
    Compared,
}

pub struct TextureLayout<'a> {
    pub pixels: Pixels,
    pub size: [u32; 2],
    pub layers: u32,
    pub levels: u32,
    pub filter: Filter,
    pub anisotropy: f32,
    pub data: Option<&'a [u8]>,
}

#[derive(Clone, Copy)]
pub struct Limits {
    pub coding: TextureCoding,
    pub largest_texture: u32,
    pub uniform_alignment: usize,
    pub samples: u32,
    pub hides_covered: bool,
    pub exact_timer: bool,
    pub studio: bool,
    pub shelter: bool,
    pub effects: bool,
    pub films: bool,
    pub particles: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Aim {
    pub eye: usize,
    pub eyes: usize,
    pub layer: Option<HostLayer>,
}

impl Aim {
    pub fn is_last(&self) -> bool {
        self.eye + 1 >= self.eyes
    }
}

pub trait Backend: Sized {
    type Context;
    type Buffer;
    type Texture;
    type Canvas: Canvas;
    const FILMS_FROM_TOP: bool = false;

    fn new(context: Self::Context, config: &RendererConfig) -> Result<Self>;
    fn limits(&self) -> Limits;
    fn change_quality(&mut self, quality: &Quality) -> Result<()>;
    fn resize(&mut self, output: [u32; 2], quality: &Quality) -> Result<()>;
    fn output(&self) -> [u32; 2];
    fn inner(&self) -> [u32; 2];
    fn target_bytes(&self) -> usize;

    fn buffer(&self, kind: BufferKind, size: usize, usage: BufferUse) -> Result<Self::Buffer>;
    fn write_buffer(&self, buffer: &Self::Buffer, offset: usize, bytes: &[u8]) -> Result<()>;
    fn delete_buffer(&self, buffer: Self::Buffer);
    fn buffer_bytes(buffer: &Self::Buffer) -> usize;
    fn texture(&self, layout: TextureLayout) -> Result<Self::Texture>;
    fn write_texture(
        &self,
        texture: &Self::Texture,
        level: u32,
        place: [usize; 4],
        bytes: &[u8],
    ) -> Result<()>;
    fn delete_texture(&self, texture: Self::Texture);
    fn texture_bytes(texture: &Self::Texture) -> usize;

    fn make_current(&self) -> Result<()>;
    fn check(&self, what: &str) -> Result<()>;
    fn begin_frame(&mut self) -> Result<()>;
    fn begin_drawing(&mut self, frame: &Frame<Self>);
    fn begin_target(&mut self, frame: &Frame<Self>, target: Target) -> Result<()>;
    fn set_step(&mut self, step: Step);
    fn set_look(&mut self, step: Step, look: Look);
    fn set_material(&mut self, frame: &Frame<Self>, step: Step, material: u32);
    fn draw_batch(&mut self, frame: &Frame<Self>, step: Step, batch: &Batch);
    fn draw_sky(&mut self);
    fn mirror_size(&self) -> [u32; 2] {
        self.inner()
    }
    fn occlude(&mut self, _frame: &Frame<Self>) {}
    fn set_lens(&mut self, _lens: Mat4) {}
    fn set_paint(&mut self, _frame: &Frame<Self>, _paint: &Paint) {}
    fn draw_painted(&mut self, _frame: &Frame<Self>, _part: &Part, _instance: u32) {}
    fn draw_particles(&mut self, _specks: &Self::Buffer, _kinds: &Self::Buffer, _count: u32) {}
    fn draw_trails(&mut self, _specks: &Self::Buffer, _kinds: &Self::Buffer, _count: u32) {}
    fn cast_particles(
        &mut self,
        _cascade: usize,
        _specks: &Self::Buffer,
        _kinds: &Self::Buffer,
        _count: u32,
    ) {
    }
    fn add_surface_shader(&mut self, _shader: &SurfaceShader) -> Result<()> {
        Err(Error::new("raster.shader", "this renderer takes no own shaders"))
    }
    fn has_ground(&self) -> bool {
        false
    }
    fn begin_ground(&mut self, _indices: &Self::Buffer, _lens: Mat4) {}
    fn draw_patch(&mut self, _vertices: &Self::Buffer, _start: usize, _rows: [[f32; 4]; 3], _count: u32) {}
    fn begin_far_shade(&mut self) -> Result<()> {
        Ok(())
    }
    fn begin_ground_cast(&mut self, _indices: &Self::Buffer, _lens: Mat4) {}
    fn end_ground(&mut self, _frame: &Frame<Self>) {}
    fn forget_depth(&mut self) {}
    fn draw_board(&mut self, _picture: &Self::Texture, _place: Mat4, _opacity: f32) {}
    fn keep_film(&mut self, _picture: &Self::Texture, _size: [u32; 2]) {}
    fn draw_splats(&mut self, _splats: &ShownSplats<Self>) {}
    fn end_target(&mut self);
    fn end_drawing(&mut self) -> Result<()>;
    fn aim(&mut self, aim: Aim) -> Result<()> {
        if aim.eyes < 2 && aim.layer.is_none() {
            return Ok(());
        }
        Err(Error::new("raster.eyes", "this renderer draws one eye"))
    }
    fn stand_in_layers(&mut self) -> Result<[HostLayer; 2]> {
        Err(Error::new("raster.eyes", "this renderer draws one eye"))
    }
    fn read_layer(&mut self, _: HostLayer) -> Result<Vec<u8>> {
        Err(Error::new("raster.eyes", "this renderer draws one eye"))
    }
    fn show_overlay(&mut self, _: Option<([u32; 2], &[u8])>) -> Result<()> {
        Err(Error::new("raster.overlay", "this renderer has no overlay"))
    }
    fn canvas(&self, letters: usize, quads: usize) -> Result<Self::Canvas>;
    fn paint_over(&mut self, canvas: &mut Self::Canvas, quads: &[Quad]) -> Result<()>;
    fn gpu_milliseconds(&self) -> Option<f32>;
    fn present(&mut self) -> Result<()>;
    fn read_picture(&self) -> Result<Vec<u8>>;
    fn wait_idle(&self) -> Result<()>;
    fn describe(&self) -> String;
    fn problems(&self) -> u32;
}

impl Pixels {
    pub fn level_bytes(self, size: [u32; 2], level: u32) -> usize {
        let size = size.map(|side| (side >> level).max(1));
        let texels = size[0] as usize * size[1] as usize;
        match self {
            Self::Rgba8 | Self::Bright | Self::Cells | Self::Depth24 => texels * 4,
            Self::Coverage => texels,
            Self::Rows | Self::Splats => texels * 16,
            Self::Sky => texels * 12,
            Self::Depth16 => texels * 2,
            Self::Material(coding, kind) => coding.mip_bytes(kind, size),
        }
    }

    pub fn bytes_before(self, size: [u32; 2], level: u32) -> usize {
        (0..level).map(|level| self.level_bytes(size, level)).sum()
    }
}

impl<'a> TextureLayout<'a> {
    pub fn plain(pixels: Pixels, size: [u32; 2], filter: Filter, data: Option<&'a [u8]>) -> Self {
        Self {
            pixels,
            size,
            layers: 0,
            levels: 1,
            filter,
            anisotropy: 1.0,
            data,
        }
    }

    pub fn bytes(&self) -> usize {
        self.pixels.bytes_before(self.size, self.levels) * self.layers.max(1) as usize
    }
}
