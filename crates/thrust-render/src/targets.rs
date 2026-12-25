use thrust_core::Result;
use thrust_gpu::{Format, Gpu, ImageDesc, ImageId};
use thrust_graph::Graph;

pub(crate) struct Targets {
    pub depth: [ImageId; 2],
    pub normals: [ImageId; 2],
    pub moments: [ImageId; 2],
    pub light_history: [ImageId; 2],
    pub resolved: [ImageId; 2],
    pub frame: FrameImages,
    pub sky: ImageId,
    pub cloud_noise: ImageId,
    pub shelter: ImageId,
    pub fog: [ImageId; 2],
    pub fog_sum: ImageId,
    pub screen: ImageId,
    pub resolved_mips: u32,
    pub sea: Option<Sea>,
    pub wide_screen: Option<ImageId>,
}

pub(crate) struct FrameImages {
    pub albedo: ImageId,
    pub material: ImageId,
    pub motion: ImageId,
    pub light: ImageId,
    pub filter_a: ImageId,
    pub filter_b: ImageId,
    pub hdr: ImageId,
    pub visibility: ImageId,
    pub drawn_depth: ImageId,
    pub upscaler_depth: ImageId,
    pub neural: [ImageId; 3],
    pub guides: [ImageId; 4],
    pub lens: ImageId,
    pub effects: [ImageId; 2],
    pub lens_tiles: ImageId,
    pub bloom: ImageId,
}

#[derive(Clone, Copy)]
pub(crate) struct Sea {
    pub waves: [ImageId; 3],
    pub work: [ImageId; 2],
}

const LENS_TILE: u32 = 16;
const RESOLVED_MIPS: u32 = 8;
const SEA_SIZE: u32 = 256;
pub const SKY_SIZE: u32 = 1536;
pub(crate) const SKY_ROWS: u32 = SKY_SIZE / 32;
const NOISE_SIZE: u32 = 528;
const SHELTER_SIZE: u32 = 1024;
pub(crate) const FOG_SIZE: [u32; 2] = [1024, 432];

pub(crate) struct EyeImages {
    pub screen: ImageId,
    pairs: [[ImageId; 2]; 5],
    fog: [ImageId; 2],
}

impl EyeImages {
    pub fn new(gpu: &mut Gpu, size: [u32; 2]) -> Result<Self> {
        let hdr = Format::Rgba16Float;
        let mut pair = |format, mips| -> Result<[ImageId; 2]> {
            let desc = ImageDesc {
                width: size[0],
                height: size[1],
                mips,
                format,
            };
            Ok([gpu.create_target(desc)?, gpu.create_target(desc)?])
        };
        Ok(Self {
            pairs: [
                pair(Format::R32Float, 1)?,
                pair(Format::Rgba16Snorm, 1)?,
                pair(hdr, 1)?,
                pair(hdr, 1)?,
                pair(hdr, RESOLVED_MIPS)?,
            ],
            fog: [fixed(gpu, FOG_SIZE, hdr)?, fixed(gpu, FOG_SIZE, hdr)?],
            screen: target(gpu, size, Format::Rgba8Unorm)?,
        })
    }

    pub fn pairs(&self, index: usize) -> [ImageId; 2] {
        self.pairs[index]
    }

    pub fn resize(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        for id in self.pairs.into_iter().flatten().chain([self.screen]) {
            gpu.resize_target(id, size)?;
        }
        Ok(())
    }
}

impl Targets {
    pub fn exchange(&mut self, other: &mut EyeImages) {
        let own = [
            &mut self.depth,
            &mut self.normals,
            &mut self.moments,
            &mut self.light_history,
            &mut self.resolved,
        ];
        for (own, other) in own.into_iter().zip(&mut other.pairs) {
            std::mem::swap(own, other);
        }
        std::mem::swap(&mut self.fog, &mut other.fog);
        std::mem::swap(&mut self.screen, &mut other.screen);
    }

    pub fn new<W>(gpu: &mut Gpu, graph: &mut Graph<W>, size: [u32; 2]) -> Result<Self> {
        let hdr = Format::Rgba16Float;
        let mut kept = |format| target(gpu, size, format);
        let depth = [kept(Format::R32Float)?, kept(Format::R32Float)?];
        let normals = [kept(Format::Rgba16Snorm)?, kept(Format::Rgba16Snorm)?];
        let moments = [kept(hdr)?, kept(hdr)?];
        let light_history = [kept(hdr)?, kept(hdr)?];
        let screen = kept(Format::Rgba8Unorm)?;
        let mut resolved = || {
            gpu.create_target(ImageDesc {
                width: size[0],
                height: size[1],
                mips: RESOLVED_MIPS,
                format: hdr,
            })
        };
        let resolved = [resolved()?, resolved()?];
        let mut brief = |[width, height]: [u32; 2], format| {
            let desc = ImageDesc {
                width,
                height,
                mips: 1,
                format,
            };
            graph.create(gpu, desc)
        };
        let unorm = Format::Rgba8Unorm;
        let frame = FrameImages {
            albedo: brief(size, unorm)?,
            material: brief(size, unorm)?,
            motion: brief(size, Format::Rg16Float)?,
            light: brief(size, hdr)?,
            filter_a: brief(size, hdr)?,
            filter_b: brief(size, hdr)?,
            hdr: brief(size, hdr)?,
            visibility: brief(size, Format::R32Uint)?,
            drawn_depth: brief(size, Format::Depth32Float)?,
            upscaler_depth: brief(size, Format::R32Float)?,
            neural: [
                brief(size, unorm)?,
                brief(size, Format::Rg16Float)?,
                brief(size, unorm)?,
            ],
            guides: [
                brief(size, unorm)?,
                brief(size, unorm)?,
                brief(size, hdr)?,
                brief(size, Format::R32Float)?,
            ],
            lens: brief(size, hdr)?,
            effects: [brief(size, hdr)?, brief(size, hdr)?],
            lens_tiles: brief(lens_tiles(size), hdr)?,
            bloom: brief(quarter(size), hdr)?,
        };
        Ok(Self {
            depth,
            normals,
            moments,
            light_history,
            resolved,
            frame,
            screen,
            sky: gpu.create_image(ImageDesc {
                width: SKY_SIZE,
                height: SKY_SIZE,
                mips: 10,
                format: hdr,
            })?,
            cloud_noise: fixed(gpu, [NOISE_SIZE; 2], unorm)?,
            shelter: fixed(gpu, [SHELTER_SIZE; 2], Format::R32Float)?,
            fog: [fixed(gpu, FOG_SIZE, hdr)?, fixed(gpu, FOG_SIZE, hdr)?],
            fog_sum: fixed(gpu, FOG_SIZE, hdr)?,
            resolved_mips: RESOLVED_MIPS,
            sea: None,
            wide_screen: None,
        })
    }

    pub fn resize_history(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        let pairs = [
            self.depth,
            self.normals,
            self.moments,
            self.light_history,
            self.resolved,
        ];
        for id in pairs.into_iter().flatten() {
            gpu.resize_target(id, size)?;
        }
        Ok(())
    }

    pub fn ensure_wide_screen(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        if self.wide_screen.is_none() {
            self.wide_screen = Some(target(gpu, size, Format::Rgba16Float)?);
        }
        Ok(())
    }

    pub fn ensure_sea(&mut self, gpu: &mut Gpu) -> Result<()> {
        if self.sea.is_none() {
            let mut waves = || {
                gpu.create_image(ImageDesc {
                    width: SEA_SIZE,
                    height: SEA_SIZE,
                    mips: 9,
                    format: Format::Rgba16Float,
                })
            };
            let waves = [waves()?, waves()?, waves()?];
            let mut work = || fixed(gpu, [SEA_SIZE, SEA_SIZE * 3], Format::Rgba16Float);
            self.sea = Some(Sea {
                waves,
                work: [work()?, work()?],
            });
        }
        Ok(())
    }

    pub fn resize<W>(&mut self, gpu: &mut Gpu, graph: &mut Graph<W>, size: [u32; 2]) -> Result<()> {
        self.resize_history(gpu, size)?;
        for id in [self.screen].into_iter().chain(self.wide_screen) {
            gpu.resize_target(id, size)?;
        }
        let frame = &self.frame;
        let brief = [
            frame.albedo,
            frame.material,
            frame.motion,
            frame.light,
            frame.filter_a,
            frame.filter_b,
            frame.hdr,
            frame.visibility,
            frame.drawn_depth,
            frame.upscaler_depth,
            frame.lens,
        ];
        for id in brief
            .into_iter()
            .chain(frame.neural)
            .chain(frame.guides)
            .chain(frame.effects)
        {
            graph.resize(gpu, id, size)?;
        }
        graph.resize(gpu, frame.lens_tiles, lens_tiles(size))?;
        graph.resize(gpu, frame.bloom, quarter(size))
    }

    pub fn noise_groups(&self) -> [u32; 2] {
        [NOISE_SIZE / 8; 2]
    }

    pub fn sky_groups(&self, complete: bool, rows: u32) -> [u32; 2] {
        if complete {
            [SKY_SIZE / 8; 2]
        } else {
            [SKY_ROWS, rows]
        }
    }

    pub fn shelter_groups(&self, complete: bool) -> [u32; 2] {
        [SHELTER_SIZE / if complete { 8 } else { 64 }; 2]
    }
}

fn quarter(size: [u32; 2]) -> [u32; 2] {
    size.map(|side| (side / 4).max(1))
}

fn lens_tiles(size: [u32; 2]) -> [u32; 2] {
    size.map(|side| side.div_ceil(LENS_TILE))
}

fn target(gpu: &mut Gpu, [width, height]: [u32; 2], format: Format) -> Result<ImageId> {
    gpu.create_target(ImageDesc {
        width,
        height,
        mips: 1,
        format,
    })
}

fn fixed(gpu: &mut Gpu, [width, height]: [u32; 2], format: Format) -> Result<ImageId> {
    gpu.create_image(ImageDesc {
        width,
        height,
        mips: 1,
        format,
    })
}
