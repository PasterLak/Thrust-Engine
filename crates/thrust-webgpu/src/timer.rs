use crate::raw::{Gpu, RawBuffer, Recorder, object};
use js_sys::Object;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsValue;
use wasm_bindgen::closure::Closure;

const COPIES: usize = 4;
const BYTES: u32 = 16;
const MAP_READ: u32 = 1;
const COPY_SOURCE: u32 = 4;
const COPY_TARGET: u32 = 8;
const RESOLVE: u32 = 512;
const NANOSECONDS: f64 = 1e-6;

struct Answer {
    buffer: RawBuffer,
    busy: Rc<Cell<bool>>,
    ready: Closure<dyn FnMut(JsValue)>,
}

pub(crate) struct Timer {
    set: JsValue,
    whole: RawBuffer,
    answers: Vec<Answer>,
    asked: Option<usize>,
    pub milliseconds: Rc<Cell<Option<f32>>>,
}

fn buffer(gpu: &Gpu, usage: u32) -> RawBuffer {
    gpu.create_buffer(&object([("size", BYTES.into()), ("usage", usage.into())]))
}

impl Timer {
    pub fn new(gpu: &Gpu) -> Option<Self> {
        if !gpu.features().has(&"timestamp-query".into()) {
            return None;
        }
        let milliseconds = Rc::new(Cell::new(None));
        let answers = (0..COPIES).map(|_| {
            let buffer = buffer(gpu, MAP_READ | COPY_TARGET);
            let busy = Rc::new(Cell::new(false));
            let (own, free, told) = (buffer.clone(), busy.clone(), milliseconds.clone());
            let ready = Closure::new(move |_| {
                let times = js_sys::BigUint64Array::new(&own.mapped());
                let [start, end] = [0, 1].map(|index| times.get_index(index) as f64);
                own.unmap();
                free.set(false);
                if end > start {
                    told.set(Some(((end - start) * NANOSECONDS) as f32));
                }
            });
            Answer { buffer, busy, ready }
        });
        Some(Self {
            set: gpu.create_query_set(&object([("type", "timestamp".into()), ("count", 2.into())])),
            whole: buffer(gpu, RESOLVE | COPY_SOURCE),
            answers: answers.collect(),
            asked: None,
            milliseconds,
        })
    }

    pub fn writes(&self, place: &str, index: u32) -> Object {
        object([("querySet", self.set.clone()), (place, index.into())])
    }

    pub fn resolve(&mut self, recorder: &Recorder) {
        self.asked = self.answers.iter().position(|answer| !answer.busy.get());
        if let Some(index) = self.asked {
            recorder.resolve_query_set(&self.set, 0, 2, &self.whole, 0);
            recorder.copy_buffer(&self.whole, 0, &self.answers[index].buffer, 0, BYTES);
        }
    }

    pub fn ask(&mut self) {
        if let Some(index) = self.asked.take() {
            let answer = &self.answers[index];
            answer.busy.set(true);
            let _ = answer.buffer.map_async(MAP_READ).then(&answer.ready);
        }
    }
}
