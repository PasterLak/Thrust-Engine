use thrust_core::{Error, Result};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Cursor, CursorIcon, CustomCursor, CustomCursorSource};

pub struct CursorImage {
    pub pixels: Vec<u8>,
    pub size: [u16; 2],
    pub hotspot: [u16; 2],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CursorId(usize);

enum Entry {
    Waiting(CustomCursorSource),
    Ready(CustomCursor),
}

#[derive(Default)]
pub(crate) struct Cursors {
    entries: Vec<Option<Entry>>,
    wanted: Option<CursorId>,
    shown: Option<CursorId>,
    shape: CursorIcon,
    dressed: CursorIcon,
    pub confined: bool,
}

impl Cursors {
    pub fn add(&mut self, image: CursorImage) -> Result<CursorId> {
        let ([width, height], [x, y]) = (image.size, image.hotspot);
        let source = CustomCursor::from_rgba(image.pixels, width, height, x, y)
            .map_err(Error::wrap("platform.cursor", "cursor image"))?;
        self.entries.push(Some(Entry::Waiting(source)));
        Ok(CursorId(self.entries.len() - 1))
    }

    pub fn show(&mut self, cursor: Option<CursorId>) {
        self.wanted = cursor.filter(|id| id.0 < self.entries.len());
    }

    pub fn shape(&mut self, name: &str) {
        self.shape = name.parse().unwrap_or_default();
    }

    pub fn confine(&mut self, confine: bool) -> bool {
        std::mem::replace(&mut self.confined, confine) != confine
    }

    pub fn change(&mut self, target: &ActiveEventLoop) -> Option<Cursor> {
        if self.wanted == self.shown && (self.wanted.is_some() || self.shape == self.dressed) {
            return None;
        }
        (self.shown, self.dressed) = (self.wanted, self.shape);
        let Some(CursorId(index)) = self.wanted else {
            return Some(self.shape.into());
        };
        let ready = match self.entries[index].take()? {
            Entry::Waiting(source) => target.create_custom_cursor(source),
            Entry::Ready(cursor) => cursor,
        };
        self.entries[index] = Some(Entry::Ready(ready.clone()));
        Some(ready.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_is_known_by_its_name() {
        let mut cursors = Cursors::default();
        cursors.shape("ew-resize");
        assert_eq!(cursors.shape, CursorIcon::EwResize);
        cursors.shape("no such shape");
        assert_eq!(cursors.shape, CursorIcon::Default);
    }

    #[test]
    fn a_cursor_needs_matching_pixels_and_only_known_ones_are_wanted() {
        let image = |bytes| CursorImage {
            pixels: vec![255; bytes],
            size: [4, 4],
            hotspot: [2, 2],
        };
        let mut cursors = Cursors::default();
        assert!(cursors.add(image(60)).is_err());
        let known = cursors.add(image(64)).unwrap();
        cursors.show(Some(CursorId(7)));
        assert_eq!(cursors.wanted, None);
        cursors.show(Some(known));
        assert_eq!(cursors.wanted, Some(known));
        assert!(cursors.confine(true) && !cursors.confine(true));
    }
}
