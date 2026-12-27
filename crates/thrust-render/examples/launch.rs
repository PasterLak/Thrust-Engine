use std::path::PathBuf;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of, pod_collect_to_vec};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferKind, Dispatch, Gpu, GpuConfig, Groups};
use thrust_shader::{Compiler, Stage};

const SIZE: [u32; 2] = [37, 21];
const ADDED: u32 = 5;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Push {
    cells: u64,
    width: u32,
    rest: u32,
}

fn main() -> Result<()> {
    let config = GpuConfig { validation: true };
    let mut gpu = Gpu::with_launches(config, None::<&thrust_platform::Window>)?;
    println!("{}, launches: {:?}", gpu.caps().name, gpu.caps().launches);
    if gpu.caps().launches.is_none() {
        println!("no ray tracing pipelines here, nothing to test");
        return Ok(());
    }
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let compiler = Compiler::new(&folder.join("../.."), &folder.join("shaders"))?;
    let code = compiler.compile("launch_probe", Stage::Launch)?;
    let pipeline = gpu.create_launch_pipeline(&code, &[ADDED])?;
    let count = (SIZE[0] * SIZE[1]) as usize;
    let cells = gpu.create_buffer(count as u64 * 4, BufferKind::Readback)?;
    let push = Push {
        cells: gpu.address(cells)?,
        width: SIZE[0],
        rest: 0,
    };
    let mut commands = gpu.begin_frame()?;
    commands.dispatch(&Dispatch {
        name: "launch",
        pipeline,
        push: bytes_of(&push),
        groups: Groups::Rays(SIZE),
    })?;
    commands.settle();
    commands.submit()?;
    gpu.wait_idle()?;
    let found: Vec<u32> = pod_collect_to_vec(&gpu.read(cells, count * 4)?);
    let wanted = (0..count as u32).map(|index| index / SIZE[0] * 1000 + index % SIZE[0] + ADDED);
    if !found.into_iter().eq(wanted) {
        return Err(Error::new("launch.cells", "the launch wrote something else"));
    }
    let messages = gpu.validation_messages();
    println!("every ray wrote its place, validation messages: {messages}");
    if messages > 0 {
        return Err(Error::new("launch.validation", "the validation layer complained"));
    }
    Ok(())
}
