//! Tests for `entities::white_space`: what Sublime 4215 drew for each `draw_white_space`,
//! `control_character_style`, `draw_unicode_white_space` (screenshots of a portable copy on
//! this text, 2026-12-02) and `draw_unicode_bidi` (2026-12-17).

use entities::selection::Selection;
use entities::white_space::*;

/// Lines: `def f(x):`, `\tif x:`, `\t\treturn 1  `, `    else:`, `\t\treturn 2`, `a\tb  c`,
/// `  `, `end`.
const TEXT: &str = "def f(x):\n\tif x:\n\t\treturn 1  \n    else:\n\t\treturn 2\na\tb  c\n  \nend";

/// The drawn white space as (line, column) pairs.
fn drawn(options: &[&str], selections: &[Selection], spaces_style: bool) -> Vec<(usize, usize)> {
    let options = WhiteSpaceOptions::parse(options.iter().copied());
    drawn_white_space(TEXT, 0..100, selections, &options, spaces_style)
        .into_iter()
        .map(|point| entities::text::line_col(TEXT, point))
        .collect()
}

#[test]
fn by_default_only_the_selection_s_white_space_is_drawn() {
    assert!(drawn(&["selection"], &[Selection::caret(21)], false).is_empty());
    // Line 6, `a\tb  c` (chars 51 to 57).
    let selected = [Selection::new(51, 57)];
    assert_eq!(
        drawn(&["selection"], &selected, false),
        vec![(5, 1), (5, 3), (5, 4)]
    );
    assert!(drawn(&["none"], &selected, false).is_empty());
}

#[test]
fn each_place_draws_its_own_white_space() {
    let none: &[Selection] = &[];
    assert_eq!(
        drawn(&["leading"], none, false),
        vec![
            (1, 0),
            (2, 0),
            (2, 1),
            (3, 0),
            (3, 1),
            (3, 2),
            (3, 3),
            (4, 0),
            (4, 1)
        ]
    );
    assert_eq!(
        drawn(&["trailing", "isolated"], none, false),
        vec![(2, 10), (2, 11), (6, 0), (6, 1)]
    );
    assert_eq!(
        drawn(&["enclosed"], none, false),
        vec![(0, 3), (1, 3), (2, 8), (4, 8), (5, 1), (5, 3), (5, 4)]
    );
    assert_eq!(drawn(&["all"], none, false).len(), 20);
}

#[test]
fn later_options_override_earlier_ones_and_suffixes_pick_tabs_or_spaces() {
    let none: &[Selection] = &[];
    let all_but_leading = drawn(&["all", "leading_none"], none, false);
    assert!(!all_but_leading.contains(&(1, 0)) && all_but_leading.contains(&(2, 10)));
    assert_eq!(
        drawn(&["all_tabs"], none, false),
        vec![(1, 0), (2, 0), (2, 1), (4, 0), (4, 1), (5, 1)]
    );
    // Mixed: what does not match the indentation style (spaces when it is tabs).
    let mixed = drawn(&["all_mixed"], none, false);
    assert!(mixed.contains(&(3, 0)) && !mixed.contains(&(1, 0)));
    let mixed = drawn(&["all_mixed"], none, true);
    assert!(!mixed.contains(&(3, 0)) && mixed.contains(&(1, 0)));
    assert_eq!(
        drawn(&["all", "junk", "leading_junk"], none, false).len(),
        20
    );
}

#[test]
fn control_characters_are_labels_in_hex_or_by_name() {
    use ControlStyle::*;
    use UnicodeWhiteSpace as U;
    let label = |c, style, unicode_white_space| {
        control_label(
            c,
            ControlCharacters {
                style,
                unicode_white_space,
                bidi: true,
            },
        )
    };
    assert_eq!(
        label('\u{7}', Hex, U::Punctuation).as_deref(),
        Some("<0x07>")
    );
    assert_eq!(
        label('\u{1b}', Names, U::Punctuation).as_deref(),
        Some("<ESC>")
    );
    assert_eq!(label('\u{7f}', Names, U::None).as_deref(), Some("<DEL>"));
    assert_eq!(label('\t', Hex, U::All), None);
    assert_eq!(label('a', Hex, U::All), None);
    // No-break and zero-width spaces count as punctuation; the ideographic space only with "all".
    assert_eq!(
        label('\u{a0}', Hex, U::Punctuation).as_deref(),
        Some("<0xa0>")
    );
    assert_eq!(
        label('\u{200b}', Names, U::Punctuation).as_deref(),
        Some("<ZWS>")
    );
    assert_eq!(label('\u{3000}', Hex, U::Punctuation), None);
    assert_eq!(label('\u{3000}', Hex, U::All).as_deref(), Some("<0x3000>"));
    assert_eq!(label('\u{3000}', Names, U::All).as_deref(), Some("<FWSP>"));
    assert_eq!(label('\u{a0}', Names, U::None), None);

    let text = "a\u{a0}b\u{7}é";
    assert_eq!(
        control_labels(text, ControlCharacters::default()),
        vec![
            (1, Drawn::Label("<0xa0>".to_string())),
            (3, Drawn::Label("<0x07>".to_string()))
        ]
    );
}

#[test]
fn bidi_controls_are_labels_unless_draw_unicode_bidi_is_off() {
    // Sublime 4215 on `a\u{202e}b\u{202c}c`, `l\u{200e}m\u{200f}n\u{61c}o`…: each of the twelve a
    // label, in hex or by name, whatever `draw_unicode_white_space` says.
    let bidi = [
        ('\u{61c}', "ALM"),
        ('\u{200e}', "LRM"),
        ('\u{200f}', "RLM"),
        ('\u{202a}', "LRE"),
        ('\u{202b}', "RLE"),
        ('\u{202c}', "PDF"),
        ('\u{202d}', "LRO"),
        ('\u{202e}', "RLO"),
        ('\u{2066}', "LRI"),
        ('\u{2067}', "RLI"),
        ('\u{2068}', "FSI"),
        ('\u{2069}', "PDI"),
    ];
    let hex = ControlCharacters {
        unicode_white_space: UnicodeWhiteSpace::None,
        ..ControlCharacters::default()
    };
    let names = ControlCharacters {
        style: ControlStyle::Names,
        ..ControlCharacters::default()
    };
    let off = ControlCharacters {
        bidi: false,
        ..ControlCharacters::default()
    };
    for (c, name) in bidi {
        assert!(is_bidi_control(c), "{c:?}");
        // An even number of hex digits, as Sublime writes them.
        let hex_label = if c == '\u{61c}' {
            "<0x061c>".to_string()
        } else {
            format!("<0x{:x}>", c as u32)
        };
        assert_eq!(control_label(c, hex), Some(hex_label), "{c:?}");
        assert_eq!(control_label(c, names), Some(format!("<{name}>")));
        // Off: not drawn, and no room.
        assert_eq!(drawn_as(c, off), Some(Drawn::Hidden), "{c:?}");
        assert_eq!(control_label(c, off), None);
    }
    // Hebrew and Arabic letters are drawn as themselves, in the text's order (no reordering).
    assert!(!is_bidi_control('\u{5d0}') && !is_bidi_control('\u{627}'));
    assert_eq!(drawn_as('\u{5d0}', off), None);
    // Off leaves the other labels alone.
    assert_eq!(
        control_labels("x\u{202e}y\u{7}\u{a0}", off),
        vec![
            (1, Drawn::Hidden),
            (3, Drawn::Label("<0x07>".to_string())),
            (4, Drawn::Label("<0xa0>".to_string()))
        ]
    );
}
