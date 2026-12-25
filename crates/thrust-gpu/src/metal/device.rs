use crate::metal::accel::{Scene, Shape};
use crate::metal::archive::{Archive, Shelf};
use crate::metal::images::{Buffer, Image};
use crate::metal::pipeline::{Computing, Pipeline, compile};
use crate::metal::raster::draws_meshes;
use crate::metal::recorder::RawFence;
use crate::metal::residency::Residency;
use crate::metal::screen::{Screen, SharedWindow};
use crate::metal::streaming::Stream;
use crate::metal::timing::Timer;
use crate::metal::upload::Ring;
use crate::metal::{PRIVATE, RawBuffer, RawCommands, RawDevice, RawHeap, SHARED, missing};
use crate::pool::Pool;
use crate::progress::PipelineProgress;
use crate::scope::Scopes;
use crate::types::{
    ANISOTROPIES, BufferId, BufferKind, FRAMES, GpuCaps, GpuConfig, ImageDesc, ImageId, MAX_IMAGES, SAMPLERS,
};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{msg_send, sel};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandQueue, MTLCreateSystemDefaultDevice,
    MTLDevice, MTLGPUFamily, MTLHazardTrackingMode, MTLHeapDescriptor, MTLHeapType, MTLResourceID,
    MTLSamplerAddressMode, MTLSamplerDescriptor, MTLSamplerMinMagFilter, MTLSamplerMipFilter,
    MTLSamplerState, MTLSize, MTLStorageMode, MTLTexture,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use thrust_core::{Error, Result};

const IMAGE_ENTRIES: usize = MAX_IMAGES as usize;
const SCENE_ENTRY: usize = IMAGE_ENTRIES * 2 + SAMPLERS;
const TABLE_ENTRIES: usize = SCENE_ENTRY + 1;
const INSTANCES: &str = include_str!("instances.metal");
const INSTANCE_GROUP: MTLSize = MTLSize {
    width: 64,
    height: 1,
    depth: 1,
};

pub(crate) struct Frame {
    pub commands: Option<RawCommands>,
    pub ring: Ring,
    pub timer: Timer,
}

pub struct Gpu {
    pub(crate) buffers: Vec<Option<Buffer>>,
    pub(crate) images: Vec<Image>,
    pub(crate) pipelines: Vec<Pipeline>,
    pub(crate) accels: Vec<Option<Shape>>,
    pub(crate) scopes: Scopes,
    pub(crate) tlas: Option<Scene>,
    pub(crate) spare: Option<Shape>,
    pub(crate) pool: Option<Pool>,
    pub(crate) heaps: Vec<Option<RawHeap>>,
    pub(crate) heaps_hold_shapes: bool,
    pub(crate) stream: Stream,
    pub(crate) frames: [Frame; FRAMES],
    pub(crate) frame: usize,
    pub(crate) last: RefCell<Option<RawCommands>>,
    pub(crate) problems: Cell<u32>,
    pub(crate) archive: Option<Archive>,
    pub(crate) progress: Arc<PipelineProgress>,
    pub(crate) table: RawBuffer,
    pub(crate) instances: Computing,
    pub(crate) screen: Option<Screen>,
    pub(crate) fence: RawFence,
    pub(crate) residency: Rc<Residency>,
    pub(crate) queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pub(crate) device: RawDevice,
    pub(crate) watched: bool,
    samplers: Vec<Retained<ProtocolObject<dyn MTLSamplerState>>>,
}

fn sampler(
    device: &RawDevice,
    mode: MTLSamplerAddressMode,
    anisotropy: f32,
) -> Result<Retained<ProtocolObject<dyn MTLSamplerState>>> {
    let info = MTLSamplerDescriptor::new();
    info.setMinFilter(MTLSamplerMinMagFilter::Linear);
    info.setMagFilter(MTLSamplerMinMagFilter::Linear);
    info.setMipFilter(MTLSamplerMipFilter::Linear);
    info.setSAddressMode(mode);
    info.setTAddressMode(mode);
    info.setRAddressMode(mode);
    info.setMaxAnisotropy(anisotropy as usize);
    info.setSupportArgumentBuffers(true);
    device
        .newSamplerStateWithDescriptor(&info)
        .ok_or_else(missing("a sampler"))
}

unsafe impl Send for Gpu {}

impl Gpu {
    pub fn new<W: SharedWindow>(_: GpuConfig, window: Option<&W>) -> Result<Self> {
        autoreleasepool(|_| {
            let device = MTLCreateSystemDefaultDevice()
                .ok_or_else(|| Error::new("gpu.device", "this computer has no Metal device"))?;
            if !device.supportsRaytracing() {
                return Err(Error::new("gpu.device", "the GPU cannot trace rays"));
            }
            if device.respondsToSelector(sel!(setShouldMaximizeConcurrentCompilation:)) {
                device.setShouldMaximizeConcurrentCompilation(true);
            }
            let screen = window.map(|window| Screen::new(&device, window)).transpose()?;
            Self::on(device, screen)
        })
    }

    fn on(device: RawDevice, screen: Option<Screen>) -> Result<Self> {
        let queue = device.newCommandQueue().ok_or_else(missing("a queue"))?;
        let residency = Rc::new(Residency::new(&device, &queue));
        let table = device
            .newBufferWithLength_options(TABLE_ENTRIES * size_of::<MTLResourceID>(), SHARED)
            .ok_or_else(missing("the resource table"))?;
        let repeat = MTLSamplerAddressMode::Repeat;
        let mut samplers = vec![
            sampler(&device, repeat, 1.0)?,
            sampler(&device, MTLSamplerAddressMode::ClampToEdge, 1.0)?,
        ];
        for anisotropy in ANISOTROPIES {
            samplers.push(sampler(&device, repeat, anisotropy)?);
        }
        let frame = || Frame {
            commands: None,
            ring: Ring::default(),
            timer: Timer::new(&device),
        };
        let frames = [frame(), frame()];
        let gpu = Self {
            buffers: Vec::new(),
            images: Vec::new(),
            pipelines: Vec::new(),
            accels: Vec::new(),
            scopes: Scopes::default(),
            tlas: None,
            spare: None,
            pool: None,
            heaps: Vec::new(),
            heaps_hold_shapes: device.supportsFamily(MTLGPUFamily::Apple6),
            stream: Stream::default(),
            frames,
            frame: 0,
            last: RefCell::new(None),
            problems: Cell::new(0),
            archive: None,
            progress: Arc::default(),
            table,
            instances: compile(&device, INSTANCES, INSTANCE_GROUP, &[], &Shelf::EMPTY)?.pipeline,
            screen,
            fence: device.newFence().ok_or_else(missing("a fence"))?,
            residency,
            queue,
            device,
            watched: std::env::var_os("MTL_DEBUG_LAYER").is_some_and(|value| value != "0"),
            samplers,
        };
        for (index, sampler) in gpu.samplers.iter().enumerate() {
            gpu.bind(IMAGE_ENTRIES * 2 + index, sampler.gpuResourceID());
        }
        Ok(gpu)
    }

    fn bind(&self, entry: usize, resource: MTLResourceID) {
        unsafe {
            let entries = self.table.contents().cast::<MTLResourceID>();
            entries.add(entry).write(resource);
        }
    }

    pub(crate) fn bind_scene(&self, resource: MTLResourceID) {
        self.bind(SCENE_ENTRY, resource);
    }

    pub fn caps(&self) -> GpuCaps {
        GpuCaps {
            name: self.device.name().to_string(),
            mesh_shaders: draws_meshes(&self.device),
            mesh_clusters: self.device.supportsFamily(MTLGPUFamily::Apple7),
        }
    }

    pub fn pipeline_progress(&self) -> Arc<PipelineProgress> {
        self.progress.clone()
    }

    pub fn reserved_memory(&self) -> u64 {
        self.device.currentAllocatedSize() as u64
    }

    pub fn validation_messages(&self) -> u32 {
        self.problems.get()
    }

    pub(crate) fn allocate(&self, size: u64, kind: BufferKind) -> Result<Buffer> {
        let (length, options) = match kind {
            BufferKind::Device => (size, PRIVATE),
            BufferKind::Upload | BufferKind::Readback => (size, SHARED),
            BufferKind::AccelStorage => (16, PRIVATE),
        };
        let raw = self
            .device
            .newBufferWithLength_options(length.max(16) as usize, options)
            .ok_or_else(missing("a buffer"))?;
        let storage = match kind {
            BufferKind::AccelStorage if self.heaps_hold_shapes => Some(self.allocate_heap(size)?),
            _ => None,
        };
        let mapped = match kind {
            BufferKind::Upload | BufferKind::Readback => raw.contents().as_ptr().cast(),
            _ => std::ptr::null_mut(),
        };
        self.residency.add(ProtocolObject::from_ref(&*raw));
        Ok(Buffer {
            address: raw.gpuAddress(),
            raw,
            size,
            mapped,
            storage,
        })
    }

    pub(crate) fn allocate_heap(&self, size: u64) -> Result<RawHeap> {
        let info = MTLHeapDescriptor::new();
        info.setType(MTLHeapType::Placement);
        info.setStorageMode(MTLStorageMode::Private);
        info.setHazardTrackingMode(MTLHazardTrackingMode::Untracked);
        info.setSize(size as usize);
        let heap = self
            .device
            .newHeapWithDescriptor(&info)
            .ok_or_else(missing("a heap"))?;
        self.residency.add_heap(&heap);
        Ok(heap)
    }

    pub(crate) fn discard(&self, buffer: Buffer) {
        self.residency.remove(ProtocolObject::from_ref(&*buffer.raw));
        if let Some(heap) = &buffer.storage {
            self.residency.remove_heap(heap);
        }
    }

    pub fn create_buffer(&mut self, size: u64, kind: BufferKind) -> Result<BufferId> {
        let buffer = self.allocate(size, kind)?;
        self.buffers.push(Some(buffer));
        let id = BufferId(self.buffers.len() as u32 - 1);
        self.scopes.note_buffer(id);
        Ok(id)
    }

    pub(crate) fn buffer(&self, id: BufferId) -> Result<&Buffer> {
        self.buffers
            .get(id.0 as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| Error::new("gpu.stale_buffer", format!("{id:?}")))
    }

    pub fn address(&self, id: BufferId) -> Result<u64> {
        Ok(self.buffer(id)?.address)
    }

    pub fn write(&mut self, id: BufferId, offset: u64, bytes: &[u8]) -> Result<()> {
        let buffer = self.buffer(id)?;
        if buffer.mapped.is_null() || offset + bytes.len() as u64 > buffer.size {
            return Err(Error::new(
                "gpu.write",
                "buffer is not writable or the range is out of bounds",
            ));
        }
        unsafe {
            let target = buffer.mapped.add(offset as usize);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        }
        Ok(())
    }

    pub fn mapped(&self, id: BufferId, bytes: usize) -> Result<&[u8]> {
        let buffer = self.buffer(id)?;
        if buffer.mapped.is_null() || bytes as u64 > buffer.size {
            return Err(Error::new(
                "gpu.read",
                "buffer is not readable or the range is out of bounds",
            ));
        }
        Ok(unsafe { std::slice::from_raw_parts(buffer.mapped, bytes) })
    }

    pub fn read(&self, id: BufferId, bytes: usize) -> Result<Vec<u8>> {
        self.wait_idle()?;
        self.mapped(id, bytes).map(<[u8]>::to_vec)
    }

    pub fn release_buffer(&mut self, id: BufferId) -> Result<()> {
        self.wait_idle()?;
        self.drop_buffer(id);
        Ok(())
    }

    pub(crate) fn drop_buffer(&mut self, id: BufferId) {
        if let Some(buffer) = self.buffers[id.0 as usize].take() {
            self.discard(buffer);
        }
    }

    pub fn create_image(&mut self, desc: ImageDesc) -> Result<ImageId> {
        let image = Image::new(&self.device, desc)?;
        self.add_scoped_image(image)
    }

    pub fn create_target(&mut self, desc: ImageDesc) -> Result<ImageId> {
        let image = Image::new(&self.device, desc)?;
        self.add_image(image, None)
    }

    pub fn resize_target(&mut self, id: ImageId, [width, height]: [u32; 2]) -> Result<()> {
        self.wait_idle()?;
        let desc = ImageDesc {
            width,
            height,
            ..self.images[id.0 as usize].desc
        };
        self.vacate(id, desc);
        let image = Image::new(&self.device, desc)?;
        self.add_image(image, Some(id)).map(|_| ())
    }

    pub(crate) fn vacate(&mut self, id: ImageId, desc: ImageDesc) -> Image {
        let old = std::mem::replace(&mut self.images[id.0 as usize], Image::vacant(desc));
        if let Some(raw) = &old.raw
            && !old.placed
        {
            self.residency.remove(ProtocolObject::from_ref(&**raw));
        }
        old
    }

    pub(crate) fn add_scoped_image(&mut self, image: Image) -> Result<ImageId> {
        let slot = self.stream.vacant.pop();
        let id = self.add_image(image, slot)?;
        self.scopes.note_image(id);
        Ok(id)
    }

    pub(crate) fn add_image(&mut self, image: Image, slot: Option<ImageId>) -> Result<ImageId> {
        let id = slot.unwrap_or(ImageId(self.images.len() as u32));
        if id.0 >= MAX_IMAGES {
            return Err(Error::new(
                "gpu.image_limit",
                format!("more than {MAX_IMAGES} images"),
            ));
        }
        if let Some(raw) = &image.raw {
            if !image.placed {
                self.residency.add(ProtocolObject::from_ref(&**raw));
            }
            let place = id.0 as usize;
            self.bind(place, raw.gpuResourceID());
            if image.desc.format.storage() {
                self.bind(IMAGE_ENTRIES + place, raw.gpuResourceID());
            }
        }
        match self.images.get_mut(id.0 as usize) {
            Some(place) => *place = image,
            None => self.images.push(image),
        }
        Ok(id)
    }

    pub(crate) fn finish(&self, commands: &RawCommands) -> Result<()> {
        commands.waitUntilCompleted();
        if commands.status() != MTLCommandBufferStatus::Error {
            return Ok(());
        }
        self.problems.set(self.problems.get() + 1);
        let text = commands.error().map(|error| match self.watched {
            true => {
                let passes: Retained<NSString> = unsafe { msg_send![&*error.userInfo(), description] };
                format!("{} {passes}", error.localizedDescription())
            }
            false => error.localizedDescription().to_string(),
        });
        Err(Error::new("gpu.device_lost", text.unwrap_or_default()))
    }

    pub fn wait_idle(&self) -> Result<()> {
        let last = self.last.borrow_mut().take();
        last.map_or(Ok(()), |commands| self.finish(&commands))
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        let _ = self.wait_idle();
    }
}
