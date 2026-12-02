//! How wide a line of text is when it is set in a typeface file at a weight and
//! a size, and words broken into lines between margins by such a measure.
//!
//! A game that must know where its lines end, to size a card to its words or to
//! place what follows them, breaks its text here and draws each line as it was
//! broken, so that the lines on the screen are the lines it counted. A renderer
//! that breaks text itself measures it its own way, so its breaks need not be
//! these.
//!
//! [`broken`] breaks lines at spaces. A game that also breaks a compound after its
//! hyphen, or that measures a line by what comes before it, splits its text into
//! [`pieces`], fills them into lines with [`filled`] and writes each line with
//! [`line`](fn@line).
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

use std::ops::Range;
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
    fit_lines(
        word_spans(words),
        |span, n| width(&words[span]) <= between(n),
        |span| words[span].to_owned(),
    )
}

/// A piece of text that no line breaks inside, with the spaces before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece<'a> {
    /// Its letters: a word, or the part of a compound up to and with its hyphen.
    pub text: &'a str,
    /// The spaces between it and the piece before it: none after a compound's
    /// hyphen. The first piece of a text counts the spaces the text starts with.
    pub spaces: usize,
}

/// The pieces of `words` that a line may end between: at a space, as [`broken`]
/// splits words, and after a hyphen-minus that joins a letter or a digit to a letter
/// inside a word, where Unicode's line breaking (UAX #14) lets a compound break
/// ("well-" | "known"). No piece ends at a hyphen that starts a word, ends one or
/// comes before a digit, such as the sign of "-24" or the range "16-20", nor at any
/// other dash. A no-break space (U+00A0) is no space here, so the words it joins are
/// one piece. Text of no words gives no pieces.
#[must_use]
pub fn pieces(words: &str) -> Vec<Piece<'_>> {
    let mut previous_end = 0;
    word_spans(words)
        .flat_map(|span| {
            let spaces = span.start - previous_end;
            previous_end = span.end;
            compound(&words[span])
                .into_iter()
                .enumerate()
                .map(move |(i, part)| Piece {
                    text: part,
                    spaces: if i == 0 { spaces } else { 0 },
                })
        })
        .collect()
}

/// `pieces` on one line: each after the first behind its spaces.
#[must_use]
pub fn line(pieces: &[Piece<'_>]) -> String {
    let mut line = String::new();
    for (i, piece) in pieces.iter().enumerate() {
        if i > 0 {
            line.push_str(&" ".repeat(piece.spaces));
        }
        line.push_str(piece.text);
    }
    line
}

/// `count` things that no line breaks inside, numbered 0 to `count - 1` in the order
/// they are written, filled into lines as [`broken`] fills words. They are the
/// [`pieces`] of a text, or runs of its pieces that a game holds together, such as a
/// citation, so `count` is how many of those there are. Line `n` (counted from 0) is
/// the range of their numbers it holds: as many as fit within `between(n)` by
/// `width`, and one wider than its line by itself on a line of its own. A `count` of
/// 0 gives no lines.
///
/// `width` is given the range of numbers a line would hold rather than its letters,
/// so a game can measure a line by what comes before it as well as by what it holds,
/// such as a name it writes out only where the name is first mentioned. It is asked
/// only of ranges of two or more.
pub fn filled(
    count: usize,
    between: impl Fn(usize) -> f32,
    width: impl Fn(Range<usize>) -> f32,
) -> Vec<Range<usize>> {
    fit_lines(
        (0..count).map(|i| i..i + 1),
        // Only a greater width breaks a range. An unordered comparison keeps it.
        |span, n| width(span).partial_cmp(&between(n)) != Some(std::cmp::Ordering::Greater),
        |span| span,
    )
}

// A unit is a byte range in the text, or the index range of a caller's unit.
fn fit_lines<Line>(
    mut units: impl Iterator<Item = Range<usize>>,
    fits: impl Fn(Range<usize>, usize) -> bool,
    finish: impl Fn(Range<usize>) -> Line,
) -> Vec<Line> {
    let mut lines = Vec::new();
    let Some(mut line) = units.next() else {
        return lines;
    };
    for unit in units {
        if fits(line.start..unit.end, lines.len()) {
            line.end = unit.end;
        } else {
            lines.push(finish(line));
            line = unit;
        }
    }
    lines.push(finish(line));
    lines
}

/// Byte ranges of the words, leaving the ASCII spaces between them in the input.
fn word_spans(words: &str) -> impl Iterator<Item = Range<usize>> {
    let mut offset = 0;
    words.split(' ').filter_map(move |word| {
        let start = offset;
        let end = start + word.len();
        offset = end + 1;
        (!word.is_empty()).then_some(start..end)
    })
}

/// `word` in the parts a line may break between: after each hyphen-minus that joins
/// a letter or a digit to a letter.
fn compound(word: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut previous: Option<char> = None;
    let mut letters = word.char_indices().peekable();
    while let Some((i, letter)) = letters.next() {
        let next = letters.peek().map(|&(_, next)| next);
        if letter == '-'
            && previous.is_some_and(char::is_alphanumeric)
            && next.is_some_and(char::is_alphabetic)
        {
            parts.push(&word[start..=i]);
            start = i + 1;
        }
        previous = Some(letter);
    }
    parts.push(&word[start..]);
    parts
}
