use crate::backend::WebGpu;
use crate::formats::{DEPTH, PICTURE};
use crate::groups::{Kind, Part};
use crate::pipelines::Drawn;
use crate::raw::{Group, object};
use crate::targets::{Keeping, Room, area, color, drop_image, plan};
use crate::transfer::{Device, Image, ImageDesc};
use js_sys::Object;
use std::rc::Rc;
use thrust_raster::Quality;
use thrust_raster::backend::{Frame, Target};

#[derive(Clone, Copy, Default)]
pub(crate) struct Finishing {
    pub blurs: bool,
    pub grades: bool,
}

pub(crate) struct Looks {
    single: Option<Single>,
    contacts: Option<Contacts>,
    whole: Object,
    pub bytes: usize,
}

struct Single {
    depth: Image,
    plan: Object,
    source: Rc<Group>,
}

struct Contacts {
    size: [u32; 2],
    maps: [Image; 2],
    plans: [Object; 2],
    opening: Object,
    rest: [Object; 2],
}

impl Finishing {
    pub fn changes(self) -> bool {
        self.blurs || self.grades
    }
}

impl Single {
    fn new(device: &Device, room: &Room) -> Self {
        let depth = device.image(&ImageDesc::flat(DEPTH, room.picture.size));
        let written = object([
            ("view", depth.view.clone()),
            ("depthClearValue", 0.into()),
            ("depthLoadOp", "clear".into()),
            ("depthStoreOp", "store".into()),
        ]);
        Self {
            plan: plan(None, Some(written)),
            source: device.groups.find(Kind::Deep, &[(0, room.deep().part())]),
            depth,
        }
    }
}

impl Contacts {
    fn new(device: &Device, room: &Room) -> Self {
        let size = room.picture.size.map(|side| side.div_ceil(2));
        let maps = [0; 2].map(|_| device.image(&ImageDesc::flat(PICTURE, size)));
        let going_on = |depth| Keeping {
            goes_on: true,
            stops: false,
            depth,
        };
        Self {
            size,
            plans: [0, 1].map(|index| plan(Some(color(&maps[index].view, "clear")), None)),
            opening: room.plan_for(Keeping {
                stops: true,
                ..Keeping::default()
            }),
            rest: [false, true].map(|depth| room.plan_for(going_on(depth))),
            maps,
        }
    }
}

impl Looks {
    fn new(device: &Device, room: &Room, quality: &Quality) -> Self {
        let single = room.is_many().then(|| Single::new(device, room));
        let contacts = quality.occlusion.then(|| Contacts::new(device, room));
        let bytes = single.as_ref().map_or(0, |_| area(room.picture.size))
            + contacts.as_ref().map_or(0, |contacts| area(contacts.size) * 2);
        Self {
            whole: room.plan_for(Keeping {
                depth: true,
                ..Keeping::default()
            }),
            single,
            contacts,
            bytes,
        }
    }

    pub fn shade(&self) -> Option<&Image> {
        self.contacts.as_ref().map(|contacts| &contacts.maps[1])
    }
}

impl WebGpu {
    pub(crate) fn prepare_looks(&mut self) {
        if self.looks.is_none() {
            self.looks = Some(Looks::new(&self.device, &self.targets.scene, &self.quality));
        }
    }

    pub(crate) fn drop_looks(&mut self) {
        let Some(looks) = self.looks.take() else { return };
        let maps = looks.contacts.into_iter().flat_map(|contacts| contacts.maps);
        for image in maps.chain(looks.single.map(|single| single.depth)) {
            drop_image(&self.device, image);
        }
    }

    pub(crate) fn scene_plan(&self, frame: &Frame<Self>) -> Option<Object> {
        let looks = self.looks.as_ref()?;
        match &looks.contacts {
            Some(contacts) if frame.occludes() => Some(contacts.opening.clone()),
            _ => frame.blurs().then(|| looks.whole.clone()),
        }
    }

    pub(crate) fn depth_seen(&self) -> &Image {
        let looks = self
            .looks
            .as_ref()
            .filter(|_| self.finishing.blurs || self.opened);
        match looks {
            Some(looks) => match &looks.single {
                Some(single) => &single.depth,
                None => self.targets.scene.deep(),
            },
            None => &self.nothing.depth,
        }
    }

    fn deepen(&mut self) {
        let single = self.looks.as_ref().and_then(|looks| looks.single.as_ref());
        if let Some((plan, source)) = single.map(|single| (single.plan.clone(), single.source.clone())) {
            self.pass_over(&plan, &source, Drawn::Deepen);
        }
    }

    pub(crate) fn deepen_last(&mut self) {
        if self.finishing.blurs {
            self.deepen();
        }
    }

    fn pass_over(&mut self, plan: &Object, source: &Group, drawn: Drawn) {
        self.whole_screen(plan, |own| {
            if let Some(open) = &own.open {
                open.pass.set_group(1, source);
            }
            own.put_screen(drawn);
        });
    }

    fn contact_source(&self, rough: &Image) -> Rc<Group> {
        let parts = [
            (0, Part::Sampler(&self.samplers.smooth)),
            (1, self.nothing.flat.part()),
            (2, self.depth_seen().part()),
            (3, rough.part()),
        ];
        self.device.groups.find(Kind::Source, &parts)
    }

    pub(crate) fn find_contacts(&mut self, frame: &Frame<Self>) {
        self.close();
        self.deepen();
        self.opened = true;
        let Some(contacts) = self.looks.as_ref().and_then(|looks| looks.contacts.as_ref()) else {
            return;
        };
        let [first, second] = contacts.plans.clone();
        let rest = contacts.rest[usize::from(frame.blurs())].clone();
        let sources = [
            self.contact_source(&self.nothing.flat),
            self.contact_source(&contacts.maps[0]),
        ];
        self.call.rows[0] = [0.0, 0.0, 0.0, contacts.size[1] as f32];
        self.pass_over(&first, &sources[0], Drawn::Contacts);
        self.pass_over(&second, &sources[1], Drawn::SmoothContacts);
        self.open_pass(frame, Target::Scene, &rest);
        self.cut(self.window);
    }
}
