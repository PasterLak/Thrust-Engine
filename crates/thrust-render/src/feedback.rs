use thrust_core::Result;
use thrust_core::bytemuck;
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu, Uploader};

const MAX_SLOTS: usize = 2048;
const LISTENS_EVERY: u32 = 3;
pub(crate) const UNSEEN: u32 = u32::MAX;

pub(crate) struct Feedback {
    pub buffer: BufferId,
    readbacks: [BufferId; 2],
    recorded: [bool; 2],
    turn: u32,
}

impl Feedback {
    pub fn new(gpu: &mut Gpu, uploader: &mut Uploader) -> Result<Self> {
        let words = (MAX_SLOTS * 4) as u64;
        Ok(Self {
            readbacks: [
                gpu.create_buffer(words, BufferKind::Readback)?,
                gpu.create_buffer(words, BufferKind::Readback)?,
            ],
            buffer: uploader.buffer(gpu, &[&[u8::MAX; MAX_SLOTS * 4]])?,
            recorded: [false; 2],
            turn: 0,
        })
    }

    pub fn listens(&self) -> bool {
        self.turn == 0
    }

    pub fn complete(&self) -> bool {
        self.recorded == [true; 2]
    }

    pub fn words<'a>(&self, gpu: &'a Gpu) -> Result<Option<&'a [u32]>> {
        let slot = gpu.frame_slot();
        if !self.recorded[slot] {
            return Ok(None);
        }
        let words = gpu.mapped(self.readbacks[slot], MAX_SLOTS * 4)?;
        Ok(Some(bytemuck::cast_slice(words)))
    }

    pub fn collect(&mut self, commands: &mut Commands<'_>) -> Result<()> {
        if self.listens() {
            let slot = commands.frame_slot();
            commands.move_words(self.buffer, self.readbacks[slot], UNSEEN)?;
            self.recorded[slot] = true;
        }
        self.turn = (self.turn + 1) % LISTENS_EVERY;
        Ok(())
    }
}
