#![allow(dead_code)]

use super::colored;
use std::sync::Arc;
use std::time::Duration;
use thrust_asset::{AssetStore, Mesh};
use thrust_core::Result;
use thrust_core::math::{Affine3A, Quat, Vec3, Vec3A, vec3};
use thrust_gpu::Gpu;
use thrust_render::{
    Environment, Instance, InstanceId, MaterialFlags, MaterialId, MeshId, Motion, Renderer, RendererConfig,
    SceneDesc, SceneMesh, View, Visibility,
};

const TILES: usize = 48;
const POSTS: usize = 60;
const MOVERS: usize = 6;
const COLORS: [[f32; 3]; 6] = [
    [0.75, 0.70, 0.62],
    [0.22, 0.24, 0.28],
    [0.70, 0.22, 0.14],
    [0.16, 0.42, 0.62],
    [0.80, 0.62, 0.16],
    [0.24, 0.48, 0.22],
];

pub fn renderer(gpu: &mut Gpu, config: &RendererConfig, store: &Arc<AssetStore>) -> Result<Renderer> {
    let renderer = Renderer::prepare(gpu, config, store, MaterialFlags::TEXTURED)?;
    while !gpu.pipelines_ready()? {
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(renderer)
}

fn block(half: Vec3) -> Mesh {
    let mut mesh = Mesh::default();
    for side in 0..6 {
        let sign = if side % 2 == 0 { 1.0 } else { -1.0 };
        let normal = Vec3::from_array(std::array::from_fn(
            |axis| {
                if axis == side / 2 { sign } else { 0.0 }
            },
        ));
        let across = if side / 2 == 1 { Vec3::X } else { Vec3::Y };
        let along = across.cross(normal);
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(a, b)| ((normal + along * a + across * b) * half).to_array());
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        mesh.quad(corners, uvs, normal.to_array());
    }
    mesh
}

pub fn scene() -> SceneDesc {
    let sizes = [
        vec3(0.5, 0.1, 0.5),
        vec3(0.5, 0.1, 0.5),
        vec3(0.18, 1.6, 0.18),
        vec3(0.5, 0.5, 0.5),
        vec3(0.7, 0.35, 0.35),
        vec3(0.25, 0.9, 0.25),
    ];
    let meshes = sizes
        .iter()
        .enumerate()
        .map(|(material, half)| SceneMesh {
            parts: vec![(MaterialId(material), block(*half))],
            flexible: false,
        })
        .collect();
    let place = |mesh, transform, motion| Instance {
        mesh,
        transform,
        visibility: Visibility::Solid,
        motion,
    };
    let mut instances: Vec<_> = (0..MOVERS)
        .map(|index| place(MeshId(3 + index % 3), mover(index, 0.0), Motion::Guided))
        .collect();
    let half = TILES as f32 * 0.5;
    instances.extend((0..TILES * TILES).map(|index| {
        let (x, z) = (index % TILES, index / TILES);
        let middle = vec3(x as f32 - half, -0.1, z as f32 - half);
        place(
            MeshId((x + z) % 2),
            Affine3A::from_translation(middle),
            Motion::Still,
        )
    }));
    instances.extend((0..POSTS).map(|index| {
        let angle = index as f32 * 2.4;
        let away = 3.0 + index as f32 * 0.32;
        let foot = vec3(angle.cos() * away, 1.6, angle.sin() * away);
        place(MeshId(2), Affine3A::from_translation(foot), Motion::Still)
    }));
    SceneDesc {
        materials: COLORS.iter().map(|color| colored(*color, 0.6)).collect(),
        meshes,
        instances,
        ..SceneDesc::default()
    }
}

fn mover(index: usize, time: f32) -> Affine3A {
    let phase = index as f32 * 1.05 + time * (0.8 + index as f32 * 0.15);
    let away = 2.0 + index as f32 * 0.9;
    let place = vec3(phase.cos() * away, 0.9, phase.sin() * away);
    Affine3A::from_rotation_translation(Quat::from_rotation_y(-phase), place)
}

pub fn move_things(renderer: &mut Renderer, time: f32, moved: Vec3) {
    for index in 0..MOVERS {
        let mut place = mover(index, time);
        place.translation -= Vec3A::from(moved);
        renderer.guide(InstanceId(index), Some(place));
    }
}

pub fn view(time: f32, delta: f32, reset: bool) -> View {
    let turn = 0.5 * time;
    let eye = vec3(turn.cos() * 8.0, 2.2, turn.sin() * 8.0);
    let ahead = vec3((time * 0.7).sin() * 2.0, 0.8, 0.0) - eye;
    View {
        eye,
        forward: ahead.normalize(),
        vertical_fov: 0.95,
        time,
        delta,
        reset,
        debug: 0,
    }
}

pub fn environment() -> Environment {
    Environment {
        hour: 10.0,
        cloud_cover: 0.15,
        rain: 0.0,
        wetness: 0.0,
        wind: 0.0,
        wind_heading: [1.0, 0.0],
        mist: 0.0,
        ..Environment::default()
    }
}
