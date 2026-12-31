mod contact;
mod itself;
mod reach;
mod shifting;
mod wet;

pub(crate) use contact::{Mover, Touch};
use contact::{Pin, Rest};
use itself::Itself;
use thrust_core::math::{Vec2, Vec3, Vec4, vec2, vec3};

const SUBSTEP: f32 = 1.0 / 480.0;
const LONGEST_FRAME: f32 = 1.0 / 20.0;
const GRAVITY: Vec3 = vec3(0.0, -9.81, 0.0);
const AIR_DENSITY: f32 = 1.25;
const PRESSURE: f32 = 1.4;
const FRICTION: f32 = 0.035;

#[derive(Clone, Copy, Debug)]
pub struct ClothDesc {
    pub cells: [usize; 2],
    pub size: Vec2,
    pub mass_per_area: f32,
    pub bend_compliance: f32,
    pub hoist: Vec3,
    pub edge: Vec3,
    pub fly: Vec3,
    pub pole_radius: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Wind {
    pub velocity: Vec3,
    pub turbulence: f32,
}

#[derive(Clone, Copy)]
struct Link {
    a: u32,
    b: u32,
    rest: f32,
    compliance: f32,
}

pub struct Cloth {
    desc: ClothDesc,
    positions: Vec<Vec3>,
    previous: Vec<Vec3>,
    velocities: Vec<Vec3>,
    forces: Vec<Vec3>,
    normals: Vec<Vec3>,
    links: Vec<Link>,
    free: Vec<f32>,
    pins: Vec<Pin>,
    touches: Vec<Touch>,
    movers: Vec<Mover>,
    samples: Vec<Vec3>,
    outside: Vec<Vec4>,
    itself: Itself,
    rest: Rest,
    wet: wet::Wet,
    tethered: bool,
    threads: usize,
    inverse_mass: f32,
    pending: f32,
    steps: u32,
    time: f64,
    pull: Vec3,
}

impl Cloth {
    pub fn new(desc: ClothDesc) -> Self {
        let [columns, rows] = desc.cells;
        let cell = desc.size / vec2(columns as f32, rows as f32);
        let positions: Vec<_> = (0..=rows)
            .flat_map(|row| (0..=columns).map(move |column| (column, row)))
            .map(|(column, row)| {
                let side =
                    desc.edge.cross(desc.fly) * ((column as f32 * 0.6 + row as f32 * 0.35).sin() * 0.02);
                let bow = side * f32::from(column > 0);
                desc.hoist + desc.fly * (column as f32 * cell.x) + desc.edge * (row as f32 * cell.y) + bow
            })
            .collect();
        let mut links = Vec::new();
        for (step, compliance) in [
            ([1i32, 0i32], 0.0),
            ([0, 1], 0.0),
            ([1, 1], 2e-4),
            ([1, -1], 2e-4),
            ([2, 0], desc.bend_compliance),
            ([0, 2], desc.bend_compliance),
        ] {
            for row in 0..=rows as i32 {
                for column in 0..=columns as i32 {
                    let (x, y) = (column + step[0], row + step[1]);
                    if x <= columns as i32 && (0..=rows as i32).contains(&y) {
                        let index = |x: i32, y: i32| (y as usize * (columns + 1) + x as usize) as u32;
                        let (a, b) = (index(column, row), index(x, y));
                        links.push(Link {
                            a,
                            b,
                            rest: positions[a as usize].distance(positions[b as usize]),
                            compliance,
                        });
                    }
                }
            }
        }
        let count = positions.len();
        let mass = desc.mass_per_area * desc.size.x * desc.size.y / count as f32;
        Self {
            desc,
            previous: positions.clone(),
            velocities: vec![Vec3::ZERO; count],
            forces: vec![Vec3::ZERO; count],
            normals: vec![Vec3::Z; count],
            positions,
            threads: links.partition_point(|link| link.compliance == 0.0),
            links,
            free: (0..count)
                .map(|index| f32::from(!index.is_multiple_of(columns + 1)))
                .collect(),
            pins: Vec::new(),
            touches: Vec::new(),
            movers: Vec::new(),
            samples: Vec::new(),
            outside: Vec::new(),
            itself: Itself::default(),
            rest: Rest::default(),
            wet: wet::Wet::new(),
            tethered: true,
            inverse_mass: 1.0 / mass,
            pending: 0.0,
            steps: 0,
            pull: GRAVITY,
            time: 0.0,
        }
    }

    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }

    pub fn normals(&self) -> &[Vec3] {
        &self.normals
    }

    pub fn set_pull(&mut self, pull: Vec3) {
        self.pull = pull;
        self.rest.time = 0.0;
    }

    pub fn advance(&mut self, delta: f32, wind: Wind) {
        self.pending += delta.clamp(0.0, LONGEST_FRAME);
        let whole = (self.pending / SUBSTEP).floor().max(1.0);
        let mut done = 0.0;
        self.find_meetings(delta);
        while self.pending >= SUBSTEP {
            self.pending -= SUBSTEP;
            done += 1.0;
            self.substep(wind, (done / whole).min(1.0), (whole - done).max(0.0) * SUBSTEP);
        }
        if done > 0.0 {
            self.settle_pins();
        }
        self.update_normals();
    }

    fn pinned(&self, index: usize) -> bool {
        self.free[index] == 0.0
    }

    fn substep(&mut self, wind: Wind, share: f32, left: f32) {
        self.time += f64::from(SUBSTEP);
        if self.steps.is_multiple_of(2) {
            self.gather_forces(wind);
        }
        self.steps = self.steps.wrapping_add(1);
        let acceleration = self.inverse_mass * SUBSTEP;
        for index in 0..self.positions.len() {
            self.previous[index] = self.positions[index];
            if self.pinned(index) {
                continue;
            }
            let gained = [self.forces[index] * acceleration, self.pull * SUBSTEP];
            let velocity = self.wet.speed(index, self.velocities[index], gained);
            self.positions[index] += velocity * SUBSTEP;
        }
        self.move_pins(share);
        self.solve_links();
        if self.tethered {
            self.hold_reach();
            self.leave_pole();
        } else {
            self.hold_together();
        }
        self.leave_itself();
        self.leave_things(left);
        for index in 0..self.positions.len() {
            self.velocities[index] = (self.positions[index] - self.previous[index]) / SUBSTEP;
        }
        self.calm_tangles();
    }

    fn solve_links(&mut self) {
        let softness = 1.0 / (self.inverse_mass * SUBSTEP * SUBSTEP);
        let threads = &self.links[..self.threads];
        for link in self.links.iter().chain(threads) {
            let (a, b) = (link.a as usize, link.b as usize);
            let apart = self.positions[b] - self.positions[a];
            let length = apart.length();
            let (free_a, free_b) = (self.free[a], self.free[b]);
            let share = free_a + free_b + link.compliance * softness;
            if length < 1e-6 || share <= 0.0 {
                continue;
            }
            let shift = apart * ((length - link.rest) / (length * share));
            self.positions[a] += shift * free_a;
            self.positions[b] -= shift * free_b;
        }
    }

    fn hold_reach(&mut self) {
        let stride = self.desc.cells[0] + 1;
        let cell = self.desc.size.x / self.desc.cells[0] as f32;
        for row in self.positions.chunks_exact_mut(stride) {
            let hoist = row[0];
            for (column, position) in row.iter_mut().enumerate().skip(1) {
                let limit = column as f32 * cell;
                let out = *position - hoist;
                let squared = out.length_squared();
                if squared > limit * limit {
                    *position = hoist + out * (limit / squared.sqrt());
                }
            }
        }
    }

    fn leave_pole(&mut self) {
        let radius = self.desc.pole_radius;
        let axis = self.desc.hoist - self.desc.fly * radius;
        for index in 0..self.positions.len() {
            let out = vec2(self.positions[index].x - axis.x, self.positions[index].z - axis.z);
            let distance = out.length();
            if !self.pinned(index) && distance < radius && distance > 1e-6 {
                let pushed = out * (radius / distance);
                self.positions[index].x = axis.x + pushed.x;
                self.positions[index].z = axis.z + pushed.y;
            }
        }
    }

    fn gather_forces(&mut self, wind: Wind) {
        self.forces.fill(Vec3::ZERO);
        let speed = wind.velocity.length();
        let heading = wind.velocity.normalize_or(Vec3::X);
        let side = heading.cross(Vec3::Y).normalize_or(Vec3::Z);
        let time = self.time;
        let wave = |rate: f64, phase: f32| ((time * rate) as f32 % std::f32::consts::TAU + phase).sin();
        let gust =
            1.0 + wind.turbulence * (0.5 * wave(0.7, 0.0) + 0.3 * wave(1.9, 1.3) + 0.2 * wave(4.3, 2.1));
        let drift = |rate: f32| (time * f64::from(speed * rate) % std::f64::consts::TAU) as f32;
        let (long, middle, short) = (drift(2.1), drift(5.3), drift(11.7));
        let [columns, rows] = self.desc.cells;
        for row in 0..rows {
            for column in 0..columns {
                let a = row * (columns + 1) + column;
                let corners = [a, a + 1, a + columns + 1, a + columns + 2];
                let [pa, pb, pc, pd] = corners.map(|corner| self.positions[corner]);
                let area = (pd - pa).cross(pb - pc) * 0.5;
                let size = area.length();
                if size < 1e-9 {
                    continue;
                }
                let normal = area / size;
                let center = (pa + pd) * 0.5;
                let along = center.dot(heading);
                let swirl = 0.5 * (along * 2.1 - long + center.y * 0.7).sin()
                    + 0.35 * (along * 5.3 - middle - center.y * 1.9).sin()
                    + 0.15 * (along * 11.7 - short + center.y * 4.1).sin();
                let air = wind.velocity * gust + (side + Vec3::Y * 0.35) * (swirl * wind.turbulence * speed);
                let velocity = corners
                    .iter()
                    .map(|corner| self.velocities[*corner])
                    .sum::<Vec3>()
                    * 0.25;
                let relative = air - velocity;
                let pace = relative.length();
                let strength = 0.5 * AIR_DENSITY * size * pace;
                let force = (normal * (PRESSURE * relative.dot(normal)) + relative * FRICTION) * strength;
                for corner in corners {
                    self.forces[corner] += force * 0.25;
                }
            }
        }
    }

    fn update_normals(&mut self) {
        let [columns, rows] = self.desc.cells;
        let stride = columns + 1;
        for row in 0..=rows {
            for column in 0..=columns {
                let at = |x: usize, y: usize| self.positions[y * stride + x];
                let across = at((column + 1).min(columns), row) - at(column.saturating_sub(1), row);
                let down = at(column, (row + 1).min(rows)) - at(column, row.saturating_sub(1));
                self.normals[row * stride + column] = across.cross(down).normalize_or(Vec3::Z);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flag() -> Cloth {
        Cloth::new(ClothDesc {
            cells: [22, 16],
            size: vec2(2.2, 1.6),
            mass_per_area: 0.13,
            bend_compliance: 0.4,
            hoist: vec3(0.0, 8.0, 0.0),
            edge: Vec3::NEG_Y,
            fly: Vec3::X,
            pole_radius: 0.04,
        })
    }

    fn blow(cloth: &mut Cloth, seconds: f32, speed: f32) {
        let wind = Wind {
            velocity: vec3(speed, 0.0, 0.0),
            turbulence: 0.25,
        };
        for _ in 0..(seconds * 60.0) as usize {
            cloth.advance(1.0 / 60.0, wind);
        }
    }

    fn fly_corner(cloth: &Cloth) -> Vec3 {
        cloth.positions()[22]
    }

    #[test]
    fn washing_hangs_from_a_level_edge() {
        let mut sheet = Cloth::new(ClothDesc {
            edge: Vec3::X,
            fly: Vec3::NEG_Y,
            pole_radius: 0.0,
            ..flag().desc
        });
        let calm = Wind {
            velocity: Vec3::ZERO,
            turbulence: 0.0,
        };
        (0..240).for_each(|_| sheet.advance(1.0 / 60.0, calm));
        let stride = sheet.desc.cells[0] + 1;
        for row in sheet.positions().chunks_exact(stride) {
            assert_eq!(row[0].y, sheet.desc.hoist.y);
            assert!(row[stride - 1].y < row[0].y - sheet.desc.size.x * 0.9);
        }
    }

    #[test]
    fn hangs_without_wind_and_streams_in_a_gale() {
        let mut calm = flag();
        blow(&mut calm, 12.0, 0.0);
        assert!(fly_corner(&calm).x < 0.8, "{}", fly_corner(&calm));
        assert!(fly_corner(&calm).y < 6.8, "{}", fly_corner(&calm));
        let mut gale = flag();
        blow(&mut gale, 12.0, 14.0);
        assert!(fly_corner(&gale).x > 1.6, "{}", fly_corner(&gale));
    }

    #[test]
    fn keeps_its_length_in_strong_wind() {
        let mut cloth = flag();
        blow(&mut cloth, 6.0, 20.0);
        for link in cloth.links.iter().filter(|link| link.compliance == 0.0) {
            let length = cloth.positions[link.a as usize].distance(cloth.positions[link.b as usize]);
            assert!((length / link.rest - 1.0).abs() < 0.12, "{}", length / link.rest);
        }
    }

    #[test]
    fn repeats_exactly_and_keeps_the_hoist_fixed() {
        let (mut first, mut second) = (flag(), flag());
        blow(&mut first, 2.0, 8.0);
        blow(&mut second, 2.0, 8.0);
        assert_eq!(first.positions(), second.positions());
        assert_eq!(first.positions()[0], vec3(0.0, 8.0, 0.0));
        assert_ne!(fly_corner(&first), vec3(2.2, 8.0, 0.0));
    }

    #[test]
    fn does_not_drift_with_frame_rate() {
        let (mut slow, mut fast) = (flag(), flag());
        let wind = Wind {
            velocity: vec3(6.0, 0.0, 0.0),
            turbulence: 0.2,
        };
        for _ in 0..32 {
            slow.advance(1.0 / 32.0, wind);
        }
        for _ in 0..128 {
            fast.advance(1.0 / 128.0, wind);
        }
        assert!(fly_corner(&slow).distance(fly_corner(&fast)) < 0.05);
    }

    #[test]
    #[ignore = "benchmark"]
    fn bench_a_flag() {
        let hung = || {
            Cloth::new(ClothDesc {
                cells: [44, 32],
                size: vec2(2.64, 1.92),
                ..flag().desc
            })
        };
        thrust_counting::bench_fresh("physics/60 frames of a flag", hung, |cloth| {
            blow(cloth, 1.0, 8.0);
        });
    }
}
