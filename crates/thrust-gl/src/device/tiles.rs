use super::{Device, Target};
use crate::texture::Texture;
use glow::HasContext;
use std::ffi::c_void;

pub(super) type Storage = unsafe extern "system" fn(u32, i32, u32, i32, i32);

pub(super) const EXTENSION: &str = "GL_EXT_multisampled_render_to_texture";

pub(super) fn storage(function: *const c_void) -> Option<Storage> {
    (!function.is_null()).then(|| unsafe { std::mem::transmute::<*const c_void, Storage>(function) })
}

impl Device {
    pub fn tile_target(&self, size: [u32; 2], color: &Texture, samples: u32) -> Option<Target> {
        let storage = self.can.tile_samples?;
        let gl = &self.gl;
        let [width, height] = size.map(|side| side as i32);
        let samples = samples as i32;
        let target = unsafe {
            let framebuffer = gl.create_framebuffer().ok()?;
            let mut target = Target {
                framebuffer,
                renderbuffers: Vec::with_capacity(1),
                bytes: 0,
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_texture_2d_multisample(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                color.target,
                Some(color.raw),
                0,
                samples,
            );
            if let Ok(depth) = gl.create_renderbuffer() {
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth));
                storage(
                    glow::RENDERBUFFER,
                    samples,
                    glow::DEPTH_COMPONENT24,
                    width,
                    height,
                );
                let place = glow::DEPTH_ATTACHMENT;
                gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, place, glow::RENDERBUFFER, Some(depth));
                target.renderbuffers.push(depth);
            }
            target
        };
        let state = unsafe { gl.check_framebuffer_status(glow::FRAMEBUFFER) };
        let fine = self.check("tile target").is_ok();
        if fine && state == glow::FRAMEBUFFER_COMPLETE && target.renderbuffers.len() == 1 {
            return Some(target);
        }
        self.delete_target(target);
        None
    }
}
