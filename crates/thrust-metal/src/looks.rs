#![allow(unsafe_code)]

use crate::backend::{Buffer, Metal};
use crate::context::Gpu;
use crate::pass::{Encoder, Slot, Unit, fragment_bytes, fragment_texture, screen, vertex_bytes};
use crate::pipelines::Pipeline;
use crate::targets::{
    DEPTH, Image, Kept, PassPlan, RawTexture, Shadows, Targets, area, image, shadow_format,
};
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBuffer, MTLCommandEncoder, MTLLoadAction, MTLPrimitiveType, MTLRenderCommandEncoder,
    MTLRenderPassDescriptor, MTLStoreAction,
};
use thrust_core::Result;
use thrust_raster::Quality;
use thrust_raster::backend::{FAR_SHADE_SIDE, Frame, ShownSplats, Target};

#[derive(Clone, Copy, Default)]
pub(crate) struct Finishing {
    pub blurs: bool,
    pub grades: bool,
}

pub(crate) struct Looks {
    pub depth: RawTexture,
    pub contacts: Option<Contacts>,
    pub whole: PassPlan,
    pub bytes: usize,
}

pub(crate) struct Contacts {
    size: [u32; 2],
    plans: [PassPlan; 2],
    maps: [RawTexture; 2],
    opening: PassPlan,
    rest: PassPlan,
}

fn plain_plan(map: &RawTexture) -> PassPlan {
    let plan = MTLRenderPassDescriptor::new();
    let color = unsafe { plan.colorAttachments().objectAtIndexedSubscript(0) };
    color.setLoadAction(MTLLoadAction::DontCare);
    color.setStoreAction(MTLStoreAction::Store);
    color.setTexture(Some(map));
    plan
}

impl Looks {
    pub fn new(gpu: &Gpu, targets: &Targets, quality: &Quality) -> Result<Self> {
        let inner = targets.inner;
        let mut bytes = 0;
        let single = if quality.samples > 1 {
            bytes += area(inner);
            Some(image(
                gpu,
                &Image {
                    format: DEPTH,
                    ..Image::flat(inner)
                },
            )?)
        } else {
            None
        };
        let plan = |kept| targets.plan(kept, single.as_ref());
        let contacts = if quality.occlusion {
            let size = inner.map(|side| side.div_ceil(2));
            let maps = [image(gpu, &Image::flat(size))?, image(gpu, &Image::flat(size))?];
            bytes += area(size) * 2;
            Some(Contacts {
                size,
                plans: [plain_plan(&maps[0]), plain_plan(&maps[1])],
                maps,
                opening: plan(Kept::Opening),
                rest: plan(Kept::Rest),
            })
        } else {
            None
        };
        Ok(Self {
            whole: plan(Kept::Depth),
            depth: single.unwrap_or_else(|| targets.depth().clone()),
            contacts,
            bytes,
        })
    }
}

impl Metal {
    pub(crate) fn prepare_looks(&mut self) -> Result<()> {
        if self.looks.is_none() {
            self.looks = Some(Looks::new(&self.gpu, &self.targets, &self.quality)?);
        }
        Ok(())
    }

    pub(crate) fn scene_plan(&self, frame: &Frame<Self>) -> &PassPlan {
        let looks = self.looks.as_ref();
        let contacts = looks.and_then(|looks| looks.contacts.as_ref());
        match (looks, contacts) {
            (_, Some(contacts)) if frame.occludes() => &contacts.opening,
            (Some(looks), _) if frame.blurs() => &looks.whole,
            _ => &self.targets.scene,
        }
    }

    fn pass_over(
        &self,
        plan: &PassPlan,
        pipeline: &Pipeline,
        size: [u32; 2],
        maps: [&RawTexture; 2],
    ) -> Result<()> {
        let encoder = self.encoder(plan)?;
        self.bind_uniforms(&encoder);
        fragment_bytes(&encoder, Slot::Texel, &[0.0, 0.0, 0.0, size[1] as f32]);
        fragment_texture(&encoder, Unit::Depth, maps[0]);
        fragment_texture(&encoder, Unit::Occlusion, maps[1]);
        screen(&encoder, pipeline);
        encoder.endEncoding();
        Ok(())
    }

    pub(crate) fn find_contacts(&mut self, frame: &Frame<Self>) -> Result<()> {
        let Some((looks, contacts)) = self
            .looks
            .as_ref()
            .and_then(|looks| Some((looks, looks.contacts.as_ref()?)))
        else {
            return Ok(());
        };
        if let Some(encoder) = self.open.take() {
            encoder.endEncoding();
        }
        let ([first, second], [rough, smooth]) = (&contacts.plans, &contacts.maps);
        let pipelines = &self.pipelines;
        let size = contacts.size;
        self.pass_over(
            first,
            &pipelines.contacts,
            size,
            [&looks.depth, self.extras.nothing()],
        )?;
        self.pass_over(second, &pipelines.smooth_contacts, size, [&looks.depth, rough])?;
        let encoder = self.open_pass(frame, Target::Scene, &contacts.rest)?;
        fragment_texture(&encoder, Unit::Occlusion, smooth);
        self.open = Some(encoder);
        Ok(())
    }

    pub(crate) fn bind_uniforms(&self, encoder: &Encoder) {
        let frame: Option<&ProtocolObject<dyn MTLBuffer>> = self.uniforms.as_deref();
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(frame, 0, Slot::Frame as usize);
            encoder.setFragmentBuffer_offset_atIndex(frame, 0, Slot::Frame as usize);
        }
    }

    pub(crate) fn open_far_shade(&mut self) -> Result<()> {
        if self.extras.far_side != FAR_SHADE_SIDE {
            let format = shadow_format(&self.quality);
            let far = Shadows::with(&self.gpu, format, FAR_SHADE_SIDE, 1)?;
            self.extras.grow_far(far);
        }
        let encoder = self.encoder(&self.extras.far.layers[0])?;
        self.bind_uniforms(&encoder);
        self.area = [FAR_SHADE_SIDE; 2];
        self.window = None;
        self.pass = Target::Shadow(0);
        self.open = Some(encoder);
        Ok(())
    }

    pub(crate) fn put_splats(&self, splats: &ShownSplats<Self>) {
        let Some(encoder) = self.open.as_ref().filter(|_| !self.hidden) else {
            return;
        };
        encoder.setRenderPipelineState(&self.pipelines.splat);
        encoder.setDepthStencilState(Some(&self.shaders.behind_depth));
        vertex_bytes(encoder, Slot::Board, &splats.place);
        vertex_bytes(
            encoder,
            Slot::Texel,
            &[splats.opacity, splats.brightness, 0.0, 0.0],
        );
        let order: &Buffer = splats.order;
        unsafe {
            encoder.setVertexTexture_atIndex(Some(&splats.splats.raw), Unit::Source as usize);
            encoder.setVertexBuffer_offset_atIndex(Some(&order.raw), 0, Slot::Visible as usize);
            encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(
                MTLPrimitiveType::TriangleStrip,
                0,
                4,
                splats.count as usize,
            );
        }
    }

    pub(crate) fn finish_pipeline(&self) -> (&Pipeline, bool) {
        let changed = self.finishing.blurs || self.finishing.grades;
        if changed {
            (&self.pipelines.finish, true)
        } else {
            (&self.pipelines.copy, false)
        }
    }

    pub(crate) fn bind_finish(&self, encoder: &Encoder) {
        self.bind_uniforms(encoder);
        let looks = self.looks.as_ref().filter(|_| self.finishing.blurs);
        let depth = looks.map_or(self.extras.no_depth(), |looks| &looks.depth);
        fragment_texture(encoder, Unit::Depth, depth);
    }
}
