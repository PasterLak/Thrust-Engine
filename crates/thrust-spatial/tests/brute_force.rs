use thrust_core::Random;
use thrust_core::math::{Mat4, Vec2, Vec3, Vec3Swizzles, Vec4};
use thrust_spatial::{
    Aabb, Bvh, DynamicTree, Frustum, KdTree, Octree, Quadtree, Ray, Rect, SpatialHash, SweepAndPrune,
};

const WORLD: f32 = 50.0;

fn point(random: &mut Random, reach: f32) -> Vec3 {
    Vec3::new(
        random.range(-reach, reach),
        random.range(-reach, reach),
        random.range(-reach, reach),
    )
}

fn boxes(random: &mut Random, count: usize) -> Vec<Aabb> {
    (0..count)
        .map(|_| {
            let largest = if random.unit() < 0.05 { 12.0 } else { 1.5 };
            let half = Vec3::new(
                random.range(0.0, largest),
                random.range(0.0, largest),
                random.range(0.0, largest),
            );
            Aabb::around(point(random, WORLD), half)
        })
        .collect()
}

fn collect(run: impl FnOnce(&mut dyn FnMut(u32))) -> Vec<u32> {
    let mut found = Vec::new();
    run(&mut |item| found.push(item));
    found.sort_unstable();
    found
}

fn expected(items: &[Aabb], accept: impl Fn(&Aabb) -> bool) -> Vec<u32> {
    (0..)
        .zip(items)
        .filter(|(_, bounds)| accept(bounds))
        .map(|(index, _)| index)
        .collect()
}

fn frustum(random: &mut Random) -> Frustum {
    let shift = point(random, 0.5);
    let scale = random.range(0.02, 0.1);
    Frustum::new(&Mat4::from_cols(
        Vec4::new(scale, 0.0, 0.0, 0.0),
        Vec4::new(0.0, scale, 0.0, 0.0),
        Vec4::new(0.0, 0.0, scale * 0.5, 0.0),
        Vec4::new(shift.x, shift.y, 0.5 + shift.z * 0.2, 1.0),
    ))
}

#[test]
fn box_structures_match_brute_force() {
    let mut random = Random::new(1);
    for count in [0, 1, 2, 5, 9, 700] {
        let items = boxes(&mut random, count);
        let bvh = Bvh::build(&items);
        let mut tree = DynamicTree::new(0.0);
        let mut octree = Octree::new(Vec3::ZERO, 16.0, 1.0);
        for (index, bounds) in (0..).zip(&items) {
            tree.insert(index, bounds);
            octree.insert(index, bounds);
        }
        for _ in 0..60 {
            let area = Aabb::around(point(&mut random, WORLD), Vec3::splat(random.range(0.1, 15.0)));
            let wanted = expected(&items, |item| item.overlaps(&area));
            assert_eq!(collect(|visit| bvh.query(&area, visit)), wanted);
            assert_eq!(collect(|visit| tree.query(&area, visit)), wanted);
            assert_eq!(collect(|visit| octree.query(&area, visit)), wanted);
            let (center, radius) = (area.center(), area.half().x);
            let wanted = expected(&items, |item| item.distance_squared(center) <= radius * radius);
            assert_eq!(collect(|visit| bvh.query_radius(center, radius, visit)), wanted);
            assert_eq!(collect(|visit| tree.query_radius(center, radius, visit)), wanted);
            assert_eq!(
                collect(|visit| octree.query_radius(center, radius, visit)),
                wanted
            );
            let view = frustum(&mut random);
            let wanted = expected(&items, |item| view.overlaps(item));
            assert_eq!(collect(|visit| bvh.query_frustum(&view, visit)), wanted);
            assert_eq!(collect(|visit| tree.query_frustum(&view, visit)), wanted);
            assert_eq!(collect(|visit| octree.query_frustum(&view, visit)), wanted);
        }
    }
}

#[test]
fn raycasts_match_brute_force_including_axis_aligned_rays() {
    let mut random = Random::new(2);
    let items = boxes(&mut random, 900);
    let bvh = Bvh::build(&items);
    let mut tree = DynamicTree::new(0.3);
    let mut octree = Octree::new(Vec3::ZERO, 128.0, 1.0);
    for (index, bounds) in (0..).zip(&items) {
        tree.insert(index, bounds);
        octree.insert(index, bounds);
    }
    for round in 0..600 {
        let direction = match round % 4 {
            0 => Vec3::X,
            1 => Vec3::NEG_Z,
            _ => point(&mut random, 1.0).normalize_or(Vec3::Y),
        };
        let ray = Ray::new(point(&mut random, WORLD * 1.5), direction);
        let limit = random.range(5.0, 200.0);
        let test = |item: u32, closest: f32| ray.enter(&items[item as usize], closest);
        let wanted = items
            .iter()
            .filter_map(|item| ray.enter(item, limit))
            .min_by(f32::total_cmp);
        assert_eq!(bvh.raycast(&ray, limit, test).map(|hit| hit.distance), wanted);
        assert_eq!(tree.raycast(&ray, limit, test).map(|hit| hit.distance), wanted);
        let crossed = expected(&items, |item| ray.enter(item, limit).is_some());
        assert_eq!(collect(|visit| octree.query_ray(&ray, limit, visit)), crossed);
    }
}

#[test]
fn trees_stay_correct_through_random_edits() {
    let mut random = Random::new(3);
    let mut live: Vec<Option<(Aabb, _, _)>> = Vec::new();
    let mut tree = DynamicTree::new(0.4);
    let mut octree = Octree::new(Vec3::ZERO, 8.0, 0.5);
    for step in 0..6000 {
        let action = random.unit();
        let bounds = boxes(&mut random, 1)[0];
        if action < 0.4 || live.is_empty() {
            let item = live.len() as u32;
            live.push(Some((
                bounds,
                tree.insert(item, &bounds),
                octree.insert(item, &bounds),
            )));
        } else {
            let slot = random.index(live.len());
            if let Some((stored, proxy, id)) = &mut live[slot] {
                if action < 0.75 {
                    let shift = point(&mut random, 1.0);
                    let moved = Aabb::new(stored.min + shift, stored.max + shift);
                    *stored = moved;
                    tree.update(*proxy, &moved);
                    assert!(octree.update(*id, &moved));
                } else {
                    assert!(tree.remove(*proxy) && octree.remove(*id));
                    assert!(!tree.remove(*proxy) && !octree.remove(*id));
                    live[slot] = None;
                }
            }
        }
        if step % 40 == 0 {
            let area = Aabb::around(point(&mut random, WORLD), Vec3::splat(10.0));
            let exact = |item: &u32| {
                live[*item as usize]
                    .as_ref()
                    .is_some_and(|entry| entry.0.overlaps(&area))
            };
            let wanted: Vec<u32> = (0..live.len() as u32).filter(exact).collect();
            let mut found = collect(|visit| tree.query(&area, visit));
            found.retain(exact);
            assert_eq!(found, wanted);
            assert_eq!(collect(|visit| octree.query(&area, visit)), wanted);
        }
    }
    let count = live.iter().flatten().count();
    assert_eq!((tree.len(), octree.len()), (count, count));
}

#[test]
fn point_structures_match_brute_force() {
    let mut random = Random::new(4);
    for count in [0, 1, 3, 2000] {
        let points: Vec<_> = (0..count).map(|_| point(&mut random, WORLD)).collect();
        let tree = KdTree::build(&points);
        let mut hash = SpatialHash::new(3.0);
        hash.rebuild(&points);
        let mut many = Vec::new();
        for _ in 0..200 {
            let center = point(&mut random, WORLD * 1.2);
            let radius = random.range(0.5, 14.0);
            let wanted: Vec<u32> = (0..count as u32)
                .filter(|index| points[*index as usize].distance_squared(center) <= radius * radius)
                .collect();
            assert_eq!(collect(|visit| tree.query_radius(center, radius, visit)), wanted);
            assert_eq!(collect(|visit| hash.query_radius(center, radius, visit)), wanted);
            let area = Aabb::around(center, Vec3::splat(radius));
            let inside: Vec<u32> = (0..count as u32)
                .filter(|index| area.contains_point(points[*index as usize]))
                .collect();
            assert_eq!(collect(|visit| hash.query(&area, visit)), inside);
            let mut distances: Vec<f32> = points
                .iter()
                .map(|point| point.distance_squared(center))
                .collect();
            distances.sort_unstable_by(f32::total_cmp);
            distances.retain(|distance| *distance <= radius * radius);
            let nearest = tree.nearest(center, radius).map(|hit| hit.distance_squared);
            assert_eq!(nearest, distances.first().copied());
            tree.nearest_many(center, radius, 6, &mut many);
            distances.truncate(6);
            assert_eq!(
                many.iter().map(|hit| hit.distance_squared).collect::<Vec<_>>(),
                distances
            );
        }
    }
}

#[test]
fn sweep_reports_each_pair_once_and_refit_follows_motion() {
    let mut random = Random::new(5);
    let mut items = boxes(&mut random, 400);
    let mut bvh = Bvh::build(&items);
    let mut sweep = SweepAndPrune::default();
    for _ in 0..5 {
        for item in &mut items {
            let shift = point(&mut random, 3.0);
            *item = Aabb::new(item.min + shift, item.max + shift);
        }
        let mut found = Vec::new();
        sweep.pairs(&items, |a, b| found.push((a, b)));
        found.sort_unstable();
        let wanted: Vec<_> = (0..items.len())
            .flat_map(|a| (a + 1..items.len()).map(move |b| (a, b)))
            .filter(|(a, b)| items[*a].overlaps(&items[*b]))
            .map(|(a, b)| (a as u32, b as u32))
            .collect();
        assert_eq!(found, wanted);
        bvh.refit(&items);
        let area = Aabb::around(Vec3::ZERO, Vec3::splat(9.0));
        assert_eq!(
            collect(|visit| bvh.query(&area, visit)),
            expected(&items, |item| item.overlaps(&area))
        );
    }
}

#[test]
fn identical_items_do_not_break_builds() {
    let items = vec![Aabb::point(Vec3::ONE); 5000];
    let bvh = Bvh::build(&items);
    assert_eq!(collect(|visit| bvh.query(&items[0], visit)).len(), 5000);
    let tree = KdTree::build(&vec![Vec3::ONE; 5000]);
    assert_eq!(
        collect(|visit| tree.query_radius(Vec3::ONE, 0.1, visit)).len(),
        5000
    );
}

#[test]
fn a_quadtree_matches_brute_force_through_random_edits() {
    let mut random = Random::new(6);
    let rects = |random: &mut Random, count| -> Vec<Rect> {
        let flat = |bounds: Aabb| Rect::new(bounds.min.xz(), bounds.max.xz());
        boxes(random, count).into_iter().map(flat).collect()
    };
    let mut items = rects(&mut random, 800);
    let mut tree = Quadtree::new(Vec2::ZERO, 8.0, 1.0);
    let ids: Vec<_> = (0..)
        .zip(&items)
        .map(|(index, bounds)| tree.insert(index, bounds))
        .collect();
    let mut gone = vec![false; items.len()];
    for round in 0..80 {
        for (index, moved) in rects(&mut random, 10).into_iter().enumerate() {
            let place = (round * 10 + index * 7) % items.len();
            assert_eq!(tree.update(ids[place], &moved), !gone[place]);
            items[place] = moved;
        }
        assert_eq!(tree.remove(ids[round * 3]), !gone[round * 3]);
        gone[round * 3] = true;
        let wanted = |accept: &dyn Fn(&Rect) -> bool| -> Vec<u32> {
            (0..items.len())
                .filter(|index| !gone[*index] && accept(&items[*index]))
                .map(|index| index as u32)
                .collect()
        };
        let center = point(&mut random, WORLD).xz();
        let radius = random.range(0.1, 15.0);
        let area = Rect::around(center, Vec2::splat(radius));
        assert_eq!(
            collect(|visit| tree.query(&area, visit)),
            wanted(&|item| item.overlaps(&area))
        );
        assert_eq!(
            collect(|visit| tree.query_radius(center, radius, visit)),
            wanted(&|item| item.distance_squared(center) <= radius * radius)
        );
        let end = point(&mut random, WORLD).xz();
        assert_eq!(
            collect(|visit| tree.query_segment(center, end, visit)),
            wanted(&|item| item.is_crossed(center, end))
        );
        let sampled =
            |item: &Rect| (0..=4000).any(|step| item.contains_point(center.lerp(end, step as f32 / 4000.0)));
        for (index, item) in items.iter().enumerate() {
            assert!(!sampled(item) || item.is_crossed(center, end), "{index}");
        }
    }
    assert_eq!(tree.len(), gone.iter().filter(|gone| !**gone).count());
}
