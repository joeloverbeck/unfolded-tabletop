//! Normalizing externally authored text into printable ASCII for Bevy's
//! built-in default typeface.
//!
//! Extracted from Arkham Unfolded's `src/tabletop_support.rs` (`drawable_text`)
//! at `bea3f376cb328be8fb31f0cfd22d0775a990ccdc`.
//!
//! Bevy's built-in `FiraMono-subset.ttf` draws printable ASCII, so text that a
//! game's interface did not author—such as messages from an agent player,
//! manager names, or typed drafts—can hold typographic punctuation or other
//! Unicode characters that render as missing-glyph boxes. [`ascii`] maps common
//! typographic punctuation and symbols to plain ASCII forms, drops invisible
//! joiners and carriage returns, folds other Unicode whitespace to a space, and
//! replaces any remaining character outside printable ASCII with `?`.
//!
//! Game-specific spellings (such as Arkham's `§` or `·` separators, or Baseball
//! Highlights' `·` separator), preserving the raw UTF-8 text in saved logs and
//! drafts, and checking displayed text against the game's actual font asset
//! stay in each consumer's adapter. No test here inspects a typeface file's
//! character map; tests hold only the mapping rules and that every output
//! character is printable ASCII (`' '..='~'`) or `'\n'`.

/// Normalizes `value` into printable ASCII (`' '..='~'`) and newlines (`'\n'`).
///
/// Typographic quotes, apostrophes, dashes, ellipses, multiplication signs,
/// bullets, and common arrows become plain ASCII; invisible joiners, BOMs, and
/// `\r` are dropped; other Unicode whitespace becomes `' '`; any remaining
/// character becomes `'?'`.
#[must_use]
pub fn ascii(value: &str) -> String {
    let normalized = value
        .replace(" — ", " - ")
        .replace("— ", " - ")
        .replace(" —", " - ")
        .replace('—', " - ")
        .replace('…', "...")
        .replace('×', "x");
    let mut out = String::with_capacity(normalized.len());
    for ch in normalized.chars() {
        match ch {
            ' '..='~' | '\n' => out.push(ch),
            '\r' => {}
            '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' => out.push('\''),
            '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' | '«' | '»' => {
                out.push('"')
            }
            '−' | '\u{2010}'..='\u{2015}' => out.push('-'),
            '•' => out.push('*'),
            '→' | '▸' => out.push('>'),
            '←' => out.push('<'),
            '▾' => out.push('v'),
            '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}' => {}
            other if other.is_whitespace() => out.push(' '),
            _ => out.push('?'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::ascii;

    #[test]
    fn printable_ascii_and_newlines_pass_through_while_cr_is_dropped() {
        let printable: String = (' '..='~').collect();
        assert_eq!(ascii(&printable), printable);
        assert_eq!(ascii("Line 1\r\nLine 2\n"), "Line 1\nLine 2\n");
    }

    #[test]
    fn typographic_punctuation_symbols_whitespace_and_unknown_glyphs_normalize_to_ascii() {
        assert_eq!(
            ascii(
                "Thanks, Skip. That swing could\u{2019}ve turned our 2\u{2013}0 lead into a 3\u{2013}2 hole."
            ),
            "Thanks, Skip. That swing could've turned our 2-0 lead into a 3-2 hole."
        );
        assert_eq!(
            ascii(
                "\u{201C}Don\u{2019}t go \u{2014} it\u{2019}s cold\u{2026}\u{201D} na\u{00EF}ve \u{2713}"
            ),
            "\"Don't go - it's cold...\" na?ve ?"
        );
        assert_eq!(
            ascii(
                "a\u{2014}b \u{2018}c\u{2019} \u{00AB}d\u{00BB} 2\u{00D7}3 \u{2022} \u{2192}\u{25B8}\u{2190}\u{25BE} \u{200B}ok\u{00A0}\u{26BE}"
            ),
            "a - b 'c' \"d\" 2x3 * >><v ok ?"
        );
    }

    #[test]
    fn output_contains_only_printable_ascii_and_newlines() {
        let sample = "a\u{2014}b \u{2014} c\u{2013}d\u{2212}e\u{2019}\u{201C}\u{201D}\u{2026}\u{200D}\u{FEFF}\u{00A0}\t\r\n\u{00E9}\u{26BE}\u{0007}";
        let out = ascii(sample);
        assert!(
            out.chars().all(|ch| matches!(ch, ' '..='~' | '\n')),
            "non-printable output: {out:?}"
        );
    }
}
