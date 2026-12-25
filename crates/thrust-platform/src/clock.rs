use std::time::Duration;

#[cfg(not(target_family = "wasm"))]
pub use std::time::Instant;
#[cfg(target_family = "wasm")]
pub use web_time::Instant;

#[cfg(target_family = "wasm")]
pub fn uptime() -> Duration {
    crate::web::since_page_start()
}

#[cfg(not(target_family = "wasm"))]
pub fn uptime() -> Duration {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed()
}
