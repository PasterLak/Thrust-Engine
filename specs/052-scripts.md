# 052 Scripts

## Goal
Interfaces and games in any language: Arabic letters join, Hindi ones stack and change places, Hebrew runs from the right, and a line may mix them with others.

## Interface
Games call nothing new. `Sheet`, `Canvas` and `Painter` take the same strings as before and set joined scripts by themselves. `add_font` of each adds fonts, and a letter that the chosen font lacks is drawn from the first one that has it.

`thrust-text` can be used alone:
- `next_line(text, room, width)` tells where a line ends and the next one starts. The program measures the parts. Lines break after spaces and hyphens inside words, and between Chinese, Japanese and Korean letters but not before closing marks. A longer word is split, a joined one sticks out.
- `cut(text, room, width)` finds the longest beginning that fits, and `Align` names the side of a line.
- `Setter::directed` sets a line in the direction of its paragraph, which `reads_from_right` tells by the first letter with a direction.
- `is_hidden(letter)` is true for control characters, soft hyphens and marks without width. All text calls draw nothing for them. A tab is as wide as four spaces.
- `is_simple(text)` tells whether letters can stand one after another, as in Latin, Cyrillic, Greek, Chinese, Japanese and Korean. Such text does not touch the shaper and costs what it did before.
- `Setter::line(font, text)` sets one line and returns a `Line`: its signs, width and whether it reads from the right. `Setter::sign(index)` gives a `Sign`: font, glyph, place and advance in parts of the em, and the byte of the text that it comes from, for cursors and selections.

## Design
- A line is cut into runs of one direction by the Unicode rules (`unicode-bidi`), then into pieces of one script and one font. Marks and spaces stay with the letters before them.
- `harfrust` shapes each piece and knows the letters around it, so words join over a change of font.
- Of each font only the tables for shaping are kept, 50 to 290 KB for system fonts of 0.4 to 1.5 MB. The sheet and the painter do that at the first joined text, the canvas at once.
- Set lines are kept, so text that stays costs 0.04 us a line and no allocation. A new line costs about 15 us.
- A line that cannot be set is drawn letter by letter.
- `Painter::text` cuts long lines at their reading end: the ellipsis of an Arabic line stands on the left.

## Limits
- 1024 lines or 32 768 signs are kept, then the store is emptied. A line has at most 16 KB of text.
- Text is written from the left end of the line. To align it to the right, use `width` or `Sheet::paragraph`.
- `Canvas` does not wrap lines. Thai and other scripts without spaces do not wrap. No vertical text, no coloured emoji. Variable fonts stand at their first form.
- Ligatures and pair distances of Latin fonts from `GSUB` and `GPOS` are used only in lines with joined scripts.
- The vector text of `thrust-gl-kit` does not set joined scripts.

## Acceptance
- Nine Arabic and Hindi texts give the glyphs and places of HarfBuzz 15.0 (`tests/fonts/reference.tsv`). The fonts are small parts of Noto Naskh Arabic and Noto Sans Devanagari under the Open Font License.
- Example `sheet`: both scripts in one line match a canvas, without an allocation per frame.
- `Painter` on OpenGL keeps the limit of a cut line. Metal shares that code and was not run.
