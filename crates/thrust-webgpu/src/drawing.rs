use crate::backend::WebGpu;
use crate::groups::{Kind, Part};
use crate::looks::Looks;
use crate::pipelines::Drawn;
use crate::raw::{Pass, put};
use crate::targets::Shadows;
use crate::transfer::{Buffer, Image, Texture};
use js_sys::Object;
use thrust_core::math::Mat4;
use thrust_raster::backend::{
    Batch, Frame, INDEX, INFLUENCE, Look, Paint, Part as MeshPart, Step, Target, VERTEX, overlap,
};
use wasm_bindgen::JsValue;

const WIDE: usize = 4;
const NEAR_LAYER: i32 = -1;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Bound {
    Nothing,
    Meshes(bool),
    Swarm,
}

pub(crate) struct Open {
    pub pass: Pass,
    pub drawn: Option<Drawn>,
    pub bound: Bound,
}

fn kind_of(step: Step, look: Look, probe: bool) -> Drawn {
    match step {
        Step::Shadow(_) | Step::LampShadow(_) => Drawn::Shadow((look.index() % Look::DEPTH_COUNT) as u8),
        Step::Early => Drawn::Early(look.skinned),
        Step::Tint => Drawn::Tint,
        Step::Glass => Drawn::Glass,
        _ if look.water && probe => Drawn::StillWater,
        _ if look.water => Drawn::Water,
        _ if look.veil => Drawn::Veil,
        _ => Drawn::Solid(look.index() as u8),
    }
}

fn layers<'a>(shadows: Option<&'a Shadows>, nothing: &'a Image) -> Part<'a> {
    shadows.map_or(nothing, |shadows| &shadows.map).part()
}

impl WebGpu {
    pub(crate) fn plan_of(&self, target: Target) -> (&Object, [u32; 2]) {
        let extras = &self.extras;
        let scene = &self.targets.scene;
        match target {
            Target::Shadow(layer) => (&self.shadows.plans[layer], [self.shadows.side; 2]),
            Target::LampShadow(layer) => match &extras.lamps {
                Some(lamps) => (&lamps.plans[layer], [lamps.side; 2]),
                None => (&scene.plan, self.targets.inner),
            },
            Target::Mirror => self.targets.mirror.as_ref().unwrap_or(scene).aim(),
            Target::Probe(_) => extras.probe.as_ref().map_or(scene, |probe| &probe.room).aim(),
            Target::Film => self.targets.film.as_ref().unwrap_or(scene).aim(),
            Target::Scene => scene.aim(),
        }
    }

    pub(crate) fn begin_pass(&mut self, plan: &Object) -> Open {
        let first = self.recorder.is_none();
        let timed = self.timer.as_ref().filter(|_| first);
        if let Some(timer) = timed {
            put(
                plan,
                "timestampWrites",
                &timer.writes("beginningOfPassWriteIndex", 0),
            );
        }
        let gpu = &self.device.gpu;
        let recorder = self.recorder.get_or_insert_with(|| gpu.create_command_encoder());
        let pass = recorder.begin_render_pass(plan);
        if timed.is_some() {
            put(plan, "timestampWrites", &JsValue::UNDEFINED);
        }
        Open {
            pass,
            drawn: None,
            bound: Bound::Nothing,
        }
    }

    pub(crate) fn open_pass(&mut self, frame: &Frame<Self>, target: Target, plan: &Object) {
        self.bind_frame(frame, target);
        let open = self.begin_pass(plan);
        let pass = &open.pass;
        self.set_shared(pass);
        let nothing = self.nothing.flat.part();
        let (surface, _, size) = frame.surface(0);
        let parts = [
            (0, surface.part(size)),
            (1, Part::Sampler(&self.samplers.repeated)),
            (2, nothing),
            (3, nothing),
            (4, nothing),
        ];
        let group = self.device.groups.find(Kind::Material, &parts);
        pass.set_group_at(1, &group, &[0], 0, 1);
        self.open = Some(open);
        self.call_due = true;
    }

    pub(crate) fn set_shared(&self, pass: &Pass) {
        let [frame, things] = &self.shared;
        for (index, group) in [(0, frame), (2, things)] {
            if let Some(group) = group {
                pass.set_group(index, group);
            }
        }
    }

    fn bind_frame(&mut self, frame: &Frame<Self>, target: Target) {
        let (nothing, extras) = (&self.nothing, &self.extras);
        let casts = matches!(target, Target::Shadow(_) | Target::LampShadow(_));
        let around = matches!(target, Target::Probe(_)) || casts;
        let probe = extras.probe.as_ref().filter(|_| !around);
        let mirror = self.targets.mirror.as_ref().filter(|_| target == Target::Scene);
        let looks = self.looks.as_ref().filter(|_| self.opened);
        let contacts = looks.and_then(Looks::shade);
        let whole = |buffer: &Buffer| buffer.size;
        let (data, lamps, globes) = (frame.frame(), frame.lamps(), frame.globes());
        let parts = [
            (0, data.part(whole(data))),
            (1, lamps.part(whole(lamps))),
            (2, Part::Sampler(&self.samplers.smooth)),
            (4, Part::Sampler(&self.samplers.compared)),
            (5, frame.sky().part()),
            (6, layers((!casts).then_some(&self.shadows), &nothing.layers)),
            (7, frame.cells().part()),
            (8, frame.shelter().part()),
            (9, probe.map_or(nothing.cube.part(), |probe| probe.map.part())),
            (10, mirror.map_or(nothing.flat.part(), |room| room.picture.part())),
            (
                11,
                layers(extras.lamps.as_ref().filter(|_| !casts), &nothing.layers),
            ),
            (13, contacts.unwrap_or(&nothing.flat).part()),
            (14, globes.part(whole(globes))),
        ];
        let [bones, morphs] = frame.bones_and_morphs();
        let things = [
            (0, frame.instances().part()),
            (1, bones.part()),
            (2, morphs.part()),
        ];
        let groups = &self.device.groups;
        self.shared = [
            Some(groups.find(Kind::Frame, &parts)),
            Some(groups.find(Kind::Things, &things)),
        ];
    }

    pub(crate) fn use_pipeline(&mut self, drawn: Drawn) {
        let Some(open) = self.open.as_mut().filter(|open| open.drawn != Some(drawn)) else {
            return;
        };
        let pipeline = self.pipelines.of(&self.device.groups, &self.quality, drawn);
        open.pass.set_pipeline(pipeline);
        open.drawn = Some(drawn);
    }

    pub(crate) fn choose_look(&mut self, step: Step, look: Look) {
        let probe = matches!(self.target, Target::Probe(_));
        self.use_pipeline(kind_of(step, look, probe));
    }

    pub(crate) fn give_call(&mut self) {
        let Some(open) = self.open.as_ref().filter(|_| self.call_due) else {
            return;
        };
        let Self { calls, device, .. } = self;
        let (group, offset) = calls.push(&device.gpu, &device.groups, &self.call);
        open.pass.set_group_at(3, group, &[offset], 0, 1);
        self.call_due = false;
    }

    pub(crate) fn aim_step(&mut self, step: Step) {
        self.cut(self.window);
        let (lens, cascade) = match step {
            Step::Shadow(layer) => (Mat4::IDENTITY, layer as i32),
            Step::LampShadow(_) => (self.lens, NEAR_LAYER),
            _ => return,
        };
        (self.call.lens, self.call.cascade) = (lens, cascade);
        self.call_due = true;
    }

    pub(crate) fn cut(&mut self, window: Option<[i32; 4]>) {
        let whole = [0, 0, self.area[0] as i32, self.area[1] as i32];
        let [x, y, width, height] = overlap(whole, window.unwrap_or(whole));
        self.hidden = width == 0 || height == 0;
        if let Some(open) = self.open.as_ref().filter(|_| !self.hidden) {
            let top = whole[3] - y - height;
            open.pass
                .set_scissor(x as u32, top as u32, width as u32, height as u32);
        }
    }

    pub(crate) fn bind_material(&mut self, frame: &Frame<Self>, material: u32) {
        let Some(open) = &self.open else { return };
        let (surface, offset, size) = frame.surface(material);
        let [albedo, arm, normal] = frame.textures(material);
        let parts = [
            (0, surface.part(size)),
            (1, Part::Sampler(&self.samplers.repeated)),
            (2, albedo.part()),
            (3, arm.part()),
            (4, normal.part()),
        ];
        let group = self.device.groups.find(Kind::Material, &parts);
        open.pass.set_group_at(1, &group, &[offset as u32], 0, 1);
    }

    pub(crate) fn draw_part(&mut self, frame: &Frame<Self>, part: &MeshPart, first: u32, count: u32) {
        if self.hidden {
            return;
        }
        let bent = part.look.skinned;
        if bent {
            self.call.morphs = part.morphs;
            self.call_due = true;
        }
        self.give_call();
        let Some(open) = &mut self.open else { return };
        if !matches!(open.bound, Bound::Meshes(_)) {
            open.pass.set_vertices(0, &frame.vertices().raw, 0.0);
            open.pass.set_vertices(1, &frame.visible().raw, 0.0);
        }
        let size = if part.wide { WIDE } else { INDEX };
        if open.bound != Bound::Meshes(part.wide) {
            let format = if part.wide { "uint32" } else { "uint16" };
            open.pass.set_indices(&frame.indices().raw, format);
            open.bound = Bound::Meshes(part.wide);
        }
        let mut base = part.first_vertex;
        if bent {
            let start = |index: u32, size: usize| index as f64 * size as f64;
            let (vertices, influences) = (&frame.vertices().raw, &frame.influences().raw);
            open.pass.set_vertices(0, vertices, start(base, VERTEX));
            open.pass
                .set_vertices(2, influences, start(part.influences, INFLUENCE));
            open.bound = Bound::Nothing;
            base = 0;
        }
        let start = part.first_index as usize * INDEX / size;
        open.pass
            .draw_indexed(part.indices, count, start as u32, base as i32, first);
    }

    pub(crate) fn put_batch(&mut self, frame: &Frame<Self>, batch: &Batch) {
        self.draw_part(frame, batch.part, batch.start, batch.count);
    }

    pub(crate) fn put_screen(&mut self, drawn: Drawn) {
        self.use_pipeline(drawn);
        self.give_call();
        if let Some(open) = self.open.as_ref().filter(|_| !self.hidden) {
            open.pass.draw(3, 1);
        }
    }

    pub(crate) fn start_paint(&mut self, frame: &Frame<Self>, paint: &Paint) {
        let window = self
            .window
            .map_or(paint.window, |other| overlap(paint.window, other));
        self.cut(Some(window));
        self.use_pipeline(Drawn::Paint);
        let [first, second, third] = paint.rows;
        self.call.rows = [first, second, third, [paint.opacity, 0.0, 0.0, 0.0]];
        self.call_due = true;
        self.bind_material(frame, paint.material);
    }

    pub(crate) fn put_board(&mut self, picture: &Texture, place: Mat4, opacity: f32) {
        if self.hidden {
            return;
        }
        self.call.lens = place;
        self.call.rows[0] = [opacity, 0.0, 0.0, 0.0];
        self.call_due = true;
        let group = self.source_of(picture.part());
        self.use_pipeline(Drawn::Board);
        self.give_call();
        if let Some(open) = &self.open {
            open.pass.set_group(1, &group);
            open.pass.draw(4, 1);
        }
    }
}
