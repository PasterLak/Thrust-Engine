use crate::context::Context;
use crate::failed;
use ash::vk;
use thrust_core::{Error, Result};

const BLOCK_SIZE: u64 = 64 << 20;
const DEDICATED_LIMIT: u64 = BLOCK_SIZE / 4;
const NEAR_BLOCK: u64 = 8 << 20;
const NEAR_LIMIT: u64 = 4 << 20;

#[derive(Clone, Copy)]
pub(crate) struct Slice {
    pub memory: vk::DeviceMemory,
    pub offset: u64,
    pub mapped: *mut u8,
}

struct Block {
    memory: vk::DeviceMemory,
    memory_type: u32,
    linear: bool,
    size: u64,
    used: u64,
    live: u32,
    dedicated: bool,
    owner: u32,
    mapped: *mut u8,
}

pub(crate) struct Memory {
    properties: vk::PhysicalDeviceMemoryProperties,
    blocks: Vec<Block>,
    pub owner: u32,
}

impl Memory {
    pub fn new(context: &Context) -> Self {
        let properties = unsafe {
            context
                .instance
                .get_physical_device_memory_properties(context.physical)
        };
        Self {
            properties,
            blocks: Vec::new(),
            owner: 0,
        }
    }

    pub fn allocate(
        &mut self,
        context: &Context,
        needs: vk::MemoryRequirements,
        flags: vk::MemoryPropertyFlags,
        linear: bool,
        transient: bool,
    ) -> Result<Slice> {
        let dedicated = transient || needs.size > DEDICATED_LIMIT;
        let slice = self.place(context, needs, flags, linear, dedicated, BLOCK_SIZE)?;
        if transient && let Some(block) = self.blocks.last_mut() {
            block.owner = 0;
        }
        Ok(slice)
    }

    pub fn allocate_near(
        &mut self,
        context: &Context,
        needs: vk::MemoryRequirements,
        flags: vk::MemoryPropertyFlags,
    ) -> Result<Slice> {
        self.place(context, needs, flags, true, needs.size > NEAR_LIMIT, NEAR_BLOCK)
    }

    fn place(
        &mut self,
        context: &Context,
        needs: vk::MemoryRequirements,
        flags: vk::MemoryPropertyFlags,
        linear: bool,
        dedicated: bool,
        block_size: u64,
    ) -> Result<Slice> {
        let memory_type = self.find_type(needs.memory_type_bits, flags)?;
        let written = flags.contains(vk::MemoryPropertyFlags::HOST_VISIBLE);
        if !dedicated {
            for block in &mut self.blocks {
                let start = block.used.next_multiple_of(needs.alignment);
                if !block.dedicated
                    && block.owner == self.owner
                    && block.memory_type == memory_type
                    && block.linear == linear
                    && (!written || !block.mapped.is_null())
                    && start + needs.size <= block.size
                {
                    block.used = start + needs.size;
                    block.live += 1;
                    return Ok(block.slice(start));
                }
            }
        }
        let size = if dedicated { needs.size } else { block_size };
        let mut block = self.create_block(context, memory_type, linear, size, flags)?;
        block.used = needs.size;
        block.dedicated = dedicated;
        block.owner = self.owner;
        let slice = block.slice(0);
        self.blocks.push(block);
        Ok(slice)
    }

    pub fn release(&mut self, context: &Context, slice: Slice) {
        let Some(index) = self.blocks.iter().position(|block| block.memory == slice.memory) else {
            return;
        };
        self.blocks[index].live -= 1;
        if self.blocks[index].live == 0 {
            let block = self.blocks.swap_remove(index);
            unsafe { context.device.free_memory(block.memory, None) };
        }
    }

    pub fn release_owner(&mut self, context: &Context, owner: u32) {
        self.blocks.retain(|block| {
            let kept = block.owner != owner;
            if !kept {
                unsafe { context.device.free_memory(block.memory, None) };
            }
            kept
        });
    }

    pub fn reserved_bytes(&self) -> u64 {
        self.blocks.iter().map(|block| block.size).sum()
    }

    pub fn destroy(&mut self, context: &Context) {
        for block in self.blocks.drain(..) {
            unsafe { context.device.free_memory(block.memory, None) };
        }
    }

    fn find_type(&self, bits: u32, flags: vk::MemoryPropertyFlags) -> Result<u32> {
        (0u32..)
            .zip(self.properties.memory_types_as_slice())
            .find(|(index, kind)| bits & (1 << index) != 0 && kind.property_flags.contains(flags))
            .map(|(index, _)| index)
            .ok_or_else(|| Error::new("gpu.memory_type", format!("no memory type with {flags:?}")))
    }

    fn create_block(
        &self,
        context: &Context,
        memory_type: u32,
        linear: bool,
        size: u64,
        flags: vk::MemoryPropertyFlags,
    ) -> Result<Block> {
        let mut address =
            vk::MemoryAllocateFlagsInfo::default().flags(vk::MemoryAllocateFlags::DEVICE_ADDRESS);
        let mut info = vk::MemoryAllocateInfo::default()
            .allocation_size(size)
            .memory_type_index(memory_type);
        if linear {
            info = info.push_next(&mut address);
        }
        let memory =
            unsafe { context.device.allocate_memory(&info, None) }.map_err(failed("allocate memory"))?;
        let mapped = if flags.contains(vk::MemoryPropertyFlags::HOST_VISIBLE) {
            unsafe {
                context
                    .device
                    .map_memory(memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
            }
            .map_err(failed("map memory"))
            .inspect_err(|_| unsafe { context.device.free_memory(memory, None) })?
            .cast()
        } else {
            std::ptr::null_mut()
        };
        Ok(Block {
            memory,
            memory_type,
            linear,
            size,
            used: 0,
            live: 1,
            dedicated: false,
            owner: 0,
            mapped,
        })
    }
}

impl Block {
    fn slice(&self, offset: u64) -> Slice {
        let mapped = if self.mapped.is_null() {
            self.mapped
        } else {
            unsafe { self.mapped.add(offset as usize) }
        };
        Slice {
            memory: self.memory,
            offset,
            mapped,
        }
    }
}
