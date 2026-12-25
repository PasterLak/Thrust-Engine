use crate::{Input, Key};
use winit::event::TouchPhase;

const MOST_TOUCHES: usize = 10;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Touch {
    pub id: u64,
    pub place: [f32; 2],
    pub start: [f32; 2],
    pub moved: [f32; 2],
    pub began: bool,
    pub ended: bool,
}

impl Input {
    pub(crate) fn touch(&mut self, id: u64, phase: TouchPhase, place: [f32; 2]) {
        let known = self
            .touches
            .iter()
            .position(|touch| touch.id == id && !touch.ended);
        let index = match (known, phase) {
            (Some(index), _) => index,
            (None, TouchPhase::Started) if self.touches.len() < MOST_TOUCHES => {
                if self.touches.iter().all(|touch| touch.ended) {
                    self.pointer = Some(id);
                    self.set(Key::Click, true);
                }
                self.touches.push(Touch {
                    id,
                    place,
                    start: place,
                    moved: [0.0; 2],
                    began: true,
                    ended: false,
                });
                self.touches.len() - 1
            }
            _ => return,
        };
        let over = matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled);
        let touch = &mut self.touches[index];
        for ((moved, new), old) in touch.moved.iter_mut().zip(&place).zip(&touch.place) {
            *moved += new - old;
        }
        touch.place = place;
        touch.ended = over;
        if self.pointer == Some(id) {
            self.cursor = place;
            if over {
                self.pointer = None;
                self.set(Key::Click, false);
            }
        }
    }

    pub(crate) fn end_touches(&mut self) {
        self.touches.retain(|touch| !touch.ended);
        for touch in &mut self.touches {
            touch.began = false;
            touch.moved = [0.0; 2];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_tap_is_seen_for_one_frame() {
        let mut input = Input::default();
        input.touch(7, TouchPhase::Started, [0.2, 0.3]);
        input.touch(7, TouchPhase::Ended, [0.2, 0.3]);
        assert!(input.touches[0].began && input.touches[0].ended);
        assert!(input.pressed(Key::Click) && !input.held(Key::Click));
        assert_eq!(input.cursor, [0.2, 0.3]);
        input.end_frame();
        assert!(input.touches.is_empty() && !input.pressed(Key::Click));
    }

    #[test]
    fn only_the_first_finger_is_the_pointer() {
        let mut input = Input::default();
        input.touch(1, TouchPhase::Started, [0.25, 0.5]);
        input.end_frame();
        input.touch(2, TouchPhase::Started, [0.75, 0.5]);
        input.touch(2, TouchPhase::Moved, [0.75, 0.25]);
        input.touch(2, TouchPhase::Moved, [0.75, 0.0]);
        assert_eq!(input.touches[1].moved, [0.0, -0.5]);
        assert_eq!(input.touches[1].start, [0.75, 0.5]);
        assert_eq!(input.cursor, [0.25, 0.5]);
        input.touch(1, TouchPhase::Cancelled, [0.25, 0.5]);
        assert!(!input.held(Key::Click));
        input.end_frame();
        assert_eq!(input.touches.len(), 1);
        input.touch(2, TouchPhase::Moved, [0.5, 0.0]);
        assert_eq!(input.cursor, [0.25, 0.5]);
        input.release_all();
        assert!(input.touches.is_empty());
    }
}
