use thrust_core::math::{IVec3, UVec3, Vec3};
use thrust_core::{Error, Result};

pub(crate) const WALL_STEPS: u32 = 31;
pub const PROBE_TEXELS: u32 = 3;
const MAGIC: u32 = 0x3142_4C54;
const HEADER: usize = 9;
const WIDEST: u32 = 2048;
const MOST_PROBES: u32 = 1 << 18;
const MOST_SUNS: usize = 32;
const HIDDEN: f32 = 2.0e-5;
const LEAST_SHARE: f32 = 0.002;
const SHARPNESS: f32 = 10.0;
const NEAREST_SUN: f32 = 0.02;
const SKY_SHARE: f32 = 0.64;
const BRIGHTNESS: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Glow {
    pub color: Vec3,
    pub toward: Vec3,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BakedMood {
    pub sky: [Vec3; 4],
    pub sun: Vec3,
    pub sun_color: Vec3,
    pub night: f32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct BakedLight {
    pub(crate) origin: Vec3,
    pub(crate) cell: f32,
    pub(crate) size: UVec3,
    pub(crate) walls: Vec<u32>,
    pub(crate) suns: Vec<Vec3>,
    pub(crate) layers: Vec<Vec<[u8; 8]>>,
}

pub(crate) const SKY: usize = 0;
pub(crate) const LAMPS: usize = 1;
pub(crate) const NIGHT_LAMPS: usize = 2;
pub(crate) const SUNS: usize = 3;

fn pack_color(color: Vec3) -> [u8; 4] {
    let most = color.max_element();
    if most <= 1e-9 {
        return [0; 4];
    }
    let power = most.log2().floor() + 1.0;
    let share = |value: f32| (value.max(0.0) / power.exp2() * 255.0).round().min(255.0) as u8;
    let [r, g, b] = color.to_array().map(share);
    [r, g, b, (power + 128.0).clamp(1.0, 255.0) as u8]
}

fn unpack_color([r, g, b, power]: [u8; 4]) -> Vec3 {
    if power == 0 {
        return Vec3::ZERO;
    }
    Vec3::new(f32::from(r), f32::from(g), f32::from(b)) * ((f32::from(power) - 128.0).exp2() / 255.0)
}

impl Glow {
    pub(crate) fn pack(&self) -> [u8; 8] {
        let [r, g, b, power] = pack_color(self.color);
        let side = |value: f32| ((value.clamp(-1.0, 1.0) * 127.0).round() + 128.0) as u8;
        let [x, y, z] = self.toward.to_array().map(side);
        [r, g, b, power, x, y, z, 0]
    }

    pub(crate) fn unpack([r, g, b, power, x, y, z, _]: [u8; 8]) -> Self {
        Self {
            color: unpack_color([r, g, b, power]),
            toward: (Vec3::new(f32::from(x), f32::from(y), f32::from(z)) - 128.0) / 127.0,
        }
    }

    pub fn facing(&self, normal: Vec3) -> Vec3 {
        let narrow = self.toward.length().min(1.0);
        let along = 0.5 + 0.5 * self.toward.normalize_or_zero().dot(normal);
        let power = 1.0 + 2.0 * narrow;
        let even = (1.0 - narrow) / (1.0 + narrow);
        self.color * (even + (1.0 - even) * (power + 1.0) * along.powf(power))
    }
}

fn wall(walls: u32, slot: u32) -> f32 {
    (walls >> (slot * 5) & WALL_STEPS) as f32 / WALL_STEPS as f32
}

fn sees(walls: u32, way: Vec3) -> f32 {
    if walls == 0 {
        return 0.0;
    }
    let mut seen = 1.0;
    for (axis, way) in way.to_array().into_iter().enumerate() {
        let free = wall(walls, axis as u32 * 2 + u32::from(way < 0.0));
        if free < 1.0 {
            seen *= ((free - way.abs()) * SHARPNESS + 0.5).clamp(0.0, 1.0);
        }
    }
    seen
}

impl BakedMood {
    fn sky_around(&self, toward: Vec3) -> Vec3 {
        let [mean, x, y, z] = self.sky;
        let way = toward.normalize_or_zero();
        let seen = (mean + x * way.x + y * way.y + z * way.z).max(Vec3::ZERO);
        let even = SKY_SHARE + (1.0 - SKY_SHARE) * way.y;
        (mean / SKY_SHARE).lerp(seen / even, toward.length().min(1.0))
    }
}

pub(crate) struct Corners {
    pub probes: [(usize, f32); 8],
    pub inside: f32,
}

impl BakedLight {
    pub(crate) fn empty(origin: Vec3, cell: f32, size: UVec3, suns: Vec<Vec3>) -> Result<Self> {
        let refuse = |what: &str| Err(Error::new("light.size", what.to_string()));
        let count = size
            .to_array()
            .iter()
            .fold(1u64, |count, side| count.saturating_mul(u64::from(*side)));
        if size.min_element() < 2 || !(cell.is_finite() && cell > 0.0) || !origin.is_finite() {
            return refuse("baked light needs two probes in every direction and a cell above zero");
        }
        if count > u64::from(MOST_PROBES) || suns.len() > MOST_SUNS {
            return refuse("baked light holds at most 262144 probes and 32 places of the sun");
        }
        let empty = Self {
            origin,
            cell,
            size,
            walls: vec![0; count as usize],
            layers: vec![vec![[0; 8]; count as usize]; SUNS + suns.len()],
            suns,
        };
        if empty.atlas()[0] > WIDEST || empty.atlas()[1] > WIDEST {
            return refuse("baked light is too wide, use larger cells");
        }
        Ok(empty)
    }

    fn slices_per_row(&self) -> u32 {
        (WIDEST / (self.size.x * PROBE_TEXELS)).clamp(1, self.size.y)
    }

    pub fn atlas(&self) -> [u32; 2] {
        let across = self.slices_per_row();
        [
            self.size.x * PROBE_TEXELS * across,
            self.size.z * self.size.y.div_ceil(across),
        ]
    }

    pub fn place(&self) -> [[f32; 4]; 2] {
        let [x, y, z] = self.origin.to_array();
        let size = self.size.as_vec3();
        [
            [x, y, z, 1.0 / self.cell],
            [size.x, size.y, size.z, self.slices_per_row() as f32],
        ]
    }

    pub fn shift(&mut self, way: Vec3) {
        self.origin -= way;
    }

    pub fn probes(&self) -> usize {
        self.walls.len()
    }

    pub fn bytes(&self) -> usize {
        self.walls.len() * (4 + self.layers.len() * 8)
    }

    pub(crate) fn index(&self, probe: UVec3) -> usize {
        ((probe.y * self.size.z + probe.z) * self.size.x + probe.x) as usize
    }

    pub(crate) fn corners(&self, position: Vec3, normal: Vec3) -> Corners {
        let spot = (position - self.origin) / self.cell + normal * 0.3;
        let last = self.size.as_vec3() - 1.0;
        let edge = spot.min(last - spot).min_element();
        let spot = spot.clamp(Vec3::ZERO, last);
        let base = spot.floor().min(last - 1.0);
        let part = spot - base;
        let mut probes = [(0, 0.0); 8];
        let mut whole = 0.0;
        for (corner, slot) in probes.iter_mut().enumerate() {
            let step = IVec3::new(corner as i32 & 1, corner as i32 >> 1 & 1, corner as i32 >> 2);
            let step = step.as_vec3();
            let index = self.index((base + step).as_uvec3());
            let near = (1.0 - (part - step).abs()).element_product();
            *slot = (
                index,
                near * HIDDEN + (near + LEAST_SHARE) * sees(self.walls[index], part - step),
            );
            whole += slot.1;
        }
        for (_, share) in &mut probes {
            *share /= whole.max(1e-9);
        }
        Corners {
            probes,
            inside: edge.clamp(0.0, 1.0),
        }
    }

    fn sun_shares(&self, sun: Vec3) -> [(usize, f32); 2] {
        let mut near = [(0, 0.0f32); 2];
        for (slot, place) in self.suns.iter().enumerate() {
            let share = 1.0 / place.distance_squared(sun).max(NEAREST_SUN * NEAREST_SUN);
            if share > near[0].1 {
                near = [(slot, share), near[0]];
            } else if share > near[1].1 {
                near[1] = (slot, share);
            }
        }
        let whole = (near[0].1 + near[1].1).max(1e-6);
        near.map(|(slot, share)| (slot, share / whole))
    }

    fn shares(&self, mood: &BakedMood) -> [(usize, Vec3); 5] {
        let suns = self.sun_shares(mood.sun);
        let sun = |slot: usize| {
            let (sun, share) = suns[slot];
            (SUNS + sun, mood.sun_color * share)
        };
        let mut shares = [
            (SKY, mood.sky[0] / SKY_SHARE),
            (LAMPS, Vec3::ONE),
            (NIGHT_LAMPS, Vec3::splat(mood.night)),
            sun(0),
            sun(1),
        ];
        for (layer, share) in &mut shares {
            if *layer >= self.layers.len() {
                (*layer, *share) = (SKY, Vec3::ZERO);
            }
        }
        shares
    }

    fn mixed(&self, index: usize, mood: &BakedMood, shares: &[(usize, Vec3); 5]) -> Glow {
        let (mut color, mut toward, mut whole) = (Vec3::ZERO, Vec3::ZERO, 0.0);
        for (layer, share) in shares {
            if share.max_element() <= 0.0 {
                continue;
            }
            let glow = Glow::unpack(self.layers[*layer][index]);
            let share = if *layer == SKY && share.max_element() > 0.0 {
                mood.sky_around(glow.toward)
            } else {
                *share
            };
            let part = glow.color * share;
            let weight = part.dot(BRIGHTNESS);
            color += part;
            toward += glow.toward * weight;
            whole += weight;
        }
        Glow {
            color,
            toward: toward / whole.max(1e-9),
        }
    }

    pub(crate) fn open(&self, index: usize) -> f32 {
        f32::from(self.layers[SKY][index][7]) / 255.0
    }

    pub fn openness(&self, position: Vec3) -> (f32, f32) {
        let corners = self.corners(position, Vec3::ZERO);
        let open = corners
            .probes
            .iter()
            .map(|(index, share)| self.open(*index) * share);
        (open.sum(), corners.inside)
    }

    pub fn light(&self, position: Vec3, mood: &BakedMood) -> Glow {
        let shares = self.shares(mood);
        let mut sum = Glow::default();
        for (index, share) in self.corners(position, Vec3::ZERO).probes {
            let glow = self.mixed(index, mood, &shares);
            sum.color += glow.color * share;
            sum.toward += glow.toward * share;
        }
        sum
    }

    pub fn meter(&self, position: Vec3, forward: Vec3, mood: &BakedMood) -> f32 {
        let sky = BakedMood {
            sun_color: Vec3::ZERO,
            night: 0.0,
            ..*mood
        };
        let turned = |glow: Glow| {
            let ahead = glow.facing(forward).dot(BRIGHTNESS);
            ahead / glow.color.dot(BRIGHTNESS).max(1e-9)
        };
        let glow = self.light(position, mood);
        let above = mood.sky[0].dot(BRIGHTNESS) / SKY_SHARE;
        let seen = self.openness(position).0 * 0.5;
        let whole = glow.color.dot(BRIGHTNESS);
        let walls = (whole - seen * above).max(whole * 0.1) / (1.0 - seen);
        let share = (seen * turned(self.light(position, &sky))).min(1.0);
        (walls * turned(glow)).max(1e-6).powf(1.0 - share) * above.max(1e-6).powf(share)
    }

    pub fn compose(&self, mood: &BakedMood, rows: std::ops::Range<u32>, texels: &mut [[u8; 4]]) {
        let shares = self.shares(mood);
        let across = self.slices_per_row();
        let width = self.atlas()[0] as usize;
        for (row, texels) in rows.zip(texels.chunks_exact_mut(width)) {
            let (band, z) = (row / self.size.z, row % self.size.z);
            for slice in 0..across {
                let y = band * across + slice;
                if y >= self.size.y {
                    break;
                }
                let first = self.index(UVec3::new(0, y, z));
                let start = (slice * self.size.x * PROBE_TEXELS) as usize;
                let wide = self.size.x as usize;
                for x in 0..wide {
                    let index = first + x;
                    let mixed = self.mixed(index, mood, &shares).pack();
                    let [r, g, b, power, i, j, k, _] = mixed;
                    texels[start + x] = [r, g, b, power];
                    texels[start + wide + x] = [i, j, k, (self.open(index) * 255.0) as u8];
                    texels[start + wide * 2 + x] = self.walls[index].to_le_bytes();
                }
            }
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut header = vec![MAGIC, self.suns.len() as u32];
        header.extend(self.origin.to_array().map(f32::to_bits));
        header.push(self.cell.to_bits());
        header.extend(self.size.to_array());
        header.extend(self.suns.iter().flat_map(|sun| sun.to_array().map(f32::to_bits)));
        header.extend(&self.walls);
        let mut bytes: Vec<u8> = header.into_iter().flat_map(u32::to_le_bytes).collect();
        bytes.extend(self.layers.iter().flatten().flatten());
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let damaged = || Error::new("light.file", "the baked light is damaged");
        let word = |slot: usize| -> Result<u32> {
            let part = bytes.get(slot * 4..).and_then(|part| part.first_chunk::<4>());
            part.map(|part| u32::from_le_bytes(*part)).ok_or_else(damaged)
        };
        let vector = |slot: usize| -> Result<Vec3> {
            let part = [word(slot)?, word(slot + 1)?, word(slot + 2)?];
            Ok(Vec3::from(part.map(f32::from_bits)))
        };
        let count = word(1)? as usize;
        if word(0)? != MAGIC || count > MOST_SUNS {
            return Err(damaged());
        }
        let size = UVec3::new(word(6)?, word(7)?, word(8)?);
        let suns: Result<Vec<Vec3>> = (0..count).map(|sun| vector(HEADER + sun * 3)).collect();
        let mut light = Self::empty(vector(2)?, f32::from_bits(word(5)?), size, suns?)?;
        let start = HEADER + count * 3;
        let probes = light.probes();
        if bytes.len() != start * 4 + light.bytes() {
            return Err(damaged());
        }
        for (slot, walls) in light.walls.iter_mut().enumerate() {
            *walls = word(start + slot)?;
        }
        let glows = bytes[(start + probes) * 4..].as_chunks::<8>().0;
        for (layer, glows) in light.layers.iter_mut().zip(glows.chunks_exact(probes)) {
            layer.copy_from_slice(glows);
        }
        Ok(light)
    }
}
