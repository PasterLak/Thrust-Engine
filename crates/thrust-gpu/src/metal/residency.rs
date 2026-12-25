use crate::metal::RawDevice;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::sel;
use objc2_metal::{
    MTLAccelerationStructureCommandEncoder, MTLCommandQueue, MTLComputeCommandEncoder, MTLDevice,
    MTLGPUFamily, MTLHeap, MTLRenderCommandEncoder, MTLRenderStages, MTLResidencySet,
    MTLResidencySetDescriptor, MTLResource, MTLResourceUsage,
};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

const EXPECTED: usize = 1024;

type Resource = ProtocolObject<dyn MTLResource>;
type Heap = ProtocolObject<dyn MTLHeap>;

#[derive(Default)]
struct Listed {
    resources: Vec<NonNull<Resource>>,
    heaps: Vec<NonNull<Heap>>,
}

pub(crate) struct Residency {
    set: Option<Retained<ProtocolObject<dyn MTLResidencySet>>>,
    changed: Cell<bool>,
    listed: RefCell<Listed>,
}

fn create_set(device: &RawDevice) -> Option<Retained<ProtocolObject<dyn MTLResidencySet>>> {
    let known = device.respondsToSelector(sel!(newResidencySetWithDescriptor:error:));
    if !known || !device.supportsFamily(MTLGPUFamily::Apple6) {
        return None;
    }
    let descriptor = MTLResidencySetDescriptor::new();
    unsafe { descriptor.setInitialCapacity(EXPECTED) };
    device.newResidencySetWithDescriptor_error(&descriptor).ok()
}

fn forget<T: ?Sized>(list: &mut Vec<NonNull<T>>, item: &T) {
    if let Some(index) = list
        .iter()
        .position(|kept| std::ptr::addr_eq(kept.as_ptr(), item))
    {
        list.swap_remove(index);
    }
}

impl Residency {
    pub fn new(device: &RawDevice, queue: &ProtocolObject<dyn MTLCommandQueue>) -> Self {
        let set = create_set(device);
        if let Some(set) = &set {
            queue.addResidencySet(set);
        }
        Self {
            set,
            changed: Cell::new(false),
            listed: RefCell::default(),
        }
    }

    pub fn add(&self, resource: &Resource) {
        match &self.set {
            Some(set) => set.addAllocation(ProtocolObject::from_ref(resource)),
            None => self.listed.borrow_mut().resources.push(NonNull::from(resource)),
        }
        self.changed.set(true);
    }

    pub fn remove(&self, resource: &Resource) {
        match &self.set {
            Some(set) => set.removeAllocation(ProtocolObject::from_ref(resource)),
            None => forget(&mut self.listed.borrow_mut().resources, resource),
        }
        self.changed.set(true);
    }

    pub fn add_heap(&self, heap: &Heap) {
        match &self.set {
            Some(set) => set.addAllocation(ProtocolObject::from_ref(heap)),
            None => self.listed.borrow_mut().heaps.push(NonNull::from(heap)),
        }
        self.changed.set(true);
    }

    pub fn remove_heap(&self, heap: &Heap) {
        match &self.set {
            Some(set) => set.removeAllocation(ProtocolObject::from_ref(heap)),
            None => forget(&mut self.listed.borrow_mut().heaps, heap),
        }
        self.changed.set(true);
    }

    pub fn settle(&self) {
        if let Some(set) = &self.set
            && self.changed.replace(false)
        {
            set.commit();
        }
    }

    pub fn use_in_compute(&self, encoder: &ProtocolObject<dyn MTLComputeCommandEncoder>) {
        let mut listed = self.listed.borrow_mut();
        let (resources, heaps) = (listed.resources.len(), listed.heaps.len());
        let usage = MTLResourceUsage::Read | MTLResourceUsage::Write;
        unsafe {
            if let Some(first) = NonNull::new(listed.resources.as_mut_ptr()).filter(|_| resources > 0) {
                encoder.useResources_count_usage(first, resources, usage);
            }
            if let Some(first) = NonNull::new(listed.heaps.as_mut_ptr()).filter(|_| heaps > 0) {
                encoder.useHeaps_count(first, heaps);
            }
        }
    }

    pub fn use_in_build(&self, encoder: &ProtocolObject<dyn MTLAccelerationStructureCommandEncoder>) {
        let mut listed = self.listed.borrow_mut();
        let (resources, heaps) = (listed.resources.len(), listed.heaps.len());
        unsafe {
            if let Some(first) = NonNull::new(listed.resources.as_mut_ptr()).filter(|_| resources > 0) {
                encoder.useResources_count_usage(first, resources, MTLResourceUsage::Read);
            }
            if let Some(first) = NonNull::new(listed.heaps.as_mut_ptr()).filter(|_| heaps > 0) {
                encoder.useHeaps_count(first, heaps);
            }
        }
    }

    pub fn use_in_drawing(
        &self,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
        stages: MTLRenderStages,
    ) {
        let mut listed = self.listed.borrow_mut();
        let (resources, heaps) = (listed.resources.len(), listed.heaps.len());
        unsafe {
            if let Some(first) = NonNull::new(listed.resources.as_mut_ptr()).filter(|_| resources > 0) {
                encoder.useResources_count_usage_stages(first, resources, MTLResourceUsage::Read, stages);
            }
            if let Some(first) = NonNull::new(listed.heaps.as_mut_ptr()).filter(|_| heaps > 0) {
                encoder.useHeaps_count_stages(first, heaps, stages);
            }
        }
    }
}
