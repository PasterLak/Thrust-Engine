use crate::Aabb;
use thrust_core::math::Vec3;

#[derive(Default)]
pub struct SweepAndPrune {
    order: Vec<u32>,
    sorted: Vec<(Aabb, u32)>,
}

impl SweepAndPrune {
    pub fn pairs(&mut self, bounds: &[Aabb], mut visit: impl FnMut(u32, u32)) {
        if self.order.len() != bounds.len() {
            self.order.clear();
            self.order.extend(0..bounds.len() as u32);
        }
        let axis = widest_axis(bounds);
        let key = |index: u32| bounds[index as usize].min[axis];
        self.order.sort_unstable_by(|a, b| key(*a).total_cmp(&key(*b)));
        self.sorted.clear();
        self.sorted
            .extend(self.order.iter().map(|index| (bounds[*index as usize], *index)));
        for (position, (first, a)) in self.sorted.iter().enumerate() {
            let limit = first.max[axis];
            for (second, b) in &self.sorted[position + 1..] {
                if second.min[axis] > limit {
                    break;
                }
                if first.overlaps(second) {
                    visit(*a.min(b), *a.max(b));
                }
            }
        }
    }
}

fn widest_axis(bounds: &[Aabb]) -> usize {
    let count = bounds.len().max(1) as f32;
    let mean = bounds.iter().map(Aabb::center).sum::<Vec3>() / count;
    let spread = bounds
        .iter()
        .map(|item| (item.center() - mean).powf(2.0))
        .sum::<Vec3>();
    (0..3)
        .max_by(|a, b| spread[*a].total_cmp(&spread[*b]))
        .unwrap_or(0)
}
