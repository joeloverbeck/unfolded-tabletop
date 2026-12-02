//! Lines broken by a width counted by hand, and widths read from Lato Regular,
//! held to what follows from the file whatever it says.

use std::{cell::RefCell, ops::Range};
use unfolded_lettering::{Setting, broken, filled, line, pieces};

/// Lato Regular 2.015, as Cuba Libre Unfolded ships it (OFL; `fonts/FONT-NOTICE.txt`).
const LATO: &[u8] = include_bytes!("fonts/Lato-Regular.ttf");

fn lato(size: f32) -> Setting<'static> {
    Setting {
        file: LATO,
        weight: 400,
        size,
    }
}

/// A width a reader can count: one unit a character.
fn characters(line: &str) -> f32 {
    line.chars().count() as f32
}

#[test]
fn as_many_words_as_fit_go_on_each_line() {
    // "the cat" is 7 characters and fits 7; "the cat sat" is 11 and does not.
    assert_eq!(
        broken("the cat sat on the mat", |_| 7., characters),
        ["the cat", "sat on", "the mat"]
    );
    // A line exactly as wide as its margins allow fits.
    assert_eq!(broken("ab cd", |_| 5., characters), ["ab cd"]);
    assert_eq!(broken("ab cd", |_| 4., characters), ["ab", "cd"]);
}

#[test]
fn a_word_wider_than_its_line_stands_on_a_line_of_its_own() {
    assert_eq!(
        broken("a extraordinary b", |_| 5., characters),
        ["a", "extraordinary", "b"]
    );
}

#[test]
fn each_line_is_as_wide_as_its_own_margins_allow() {
    // The first line holds 3 characters, every later one 10.
    let between = |n: usize| if n == 0 { 3. } else { 10. };
    assert_eq!(
        broken("ab cd ef gh", between, characters),
        ["ab", "cd ef gh"]
    );
}

#[test]
fn a_no_break_space_holds_two_words_together() {
    assert_eq!(
        broken("ab\u{a0}cd ef", |_| 5., characters),
        ["ab\u{a0}cd", "ef"]
    );
    assert_eq!(broken("ab\u{a0}cd", |_| 2., characters), ["ab\u{a0}cd"]);
}

#[test]
fn spaces_between_words_on_a_line_are_kept_and_dropped_where_it_breaks() {
    let count = "4 Guerrillas here  ·  Tied with Matanzas";
    assert_eq!(broken(count, |_| 100., characters), [count]);
    // "here  ·" is 7 characters with its two spaces and fits 7; "here  ·  Tied"
    // is 13 and does not, so the two spaces before "Tied" go at the break.
    assert_eq!(
        broken("here  ·  Tied", |_| 7., characters),
        ["here  ·", "Tied"]
    );
    assert_eq!(broken("  ab  cd  ", |_| 100., characters), ["ab  cd"]);
}

#[test]
fn broken_measures_the_words_then_asks_for_their_line_margin() {
    let calls = RefCell::new(Vec::new());
    let lines = broken(
        "  ré-uni  x  y z ",
        |n| {
            calls.borrow_mut().push(format!("margin {n}"));
            4.
        },
        |candidate| {
            calls.borrow_mut().push(candidate.to_owned());
            characters(candidate)
        },
    );
    assert_eq!(lines, ["ré-uni", "x  y", "z"]);
    assert_eq!(
        calls.into_inner(),
        [
            "ré-uni  x",
            "margin 0",
            "x  y",
            "margin 1",
            "x  y z",
            "margin 1"
        ]
    );
}

#[test]
fn filled_measures_the_range_then_asks_for_its_line_margin() {
    let calls = RefCell::new(Vec::new());
    let lines = filled(
        4,
        |n| {
            calls.borrow_mut().push(format!("margin {n}"));
            2.
        },
        |range| {
            calls.borrow_mut().push(format!("{range:?}"));
            range.len() as f32
        },
    );
    assert_eq!(lines, [0..2, 2..4]);
    assert_eq!(
        calls.into_inner(),
        ["0..2", "margin 0", "0..3", "margin 0", "2..4", "margin 1"]
    );
}

#[test]
fn an_unordered_width_or_margin_breaks_words_and_keeps_a_range() {
    for (width, margin) in [(f32::NAN, 1.), (1., f32::NAN)] {
        assert_eq!(broken("a b", |_| margin, |_| width), ["a", "b"]);
        let ranges = filled(2, |_| margin, |_| width);
        assert_eq!(ranges.len(), 1);
        assert_eq!(ranges[0], 0..2);
    }
}

#[test]
fn broken_measures_slices_of_the_input() {
    let text = "  café  au lait";
    let lines = broken(
        text,
        |_| 7.,
        |candidate| {
            assert!(text.substr_range(candidate).is_some(), "{candidate:?}");
            characters(candidate)
        },
    );
    assert_eq!(lines, ["café", "au lait"]);
}

#[test]
fn text_of_no_words_gives_no_lines() {
    assert!(broken("", |_| 10., characters).is_empty());
    assert!(broken("   ", |_| 10., characters).is_empty());
}

/// `pieces` as (text, spaces) pairs, to compare with a list written by hand.
fn split(words: &str) -> Vec<(&str, usize)> {
    pieces(words)
        .into_iter()
        .map(|piece| (piece.text, piece.spaces))
        .collect()
}

#[test]
fn a_compound_is_in_pieces_after_each_hyphen_between_letters() {
    assert_eq!(
        split("the well-known cat"),
        [("the", 0), ("well-", 1), ("known", 0), ("cat", 1)]
    );
    assert_eq!(split("a-b-c"), [("a-", 0), ("b-", 0), ("c", 0)]);
    // A digit before the hyphen joins too.
    assert_eq!(split("3-way"), [("3-", 0), ("way", 0)]);
    // A run of spaces is counted, and the spaces after the last word dropped.
    assert_eq!(split("Two  ends  "), [("Two", 0), ("ends", 2)]);
    assert_eq!(split("  ab"), [("ab", 2)]);
    assert!(split("").is_empty());
    assert!(split("   ").is_empty());
}

/// A sign, a range, a hyphen at either end of a word or beside another, and other
/// dashes are no place to break inside a word.
#[test]
fn no_piece_ends_at_a_sign_a_range_an_end_or_another_dash() {
    for whole in [
        "-24", "16-20", "x-1", "well-", "-", "--", "a--b", "a—b", "a–b", "a‐b",
    ] {
        assert_eq!(split(whole), [(whole, 0)]);
    }
    // A hyphen that starts a word, before a letter, stays with the letters after
    // it; a later hyphen in the same word between letters still breaks.
    assert_eq!(split("-abc"), [("-abc", 0)]);
    assert_eq!(split("x -abc"), [("x", 0), ("-abc", 1)]);
    assert_eq!(split("-abc-def"), [("-abc-", 0), ("def", 0)]);
}

#[test]
fn a_no_break_space_holds_two_words_in_one_piece() {
    assert_eq!(split("ab\u{a0}cd ef"), [("ab\u{a0}cd", 0), ("ef", 1)]);
    // A compound after it still breaks.
    assert_eq!(split("ab\u{a0}cd-ef"), [("ab\u{a0}cd-", 0), ("ef", 0)]);
}

#[test]
fn a_line_of_pieces_keeps_the_spaces_between_them() {
    let all = pieces("  here  ·  well-known");
    assert_eq!(line(&all), "here  ·  well-known");
    assert_eq!(line(&all[1..3]), "·  well-");
    assert_eq!(line(&[]), "");
}

#[test]
fn pieces_fill_each_line_as_far_as_they_fit() {
    let words = pieces("the well-known cat");
    let width = |span: Range<usize>| characters(&line(&words[span]));
    let lines = |room: f32| -> Vec<String> {
        (filled(words.len(), |_| room, width).into_iter())
            .map(|span| line(&words[span]))
            .collect()
    };
    // "the well-known" is 14 characters and fits 14 exactly.
    assert_eq!(lines(14.), ["the well-known", "cat"]);
    // "the well-" is 9 and fits 13; "the well-known" does not, so the line ends
    // after the hyphen, with no space before "known".
    assert_eq!(lines(13.), ["the well-", "known cat"]);
    assert_eq!(lines(8.), ["the", "well-", "known", "cat"]);
    // A piece wider than its line stands alone.
    assert_eq!(filled(words.len(), |_| 0., width), [0..1, 1..2, 2..3, 3..4]);
    assert!(filled(0, |_| 10., |_| 0.).is_empty());
    let one = filled(1, |_| 0., |_| 99.);
    assert_eq!((one.len(), one[0].clone()), (1, 0..1));
}

#[test]
fn a_no_break_space_holds_two_words_on_one_line() {
    let words = pieces("ab\u{a0}cd ef");
    let width = |span: Range<usize>| characters(&line(&words[span]));
    assert_eq!(filled(words.len(), |_| 2., width), [0..1, 1..2]);
}

/// A line can be measured by what comes before it: here the text's first piece is
/// four characters wider at the start of a line, as a game may write a name out only
/// where it is first mentioned.
#[test]
fn a_line_is_measured_by_the_pieces_it_would_hold() {
    let words = pieces("Cuba Cuba Cuba");
    let width = |span: Range<usize>| {
        assert!(span.len() >= 2, "{span:?}");
        let named = if span.start == 0 { 4. } else { 0. };
        characters(&line(&words[span])) + named
    };
    // "Cuba Cuba" is 9 characters: 13 from the start, so the first line holds one
    // piece; 9 after it, so the second holds two.
    assert_eq!(filled(words.len(), |_| 9., width), [0..1, 1..3]);
    // Each line's own margins still count.
    let between = |n: usize| if n == 0 { 13. } else { 4. };
    assert_eq!(filled(words.len(), between, width), [0..2, 2..3]);
}

#[test]
fn words_are_as_wide_as_their_parts() {
    let set = lato(17.);
    let whole = set.width("Government keeps Control.");
    let parts = set.width("Government") + set.width(" ") + set.width("keeps Control.");
    assert!(whole > 0., "{whole}");
    assert!((whole - parts).abs() < 0.001, "{whole} {parts}");
    assert_eq!(set.width(""), 0.);
}

#[test]
fn a_size_twice_as_large_sets_words_twice_as_wide() {
    for words in ["Havana", "2 Directorio stay here."] {
        let (small, large) = (lato(17.).width(words), lato(34.).width(words));
        assert!(
            (large - 2. * small).abs() < 0.001,
            "{words}: {small} {large}"
        );
        let (small, large) = (
            lato(17.).shaped_width(words, 0.),
            lato(34.).shaped_width(words, 0.),
        );
        assert!(
            (large - 2. * small).abs() < 0.001,
            "{words}: {small} {large}"
        );
    }
}

/// "AV" is the classic kerned pair: shaped, it is set closer than its two letters'
/// advances one after the other.
#[test]
fn shaping_sets_a_kerned_pair_closer() {
    let set = lato(100.);
    let (shaped, plain) = (set.shaped_width("AV", 0.), set.width("AV"));
    assert!(shaped < plain - 1., "{shaped} {plain}");
}

#[test]
fn letter_spacing_adds_to_each_letter_or_takes_from_it() {
    let set = lato(16.);
    let plain = set.shaped_width("When", 0.);
    // Four letters, each 0.5 wider or 0.14 tighter.
    assert!((set.shaped_width("When", 0.5) - plain - 4. * 0.5).abs() < 0.001);
    assert!((plain - set.shaped_width("When", -0.14) - 4. * 0.14).abs() < 0.001);
}

#[test]
fn a_file_that_is_no_typeface_gives_no_width() {
    for file in [&LATO[..100], b"not a typeface".as_slice(), &[]] {
        let set = Setting {
            file,
            weight: 400,
            size: 17.,
        };
        assert_eq!(set.width("Havana"), 0.);
        assert_eq!(set.shaped_width("Havana", 0.), 0.);
    }
}
