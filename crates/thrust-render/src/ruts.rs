use crate::frame::PushData;
use thrust_core::Result;
use thrust_core::bytemuck::{self, Pod, Zeroable, bytes_of};
use thrust_gpu::{BufferId, BufferKind, Format, Gpu, ImageDesc, ImageId, Scope};

const COPIES: usize = 2;
const HEADER: u64 = 64;

#[derive(Clone, Copy, PartialEq, Debug, Pod, Zeroable)]
#[repr(C)]
pub struct Rut {
    pub place: [f32; 2],
    pub heading: [f32; 2],
    pub half: [f32; 2],
    pub kind: f32,
    pub strength: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct RutsDesc {
    pub extent: [f32; 2],
    pub cells: [u32; 2],
    pub limit: usize,
    pub strength: f32,
    pub faintest: f32,
    pub snowy_layers: u32,
    pub loose_layers: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct RutsRecord {
    pub(crate) origin: [f32; 2],
    inverse: [f32; 2],
    texel: [f32; 2],
    picture: u32,
    strength: f32,
    faintest: f32,
    snowy: u32,
    loose: u32,
    padding: u32,
    fade: [f32; 2],
    list: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct Press {
    pub push: PushData,
    pub picture: ImageId,
    pub size: [u32; 2],
    pub count: u32,
    pub clear: bool,
    pub fades: bool,
}

pub struct Ruts {
    pub(crate) scope: Scope,
    pub(crate) record: RutsRecord,
    picture: ImageId,
    size: [u32; 2],
    limit: usize,
    list: Vec<Rut>,
    fade: Option<[f32; 2]>,
    drawn: bool,
    sending: [Option<u32>; 2],
    clearing: bool,
    buffers: [BufferId; COPIES],
}

impl Ruts {
    pub(crate) fn new(gpu: &mut Gpu, desc: &RutsDesc) -> Result<Self> {
        let size = desc.cells.map(|side| side.max(1));
        let picture = gpu.create_target(ImageDesc {
            width: size[0],
            height: size[1],
            mips: 1,
            format: Format::Rg16Float,
        })?;
        let extent = desc.extent.map(|side| side.max(1e-3));
        let bytes = HEADER + (desc.limit * size_of::<Rut>()) as u64;
        Ok(Self {
            scope: Scope::default(),
            record: RutsRecord {
                origin: [0.0; 2],
                inverse: extent.map(|side| 1.0 / side),
                texel: [extent[0] / size[0] as f32, extent[1] / size[1] as f32],
                picture: picture.slot(),
                strength: desc.strength,
                faintest: desc.faintest,
                snowy: desc.snowy_layers,
                loose: desc.loose_layers,
                padding: 0,
                fade: [1.0; 2],
                list: 0,
            },
            picture,
            size,
            limit: desc.limit,
            list: Vec::with_capacity(desc.limit),
            fade: None,
            drawn: false,
            sending: [None; 2],
            clearing: false,
            buffers: [
                gpu.create_buffer(bytes, BufferKind::Shared)?,
                gpu.create_buffer(bytes, BufferKind::Shared)?,
            ],
        })
    }

    pub fn press(&mut self, ruts: &[Rut]) {
        let room = ruts.len().min(self.limit - self.list.len());
        self.list.extend_from_slice(&ruts[..room]);
    }

    pub fn fade(&mut self, [deep, shallow]: [f32; 2]) {
        let [first, second] = self.fade.unwrap_or([1.0; 2]);
        self.fade = Some([first * deep, second * shallow]);
    }

    pub(crate) fn upload(&mut self, gpu: &mut Gpu) -> Result<()> {
        let buffer = self.buffers[gpu.frame_slot()];
        self.record.list = gpu.address(buffer)? + HEADER;
        self.record.fade = self.fade.unwrap_or([1.0; 2]);
        gpu.write(buffer, 0, bytes_of(&self.record))?;
        let pressed = !self.list.is_empty();
        if pressed {
            gpu.write(buffer, HEADER, bytemuck::cast_slice(&self.list))?;
        }
        self.clearing = !self.drawn;
        let fades = self.fade.is_some() || self.clearing;
        self.sending = [fades.then_some(1), pressed.then_some(self.list.len() as u32)];
        self.drawn = true;
        self.fade = None;
        self.list.clear();
        Ok(())
    }

    pub(crate) fn address(&self, gpu: &Gpu) -> Result<u64> {
        gpu.address(self.buffers[gpu.frame_slot()])
    }

    pub(crate) fn picture(&self) -> ImageId {
        self.picture
    }

    pub(crate) fn pending(&self, frame: u64) -> [Option<(&'static str, Press)>; 2] {
        let press = |count: u32, fades: bool| Press {
            push: PushData {
                frame,
                source: u32::from(fades),
                ..PushData::zeroed()
            },
            picture: self.picture,
            size: self.size,
            count,
            clear: fades && self.clearing,
            fades,
        };
        let [fade, list] = self.sending;
        [
            fade.map(|count| ("ruts_fade", press(count, true))),
            list.map(|count| ("ruts", press(count, false))),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_have_the_size_of_the_shader() {
        assert_eq!(size_of::<Rut>(), 32);
        assert_eq!(size_of::<RutsRecord>() as u64, HEADER);
    }
}
