use std::hint::black_box;
use std::time::Instant;
use thrust_core::Random;
use thrust_core::math::{Vec2, Vec3, Vec3Swizzles};
use thrust_spatial::{
    Aabb, Bvh, DynamicTree, KdTree, Octree, Quadtree, Ray, Rect, SpatialHash, SweepAndPrune,
};

const ITEMS: usize = 100_000;
const QUERIES: usize = 20_000;
const REACH: f32 = 250.0;

fn median(mut run: impl FnMut()) -> f64 {
    let mut times: Vec<f64> = (0..9)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed().as_secs_f64()
        })
        .collect();
    times.sort_unstable_by(f64::total_cmp);
    times[4]
}

fn report(name: &str, seconds: f64, operations: usize) {
    println!(
        "{name:<34} {:>9.3} ms {:>9.1} ns/op",
        seconds * 1e3,
        seconds * 1e9 / operations as f64
    );
}

fn main() {
    let mut random = Random::new(9);
    let mut point = || {
        Vec3::new(
            random.range(-REACH, REACH),
            random.range(-REACH, REACH),
            random.range(-REACH, REACH),
        )
    };
    let points: Vec<_> = (0..ITEMS).map(|_| point()).collect();
    let spots: Vec<_> = (0..QUERIES).map(|_| point()).collect();
    let rays: Vec<_> = (0..QUERIES)
        .map(|_| Ray::new(point(), point().normalize()))
        .collect();
    let items: Vec<_> = points.iter().map(|spot| Aabb::around(*spot, Vec3::ONE)).collect();
    let moved: Vec<_> = items
        .iter()
        .map(|item| Aabb::new(item.min + 0.4, item.max + 0.4))
        .collect();
    let areas: Vec<_> = spots
        .iter()
        .map(|spot| Aabb::around(*spot, Vec3::splat(8.0)))
        .collect();
    let mut found = 0u64;

    let mut hash = SpatialHash::new(8.0);
    report("spatial hash rebuild", median(|| hash.rebuild(&points)), ITEMS);
    let time = median(|| {
        spots
            .iter()
            .for_each(|spot| hash.query_radius(*spot, 8.0, |_| found += 1))
    });
    report("spatial hash radius query", time, QUERIES);

    let mut bvh = Bvh::default();
    report("bvh build", median(|| bvh = Bvh::build(&items)), ITEMS);
    report("bvh refit", median(|| bvh.refit(&moved)), ITEMS);
    report(
        "bvh box query",
        median(|| areas.iter().for_each(|area| bvh.query(area, |_| found += 1))),
        QUERIES,
    );
    let time = median(|| {
        for ray in &rays {
            black_box(bvh.raycast(ray, 1000.0, |item, limit| ray.enter(&moved[item as usize], limit)));
        }
    });
    report("bvh closest ray", time, QUERIES);

    let mut tree = DynamicTree::new(0.2);
    let mut proxies = Vec::new();
    let time = median(|| {
        tree = DynamicTree::new(0.2);
        proxies = (0..)
            .zip(&items)
            .map(|(index, item)| tree.insert(index, item))
            .collect();
    });
    report("dynamic tree insert", time, ITEMS);
    let mut forward = false;
    let time = median(|| {
        forward = !forward;
        let source = if forward { &moved } else { &items };
        for (proxy, item) in proxies.iter().zip(source) {
            tree.update(*proxy, item);
        }
    });
    report("dynamic tree move", time, ITEMS);
    report(
        "dynamic tree box query",
        median(|| areas.iter().for_each(|area| tree.query(area, |_| found += 1))),
        QUERIES,
    );

    let mut octree = Octree::new(Vec3::ZERO, REACH * 2.0, 8.0);
    let mut ids = Vec::new();
    let time = median(|| {
        octree = Octree::new(Vec3::ZERO, REACH * 2.0, 8.0);
        ids = (0..)
            .zip(&items)
            .map(|(index, item)| octree.insert(index, item))
            .collect();
    });
    report("octree insert", time, ITEMS);
    let time = median(|| {
        forward = !forward;
        let source = if forward { &moved } else { &items };
        for (id, item) in ids.iter().zip(source) {
            octree.update(*id, item);
        }
    });
    report("octree move", time, ITEMS);
    report(
        "octree box query",
        median(|| areas.iter().for_each(|area| octree.query(area, |_| found += 1))),
        QUERIES,
    );

    let flat = |bounds: &Aabb| Rect::new(bounds.min.xz(), bounds.max.xz());
    let rects: Vec<_> = items.iter().map(flat).collect();
    let windows: Vec<_> = areas.iter().map(flat).collect();
    let mut quadtree = Quadtree::new(Vec2::ZERO, REACH * 2.0, 8.0);
    let time = median(|| {
        quadtree = Quadtree::new(Vec2::ZERO, REACH * 2.0, 8.0);
        for (index, rect) in (0..).zip(&rects) {
            quadtree.insert(index, rect);
        }
    });
    report("quadtree insert", time, ITEMS);
    let mut met = 0u64;
    let time = median(|| {
        windows
            .iter()
            .for_each(|window| quadtree.query(window, |_| met += 1))
    });
    report("quadtree box query", time, QUERIES);
    println!("a quadtree query meets {} items", met / (9 * QUERIES as u64));

    let mut kd = KdTree::default();
    report("kd tree build", median(|| kd = KdTree::build(&points)), ITEMS);
    let time = median(|| {
        for spot in &spots {
            black_box(kd.nearest(*spot, REACH));
        }
    });
    report("kd tree nearest", time, QUERIES);

    let mut sweep = SweepAndPrune::default();
    report(
        "sweep and prune pairs",
        median(|| sweep.pairs(&items[..10_000], |_, _| found += 1)),
        10_000,
    );
    let time = median(|| {
        for spot in &spots[..200] {
            found += points
                .iter()
                .filter(|point| point.distance_squared(*spot) <= 64.0)
                .count() as u64;
        }
    });
    report("brute force radius query", time, 200);
    black_box(found);
}
