use crate::backend::WebGpu;
use crate::canvas::WebGpuCanvas;
use crate::context::screen_view;
use crate::drawing::Bound;
use crate::extras::Probe;
use crate::groups::{Kind, Part};
use crate::pipelines::Drawn;
use crate::raw::{Group, list, put};
use crate::targets::{color, plan};
use crate::transfer::{Buffer, Gone, Texture, sides, spot};
use std::rc::Rc;
use thrust_core::Result;
use thrust_raster::Quad;
use thrust_raster::backend::{Filter, Pixels, ShownSplats, TextureLayout};

const SHARPENING: f32 = 0.35;

impl WebGpu {
    pub(crate) fn throw(&mut self, drawn: Drawn, specks: &Buffer, kinds: &Buffer, sizes: [u32; 2]) {
        if self.hidden {
            return;
        }
        let group = self
            .device
            .groups
            .find(Kind::Swarm, &[(0, kinds.part(kinds.size))]);
        self.use_pipeline(drawn);
        self.give_call();
        if let Some(open) = &mut self.open {
            open.bound = Bound::Swarm;
            open.pass.set_group(1, &group);
            open.pass.set_vertices(0, &specks.raw, 0.0);
            open.pass.draw(sizes[0], sizes[1]);
        }
    }

    pub(crate) fn put_splats(&mut self, splats: &ShownSplats<Self>) {
        if self.hidden {
            return;
        }
        self.call.lens = splats.place;
        self.call.rows[0] = [splats.opacity, splats.brightness, 0.0, 0.0];
        self.call_due = true;
        let group = self.device.groups.find(Kind::Cloud, &[(0, splats.splats.part())]);
        self.use_pipeline(Drawn::Splat);
        self.give_call();
        if let Some(open) = &mut self.open {
            open.bound = Bound::Swarm;
            open.pass.set_group(1, &group);
            open.pass.set_vertices(0, &splats.order.raw, 0.0);
            open.pass.draw(4, splats.count);
        }
    }

    pub(crate) fn keep_face(&mut self, face: usize) {
        let Some(probe) = self.extras.probe.take() else {
            return;
        };
        if let Some(recorder) = &self.recorder {
            let from = spot(&probe.room.picture.raw, 0, [0; 3]);
            let to = spot(&probe.map.raw, 0, [0, 0, Probe::slice(face)]);
            recorder.copy_texture(&from, &to, &sides([probe.side, probe.side, 1]));
        }
        self.call.rows[0] = [0.0; 4];
        for (plan, source) in &probe.steps[face] {
            self.whole_screen(plan, |own| {
                if let Some(open) = &own.open {
                    open.pass.set_group(1, source);
                }
                own.put_screen(Drawn::Shrink);
            });
        }
        self.extras.probe = Some(probe);
    }

    pub(crate) fn copy_film(&self, picture: &Texture, area: [u32; 2]) {
        if let (Some(film), Some(recorder)) = (&self.targets.film, &self.recorder) {
            let from = spot(&film.picture.raw, 0, [0; 3]);
            let to = spot(&picture.raw, 0, [0; 3]);
            recorder.copy_texture(&from, &to, &sides([area[0], area[1], 1]));
        }
    }

    pub(crate) fn source_of(&self, picture: Part) -> Rc<Group> {
        self.nothing
            .source(&self.device, &self.samplers, [picture, self.nothing.depth.part()])
    }

    pub(crate) fn whole_screen(&mut self, plan: &js_sys::Object, draw: impl FnOnce(&mut Self)) {
        let open = self.begin_pass(plan);
        self.set_shared(&open.pass);
        self.open = Some(open);
        self.hidden = false;
        self.call_due = true;
        draw(self);
        self.close();
    }

    pub(crate) fn close(&mut self) {
        if let Some(open) = self.open.take() {
            open.pass.end();
        }
    }

    pub(crate) fn finish(&mut self) {
        if self.recorder.is_none() || self.shown.is_some() {
            return;
        }
        self.deepen_last();
        let view = screen_view(&self.surface);
        let plan = plan(Some(color(&view, "clear")), None);
        if let Some(timer) = &self.timer {
            put(&plan, "timestampWrites", &timer.writes("endOfPassWriteIndex", 1));
        }
        self.shown = Some(view);
        let targets = &self.targets;
        let [width, height] = targets.inner.map(|side| 1.0 / side as f32);
        let sharpening = if targets.inner[1] >= targets.output[1] {
            0.0
        } else {
            SHARPENING
        };
        self.call.rows[0] = [width, height, sharpening, targets.output[1] as f32];
        let depth = self.depth_seen().part();
        let picture = targets.scene.picture.part();
        let picture = self
            .nothing
            .source(&self.device, &self.samplers, [picture, depth]);
        let overlay = self
            .overlay
            .as_ref()
            .map(|overlay| self.source_of(overlay.part()));
        let copied = if self.finishing.changes() {
            Drawn::Finish
        } else {
            Drawn::Copy
        };
        self.whole_screen(&plan, |own| {
            for (group, drawn) in [(Some(picture), copied), (overlay, Drawn::Overlay)] {
                if let (Some(group), Some(open)) = (&group, &own.open) {
                    open.pass.set_group(1, group);
                    own.put_screen(drawn);
                }
            }
        });
        if let (Some(timer), Some(recorder)) = (&mut self.timer, &self.recorder) {
            timer.resolve(recorder);
        }
    }

    pub(crate) fn submit(&mut self) {
        let Some(recorder) = self.recorder.take() else {
            return;
        };
        self.calls.send(&self.device.gpu);
        self.device.gpu.queue().submit(&list([recorder.finish()]));
        if let Some(timer) = &mut self.timer {
            timer.ask();
        }
        self.device.bury();
    }

    pub(crate) fn lay_canvas(&mut self, canvas: &mut WebGpuCanvas, quads: &[Quad]) -> Result<()> {
        if quads.is_empty() {
            return Ok(());
        }
        self.finish();
        self.submit();
        match &self.shown {
            Some(view) => canvas.draw(view, "load", self.targets.output, quads),
            None => Ok(()),
        }
    }

    pub(crate) fn keep_overlay(&mut self, picture: Option<([u32; 2], &[u8])>) -> Result<()> {
        if let (Some((size, pixels)), Some(texture)) = (picture, &self.overlay)
            && texture.size == size
        {
            let place = [0, 0, size[0] as usize, size[1] as usize];
            return self.device.write_texture(texture, 0, place, pixels);
        }
        if let Some(old) = self.overlay.take() {
            self.device.drop_later(Gone::Texture(old.raw));
        }
        if let Some((size, pixels)) = picture {
            let layout = TextureLayout::plain(Pixels::Rgba8, size, Filter::Smooth, Some(pixels));
            self.overlay = Some(self.device.texture(&layout)?);
        }
        Ok(())
    }
}
