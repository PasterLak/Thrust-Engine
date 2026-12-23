use thrust_core::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Neighbor {
    pub item: u32,
    pub distance_squared: f32,
}

#[derive(Clone, Copy)]
struct Point {
    position: Vec3,
    item: u32,
}

#[derive(Default)]
pub struct KdTree {
    points: Vec<Point>,
    axes: Vec<u8>,
}

impl KdTree {
    pub fn build(positions: &[Vec3]) -> Self {
        let mut points: Vec<_> = positions
            .iter()
            .zip(0..)
            .map(|(position, item)| Point {
                position: *position,
                item,
            })
            .collect();
        let mut axes = vec![0; points.len()];
        arrange(&mut points, &mut axes);
        Self { points, axes }
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    pub fn nearest(&self, target: Vec3, limit: f32) -> Option<Neighbor> {
        let mut best = Neighbor {
            item: u32::MAX,
            distance_squared: limit * limit,
        };
        self.search(
            0,
            self.points.len(),
            target,
            &mut best.distance_squared.clone(),
            &mut |item, distance| {
                best = Neighbor {
                    item,
                    distance_squared: distance,
                };
                distance
            },
        );
        (best.item != u32::MAX).then_some(best)
    }

    pub fn nearest_many(&self, target: Vec3, limit: f32, count: usize, result: &mut Vec<Neighbor>) {
        result.clear();
        if count == 0 {
            return;
        }
        let limit = limit * limit;
        self.search(
            0,
            self.points.len(),
            target,
            &mut limit.clone(),
            &mut |item, distance| {
                let place = result.partition_point(|known| known.distance_squared <= distance);
                if result.len() == count {
                    result.pop();
                }
                result.insert(
                    place.min(result.len()),
                    Neighbor {
                        item,
                        distance_squared: distance,
                    },
                );
                if result.len() == count {
                    result[count - 1].distance_squared
                } else {
                    limit
                }
            },
        );
    }

    pub fn query_radius(&self, center: Vec3, radius: f32, mut visit: impl FnMut(u32)) {
        let limit = radius * radius;
        self.search(
            0,
            self.points.len(),
            center,
            &mut limit.clone(),
            &mut |item, _| {
                visit(item);
                limit
            },
        );
    }

    fn search(
        &self,
        mut start: usize,
        mut end: usize,
        target: Vec3,
        limit: &mut f32,
        found: &mut impl FnMut(u32, f32) -> f32,
    ) {
        while start < end {
            let middle = start + (end - start) / 2;
            let point = &self.points[middle];
            let distance = point.position.distance_squared(target);
            if distance <= *limit {
                *limit = found(point.item, distance);
            }
            let axis = self.axes[middle] as usize;
            let gap = target[axis] - point.position[axis];
            let (near, far) = if gap < 0.0 {
                ((start, middle), (middle + 1, end))
            } else {
                ((middle + 1, end), (start, middle))
            };
            self.search(near.0, near.1, target, limit, found);
            if gap * gap > *limit {
                return;
            }
            (start, end) = far;
        }
    }
}

fn arrange(points: &mut [Point], axes: &mut [u8]) {
    if points.is_empty() {
        return;
    }
    let low = points
        .iter()
        .fold(Vec3::INFINITY, |low, point| low.min(point.position));
    let high = points
        .iter()
        .fold(Vec3::NEG_INFINITY, |high, point| high.max(point.position));
    let size = high - low;
    let axis = (0..3).max_by(|a, b| size[*a].total_cmp(&size[*b])).unwrap_or(0);
    let middle = points.len() / 2;
    points.select_nth_unstable_by(middle, |a, b| a.position[axis].total_cmp(&b.position[axis]));
    axes[middle] = axis as u8;
    let (left, right) = points.split_at_mut(middle);
    let (left_axes, right_axes) = axes.split_at_mut(middle);
    arrange(left, left_axes);
    arrange(&mut right[1..], &mut right_axes[1..]);
}
