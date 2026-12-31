use crate::asks::Sign;
use crate::ui::{Role, Ui};
use crate::{Color, Picture, PictureId, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Piece<'a> {
    Words(&'a str),
    Paint(Color),
    Back,
    Key(&'a str),
    Picture(u32),
}

fn hex(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let [_, red, green, blue] = value.to_be_bytes();
    Some([red, green, blue, 255])
}

fn tag<'a>(name: &'a str, paint: &crate::Paint) -> Option<Piece<'a>> {
    if let Some(key) = name.strip_prefix("key:") {
        return Some(Piece::Key(key));
    }
    if let Some(picture) = name.strip_prefix("pic:") {
        return picture.parse().ok().map(Piece::Picture);
    }
    let color = match name {
        "/" => return Some(Piece::Back),
        "accent" => paint.accent,
        "danger" => paint.danger,
        "faint" => paint.faint,
        _ => hex(name)?,
    };
    Some(Piece::Paint(color))
}

fn next<'a>(text: &mut &'a str, paint: &crate::Paint) -> Option<Piece<'a>> {
    let all: &'a str = text;
    if all.is_empty() {
        return None;
    }
    if let Some(rest) = all.strip_prefix('[') {
        let closed = rest.split_once(']');
        if let Some((piece, rest)) = closed.and_then(|(name, rest)| Some((tag(name, paint)?, rest))) {
            *text = rest;
            return Some(piece);
        }
    }
    if let Some(rest) = all.strip_prefix(['\n', ' ']) {
        *text = rest;
        return Some(Piece::Words(&all[..1]));
    }
    let start = all.chars().next().map_or(0, char::len_utf8);
    let end = all[start..]
        .find(['[', ' ', '\n'])
        .map_or(all.len(), |at| start + at);
    let end = end + usize::from(all[end..].starts_with(' ') && end > 0);
    *text = &all[end..];
    Some(Piece::Words(&all[..end]))
}

impl Ui<'_> {
    pub fn rich(&mut self, text: &str) {
        let (size, room, top) = (self.letters(), self.flow.width, self.flow.y);
        let step = self.look.px(self.look.letters * 1.4);
        let (left, paint) = (self.flow.left, self.look.paint);
        let mut color = self.text_color();
        let plain = color;
        let (mut x, mut y, mut rest) = (0.0, top, text);
        while let Some(piece) = next(&mut rest, &paint) {
            let mut wide = match piece {
                Piece::Words("\n") => {
                    (x, y) = (0.0, y + step);
                    continue;
                }
                Piece::Paint(new) => {
                    color = new;
                    continue;
                }
                Piece::Back => {
                    color = plain;
                    continue;
                }
                Piece::Words(words) => self.text_width(words.trim_end(), size),
                Piece::Key(name) => self.sign_width(Sign::Key(name), step),
                Piece::Picture(_) => step,
            };
            if x > 0.0 && x + wide > room + 0.5 {
                (x, y) = (0.0, y + step);
            }
            wide = wide.min(room);
            let place: Rect = [left + x, y, wide.ceil(), step];
            match piece {
                Piece::Words(words) => {
                    self.write(words.trim_end(), place, 0.0, size, color);
                    let after = words.len() - words.trim_end().len();
                    x += wide + self.text_width("n", size) * 0.55 * after as f32;
                }
                Piece::Key(name) => {
                    self.draw_sign(Sign::Key(name), place);
                    x += wide;
                }
                Piece::Picture(id) => {
                    self.draw(&Picture::new(PictureId(id), [place[0], y, step, step]));
                    x += wide;
                }
                _ => {}
            }
        }
        let tall = y + step - top;
        self.note(Role::Text, text, [left, top, room, tall], false, size);
        self.rests_at([left, top, room, tall]);
        self.flow.y = top + tall + self.look.px(self.look.gap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_read_and_wrong_ones_stay_text() {
        let paint = crate::Paint::default();
        let mut text = "Press [key:E] or [#ff0000]run[/] [no] a[";
        let mut found = Vec::new();
        while let Some(piece) = next(&mut text, &paint) {
            found.push(piece);
        }
        let words = Piece::Words;
        let wanted = [
            words("Press "),
            Piece::Key("E"),
            words(" "),
            words("or "),
            Piece::Paint([255, 0, 0, 255]),
            words("run"),
            Piece::Back,
            words(" "),
            words("[no] "),
            words("a"),
            words("["),
        ];
        assert_eq!(found, wanted);
    }
}
