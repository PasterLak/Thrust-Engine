use crate::context::{Gl, missing};
use glow::HasContext;
use thrust_core::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Rgba8,
    Hdr,
    Rgba16f,
    R8,
    Rg8,
    R16f,
    R32f,
    Depth,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wrap {
    Repeat,
    Clamp,
}

pub struct Texture {
    pub(crate) raw: glow::Texture,
}

impl Texture {
    pub fn release(self, gl: &Gl) {
        unsafe { gl.raw.delete_texture(self.raw) };
    }

    pub(crate) fn allocate(
        gl: &Gl,
        size: [u32; 2],
        format: Format,
        wrap: Wrap,
        pixels: Option<&[u8]>,
    ) -> Result<Self> {
        let raw = unsafe { gl.raw.create_texture() }.map_err(missing("texture"))?;
        let (internal, layout, kind) = match format {
            Format::Rgba8 => (glow::RGBA8, glow::RGBA, glow::UNSIGNED_BYTE),
            Format::Hdr => (glow::R11F_G11F_B10F, glow::RGB, glow::FLOAT),
            Format::Rgba16f => (glow::RGBA16F, glow::RGBA, glow::HALF_FLOAT),
            Format::R8 => (glow::R8, glow::RED, glow::UNSIGNED_BYTE),
            Format::Rg8 => (glow::RG8, glow::RG, glow::UNSIGNED_BYTE),
            Format::R16f => (glow::R16F, glow::RED, glow::HALF_FLOAT),
            Format::R32f => (glow::R32F, glow::RED, glow::FLOAT),
            Format::Depth => (glow::DEPTH_COMPONENT24, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT),
        };
        let edge = match wrap {
            Wrap::Repeat => glow::REPEAT,
            Wrap::Clamp => glow::CLAMP_TO_EDGE,
        };
        let shrink = if pixels.is_some() {
            glow::LINEAR_MIPMAP_LINEAR
        } else {
            glow::LINEAR
        };
        unsafe {
            gl.raw.bind_texture(glow::TEXTURE_2D, Some(raw));
            gl.raw.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                internal as i32,
                size[0] as i32,
                size[1] as i32,
                0,
                layout,
                kind,
                glow::PixelUnpackData::Slice(pixels),
            );
            for (name, value) in [
                (glow::TEXTURE_WRAP_S, edge),
                (glow::TEXTURE_WRAP_T, edge),
                (glow::TEXTURE_MIN_FILTER, shrink),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            ] {
                gl.raw.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            if pixels.is_some() {
                gl.raw.generate_mipmap(glow::TEXTURE_2D);
            }
        }
        Ok(Self { raw })
    }

    pub fn new(gl: &Gl, size: [u32; 2], wrap: Wrap, rgba: &[u8]) -> Result<Self> {
        if rgba.len() != size[0] as usize * size[1] as usize * 4 {
            return Err(Error::new("gl.texture", "the pixels do not fill the texture"));
        }
        Self::allocate(gl, size, Format::Rgba8, wrap, Some(rgba))
    }

    pub fn pixels(gl: &Gl, size: [u32; 2], format: Format, wrap: Wrap, bytes: &[u8]) -> Result<Self> {
        let width = match format {
            Format::Rgba8 => 4,
            Format::Rg8 => 2,
            Format::R8 => 1,
            _ => return Err(Error::new("gl.texture", "pixels are stored as bytes")),
        };
        if bytes.len() != size[0] as usize * size[1] as usize * width {
            return Err(Error::new("gl.texture", "the pixels do not fill the texture"));
        }
        let texture = Self::allocate(gl, size, format, wrap, None)?;
        unsafe {
            gl.raw.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.raw.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                size[0] as i32,
                size[1] as i32,
                match width {
                    4 => glow::RGBA,
                    2 => glow::RG,
                    _ => glow::RED,
                },
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(bytes)),
            );
            gl.raw.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        }
        Ok(texture.pixelated(gl))
    }

    pub fn floats(gl: &Gl, size: [u32; 2], wrap: Wrap, values: &[f32]) -> Result<Self> {
        if values.len() != size[0] as usize * size[1] as usize {
            return Err(Error::new("gl.texture", "the values do not fill the texture"));
        }
        let texture = Self::allocate(gl, size, Format::R16f, wrap, None)?;
        unsafe {
            gl.raw.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                size[0] as i32,
                size[1] as i32,
                glow::RED,
                glow::FLOAT,
                glow::PixelUnpackData::Slice(Some(bytemuck::cast_slice(values))),
            );
        }
        Ok(texture)
    }

    pub fn pixelated(self, gl: &Gl) -> Self {
        unsafe {
            gl.raw.bind_texture(glow::TEXTURE_2D, Some(self.raw));
            for name in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.raw
                    .tex_parameter_i32(glow::TEXTURE_2D, name, glow::NEAREST as i32);
            }
        }
        self
    }

    pub fn anisotropy(self, gl: &Gl, level: f32) -> Self {
        if gl
            .raw
            .supported_extensions()
            .contains("GL_EXT_texture_filter_anisotropic")
        {
            unsafe {
                gl.raw.bind_texture(glow::TEXTURE_2D, Some(self.raw));
                gl.raw
                    .tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_MAX_ANISOTROPY_EXT, level);
            }
        }
        self
    }
}

pub struct Target {
    pub(crate) framebuffer: glow::Framebuffer,
    color: Texture,
    depth: Option<glow::Renderbuffer>,
    size: [u32; 2],
}

impl Target {
    pub fn new(gl: &Gl, size: [u32; 2], format: Format, depth: bool) -> Result<Self> {
        let size = size.map(|side| side.max(1));
        let color = Texture::allocate(gl, size, format, Wrap::Clamp, None)?;
        unsafe {
            let framebuffer = gl.raw.create_framebuffer().map_err(missing("framebuffer"))?;
            gl.raw.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.raw.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(color.raw),
                0,
            );
            let depth = if depth {
                let buffer = gl.raw.create_renderbuffer().map_err(missing("depth buffer"))?;
                gl.raw.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
                gl.raw.renderbuffer_storage(
                    glow::RENDERBUFFER,
                    glow::DEPTH_COMPONENT24,
                    size[0] as i32,
                    size[1] as i32,
                );
                gl.raw.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    glow::DEPTH_ATTACHMENT,
                    glow::RENDERBUFFER,
                    Some(buffer),
                );
                Some(buffer)
            } else {
                None
            };
            let target = Self {
                framebuffer,
                color,
                depth,
                size,
            };
            let status = gl.raw.check_framebuffer_status(glow::FRAMEBUFFER);
            if status == glow::FRAMEBUFFER_COMPLETE {
                Ok(target)
            } else {
                target.release(gl);
                Err(Error::new(
                    "gl.framebuffer",
                    format!("{format:?} {size:?}: {status:#x}"),
                ))
            }
        }
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn color(&self) -> &Texture {
        &self.color
    }

    pub fn release(self, gl: &Gl) {
        unsafe {
            gl.raw.delete_framebuffer(self.framebuffer);
            gl.raw.delete_texture(self.color.raw);
            if let Some(depth) = self.depth {
                gl.raw.delete_renderbuffer(depth);
            }
        }
    }
}
