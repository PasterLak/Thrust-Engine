#![allow(unsafe_code)]

use crate::context::Gpu;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBuffer, MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandEncoder,
    MTLCommandQueue, MTLDevice, MTLResourceOptions,
};
use std::collections::VecDeque;
use std::ptr::NonNull;
use thrust_core::{Error, Result};

pub(crate) type Commands = Retained<ProtocolObject<dyn MTLCommandBuffer>>;
pub(crate) type RawBuffer = Retained<ProtocolObject<dyn MTLBuffer>>;
type Copies = Retained<ProtocolObject<dyn MTLBlitCommandEncoder>>;

const CHUNK: usize = 1 << 20;
const KEPT_CHUNKS: usize = 4;
const MOST_WAITING: usize = 64 << 20;
const FRAMES_AHEAD: usize = 2;
const ALIGNMENT: usize = 256;
const SHOWN_MESSAGES: u32 = 20;

struct Chunk {
    raw: RawBuffer,
    size: usize,
    used: usize,
}

struct Sent {
    commands: Commands,
    chunks: Vec<Chunk>,
    timed: bool,
}

pub(crate) struct Recorder {
    gpu: Gpu,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    commands: Option<Commands>,
    copies: Option<Copies>,
    chunks: Vec<Chunk>,
    free: Vec<Chunk>,
    spare: Vec<Vec<Chunk>>,
    sent: VecDeque<Sent>,
    waiting: usize,
    frame: bool,
    pub problems: u32,
    pub milliseconds: Option<f32>,
}

pub(crate) fn memory(what: &str) -> Error {
    Error::new("metal.memory", format!("no room for {what}"))
}

pub(crate) fn shared_buffer(gpu: &Gpu, size: usize) -> Result<RawBuffer> {
    let options = MTLResourceOptions::StorageModeShared | MTLResourceOptions::CPUCacheModeWriteCombined;
    gpu.newBufferWithLength_options(size, options)
        .ok_or_else(|| memory("a shared buffer"))
}

pub(crate) fn fill(buffer: &ProtocolObject<dyn MTLBuffer>, offset: usize, bytes: &[u8]) -> Result<()> {
    if offset + bytes.len() > buffer.length() {
        return Err(Error::new("metal.memory", "a write ends behind its buffer"));
    }
    unsafe {
        let start = buffer.contents().cast::<u8>().add(offset);
        start.copy_from_nonoverlapping(NonNull::from(bytes).cast(), bytes.len());
    }
    Ok(())
}

impl Recorder {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        let queue = gpu.newCommandQueue();
        Ok(Self {
            queue: queue.ok_or_else(|| Error::new("metal.context", "no command queue"))?,
            gpu: gpu.clone(),
            commands: None,
            copies: None,
            chunks: Vec::with_capacity(KEPT_CHUNKS),
            free: Vec::with_capacity(KEPT_CHUNKS),
            spare: Vec::with_capacity(FRAMES_AHEAD + 2),
            sent: VecDeque::with_capacity(FRAMES_AHEAD + 2),
            waiting: 0,
            frame: false,
            problems: 0,
            milliseconds: None,
        })
    }

    pub fn commands(&mut self) -> Result<Commands> {
        if let Some(commands) = &self.commands {
            return Ok(commands.clone());
        }
        let commands = self.queue.commandBuffer();
        let commands = commands.ok_or_else(|| Error::new("metal.memory", "no command buffer"))?;
        Ok(self.commands.insert(commands).clone())
    }

    pub fn copies(&mut self) -> Result<Copies> {
        if let Some(copies) = &self.copies {
            return Ok(copies.clone());
        }
        let copies = self.commands()?.blitCommandEncoder();
        let copies = copies.ok_or_else(|| Error::new("metal.memory", "no copy encoder"))?;
        Ok(self.copies.insert(copies).clone())
    }

    pub fn end_copies(&mut self) {
        if let Some(copies) = self.copies.take() {
            copies.endEncoding();
        }
    }

    pub fn stage(&mut self, size: usize) -> Result<(RawBuffer, usize)> {
        if self.waiting + size > MOST_WAITING && self.waiting > 0 {
            self.submit(false);
            self.finish(0);
        }
        self.waiting += size;
        let fits = |chunk: &Chunk| chunk.used + size <= chunk.size;
        if !self.chunks.last().is_some_and(fits) {
            let chunk = match self.free.iter().position(|chunk| chunk.size >= size) {
                Some(index) => self.free.swap_remove(index),
                None => {
                    let size = size.max(CHUNK);
                    Chunk {
                        raw: shared_buffer(&self.gpu, size)?,
                        size,
                        used: 0,
                    }
                }
            };
            self.chunks.push(chunk);
        }
        let chunk = self.chunks.last_mut().ok_or_else(|| memory("an upload"))?;
        let offset = chunk.used;
        chunk.used = (offset + size).next_multiple_of(ALIGNMENT);
        Ok((chunk.raw.clone(), offset))
    }

    pub fn begin_frame(&mut self) {
        self.submit(self.frame);
        self.finish(FRAMES_AHEAD);
        self.frame = true;
    }

    pub fn submit(&mut self, timed: bool) {
        self.end_copies();
        self.frame = false;
        self.waiting = 0;
        if let Some(commands) = self.commands.take() {
            commands.commit();
            let empty = self.spare.pop().unwrap_or_default();
            self.sent.push_back(Sent {
                commands,
                chunks: std::mem::replace(&mut self.chunks, empty),
                timed,
            });
        }
    }

    pub fn finish(&mut self, left: usize) {
        while let Some(first) = self.sent.front() {
            let state = first.commands.status();
            let done = matches!(
                state,
                MTLCommandBufferStatus::Completed | MTLCommandBufferStatus::Error
            );
            if !done && self.sent.len() <= left {
                return;
            }
            if let Some(sent) = self.sent.pop_front() {
                self.collect(sent);
            }
        }
    }

    fn collect(&mut self, mut sent: Sent) {
        sent.commands.waitUntilCompleted();
        if let Some(error) = sent.commands.error() {
            self.problems += 1;
            if self.problems <= SHOWN_MESSAGES {
                eprintln!("Metal: {}", error.localizedDescription());
            }
        } else if sent.timed {
            let time = sent.commands.GPUEndTime() - sent.commands.GPUStartTime();
            self.milliseconds = Some(time as f32 * 1000.0);
        }
        for mut chunk in sent.chunks.drain(..) {
            if chunk.size == CHUNK && self.free.len() < KEPT_CHUNKS {
                chunk.used = 0;
                self.free.push(chunk);
            }
        }
        self.spare.push(sent.chunks);
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.submit(false);
        self.finish(0);
    }
}
