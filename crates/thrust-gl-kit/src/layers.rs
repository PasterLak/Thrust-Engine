use crate::context::{Gl, missing};
use crate::target::{Format, Texture, Wrap};
use glow::HasContext;
use thrust_core::{Error, Result};

const ATTACHMENTS: [u32; 4] = [
    glow::COLOR_ATTACHMENT0,
    glow::COLOR_ATTACHMENT1,
    glow::COLOR_ATTACHMENT2,
    glow::COLOR_ATTACHMENT3,
];

pub struct Layers {
    framebuffer: glow::Framebuffer,
    colors: Vec<Texture>,
    depth: Option<Texture>,
    size: [u32; 2],
}

impl Layers {
    pub fn new(gl: &Gl, size: [u32; 2], formats: &[Format], depth: bool) -> Result<Self> {
        if formats.len() > ATTACHMENTS.len() {
            return Err(Error::new("gl.framebuffer", "at most four color layers"));
        }
        let size = size.map(|side| side.max(1));
        let framebuffer = unsafe { gl.raw.create_framebuffer() }.map_err(missing("framebuffer"))?;
        let mut layers = Self {
            framebuffer,
            colors: Vec::with_capacity(formats.len()),
            depth: None,
            size,
        };
        let attach = |place: u32, texture: &Texture| unsafe {
            gl.raw.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.raw
                .framebuffer_texture_2d(glow::FRAMEBUFFER, place, glow::TEXTURE_2D, Some(texture.raw), 0);
        };
        for (format, place) in formats.iter().zip(ATTACHMENTS) {
            match Texture::allocate(gl, size, *format, Wrap::Clamp, None) {
                Ok(texture) => {
                    attach(place, &texture);
                    layers.colors.push(texture);
                }
                Err(error) => {
                    layers.release(gl);
                    return Err(error);
                }
            }
        }
        if depth {
            match Texture::allocate(gl, size, Format::Depth, Wrap::Clamp, None) {
                Ok(texture) => {
                    let texture = texture.pixelated(gl);
                    attach(glow::DEPTH_ATTACHMENT, &texture);
                    layers.depth = Some(texture);
                }
                Err(error) => {
                    layers.release(gl);
                    return Err(error);
                }
            }
        }
        let status = unsafe {
            gl.raw.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            if formats.is_empty() {
                gl.raw.draw_buffers(&[glow::NONE]);
                gl.raw.read_buffer(glow::NONE);
            }
            gl.raw.check_framebuffer_status(glow::FRAMEBUFFER)
        };
        if status == glow::FRAMEBUFFER_COMPLETE {
            Ok(layers)
        } else {
            layers.release(gl);
            let message = format!("{formats:?} {size:?}: {status:#x}");
            Err(Error::new("gl.framebuffer", message))
        }
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn color(&self, layer: usize) -> &Texture {
        &self.colors[layer]
    }

    pub fn depth(&self) -> Option<&Texture> {
        self.depth.as_ref()
    }

    pub fn release(self, gl: &Gl) {
        unsafe {
            gl.raw.delete_framebuffer(self.framebuffer);
            for texture in self.colors.iter().chain(&self.depth) {
                gl.raw.delete_texture(texture.raw);
            }
        }
    }
}

impl Gl {
    pub fn begin_layers(&self, layers: &Layers, outputs: usize, clear: &[[f32; 4]]) {
        let outputs = outputs.min(layers.colors.len());
        unsafe {
            self.raw
                .bind_framebuffer(glow::FRAMEBUFFER, Some(layers.framebuffer));
            self.raw
                .viewport(0, 0, layers.size[0] as i32, layers.size[1] as i32);
            if outputs > 0 {
                self.raw.draw_buffers(&ATTACHMENTS[..outputs]);
            }
            for (layer, color) in clear.iter().take(outputs).enumerate() {
                self.raw.clear_buffer_f32_slice(glow::COLOR, layer as u32, color);
            }
        }
    }

    pub fn clear_depth(&self) {
        unsafe {
            self.raw.depth_mask(true);
            self.raw.clear_buffer_f32_slice(glow::DEPTH, 0, &[1.0]);
        }
    }
}
