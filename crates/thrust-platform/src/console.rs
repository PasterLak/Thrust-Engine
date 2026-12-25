#[cfg(target_family = "wasm")]
pub fn log(text: &str) {
    web_sys::console::log_1(&text.into());
}

#[cfg(not(target_family = "wasm"))]
pub fn log(text: &str) {
    println!("{text}");
    crate::trail(text);
}

#[cfg(target_family = "wasm")]
pub fn arguments() -> Vec<String> {
    crate::web::query()
}

#[cfg(not(target_family = "wasm"))]
pub fn arguments() -> Vec<String> {
    let given = std::env::args().skip(1);
    given
        .map(|text| text.trim_start_matches('-').to_owned())
        .collect()
}
