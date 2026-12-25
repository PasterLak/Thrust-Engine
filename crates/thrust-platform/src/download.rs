use std::cell::RefCell;
use std::rc::Rc;
use thrust_core::Result;

type Answer = Rc<RefCell<Option<Result<Vec<u8>>>>>;

pub struct Download(Answer);

impl Download {
    pub fn start(place: &str) -> Self {
        let answer = Answer::default();
        begin(place, answer.clone());
        Self(answer)
    }

    pub fn take(&self) -> Option<Result<Vec<u8>>> {
        self.0.borrow_mut().take()
    }
}

#[cfg(target_family = "wasm")]
fn begin(place: &str, answer: Answer) {
    let place = place.to_owned();
    wasm_bindgen_futures::spawn_local(async move {
        let bytes = crate::web::fetch(&place).await;
        *answer.borrow_mut() = Some(bytes);
    });
}

#[cfg(not(target_family = "wasm"))]
fn begin(place: &str, answer: Answer) {
    let bytes = std::fs::read(place).map_err(thrust_core::Error::wrap("platform.download", place));
    *answer.borrow_mut() = Some(bytes);
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn a_download_answers_once() {
        let download = Download::start(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"));
        assert!(download.take().unwrap().is_ok());
        assert!(download.take().is_none());
        assert!(Download::start("no such file").take().unwrap().is_err());
    }
}
