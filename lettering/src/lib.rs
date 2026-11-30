//! How wide a line of text is when it is set in a typeface file at a weight and
//! a size, and words broken into lines between margins by such a measure.
//!
//! A game that must know where its lines end, to size a card to its words or to
//! place what follows them, breaks its text here and draws each line as it was
//! broken, so that the lines on the screen are the lines it counted. A renderer
//! that breaks text itself measures it its own way, so its breaks need not be
//! these.
//!
//! Which typeface, weight and size each piece of text is set in, the margins, and
//! what a game does with the lines it gets (leaving sentences off, keeping two words
//! on a last line) stay with the game.
//!
//! The widths are read from the file alone, with `swash`. The tests here hold what
//! follows from that whatever the file says: words are as wide as their parts, a
//! size twice as large sets them twice as wide, shaping sets a kerned pair closer,
//! letter spacing adds to each letter, and a file that is no typeface gives no
//! width. No test checks a width against a value measured another way. Nor do they
//! hold that the widths match the letters a renderer draws, which shapes text with
//! its own shaper, or the weight axis of a variable typeface, since the test
//! typeface has none.

use swash::{FontRef, shape::ShapeContext};

/// A typeface file set at one weight and size.
#[derive(Debug, Clone, Copy)]
pub struct Setting<'a> {
    /// The bytes of a TrueType or OpenType file; its first face is used.
    pub file: &'a [u8],
    /// The weight, on the `wght` axis of a variable typeface. A typeface without
    /// that axis is set as it is.
    pub weight: u16,
    /// The size, in the units the widths are wanted in.
    pub size: f32,
}

impl Setting<'_> {
    /// The face, or none where the file is no typeface or holds no letter, as a
    /// file cut short can while still passing for a font.
    fn face(&self) -> Option<(FontRef<'_>, f32)> {
        let font = FontRef::from_index(self.file, 0)?;
        let measures = font.metrics(&[]);
        if measures.units_per_em == 0 || measures.glyph_count == 0 {
            return None;
        }
        Some((font, f32::from(measures.units_per_em)))
    }

    /// How wide these words are on one line: the widths the file gives their
    /// letters at this weight, one after another, at this size, without kerning.
    /// A file that is no typeface gives no width.
    #[must_use]
    pub fn width(&self, words: &str) -> f32 {
        let Some((font, units_per_em)) = self.face() else {
            return 0.;
        };
        let weight = [("wght", f32::from(self.weight))];
        let at_its_weight: Vec<_> = font.variations().normalized_coords(weight).collect();
        let widths = font.glyph_metrics(&at_its_weight);
        let letters = font.charmap();
        let across: f32 = (words.chars())
            .map(|letter| widths.advance_width(letters.map(letter)))
            .sum();
        across / units_per_em * self.size
    }

    /// How wide these words are on one line when `swash` shapes them: the widths
    /// the file gives its letters, with the kerning it holds between them, at this
    /// weight and size, and `letter_spacing` after each letter. Spacing below zero sets the letters tighter. A file that is no
    /// typeface gives no width.
    #[must_use]
    pub fn shaped_width(&self, words: &str, letter_spacing: f32) -> f32 {
        let Some((font, _)) = self.face() else {
            return 0.;
        };
        let mut context = ShapeContext::new();
        let mut shaper = (context.builder(font))
            .size(self.size)
            .variations(&[("wght", f32::from(self.weight))])
            .build();
        shaper.add_str(words);
        let mut across = 0.;
        shaper.shape_with(|cluster| {
            across += cluster
                .glyphs
                .iter()
                .map(|glyph| glyph.advance)
                .sum::<f32>();
            across += letter_spacing;
        });
        across
    }
}

/// These words broken into lines, line `n` (counted from 0) no wider than
/// `between(n)` by `width`: as many words on a line as fit, and a word wider than
/// its line by itself on a line of its own.
///
/// Words are split at a space alone, so a no-break space (U+00A0) holds two words
/// together. A run of spaces between two words on one line is kept as it is; the
/// spaces where a line breaks, and before the first word and after the last, are
/// dropped. Text of no words gives no lines.
pub fn broken(
    words: &str,
    between: impl Fn(usize) -> f32,
    width: impl Fn(&str) -> f32,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    // Spaces since the last word, which join it to the next one on its line.
    let mut spaces = 0;
    for (i, word) in words.split(' ').enumerate() {
        if i > 0 {
            spaces += 1;
        }
        if word.is_empty() {
            continue;
        }
        let longer = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line}{}{word}", " ".repeat(spaces))
        };
        spaces = 0;
        if line.is_empty() || width(&longer) <= between(lines.len()) {
            line = longer;
        } else {
            lines.push(std::mem::replace(&mut line, word.to_owned()));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}
