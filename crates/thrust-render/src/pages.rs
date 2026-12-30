use crate::streaming::format;
use std::collections::VecDeque;
use std::sync::Arc;
use thrust_asset::{AssetStore, PAGE_BYTES, PageLayout, PagedTexture, TextureJob, TextureKind, open_pages};
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::{Error, Result, Workers, caught, parallel};
use thrust_gpu::{
    BufferId, BufferKind, Commands, Gpu, ImageDesc, ImageId, PageBind, PageCopy, PageMemory, PagedImage,
};

pub(crate) const PAGED: u32 = 1 << 15;
const LEAST_SIDE: u32 = 4096;
const MOST_SIDE: u32 = 1 << 15;
const LEAST_SHORT: u32 = 512;
const ASKS: usize = 1 << 14;
const NOTHING: u32 = u32::MAX;
const MOST_WAITING: usize = 256;
const PER_FRAME: usize = 48;
const LEAST_PAGES: u32 = 64;
const MOST_BIAS: f32 = 5.0;
const RESTING: u32 = 4;
const RECENT: u32 = 60;
const QUIET: u32 = 8;
const IN_FLIGHT: u32 = 2;
const HEADS: usize = 2048;
const MOST_LEVELS: usize = 8;
const WORKERS: usize = 3;

type Asked = (Arc<PagedTexture>, u32, u32);
type Read = (u32, Result<Vec<u8>>);

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Head {
    first: [u32; MOST_LEVELS],
    grid: [u32; 2],
    texel: [f32; 2],
    floors: u32,
    levels: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Book {
    heads: u64,
    floors: u64,
    asked: u64,
    bias: f32,
    spare: u32,
}

struct Sheet {
    texture: Arc<PagedTexture>,
    image: ImageId,
    tail: ImageId,
    first: u32,
    head: Head,
    stale: bool,
    reported: bool,
}

#[derive(Clone, Copy, Default)]
struct Mark {
    seen: u32,
    waiting: bool,
    unreadable: bool,
}

impl Mark {
    fn may_ask(self) -> bool {
        !self.waiting && !self.unreadable
    }
}

struct Cooling {
    entry: u32,
    place: u32,
    until: u32,
}

pub(crate) struct Pages {
    sheets: Vec<Sheet>,
    memory: PageMemory,
    owners: Vec<u32>,
    free: Vec<u32>,
    cooling: VecDeque<Cooling>,
    hand: usize,
    entries: Vec<u32>,
    marks: Vec<Mark>,
    floors: Vec<u32>,
    binds: Vec<PageBind>,
    copies: Vec<PageCopy>,
    loose: Vec<u32>,
    asks: Vec<u32>,
    book: BufferId,
    table: BufferId,
    asked: BufferId,
    readbacks: [BufferId; 2],
    staging: [BufferId; 2],
    recorded: [bool; 2],
    addresses: Book,
    first_frame: bool,
    bias: f32,
    starved: bool,
    frame: u32,
    quiet: u32,
    waiting: usize,
    workers: Workers<Asked, Read>,
    ready: Vec<(u32, Vec<u8>)>,
}

pub(crate) fn wants_pages(gpu: &Gpu, kind: TextureKind, size: [u32; 2]) -> bool {
    let [short, long] = [size[0].min(size[1]), size[0].max(size[1])];
    kind != TextureKind::ColorCutout
        && (LEAST_SIDE..=MOST_SIDE).contains(&long)
        && short >= LEAST_SHORT
        && gpu.page_cell(format(kind)) == Some(PageLayout::new(kind, size).cell)
}

impl Pages {
    pub fn new(
        gpu: &mut Gpu,
        store: &AssetStore,
        wanted: &[(TextureJob, ImageId)],
        megabytes: u32,
    ) -> Result<Self> {
        let opened = parallel::map(wanted, |(job, _)| {
            let texture = open_pages(job, store)?;
            Ok((texture.kept()?, texture))
        })?;
        let images: Vec<PagedImage<'_>> = opened
            .iter()
            .map(|(kept, texture)| PagedImage {
                desc: ImageDesc {
                    width: texture.layout.size[0],
                    height: texture.layout.size[1],
                    mips: texture.mips(),
                    format: format(texture.kind()),
                },
                kept: texture.layout.levels(),
                data: kept,
            })
            .collect();
        let places = (megabytes * ((1 << 20) / PAGE_BYTES) as u32).max(LEAST_PAGES);
        let (ids, memory) = gpu.create_paged_images(&images, places)?;
        let mut heads = vec![Head::zeroed(); HEADS];
        let mut sheets = Vec::with_capacity(wanted.len());
        let mut floors = Vec::new();
        let mut first = 0;
        for (((_, texture), image), (_, tail)) in opened.into_iter().zip(ids).zip(wanted) {
            let layout = texture.layout;
            let head = Head {
                first: std::array::from_fn(|level| first + layout.first((level as u32).min(layout.levels()))),
                grid: layout.grid(0),
                texel: layout.size.map(|side| 1.0 / side as f32),
                floors: floors.len() as u32,
                levels: layout.levels(),
            };
            heads[image.slot() as usize] = head;
            let cells = (head.grid[0] * head.grid[1]) as usize;
            floors.resize(floors.len() + cells, layout.levels());
            sheets.push(Sheet {
                texture: Arc::new(texture),
                image,
                tail: *tail,
                first,
                head,
                stale: false,
                reported: false,
            });
            first += layout.count();
        }
        let heads = gpu.create_buffer_with(bytemuck::cast_slice(&heads))?;
        let table = gpu.create_buffer_with(bytemuck::cast_slice(&floors))?;
        let book = gpu.create_buffer(size_of::<Book>() as u64, BufferKind::Device)?;
        let asked = gpu.create_buffer(ASKS as u64 * 4, BufferKind::Device)?;
        let mut pair = |bytes: usize, kind| -> Result<[BufferId; 2]> {
            Ok([
                gpu.create_buffer(bytes as u64, kind)?,
                gpu.create_buffer(bytes as u64, kind)?,
            ])
        };
        let readbacks = pair(ASKS * 4, BufferKind::Readback)?;
        let staging = pair(PER_FRAME * PAGE_BYTES, BufferKind::Upload)?;
        let addresses = Book {
            heads: gpu.address(heads)?,
            floors: gpu.address(table)?,
            asked: gpu.address(asked)?,
            bias: 0.0,
            spare: 0,
        };
        Ok(Self {
            sheets,
            memory,
            owners: vec![NOTHING; places as usize],
            free: (0..places).rev().collect(),
            cooling: VecDeque::with_capacity(PER_FRAME * 4),
            hand: 0,
            entries: vec![NOTHING; first as usize],
            marks: vec![Mark::default(); first as usize],
            floors,
            binds: Vec::with_capacity(PER_FRAME * 2),
            copies: Vec::with_capacity(PER_FRAME),
            loose: Vec::with_capacity(PER_FRAME),
            asks: vec![NOTHING; ASKS],
            book,
            table,
            asked,
            readbacks,
            staging,
            recorded: [false; 2],
            addresses,
            first_frame: true,
            bias: 0.0,
            starved: false,
            frame: RECENT,
            quiet: 0,
            waiting: 0,
            workers: Workers::new("render.pages", WORKERS, MOST_WAITING, || {
                |(texture, page, entry): Asked| {
                    (entry, caught("render.pages", || texture.read(page)).flatten())
                }
            })?,
            ready: Vec::with_capacity(MOST_WAITING),
        })
    }

    pub fn image(&self, tail: ImageId) -> Option<(ImageId, u32)> {
        let sheet = self.sheets.iter().find(|sheet| sheet.tail == tail)?;
        Some((sheet.image, sheet.texture.layout.size[0]))
    }

    pub fn book(&self) -> BufferId {
        self.book
    }

    pub fn is_settled(&self) -> bool {
        self.waiting == 0 && !self.starved && self.quiet > QUIET
    }

    pub fn bytes(&self) -> u64 {
        ((self.owners.len() - self.free.len()) * PAGE_BYTES) as u64
    }

    fn sheet(&self, entry: u32) -> usize {
        self.sheets
            .partition_point(|sheet| sheet.first <= entry)
            .saturating_sub(1)
    }

    fn touch(&mut self, entry: u32) -> Result<()> {
        let mut missing = [NOTHING; MOST_LEVELS];
        let mut count = 0;
        let mut next = Some(entry);
        while let Some(entry) = next {
            let Some(mark) = self.marks.get_mut(entry as usize) else {
                break;
            };
            if mark.seen == self.frame {
                break;
            }
            mark.seen = self.frame;
            if mark.may_ask() && self.entries[entry as usize] == NOTHING && count < missing.len() {
                missing[count] = entry;
                count += 1;
            }
            let sheet = &self.sheets[self.sheet(entry)];
            let above = sheet.texture.layout.above(entry - sheet.first);
            next = above.map(|page| page + sheet.first);
        }
        for entry in missing[..count].iter().rev() {
            if self.waiting >= MOST_WAITING {
                break;
            }
            let sheet = &self.sheets[self.sheet(*entry)];
            self.workers
                .ask((sheet.texture.clone(), entry - sheet.first, *entry))?;
            self.marks[*entry as usize].waiting = true;
            self.waiting += 1;
        }
        Ok(())
    }

    fn give_up(&mut self, entry: u32, error: &Error) {
        let mark = &mut self.marks[entry as usize];
        mark.waiting = false;
        mark.unreadable = true;
        self.waiting -= 1;
        let index = self.sheet(entry);
        if !std::mem::replace(&mut self.sheets[index].reported, true) {
            eprintln!("[streaming] a page stays blurred: {error}");
        }
    }

    fn age(&self, entry: u32) -> u32 {
        self.frame.wrapping_sub(self.marks[entry as usize].seen)
    }

    pub fn prepare(&mut self, gpu: &mut Gpu) -> Result<()> {
        let slot = gpu.frame_slot();
        self.frame = self.frame.wrapping_add(1);
        self.quiet += 1;
        if self.recorded[slot] {
            let words = gpu.mapped(self.readbacks[slot], ASKS * 4)?;
            self.asks.copy_from_slice(bytemuck::cast_slice(words));
            for index in 0..ASKS {
                if self.asks[index] != NOTHING {
                    self.touch(self.asks[index])?;
                }
            }
        }
        while let Some((entry, loaded)) = self.workers.take()? {
            match loaded {
                Ok(bytes) => self.ready.push((entry, bytes)),
                Err(error) => self.give_up(entry, &error),
            }
        }
        self.binds.clear();
        self.copies.clear();
        self.loose.clear();
        while self.binds.len() + self.loose.len() < PER_FRAME
            && self
                .cooling
                .front()
                .is_some_and(|cooled| cooled.until <= self.frame)
            && let Some(cooled) = self.cooling.pop_front()
        {
            self.free.push(cooled.place);
            self.loose.push(cooled.entry);
        }
        self.evict();
        self.place(gpu, slot)?;
        for index in 0..self.loose.len() {
            let entry = self.loose[index];
            if self.entries[entry as usize] == NOTHING {
                let bind = self.bind(entry, None);
                self.binds.push(bind);
            }
        }
        if !self.binds.is_empty() || self.waiting > 0 {
            self.quiet = 0;
        }
        gpu.bind_pages(self.memory, &self.binds)?;
        if self.frame.is_multiple_of(RECENT / 2) {
            self.balance();
        }
        Ok(())
    }

    fn bind(&self, entry: u32, page: Option<u32>) -> PageBind {
        let sheet = &self.sheets[self.sheet(entry)];
        let (mip, cell) = sheet.texture.layout.find(entry - sheet.first).unwrap_or_default();
        PageBind {
            image: sheet.image,
            mip,
            cell,
            page,
        }
    }

    fn place(&mut self, gpu: &mut Gpu, slot: usize) -> Result<()> {
        while self.copies.len() < PER_FRAME && !self.free.is_empty() {
            let Some((entry, bytes)) = self.ready.pop() else {
                break;
            };
            self.marks[entry as usize].waiting = false;
            self.waiting -= 1;
            if self.age(entry) > RECENT {
                continue;
            }
            let Some(place) = self.free.pop() else {
                break;
            };
            self.owners[place as usize] = entry;
            self.entries[entry as usize] = place;
            let bind = self.bind(entry, Some(place));
            let offset = (self.copies.len() * PAGE_BYTES) as u64;
            gpu.write(self.staging[slot], offset, &bytes)?;
            self.binds.push(bind);
            self.copies.push(PageCopy {
                image: bind.image,
                mip: bind.mip,
                cell: bind.cell,
                offset,
            });
            self.refloor(entry);
        }
        Ok(())
    }

    fn evict(&mut self) {
        let wanted = self.ready.len().min(PER_FRAME);
        for limit in [RECENT, RESTING] {
            for _ in 0..self.owners.len() {
                if self.free.len() + self.cooling.len() >= wanted {
                    return;
                }
                let place = self.hand;
                self.hand = (place + 1) % self.owners.len();
                let entry = self.owners[place];
                if entry == NOTHING || self.age(entry) <= limit {
                    continue;
                }
                self.owners[place] = NOTHING;
                self.entries[entry as usize] = NOTHING;
                self.cooling.push_back(Cooling {
                    entry,
                    place: place as u32,
                    until: self.frame + IN_FLIGHT,
                });
                self.refloor(entry);
            }
        }
        self.starved = true;
    }

    fn refloor(&mut self, entry: u32) {
        let index = self.sheet(entry);
        let sheet = &mut self.sheets[index];
        sheet.stale = true;
        let (head, layout) = (sheet.head, sheet.texture.layout);
        let (level, cell) = layout.find(entry - sheet.first).unwrap_or_default();
        let from = cell.map(|side| side << level);
        let to = [0, 1].map(|axis| ((cell[axis] + 1) << level).min(head.grid[axis]));
        for y in from[1]..to[1] {
            for x in from[0]..to[0] {
                let mut floor = head.levels;
                while floor > 0 {
                    let next = floor - 1;
                    let wide = head.grid[0] >> next;
                    let page = head.first[next as usize] + (y >> next) * wide + (x >> next);
                    if self.entries[page as usize] == NOTHING {
                        break;
                    }
                    floor = next;
                }
                self.floors[(head.floors + y * head.grid[0] + x) as usize] = floor;
            }
        }
    }

    fn balance(&mut self) {
        if std::mem::take(&mut self.starved) {
            self.bias = (self.bias + 0.5).min(MOST_BIAS);
            return;
        }
        let recent = |entry: &&u32| **entry != NOTHING && self.age(**entry) < RECENT;
        let used = self.owners.iter().filter(recent).count();
        if self.bias > 0.0 && used * 10 < self.owners.len() * 3 {
            self.bias = (self.bias - 0.5).max(0.0);
        }
    }

    pub fn record(&mut self, commands: &mut Commands<'_>) -> Result<()> {
        if self.first_frame {
            commands.fill_words(self.asked, NOTHING)?;
        }
        if self.first_frame || self.addresses.bias != self.bias {
            self.addresses.bias = self.bias;
            commands.update_buffer(self.book, bytemuck::bytes_of(&self.addresses))?;
            self.first_frame = false;
        }
        commands.fill_pages(self.staging[commands.frame_slot()], &self.copies)?;
        if self.sheets.iter().any(|sheet| sheet.stale) {
            commands.settle();
            for sheet in self.sheets.iter_mut().filter(|sheet| sheet.stale) {
                sheet.stale = false;
                let start = sheet.head.floors as usize;
                let cells = (sheet.head.grid[0] * sheet.head.grid[1]) as usize;
                let part = &self.floors[start..start + cells];
                commands.write_buffer_at(self.table, start as u64 * 4, bytemuck::cast_slice(part))?;
            }
            commands.settle();
        }
        Ok(())
    }

    pub fn collect(&mut self, commands: &mut Commands<'_>) -> Result<()> {
        let slot = commands.frame_slot();
        commands.move_words(self.asked, self.readbacks[slot], NOTHING)?;
        self.recorded[slot] = true;
        Ok(())
    }
}
