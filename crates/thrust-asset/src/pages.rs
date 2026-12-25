use crate::store::Cooked;
use crate::texture::{mip_count, settings, shrink};
use crate::{AssetStore, TextureCoding, TextureJob, TextureKind, load_texture};
use thrust_core::bytemuck;
use thrust_core::{Error, Result};

pub const PAGE_BYTES: usize = 64 << 10;
const KEPT_SIDE: u32 = 512;
const BLOCK: u32 = 4;
const HEADER: u64 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageLayout {
    pub size: [u32; 2],
    pub cell: [u32; 2],
}

pub struct PagedTexture {
    pub layout: PageLayout,
    kind: TextureKind,
    file: Cooked,
}

impl PageLayout {
    pub fn new(kind: TextureKind, size: [u32; 2]) -> Self {
        let cell = if kind.mip_bytes([BLOCK; 2]) == 8 {
            [512, 256]
        } else {
            [256, 256]
        };
        Self { size, cell }
    }

    pub fn levels(self) -> u32 {
        let kept = |level: &u32| {
            let size = shrink(self.size, *level);
            size[0].max(size[1]) <= KEPT_SIDE || size[0] < self.cell[0] || size[1] < self.cell[1]
        };
        (0..).find(kept).unwrap_or(0)
    }

    pub fn grid(self, level: u32) -> [u32; 2] {
        let size = shrink(self.size, level);
        [size[0] / self.cell[0], size[1] / self.cell[1]]
    }

    pub fn first(self, level: u32) -> u32 {
        let grids = (0..level).map(|level| self.grid(level));
        grids.map(|[wide, high]| wide * high).sum()
    }

    pub fn count(self) -> u32 {
        self.first(self.levels())
    }

    pub fn find(self, page: u32) -> Option<(u32, [u32; 2])> {
        let mut left = page;
        for level in 0..self.levels() {
            let [wide, high] = self.grid(level);
            if left < wide * high {
                return Some((level, [left % wide, left / wide]));
            }
            left -= wide * high;
        }
        None
    }

    pub fn above(self, page: u32) -> Option<u32> {
        let (level, [x, y]) = self.find(page)?;
        let next = level + 1;
        (next < self.levels()).then(|| self.first(next) + y / 2 * self.grid(next)[0] + x / 2)
    }
}

fn cut(level: &[u8], width: u32, cell: [u32; 2], [x, y]: [u32; 2], bytes: usize, output: &mut Vec<u8>) {
    let row = (width / BLOCK) as usize * bytes;
    let part = (cell[0] / BLOCK) as usize * bytes;
    let rows = (cell[1] / BLOCK) as usize;
    for line in 0..rows {
        let start = (y as usize * rows + line) * row + x as usize * part;
        output.extend_from_slice(&level[start..start + part]);
    }
}

fn cook(job: &TextureJob, store: &AssetStore) -> Result<Vec<u8>> {
    let texture = load_texture(job, store, u32::MAX)?;
    let layout = PageLayout::new(job.kind, texture.size);
    let bytes = job.kind.mip_bytes([BLOCK; 2]);
    let mut output = bytemuck::cast_slice(&texture.size).to_vec();
    output.reserve(texture.data.len());
    let mut start = 0;
    for level in 0..layout.levels() {
        let size = shrink(texture.size, level);
        let end = start + job.kind.mip_bytes(size);
        let source = texture
            .data
            .get(start..end)
            .ok_or_else(|| Error::new("asset.pages", format!("{} has too few levels", job.path)))?;
        let [wide, high] = layout.grid(level);
        for index in 0..wide * high {
            let place = [index % wide, index / wide];
            cut(source, size[0], layout.cell, place, bytes, &mut output);
        }
        start = end;
    }
    output.extend_from_slice(&texture.data[start..]);
    Ok(output)
}

pub fn open_pages(job: &TextureJob, store: &AssetStore) -> Result<PagedTexture> {
    let settings = format!("{} pages of 64 KB", settings(job, TextureCoding::Bc));
    let file = store.cooked_file(&job.path, &settings, |_| cook(job, store))?;
    let start = file.read(0..HEADER)?;
    let damaged = || Error::new("asset.cache", format!("{} is damaged", job.path));
    let sides: Vec<u32> = bytemuck::pod_collect_to_vec(&start);
    let size = *sides.first_chunk().ok_or_else(damaged)?;
    let sound = size.iter().all(|side| side.is_power_of_two() && *side <= 1 << 15);
    let texture = PagedTexture {
        layout: PageLayout::new(job.kind, size),
        kind: job.kind,
        file,
    };
    let mips = texture.mips();
    let kept: usize = (texture.layout.levels()..mips)
        .map(|level| job.kind.mip_bytes(shrink(size, level)))
        .sum();
    if !sound || texture.file.size() != texture.kept_start() + kept as u64 {
        return Err(damaged());
    }
    Ok(texture)
}

impl PagedTexture {
    pub fn kind(&self) -> TextureKind {
        self.kind
    }

    pub fn mips(&self) -> u32 {
        mip_count(self.layout.size)
    }

    fn kept_start(&self) -> u64 {
        HEADER + u64::from(self.layout.count()) * PAGE_BYTES as u64
    }

    pub fn read(&self, page: u32) -> Result<Vec<u8>> {
        let start = HEADER + u64::from(page) * PAGE_BYTES as u64;
        self.file.read(start..start + PAGE_BYTES as u64)
    }

    pub fn kept(&self) -> Result<Vec<u8>> {
        self.file.read(self.kept_start()..self.file.size())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_its_place_and_one_above() {
        for size in [[4096, 4096], [8192, 1024], [1024, 4096]] {
            for kind in [TextureKind::Color, TextureKind::Normal] {
                let layout = PageLayout::new(kind, size);
                let mut seen = 0;
                for level in 0..layout.levels() {
                    let [wide, high] = layout.grid(level);
                    for index in 0..wide * high {
                        let page = layout.first(level) + index;
                        let place = [index % wide, index / wide];
                        assert_eq!(layout.find(page), Some((level, place)));
                        if let Some(above) = layout.above(page) {
                            assert_eq!(layout.find(above), Some((level + 1, place.map(|side| side / 2))));
                        }
                        seen += 1;
                    }
                }
                assert_eq!((seen, layout.find(seen)), (layout.count(), None));
            }
        }
        assert_eq!(PageLayout::new(TextureKind::Color, [4096; 2]).levels(), 3);
    }

    #[test]
    fn a_page_holds_its_part_of_the_level() {
        let blocks = 256 * 256;
        let level: Vec<u8> = (0..blocks as u32)
            .flat_map(|index| [index.to_le_bytes(); 2].concat())
            .collect();
        let mut page = Vec::new();
        cut(&level, 1024, [512, 256], [1, 2], 8, &mut page);
        let block = |x: usize, y: usize| bytemuck::pod_read_unaligned::<u32>(&page[(y * 128 + x) * 8..][..4]);
        assert_eq!(page.len(), PAGE_BYTES);
        assert_eq!(
            (block(0, 0), block(127, 0), block(0, 1)),
            (128 * 256 + 128, 128 * 256 + 255, 129 * 256 + 128)
        );
    }

    #[test]
    fn pages_from_a_pack_equal_those_from_the_folder() {
        let root = std::env::temp_dir().join(format!("thrust-pages-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let pixels: Vec<u8> = (0..1024 * 1024u32)
            .flat_map(|index| (index / 7).to_le_bytes())
            .collect();
        crate::save_png(&root.join("a.png"), [1024; 2], &pixels).unwrap();
        let job = TextureJob {
            path: "a.png".into(),
            kind: TextureKind::Normal,
        };
        let store = AssetStore::folder(&root, &root.join("cache"));
        let own = open_pages(&job, &store).unwrap();
        store.export(&root.join("out.pak")).unwrap();
        let pack = AssetStore::pack(&root.join("out.pak")).unwrap();
        let packed = open_pages(&job, &pack).unwrap();
        assert_eq!((own.layout, own.layout.count()), (packed.layout, 16));
        for page in 0..16 {
            assert_eq!(own.read(page).unwrap(), packed.read(page).unwrap());
        }
        assert_eq!(own.kept().unwrap(), packed.kept().unwrap());
        let whole = load_texture(&job, &store, 512).unwrap();
        assert_eq!(own.kept().unwrap(), whole.data);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
