use crate::{Input, Window};
use std::time::Duration;
use thrust_core::{Error, Result};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::HtmlCanvasElement;
use winit::platform::web::{WindowAttributesExtWebSys, WindowExtWebSys};
use winit::window::WindowAttributes;

const CANVAS: &str = "thrust";

fn failed(what: &'static str) -> impl FnOnce(JsValue) -> Error {
    move |value| Error::new("platform.web", format!("{what}: {value:?}"))
}

fn document() -> Option<web_sys::Document> {
    web_sys::window()?.document()
}

pub(crate) fn since_page_start() -> Duration {
    let clock = web_sys::window().and_then(|window| window.performance());
    clock.map_or(Duration::ZERO, |clock| {
        Duration::from_secs_f64(clock.now() / 1000.0)
    })
}

pub(crate) fn query() -> Vec<String> {
    let place = web_sys::window().and_then(|window| window.location().search().ok());
    let place = place.unwrap_or_default();
    let parts = place.trim_start_matches('?').split(['&', '=']);
    parts.filter(|part| !part.is_empty()).map(str::to_owned).collect()
}

pub(crate) async fn fetch(place: &str) -> Result<Vec<u8>> {
    let window = web_sys::window().ok_or_else(|| Error::new("platform.web", "no window"))?;
    let answer = JsFuture::from(window.fetch_with_str(place))
        .await
        .map_err(failed("fetch"))?;
    let answer: web_sys::Response = answer.unchecked_into();
    if !answer.ok() {
        let text = format!("{place}: status {}", answer.status());
        return Err(Error::new("platform.download", text));
    }
    let body = answer.array_buffer().map_err(failed("body"))?;
    let body = JsFuture::from(body).await.map_err(failed("body"))?;
    Ok(js_sys::Uint8Array::new(&body).to_vec())
}

pub(crate) fn attributes(attributes: WindowAttributes) -> WindowAttributes {
    watch_panics();
    let found = document().and_then(|document| document.get_element_by_id(CANVAS));
    let canvas = found.and_then(|element| element.dyn_into::<HtmlCanvasElement>().ok());
    let missing = canvas.is_none();
    attributes.with_canvas(canvas).with_append(missing)
}

impl Window {
    pub fn size(&self) -> [u32; 2] {
        size(self.raw())
    }
}

fn size(window: &winit::window::Window) -> [u32; 2] {
    let known: [u32; 2] = window.inner_size().into();
    if !known.contains(&0) {
        return known;
    }
    let sides = window
        .canvas()
        .map_or([0; 2], |canvas| [canvas.client_width(), canvas.client_height()]);
    sides.map(|side| (f64::from(side) * window.scale_factor()).round() as u32)
}

pub(crate) fn follow_cursor(window: &Window, input: &mut Input) {
    let locked = document().and_then(|document| document.pointer_lock_element());
    input.captured = locked.is_some();
    window.raw().set_cursor_visible(!input.captured);
}

pub(crate) fn show_outcome(title: &str, outcome: &Result<()>) {
    if let Err(error) = outcome {
        crate::show_error(title, &error.to_string());
    }
}

pub(crate) fn tell_state(state: &str, text: &str) {
    let root = document().and_then(|document| document.document_element());
    if let Some(root) = root {
        let _ = root.set_attribute("data-thrust", state);
        let _ = root.set_attribute("data-text", text);
    }
}

fn watch_panics() {
    std::panic::set_hook(Box::new(|panic| crate::show_error("Thrust", &panic.to_string())));
}
