//! Lines broken by a width counted by hand, and widths read from Lato Regular,
//! held to what follows from the file whatever it says.

use unfolded_lettering::{Setting, broken};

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
fn text_of_no_words_gives_no_lines() {
    assert!(broken("", |_| 10., characters).is_empty());
    assert!(broken("   ", |_| 10., characters).is_empty());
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

#[test]
fn shaping_sets_a_kerned_pair_closer_and_a_letter_alone_as_wide_as_it_is() {
    let set = lato(100.);
    let (shaped, plain) = (set.shaped_width("AV", 0.), set.width("AV"));
    assert!(shaped < plain - 1., "{shaped} {plain}");
    for letter in ["n", "A", "V"] {
        let (shaped, plain) = (set.shaped_width(letter, 0.), set.width(letter));
        assert!((shaped - plain).abs() < 0.001, "{letter}: {shaped} {plain}");
    }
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
