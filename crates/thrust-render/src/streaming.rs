use crate::live::{Slots, limit, unknown};
use crate::materials::{MaterialRecord, NO_TEXTURE, SCREEN, check_ground, collect_jobs};
use crate::pages::{PAGED, Pages, wants_pages};
use crate::residency::{Need, Residency};
use crate::scene::{Material, MaterialFlags};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{Builder, JoinHandle};
use thrust_asset::{AssetStore, Texture, TextureJob, TextureKind, load_texture, load_textures};
use thrust_core::bytemuck::{self, Zeroable};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Commands, Format, Gpu, ImageDesc, ImageId, ImageUpload, Uploader};

const MAX_SLOTS: usize = 2048;
const TAIL_SIDE: u32 = 128;
const REFERENCE_MIP: i32 = 10;
const WORKERS: usize = 4;
const MAX_PENDING: usize = 16;
const RELEASE_FRAMES: u32 = 3;
const UNSEEN: u32 = u32::MAX;

struct Streamed {
    format: Format,
    tail: ImageId,
    tail_side: u32,
    sharp: Option<(ImageId, u32)>,
}

type Request = (usize, u32);
type Loaded = (usize, Texture);

pub(crate) struct TextureStreamer {
    textures: Vec<Streamed>,
    residency: Residency,
    pages: Option<Pages>,
    records: Vec<MaterialRecord>,
    slots: Vec<[Option<usize>; 4]>,
    screens: Vec<(usize, u32)>,
    known: Vec<TextureJob>,
    opaque: Vec<bool>,
    live: Slots,
    pub materials: BufferId,
    pub feedback: BufferId,
    readbacks: [BufferId; 2],
    staging: [BufferId; 2],
    staging_bytes: u64,
    recorded: [bool; 2],
    uploads: Vec<ImageUpload>,
    requests: Option<Sender<Request>>,
    loaded: Receiver<Result<Loaded>>,
    waiting: VecDeque<Loaded>,
    pending: usize,
    releasing: u32,
    changed: bool,
    glassy: bool,
    workers: Vec<JoinHandle<()>>,
}

pub(crate) fn format(kind: TextureKind) -> Format {
    match kind {
        TextureKind::Color => Format::Bc1Srgb,
        TextureKind::ColorCutout => Format::Bc3Srgb,
        TextureKind::Normal => Format::Bc5Unorm,
        TextureKind::Data => Format::Bc1Unorm,
        TextureKind::Height => Format::Bc4Unorm,
    }
}

fn describe(texture: &Texture, format: Format) -> ImageDesc {
    ImageDesc {
        width: texture.size[0],
        height: texture.size[1],
        mips: texture.mips,
        format,
    }
}

struct Workers {
    requests: Sender<Request>,
    loaded: Receiver<Result<Loaded>>,
    threads: Vec<JoinHandle<()>>,
}

fn spawn_workers(jobs: Vec<TextureJob>, store: &Arc<AssetStore>) -> Result<Workers> {
    let (requests, queue) = channel::<Request>();
    let (results, loaded) = channel();
    let (jobs, queue) = (Arc::new(jobs), Arc::new(Mutex::new(queue)));
    let mut workers = Vec::with_capacity(WORKERS);
    for _ in 0..WORKERS {
        let (jobs, store, queue, results) = (jobs.clone(), store.clone(), queue.clone(), results.clone());
        let work = move || {
            while let Some((index, side)) = queue.lock().ok().and_then(|queue| queue.recv().ok()) {
                let texture = load_texture(&jobs[index], &store, side);
                if results.send(texture.map(|texture| (index, texture))).is_err() {
                    return;
                }
            }
        };
        let worker = Builder::new().name("texture stream".into()).spawn(work);
        workers.push(worker.map_err(Error::wrap("render.stream", "worker"))?);
    }
    Ok(Workers {
        requests,
        loaded,
        threads: workers,
    })
}

impl TextureStreamer {
    pub fn new(
        gpu: &mut Gpu,
        uploader: &mut Uploader,
        materials: &[Material],
        store: &Arc<AssetStore>,
        room: usize,
        staging_bytes: u64,
        page_megabytes: u32,
    ) -> Result<Self> {
        let (jobs, slots) = collect_jobs(materials);
        let known = jobs.clone();
        let mut textures = Vec::with_capacity(jobs.len());
        let mut needs = Vec::with_capacity(jobs.len());
        let mut paged = Vec::new();
        for (job, texture) in jobs.iter().zip(load_textures(&jobs, store, TAIL_SIDE)?) {
            let format = format(job.kind);
            textures.push(Streamed {
                format,
                tail: uploader.image(gpu, describe(&texture, format), &texture.data)?,
                tail_side: texture.size[0],
                sharp: None,
            });
            let tail = (texture.source[0] / texture.size[0]).ilog2();
            let mut need = Need::new(
                tail,
                (0..=tail).map(|mip| {
                    let side = |axis: usize| (texture.source[axis] >> mip).max(1);
                    let level = ImageDesc {
                        width: side(0),
                        height: side(1),
                        mips: texture.mips + tail - mip,
                        format,
                    };
                    level.bytes() as u64
                }),
                texture.source[0],
                staging_bytes,
            );
            if page_megabytes > 0 && wants_pages(gpu, job.kind, texture.source) {
                paged.push((job.clone(), textures[textures.len() - 1].tail));
                need.keep_tail();
            }
            needs.push(need);
        }
        let records: Vec<_> = materials.iter().map(MaterialRecord::new).collect();
        let live = Slots::new(records.len(), room);
        let capacity = ((records.len() + room) * size_of::<MaterialRecord>()) as u64;
        let glassy = materials
            .iter()
            .any(|material| material.flags.contains(MaterialFlags::GLASS));
        let opaque = materials.iter().map(Material::opaque).collect();
        let words = (MAX_SLOTS * 4) as u64;
        let mut buffer = |size, kind| gpu.create_buffer(size, kind);
        let materials = buffer(capacity, BufferKind::Device)?;
        let readbacks = [
            buffer(words, BufferKind::Readback)?,
            buffer(words, BufferKind::Readback)?,
        ];
        let staging = [
            buffer(staging_bytes, BufferKind::Upload)?,
            buffer(staging_bytes, BufferKind::Upload)?,
        ];
        let feedback = uploader.buffer(gpu, &[&[u8::MAX; MAX_SLOTS * 4]])?;
        let Workers {
            requests,
            loaded,
            threads: workers,
        } = spawn_workers(jobs, store)?;
        let pages = (!paged.is_empty()).then(|| Pages::new(gpu, store, &paged, page_megabytes));
        Ok(Self {
            pages: pages.transpose()?,
            residency: Residency::new(needs),
            textures,
            records,
            slots,
            screens: Vec::new(),
            known,
            opaque,
            glassy,
            live,
            materials,
            feedback,
            readbacks,
            staging,
            staging_bytes,
            recorded: [false; 2],
            uploads: Vec::with_capacity(MAX_PENDING),
            requests: Some(requests),
            loaded,
            waiting: VecDeque::with_capacity(MAX_PENDING),
            pending: 0,
            releasing: 0,
            changed: true,
            workers,
        })
    }

    pub fn recolor(&mut self, material: usize, color: [f32; 3]) {
        if let Some(record) = self.records.get_mut(material)
            && record.color != color
        {
            record.color = color;
            self.changed = true;
        }
    }

    pub fn opaque(&self, material: usize) -> Option<bool> {
        self.opaque.get(self.place(material)?).copied()
    }

    pub fn glassy(&self) -> bool {
        self.glassy
    }

    pub fn shines(&self, material: usize) -> bool {
        self.place(material)
            .is_some_and(|place| self.records[place].flags & MaterialFlags::LIGHT.0 as u32 != 0)
    }

    fn place(&self, material: usize) -> Option<usize> {
        let first = self.records.len().min(self.live.first());
        if material < first {
            return Some(material);
        }
        self.live.find(material).map(|slot| first + slot)
    }

    fn describe_material(&self, material: &Material) -> Result<[Option<usize>; 4]> {
        let (jobs, slots) = collect_jobs(std::slice::from_ref(material));
        let mut found = [None; 4];
        for (found, slot) in found.iter_mut().zip(slots[0]) {
            let Some(job) = slot.map(|slot| &jobs[slot]) else {
                continue;
            };
            let known = self.known.iter().position(|known| known == job);
            *found = Some(known.ok_or_else(|| {
                Error::new(
                    "render.texture",
                    format!("{} is not used by the loaded scene", job.path),
                )
            })?);
        }
        check_ground(material, &self.slots)?;
        Ok(found)
    }

    pub fn add_material(&mut self, material: &Material) -> Result<usize> {
        let slots = self.describe_material(material)?;
        let (slot, id) = self.live.take().ok_or_else(|| limit("more materials"))?;
        let place = self.live.first() + slot;
        if place == self.records.len() {
            self.records.push(MaterialRecord::zeroed());
            self.slots.push([None; 4]);
            self.opaque.push(true);
        }
        self.records[place] = MaterialRecord::new(material);
        self.glassy |= material.flags.contains(MaterialFlags::GLASS);
        self.slots[place] = slots;
        self.opaque[place] = material.opaque();
        self.changed = true;
        Ok(id)
    }

    pub fn set_material(&mut self, id: usize, material: &Material) -> Result<()> {
        let place = self.place(id).ok_or_else(|| unknown("material"))?;
        let lights = (self.records[place].flags ^ material.flags.0 as u32) & MaterialFlags::LIGHT.0 as u32;
        if self.opaque[place] != material.opaque() || lights != 0 {
            return Err(Error::new(
                "render.material",
                "a material cannot change between solid and cut out or start to light the scene",
            ));
        }
        self.slots[place] = self.describe_material(material)?;
        self.records[place] = MaterialRecord::new(material);
        self.glassy |= material.flags.contains(MaterialFlags::GLASS);
        self.changed = true;
        Ok(())
    }

    pub fn remove_material(&mut self, id: usize) -> Result<()> {
        let slot = self.live.find(id).ok_or_else(|| unknown("material"))?;
        self.live.give(slot);
        Ok(())
    }

    pub fn count(&self) -> usize {
        self.textures.len()
    }

    pub fn resident_bytes(&self) -> u64 {
        self.residency.resident_bytes() + self.pages.as_ref().map_or(0, Pages::bytes)
    }

    pub fn settled(&self) -> bool {
        self.recorded[0]
            && self.recorded[1]
            && self.pages.as_ref().is_none_or(Pages::is_settled)
            && self.pending == 0
            && self.residency.satisfied()
    }

    pub fn set_budget(&mut self, gpu: &mut Gpu, megabytes: u32) {
        let bytes = u64::from(megabytes) << 20;
        if bytes == self.residency.budget() {
            return;
        }
        for index in 0..self.textures.len() {
            self.drop_sharp(gpu, index);
        }
        self.residency.set_budget(bytes);
        gpu.set_stream_budget(bytes);
    }

    pub fn prepare(&mut self, gpu: &mut Gpu) -> Result<()> {
        let slot = gpu.frame_slot();
        if self.recorded[slot] {
            let words: &[u32] = bytemuck::cast_slice(gpu.mapped(self.readbacks[slot], MAX_SLOTS * 4)?);
            for (index, texture) in self.textures.iter().enumerate() {
                let finest = |image: ImageId, mip: u32| match words[image.slot() as usize] {
                    UNSEEN => UNSEEN,
                    level => (level / 8 + mip).saturating_sub(16),
                };
                let mut mip = finest(texture.tail, self.residency.tail(index));
                if let Some((image, top)) = texture.sharp {
                    mip = mip.min(finest(image, top));
                }
                self.residency.observe(index, (mip != UNSEEN).then_some(mip));
            }
            self.residency.advance();
        }
        self.receive(gpu, slot)?;
        if let Some(pages) = &mut self.pages {
            pages.prepare(gpu)?;
        }
        self.request()?;
        if self.changed {
            self.fill_records();
        }
        Ok(())
    }

    fn receive(&mut self, gpu: &mut Gpu, slot: usize) -> Result<()> {
        while let Ok(loaded) = self.loaded.try_recv() {
            self.waiting.push_back(loaded?);
        }
        self.uploads.clear();
        self.releasing = self.releasing.saturating_sub(1);
        let mut used = 0;
        while let Some((index, texture)) = self.waiting.front() {
            let index = *index;
            let bytes = texture.data.len() as u64;
            if used + bytes > self.staging_bytes {
                if used == 0 {
                    return Err(Error::new(
                        "render.stream",
                        "a texture exceeds the staging buffer",
                    ));
                }
                break;
            }
            let desc = describe(texture, self.textures[index].format);
            let Some(image) = gpu.create_streamed_image(desc)? else {
                if self.releasing > 0 {
                    break;
                }
                match self.residency.victim(index) {
                    Some(victim) => {
                        self.drop_sharp(gpu, victim);
                        self.releasing = RELEASE_FRAMES;
                    }
                    None => {
                        self.waiting.pop_front();
                        self.pending -= 1;
                        self.residency.refuse(index);
                    }
                }
                break;
            };
            gpu.write(self.staging[slot], used, &texture.data)?;
            self.uploads.push(ImageUpload { image, offset: used });
            used += bytes.next_multiple_of(16);
            self.waiting.pop_front();
            self.pending -= 1;
            self.drop_sharp(gpu, index);
            let mip = self.residency.adopt(index, desc.width);
            self.textures[index].sharp = Some((image, mip));
            self.changed = true;
        }
        Ok(())
    }

    fn request(&mut self) -> Result<()> {
        while self.pending < MAX_PENDING
            && let Some((index, side)) = self.residency.next_request()
        {
            let queue = self.requests.as_ref();
            let sent = queue.is_some_and(|queue| queue.send((index, side)).is_ok());
            if !sent {
                return Err(Error::new("render.stream", "the texture workers stopped"));
            }
            self.pending += 1;
        }
        Ok(())
    }

    pub fn drop_all(&mut self, gpu: &mut Gpu) {
        for index in 0..self.textures.len() {
            self.drop_sharp(gpu, index);
        }
    }

    fn drop_sharp(&mut self, gpu: &mut Gpu, index: usize) {
        if let Some((image, _)) = self.textures[index].sharp.take() {
            gpu.retire_image(image);
            self.residency.release(index);
            self.changed = true;
        }
    }

    pub fn show(&mut self, material: usize, screen: Option<ImageId>) -> Result<()> {
        let record = self.records.get_mut(material);
        let record = record.ok_or_else(|| Error::new("render.material", "no such material"))?;
        record.flags &= !SCREEN;
        self.screens.retain(|(shown, _)| *shown != material);
        if let Some(screen) = screen {
            record.flags |= SCREEN;
            self.screens.push((material, screen.slot()));
        }
        self.changed = true;
        Ok(())
    }

    fn fill_records(&mut self) {
        for (record, slots) in self.records.iter_mut().zip(&self.slots) {
            record.textures = slots.map(|slot| {
                slot.map_or(NO_TEXTURE, |index| {
                    let texture = &self.textures[index];
                    let own = self.pages.as_ref().and_then(|pages| pages.image(texture.tail));
                    let (image, side, paged) = match (own, texture.sharp) {
                        (Some((image, side)), _) => (image, side, PAGED),
                        (_, Some((image, mip))) => (image, self.residency.side(index, mip), 0),
                        _ => (texture.tail, texture.tail_side, 0),
                    };
                    let shift = REFERENCE_MIP - side.ilog2() as i32;
                    image.slot() | (shift as u32) << 16 | paged
                })
            });
        }
        for (material, slot) in &self.screens {
            self.records[*material].textures[0] = *slot;
        }
    }

    pub fn pages(&self, gpu: &Gpu) -> Result<u64> {
        self.pages
            .as_ref()
            .map_or(Ok(0), |pages| gpu.address(pages.book()))
    }

    pub fn record(&mut self, commands: &mut Commands<'_>) -> Result<()> {
        if let Some(pages) = &mut self.pages {
            pages.record(commands)?;
        }
        commands.upload_images(self.staging[commands.frame_slot()], &self.uploads)?;
        if self.changed {
            commands.update_buffer(self.materials, bytemuck::cast_slice(&self.records))?;
            self.changed = false;
        }
        Ok(())
    }

    pub fn collect(&mut self, commands: &mut Commands<'_>) -> Result<()> {
        let slot = commands.frame_slot();
        commands.move_words(self.feedback, self.readbacks[slot], UNSEEN)?;
        self.recorded[slot] = true;
        self.pages
            .as_mut()
            .map_or(Ok(()), |pages| pages.collect(commands))
    }
}

impl Drop for TextureStreamer {
    fn drop(&mut self) {
        self.requests = None;
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}
