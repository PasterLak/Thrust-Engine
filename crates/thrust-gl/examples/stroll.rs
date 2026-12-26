#[path = "support/chimes.rs"]
mod chimes;
#[path = "support/scene.rs"]
#[allow(dead_code)]
mod scene;
#[path = "support/walk.rs"]
mod walk;

fn main() -> thrust_core::Result<()> {
    walk::play()
}
