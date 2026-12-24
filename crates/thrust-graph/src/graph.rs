use crate::compile::{Access, Plan, Structure};
use crate::place::{Block, MOST, arrange, include, is_valid};
use thrust_core::{Error, Result};
use thrust_gpu::{Commands, Gpu, HeapId, ImageDesc, ImageId, Resource, Usage};

const PLANS: usize = 8;

pub(crate) struct Pass<W> {
    pub name: &'static str,
    pub work: W,
}

pub(crate) struct Transient {
    pub image: ImageId,
    pub desc: ImageDesc,
}

pub struct Graph<W> {
    pub(crate) passes: Vec<Pass<W>>,
    pub(crate) nodes: Vec<Resource>,
    pub(crate) structure: Structure,
    pub(crate) plans: Vec<Plan>,
    pub(crate) transients: Vec<Transient>,
    pub(crate) blocks: Vec<Block>,
    pub(crate) heap: Option<HeapId>,
    pub(crate) heap_bytes: u64,
}

pub struct PassBuilder<'a, W> {
    graph: &'a mut Graph<W>,
}

impl<W> Default for Graph<W> {
    fn default() -> Self {
        Self {
            passes: Vec::new(),
            nodes: Vec::new(),
            structure: Structure::default(),
            plans: Vec::with_capacity(PLANS),
            transients: Vec::new(),
            blocks: Vec::new(),
            heap: None,
            heap_bytes: 0,
        }
    }
}

impl<W> PassBuilder<'_, W> {
    pub fn reads(self, usage: Usage, resources: &[Resource]) -> Self {
        self.add(usage, resources, false)
    }

    pub fn writes(self, usage: Usage, resources: &[Resource]) -> Self {
        self.add(usage, resources, true)
    }

    fn add(self, usage: Usage, resources: &[Resource], writes: bool) -> Self {
        for resource in resources {
            let node = self.graph.node(*resource);
            self.graph.structure.accesses.push(Access { node, usage, writes });
        }
        if let Some(end) = self.graph.structure.ends.last_mut() {
            *end = self.graph.structure.accesses.len() as u32;
        }
        self
    }
}

impl<W> Graph<W> {
    pub fn create(&mut self, gpu: &mut Gpu, desc: ImageDesc) -> Result<ImageId> {
        if self.transients.len() == MOST {
            return Err(Error::new("graph.transients", format!("more than {MOST}")));
        }
        let needs = gpu.image_needs(desc)?;
        let image = gpu.create_vacant_image(desc)?;
        self.transients.push(Transient { image, desc });
        self.blocks.push(Block::new(needs.bytes, needs.alignment));
        Ok(image)
    }

    pub fn resize(&mut self, gpu: &Gpu, image: ImageId, [width, height]: [u32; 2]) -> Result<()> {
        let found = self
            .transients
            .iter()
            .position(|transient| transient.image == image);
        let index = found.ok_or_else(|| Error::new("graph.resize", "not an image of this graph"))?;
        let desc = &mut self.transients[index].desc;
        (desc.width, desc.height) = (width, height);
        let needs = gpu.image_needs(*desc)?;
        self.blocks[index] = Block::new(needs.bytes, needs.alignment);
        self.forget();
        Ok(())
    }

    pub fn forget(&mut self) {
        self.plans.clear();
        self.blocks.iter_mut().for_each(Block::forget);
    }

    pub fn transient_bytes(&self) -> u64 {
        self.heap_bytes
    }

    pub fn begin(&mut self) {
        self.passes.clear();
        self.nodes.clear();
        self.structure.clear();
    }

    pub fn pass(&mut self, name: &'static str, work: W) -> PassBuilder<'_, W> {
        self.passes.push(Pass { name, work });
        self.structure.ends.push(self.structure.accesses.len() as u32);
        PassBuilder { graph: self }
    }

    fn node(&mut self, resource: Resource) -> u16 {
        if let Some(index) = self.nodes.iter().position(|known| *known == resource) {
            return index as u16;
        }
        let transient = match resource {
            Resource::Image(image) => self
                .transients
                .iter()
                .position(|transient| transient.image == image),
            _ => None,
        };
        self.nodes.push(resource);
        self.structure.transients.push(transient.map(|index| index as u8));
        self.nodes.len() as u16 - 1
    }

    pub fn compile(&mut self) -> Result<bool> {
        if let Some(index) = self
            .plans
            .iter()
            .position(|plan| plan.structure == self.structure)
        {
            self.plans[..=index].rotate_right(1);
            return Ok(false);
        }
        let plan = Plan::compile(&self.structure).map_err(|pass| {
            Error::new(
                "graph.unwritten",
                format!("{} reads an image nobody wrote", self.passes[pass].name),
            )
        })?;
        include(&mut self.blocks, &plan.spans);
        self.plans.truncate(PLANS - 1);
        self.plans.insert(0, plan);
        Ok(true)
    }

    pub fn prepare(&mut self, gpu: &mut Gpu) -> Result<()> {
        if self.compile()? && !is_valid(&self.blocks) {
            self.heap_bytes = arrange(&mut self.blocks);
            let places: Vec<_> = self
                .transients
                .iter()
                .zip(&self.blocks)
                .map(|(transient, block)| (transient.image, transient.desc, block.offset))
                .collect();
            self.heap = Some(gpu.place_images(self.heap, self.heap_bytes, &places)?);
        }
        Ok(())
    }

    pub fn execute(
        &self,
        commands: &mut Commands<'_>,
        mut record: impl FnMut(&mut Commands<'_>, &'static str, &W) -> Result<()>,
    ) -> Result<()> {
        let Some(plan) = self.plans.first() else {
            return Ok(());
        };
        for level in &plan.levels {
            let fresh = &plan.fresh[level.fresh.start as usize..level.fresh.end as usize];
            let images = fresh.iter().filter_map(|node| match self.nodes[*node as usize] {
                Resource::Image(image) => Some(image),
                _ => None,
            });
            if !level.after.is_empty() {
                commands.synchronize(level.before, level.after, images);
            }
            for step in &plan.steps[level.steps.start as usize..level.steps.end as usize] {
                let pass = &self.passes[*step as usize];
                record(commands, pass.name, &pass.work)?;
            }
        }
        Ok(())
    }
}
