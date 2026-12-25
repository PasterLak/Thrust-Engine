#[path = "support/chimes.rs"]
mod chimes;
#[path = "support/scene.rs"]
#[allow(dead_code)]
mod scene;
#[path = "support/walk.rs"]
mod walk;

thrust_platform::android_entry!(walk::play);
