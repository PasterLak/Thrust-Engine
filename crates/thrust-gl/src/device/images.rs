use super::{Device, SAMPLERS, Target, Unit};
use crate::texture::{Texture, form};
use glow::HasContext;
use std::num::NonZeroU32;
use thrust_core::{Error, HostLayer, Result};
use thrust_raster::backend::{Filter, Pixels, TextureLayout};

#[cfg(not(target_family = "wasm"))]
fn foreign(raw: NonZeroU32) -> Result<glow::Texture> {
    Ok(glow::NativeTexture(raw))
}

#[cfg(target_family = "wasm")]
fn foreign(_: NonZeroU32) -> Result<glow::Texture> {
    Err(Error::new(
        "gl.limit",
        "a browser has no pictures of other programs",
    ))
}

impl Device {
    pub fn texture(&self, layout: TextureLayout) -> Result<Texture> {
        let target = if layout.layers > 0 {
            glow::TEXTURE_2D_ARRAY
        } else {
            glow::TEXTURE_2D
        };
        let gl = &self.gl;
        let set = |name, value: u32| unsafe { gl.tex_parameter_i32(target, name, value as i32) };
        let raw = unsafe {
            let raw = gl.create_texture().map_err(Error::wrap("gl.memory", "texture"))?;
            gl.bind_texture(target, Some(raw));
            raw
        };
        let (smallest, largest) = match (layout.filter, layout.levels) {
            (Filter::Exact, _) => (glow::NEAREST, glow::NEAREST),
            (_, 1) => (glow::LINEAR, glow::LINEAR),
            _ => (glow::LINEAR_MIPMAP_LINEAR, glow::LINEAR),
        };
        let wrap = if layout.filter == Filter::Repeating {
            glow::REPEAT
        } else {
            glow::CLAMP_TO_EDGE
        };
        set(glow::TEXTURE_MIN_FILTER, smallest);
        set(glow::TEXTURE_MAG_FILTER, largest);
        set(glow::TEXTURE_WRAP_S, wrap);
        set(glow::TEXTURE_WRAP_T, wrap);
        set(glow::TEXTURE_MAX_LEVEL, layout.levels - 1);
        if layout.filter == Filter::Compared {
            set(glow::TEXTURE_COMPARE_MODE, glow::COMPARE_REF_TO_TEXTURE);
            set(glow::TEXTURE_COMPARE_FUNC, glow::LEQUAL);
        }
        if layout.filter == Filter::Repeating && self.can.anisotropy > 1.0 {
            let most = self.can.anisotropy.min(layout.anisotropy);
            unsafe { gl.tex_parameter_f32(target, glow::TEXTURE_MAX_ANISOTROPY_EXT, most) };
        }
        let form = form(layout.pixels);
        for level in 0..layout.levels {
            let [width, height] = layout.size.map(|side| (side >> level).max(1) as i32);
            let start = layout.pixels.bytes_before(layout.size, level);
            let length = layout.pixels.level_bytes(layout.size, level);
            let data = match layout.data {
                Some(data) => Some(
                    data.get(start..start + length)
                        .ok_or_else(|| Error::new("gl.memory", "a texture is shorter than its size"))?,
                ),
                None => None,
            };
            let level = level as i32;
            unsafe {
                if let (true, Some(data)) = (form.compressed, data) {
                    let format = form.internal as i32;
                    gl.compressed_tex_image_2d(
                        target,
                        level,
                        format,
                        width,
                        height,
                        0,
                        data.len() as i32,
                        data,
                    );
                } else if layout.layers > 0 {
                    let data = glow::PixelUnpackData::Slice(data);
                    let layers = layout.layers as i32;
                    let format = form.internal as i32;
                    gl.tex_image_3d(
                        target,
                        level,
                        format,
                        width,
                        height,
                        layers,
                        0,
                        form.format,
                        form.kind,
                        data,
                    );
                } else {
                    let data = glow::PixelUnpackData::Slice(data);
                    let format = form.internal as i32;
                    gl.tex_image_2d(
                        target,
                        level,
                        format,
                        width,
                        height,
                        0,
                        form.format,
                        form.kind,
                        data,
                    );
                }
            }
        }
        self.check("texture")?;
        let bytes = layout.bytes();
        Ok(Texture {
            raw,
            target,
            pixels: layout.pixels,
            size: layout.size,
            bytes,
        })
    }

    pub fn write_texture(
        &self,
        texture: &Texture,
        level: u32,
        [x, y, width, height]: [usize; 4],
        bytes: &[u8],
    ) -> Result<()> {
        let form = form(texture.pixels);
        let most = texture.size.map(|side| (side >> level).max(1) as usize);
        let wanted = texture.pixels.level_bytes([width as u32, height as u32], 0);
        if x + width > most[0] || y + height > most[1] || bytes.len() != wanted || form.compressed {
            return Err(Error::new("gl.memory", "a write does not fit its texture"));
        }
        unsafe {
            self.gl.active_texture(glow::TEXTURE0 + SAMPLERS.len() as u32);
            self.gl.bind_texture(texture.target, Some(texture.raw));
        }
        let [x, y, width, height] = [x, y, width, height].map(|value| value as i32);
        let data = glow::PixelUnpackData::Slice(Some(bytes));
        let (target, level) = (texture.target, level as i32);
        unsafe {
            self.gl
                .tex_sub_image_2d(target, level, x, y, width, height, form.format, form.kind, data);
        }
        Ok(())
    }

    pub fn bind_texture(&self, unit: Unit, texture: &Texture) {
        unsafe {
            self.gl.active_texture(glow::TEXTURE0 + unit as u32);
            self.gl.bind_texture(texture.target, Some(texture.raw));
        }
    }

    pub fn read_plainly(&self, unit: Unit) -> Result<()> {
        unsafe {
            let sampler = self
                .gl
                .create_sampler()
                .map_err(Error::wrap("gl.memory", "sampler"))?;
            for (name, value) in [
                (glow::TEXTURE_COMPARE_MODE, glow::NONE),
                (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
                (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                self.gl.sampler_parameter_i32(sampler, name, value as i32);
            }
            self.gl.bind_sampler(unit as u32, Some(sampler));
        }
        self.check("sampler")
    }

    pub fn depth_target(&self, map: &Texture) -> Result<Target> {
        let framebuffer = unsafe {
            let framebuffer = self
                .gl
                .create_framebuffer()
                .map_err(Error::wrap("gl.memory", "depth target"))?;
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            let place = glow::DEPTH_ATTACHMENT;
            self.gl
                .framebuffer_texture_2d(glow::FRAMEBUFFER, place, map.target, Some(map.raw), 0);
            self.gl.draw_buffers(&[glow::NONE]);
            self.gl.read_buffer(glow::NONE);
            framebuffer
        };
        self.complete()?;
        Ok(Target {
            framebuffer,
            renderbuffers: Vec::new(),
            bytes: 0,
        })
    }

    pub fn delete_texture(&self, texture: Texture) {
        unsafe { self.gl.delete_texture(texture.raw) };
    }

    pub fn picture_target(
        &self,
        size: [u32; 2],
        color: Option<&Texture>,
        depth: bool,
        samples: u32,
    ) -> Result<Target> {
        let gl = &self.gl;
        let failed = || Error::wrap("gl.memory", "render target");
        let [width, height] = size.map(|side| side as i32);
        let mut renderbuffers = Vec::new();
        let mut formats = Vec::new();
        if color.is_none() {
            formats.push((glow::COLOR_ATTACHMENT0, glow::RGBA8));
        }
        if depth {
            formats.push((glow::DEPTH_ATTACHMENT, glow::DEPTH_COMPONENT24));
        }
        let framebuffer = unsafe {
            let framebuffer = gl.create_framebuffer().map_err(failed())?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            if let Some(color) = color {
                let place = glow::COLOR_ATTACHMENT0;
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, place, color.target, Some(color.raw), 0);
            }
            for (place, format) in &formats {
                let buffer = gl.create_renderbuffer().map_err(failed())?;
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
                let samples = if samples > 1 { samples as i32 } else { 0 };
                gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, samples, *format, width, height);
                gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, *place, glow::RENDERBUFFER, Some(buffer));
                renderbuffers.push(buffer);
            }
            framebuffer
        };
        self.complete()?;
        let texels = size[0] as usize * size[1] as usize * samples.max(1) as usize;
        Ok(Target {
            framebuffer,
            renderbuffers,
            bytes: texels * 4 * formats.len(),
        })
    }

    pub fn cube(&self, side: u32, levels: u32) -> Result<Texture> {
        let target = glow::TEXTURE_CUBE_MAP;
        let gl = &self.gl;
        let levels = levels.max(1);
        let form = form(Pixels::Rgba8);
        let raw = unsafe {
            let raw = gl.create_texture().map_err(Error::wrap("gl.memory", "cube"))?;
            gl.bind_texture(target, Some(raw));
            let set = |name, value: u32| gl.tex_parameter_i32(target, name, value as i32);
            set(glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR);
            set(glow::TEXTURE_MAG_FILTER, glow::LINEAR);
            set(glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE);
            set(glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE);
            set(glow::TEXTURE_WRAP_R, glow::CLAMP_TO_EDGE);
            set(glow::TEXTURE_MAX_LEVEL, levels - 1);
            for face in 0..6 {
                for level in 0..levels {
                    let side = (side >> level) as i32;
                    gl.tex_image_2d(
                        glow::TEXTURE_CUBE_MAP_POSITIVE_X + face,
                        level as i32,
                        form.internal as i32,
                        side,
                        side,
                        0,
                        form.format,
                        form.kind,
                        glow::PixelUnpackData::Slice(None),
                    );
                }
            }
            raw
        };
        self.check("cube")?;
        Ok(Texture {
            raw,
            target,
            pixels: Pixels::Rgba8,
            size: [side; 2],
            bytes: Pixels::Rgba8.bytes_before([side; 2], levels) * 6,
        })
    }

    pub fn probe_target(&self, cube: &Texture, side: u32) -> Result<Target> {
        let gl = &self.gl;
        let failed = || Error::wrap("gl.memory", "probe target");
        let (framebuffer, depth) = unsafe {
            let framebuffer = gl.create_framebuffer().map_err(failed())?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            let depth = gl.create_renderbuffer().map_err(failed())?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
            let size = side as i32;
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, size, size);
            let place = glow::DEPTH_ATTACHMENT;
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, place, glow::RENDERBUFFER, Some(depth));
            (framebuffer, depth)
        };
        let target = Target {
            framebuffer,
            renderbuffers: vec![depth],
            bytes: side as usize * side as usize * 4,
        };
        self.aim_at_face(&target, cube, 0);
        self.complete()?;
        Ok(target)
    }

    pub fn aim_at_face(&self, target: &Target, cube: &Texture, face: usize) {
        unsafe {
            self.gl
                .bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
            self.gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_CUBE_MAP_POSITIVE_X + face as u32,
                Some(cube.raw),
                0,
            );
        }
    }

    pub fn shrink(&self, texture: &Texture) {
        unsafe {
            self.gl.active_texture(glow::TEXTURE0 + SAMPLERS.len() as u32);
            self.gl.bind_texture(texture.target, Some(texture.raw));
            self.gl.generate_mipmap(texture.target);
        }
    }

    pub fn shadow_target(&self, map: &Texture, layer: u32) -> Result<Target> {
        let framebuffer = unsafe {
            let framebuffer = self
                .gl
                .create_framebuffer()
                .map_err(Error::wrap("gl.memory", "shadow target"))?;
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            let place = glow::DEPTH_ATTACHMENT;
            self.gl
                .framebuffer_texture_layer(glow::FRAMEBUFFER, place, Some(map.raw), 0, layer as i32);
            self.gl.draw_buffers(&[glow::NONE]);
            self.gl.read_buffer(glow::NONE);
            framebuffer
        };
        self.complete()?;
        Ok(Target {
            framebuffer,
            renderbuffers: Vec::new(),
            bytes: 0,
        })
    }

    pub fn layer_target(&self, picture: HostLayer) -> Result<Target> {
        let number = NonZeroU32::new(picture.image);
        let raw = number.ok_or_else(|| Error::new("gl.limit", "a layer without an image"))?;
        let texture = foreign(raw)?;
        let framebuffer = unsafe {
            let framebuffer = self
                .gl
                .create_framebuffer()
                .map_err(Error::wrap("gl.memory", "eye target"))?;
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            self.gl.framebuffer_texture_layer(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                Some(texture),
                0,
                picture.layer as i32,
            );
            framebuffer
        };
        self.complete()?;
        Ok(Target {
            framebuffer,
            renderbuffers: Vec::new(),
            bytes: 0,
        })
    }

    fn complete(&self) -> Result<()> {
        let state = unsafe { self.gl.check_framebuffer_status(glow::FRAMEBUFFER) };
        if state != glow::FRAMEBUFFER_COMPLETE {
            return Err(Error::new("gl.limit", format!("render target state {state:#x}")));
        }
        self.check("render target")
    }

    pub fn delete_target(&self, target: Target) {
        unsafe {
            for buffer in target.renderbuffers {
                self.gl.delete_renderbuffer(buffer);
            }
            self.gl.delete_framebuffer(target.framebuffer);
        }
    }
}
