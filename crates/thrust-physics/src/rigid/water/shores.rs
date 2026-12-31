use super::sheets::Sheets;
use super::surface::{Crowd, Hit, Surface, mix};
use super::{Drops, STEP};
use crate::rigid::soft::Soft;
use crate::rigid::soft::touch::{Partner, nearest, plain};
use crate::rigid::solid::Fields;
use crate::rigid::vector;
use rapier3d::prelude::{Aabb, PhysicsWorld, QueryFilter};
use thrust_core::math::Vec3;

const AHEAD: f32 = 0.1;
pub const TOUCHES: usize = 3;

#[derive(Clone, Copy)]
pub struct Shore {
    pub drop: u32,
    pub partner: u32,
    pub knot: Option<u32>,
    pub place: Vec3,
    pub normal: Vec3,
}

#[derive(Clone, Copy)]
pub struct Knot {
    pub sheet: u32,
    pub corners: [u32; 3],
    pub parts: Vec3,
    pub flow: Vec3,
    pub push: Vec3,
    pub near: bool,
}

#[derive(Clone)]
pub struct Coast {
    from: usize,
    until: usize,
    shores: Vec<Shore>,
    knots: Vec<Knot>,
    hits: Vec<Hit>,
}

#[derive(Clone, Copy)]
pub struct Things<'a> {
    pub world: &'a PhysicsWorld,
    pub fields: &'a Fields,
    pub softs: &'a [Soft],
    pub sheets: &'a Sheets,
    pub edges: [Vec3; 2],
}

impl Things<'_> {
    pub fn colliders(&self, mut each: impl FnMut(&rapier3d::prelude::Collider)) {
        let filter = QueryFilter::default().exclude_sensors();
        let seen = self.world.query_pipeline_with_filter(filter);
        let [low, high] = self.edges.map(vector);
        seen.intersect_aabb_conservative(Aabb::new(low, high))
            .for_each(|(_, collider)| each(collider));
    }

    pub fn stir(&self, limit: f32) -> bool {
        let mut stirred = self.sheets.stir(self.edges);
        self.colliders(|collider| {
            let body = collider.parent().and_then(|body| self.world.bodies.get(body));
            stirred |= body.is_some_and(|body| !body.is_sleeping() && plain(body.linvel()).length() > limit);
        });
        let near = |soft: &Soft| soft.fastest() > limit && soft.surface().meets(self.edges, 0.0);
        stirred || self.softs.iter().any(near)
    }

    pub fn partners(&self, list: &mut Vec<Partner>) {
        list.clear();
        self.colliders(|collider| list.push(Partner::of(collider.parent(), &self.world.bodies)));
        list.extend(self.softs.iter().map(Soft::partner));
        list.push(Partner::of(None, &self.world.bodies));
    }
}

impl Coast {
    pub fn new(drops: usize) -> Self {
        Self {
            from: 0,
            until: 0,
            shores: Vec::with_capacity(drops * TOUCHES),
            knots: Vec::new(),
            hits: Vec::new(),
        }
    }

    pub fn takes(&mut self, from: usize, until: usize) {
        (self.from, self.until) = (from, until);
    }

    pub fn find(&mut self, drops: &Drops, things: &Things<'_>) {
        self.shores.clear();
        self.knots.clear();
        let far = drops.reach();
        let range = self.from..self.until;
        let places = &drops.places[range.clone()];
        let speeds = &drops.speeds[range.clone()];
        let reach = |index: usize| far + (speeds[index].length() + AHEAD) * STEP;
        let edges = [
            places.iter().copied().fold(Vec3::INFINITY, Vec3::min),
            places.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max),
        ];
        let widest = (0..places.len()).map(reach).fold(far, f32::max);
        let mut partner = 0;
        things.colliders(|collider| {
            let bounds = collider.compute_aabb();
            let [low, high] = [bounds.mins, bounds.maxs].map(plain);
            let apart = low.cmpgt(edges[1] + widest).any() || high.cmplt(edges[0] - widest).any();
            for (index, drop) in places
                .iter()
                .enumerate()
                .take(if apart { 0 } else { places.len() })
            {
                let reach = reach(index);
                if drop.cmplt(low - reach).any()
                    || drop.cmpgt(high + reach).any()
                    || self.shores.len() == self.shores.capacity()
                {
                    continue;
                }
                if let Some((place, normal)) = nearest(collider, things.fields, *drop, reach) {
                    self.shores.push(Shore {
                        drop: (self.from + index) as u32,
                        partner,
                        knot: None,
                        place,
                        normal,
                    });
                }
            }
            partner += 1;
        });
        let crowd = Crowd {
            keys: &drops.keys[range],
            places,
            side: far,
            edges,
        };
        for soft in things.softs {
            let surface = soft.surface();
            if seek(&surface, &crowd, widest, &mut self.hits) {
                self.land(&surface, &crowd, (partner, None), reach);
            }
            partner += 1;
        }
        for (index, sheet) in things.sheets.iter() {
            let surface = sheet.surface();
            let widest = widest + surface.fastest * STEP;
            if seek(&surface, &crowd, widest, &mut self.hits) {
                let sheet = Some((index as u32, sheet.speeds()));
                self.land(&surface, &crowd, (partner, sheet), reach);
            }
        }
        self.shores
            .sort_unstable_by_key(|shore| (shore.drop, shore.partner, shore.knot));
    }

    fn land(
        &mut self,
        surface: &Surface<'_>,
        crowd: &Crowd<'_>,
        (partner, sheet): (u32, Option<(u32, &[Vec3])>),
        reach: impl Fn(usize) -> f32,
    ) {
        for (index, hit) in self.hits.iter().enumerate() {
            if hit.far >= reach(index) + surface.fastest * STEP {
                continue;
            }
            let place = mix(surface.corners(hit.face), hit.parts);
            let (face, away) = (surface.normal(hit.face), crowd.places[index] - place);
            let above = away.dot(face);
            let slim = hit.far < 1e-5;
            let normal = match sheet {
                None if above <= hit.far * 0.05 || slim => face,
                Some(_) if slim => face,
                _ => away / hit.far,
            };
            let mut shore = Shore {
                drop: (self.from + index) as u32,
                partner,
                knot: None,
                place,
                normal,
            };
            if let Some((sheet, speeds)) = sheet {
                let corners = surface.faces.at(hit.face as usize);
                let flow = mix(corners.map(|corner| speeds[corner as usize]), hit.parts);
                shore.knot = Some(self.knots.len() as u32);
                shore.place += flow * STEP;
                self.knots.push(Knot {
                    sheet,
                    corners,
                    parts: hit.parts,
                    flow,
                    push: Vec3::ZERO,
                    near: hit.far < crowd.side * 0.5,
                });
            }
            self.shores.push(shore);
        }
    }

    pub fn join(&self, shores: &mut Vec<Shore>, knots: &mut Vec<Knot>) {
        let first = knots.len() as u32;
        shores.extend(self.shores.iter().map(|shore| Shore {
            knot: shore.knot.map(|knot| knot + first),
            ..*shore
        }));
        knots.extend_from_slice(&self.knots);
    }
}

fn seek(surface: &Surface<'_>, crowd: &Crowd<'_>, reach: f32, hits: &mut Vec<Hit>) -> bool {
    if !surface.meets(crowd.edges, reach) {
        return false;
    }
    hits.clear();
    hits.resize(crowd.places.len(), Hit::NONE);
    surface.search(crowd, reach, hits);
    true
}
