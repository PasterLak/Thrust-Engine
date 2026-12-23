use thrust_core::Result;
use thrust_gpu::{Format, Gpu, ImageDesc, ImageId};

pub(crate) struct Targets {
    pub depth: [ImageId; 2],
    pub normals: [ImageId; 2],
    pub moments: [ImageId; 2],
    pub light_history: [ImageId; 2],
    pub resolved: [ImageId; 2],
    pub albedo: ImageId,
    pub material: ImageId,
    pub motion: ImageId,
    pub light: ImageId,
    pub filter_a: ImageId,
    pub filter_b: ImageId,
    pub hdr: ImageId,
    pub sky: ImageId,
    pub cloud_noise: ImageId,
    pub shelter: ImageId,
    pub fog: [ImageId; 2],
    pub fog_sum: ImageId,
    pub screen: ImageId,
    pub resolved_mips: u32,
    pub upscaler_depth: Option<ImageId>,
    pub neural: Option<[ImageId; 3]>,
    pub guides: Option<[ImageId; 4]>,
    pub sea: Option<Sea>,
    pub lens: Option<[ImageId; 2]>,
    pub wide_screen: Option<ImageId>,
}

#[derive(Clone, Copy)]
pub(crate) struct Sea {
    pub waves: [ImageId; 3],
    pub work: [ImageId; 2],
}

const LENS_TILE: u32 = 16;
const SEA_SIZE: u32 = 256;
const SKY_SIZE: u32 = 1536;
const NOISE_SIZE: u32 = 528;
const SHELTER_SIZE: u32 = 1024;
pub(crate) const FOG_SIZE: [u32; 2] = [1024, 432];

impl Targets {
    pub fn new(gpu: &mut Gpu, [width, height]: [u32; 2]) -> Result<Self> {
        let resolved_mips = 8;
        let mut image = |format, mips| {
            gpu.create_target(ImageDesc {
                width,
                height,
                mips,
                format,
            })
        };
        let mut single = |format| image(format, 1);
        let hdr = Format::Rgba16Float;
        Ok(Self {
            depth: [single(Format::R32Float)?, single(Format::R32Float)?],
            normals: [single(Format::Rgba16Snorm)?, single(Format::Rgba16Snorm)?],
            moments: [single(hdr)?, single(hdr)?],
            light_history: [single(hdr)?, single(hdr)?],
            albedo: single(Format::Rgba8Unorm)?,
            material: single(Format::Rgba8Unorm)?,
            motion: single(Format::Rg16Float)?,
            light: single(hdr)?,
            filter_a: single(hdr)?,
            filter_b: single(hdr)?,
            hdr: single(hdr)?,
            screen: single(Format::Rgba8Unorm)?,
            resolved: [image(hdr, resolved_mips)?, image(hdr, resolved_mips)?],
            sky: gpu.create_image(ImageDesc {
                width: SKY_SIZE,
                height: SKY_SIZE,
                mips: 10,
                format: hdr,
            })?,
            cloud_noise: fixed(gpu, [NOISE_SIZE; 2], Format::Rgba8Unorm)?,
            shelter: fixed(gpu, [SHELTER_SIZE; 2], Format::R32Float)?,
            fog: [fixed(gpu, FOG_SIZE, hdr)?, fixed(gpu, FOG_SIZE, hdr)?],
            fog_sum: fixed(gpu, FOG_SIZE, hdr)?,
            resolved_mips,
            upscaler_depth: None,
            neural: None,
            guides: None,
            sea: None,
            lens: None,
            wide_screen: None,
        })
    }

    #[cfg(all(feature = "dlss", windows))]
    pub fn ensure_upscaler_depth(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        if self.upscaler_depth.is_none() {
            self.upscaler_depth = Some(target(gpu, size, Format::R32Float)?);
        }
        Ok(())
    }

    #[cfg(all(feature = "dlss", windows))]
    pub fn ensure_neural(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        if self.neural.is_none() {
            self.neural = Some([
                target(gpu, size, Format::Rgba8Unorm)?,
                target(gpu, size, Format::Rg16Float)?,
                target(gpu, size, Format::Rgba8Unorm)?,
            ]);
        }
        Ok(())
    }

    pub fn ensure_wide_screen(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        if self.wide_screen.is_none() {
            self.wide_screen = Some(target(gpu, size, Format::Rgba16Float)?);
        }
        Ok(())
    }

    pub fn ensure_lens(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        if self.lens.is_none() {
            let tiles = size.map(|side| side.div_ceil(LENS_TILE));
            self.lens = Some([
                target(gpu, size, Format::Rgba16Float)?,
                target(gpu, tiles, Format::Rgba16Float)?,
            ]);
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

    #[cfg(all(feature = "dlss", windows))]
    pub fn ensure_guides(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        if self.guides.is_none() {
            self.guides = Some([
                target(gpu, size, Format::Rgba8Unorm)?,
                target(gpu, size, Format::Rgba8Unorm)?,
                target(gpu, size, Format::Rgba16Float)?,
                target(gpu, size, Format::R32Float)?,
            ]);
        }
        Ok(())
    }

    pub fn resize(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        let pairs = [
            self.depth,
            self.normals,
            self.moments,
            self.light_history,
            self.resolved,
        ];
        let singles = [
            self.albedo,
            self.material,
            self.motion,
            self.light,
            self.filter_a,
            self.filter_b,
            self.hdr,
            self.screen,
        ];
        let optional = self
            .upscaler_depth
            .into_iter()
            .chain(self.neural.into_iter().flatten())
            .chain(self.guides.into_iter().flatten())
            .chain(self.wide_screen);
        if let Some([blurred, tiles]) = self.lens {
            gpu.resize_target(blurred, size)?;
            gpu.resize_target(tiles, size.map(|side| side.div_ceil(LENS_TILE)))?;
        }
        for id in pairs.into_iter().flatten().chain(singles).chain(optional) {
            gpu.resize_target(id, size)?;
        }
        Ok(())
    }

    pub fn noise_groups(&self) -> [u32; 2] {
        [NOISE_SIZE / 8; 2]
    }

    pub fn sky_groups(&self, complete: bool) -> [u32; 2] {
        [SKY_SIZE / if complete { 8 } else { 32 }; 2]
    }

    pub fn shelter_groups(&self, complete: bool) -> [u32; 2] {
        [SHELTER_SIZE / if complete { 8 } else { 64 }; 2]
    }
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
