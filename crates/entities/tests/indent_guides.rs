//! Tests for `entities::indent_guides`: the guides Sublime 4215 drew on this text (screenshots of
//! a portable copy, 2026-12-02).

use entities::indent_guides::*;

/// Lines: `def f(x):`, `\tif x:`, `\t\treturn 1`, `    else:`, `\t\treturn 2`, `a`, ``, `  `,
/// `end`.
const TEXT: &str = "def f(x):\n\tif x:\n\t\treturn 1\n    else:\n\t\treturn 2\na\n\n  \nend";

fn options(values: &[&str]) -> GuideOptions {
    GuideOptions::parse(values.iter().copied())
}

fn guides(caret_line: usize, values: &[&str]) -> Vec<(usize, usize, bool)> {
    indent_guides(TEXT, 4, 0..100, Some(caret_line), options(values))
        .into_iter()
        .map(|g| (g.line, g.column, g.active))
        .collect()
}

#[test]
fn every_indentation_level_but_the_line_s_own_has_a_guide() {
    assert_eq!(
        guides(2, &["draw_normal"]),
        vec![
            (1, 0, false),
            (2, 0, false),
            (2, 4, false),
            (3, 0, false),
            (4, 0, false),
            (4, 4, false),
        ]
    );
    assert!(guides(2, &[]).is_empty());
}

#[test]
fn the_active_guides_are_those_around_the_caret() {
    // The caret on `return 1`: column 0 over lines 1 to 4, column 4 on its line only.
    assert_eq!(
        guides(2, &["draw_normal", "draw_active"]),
        vec![
            (1, 0, true),
            (2, 0, true),
            (2, 4, true),
            (3, 0, true),
            (4, 0, true),
            (4, 4, false),
        ]
    );
    assert_eq!(guides(2, &["draw_active_single"]), vec![(2, 4, true)]);
    assert_eq!(
        guides(4, &["draw_active"]),
        vec![
            (1, 0, true),
            (2, 0, true),
            (3, 0, true),
            (4, 0, true),
            (4, 4, true)
        ]
    );
}

#[test]
fn blank_lines_take_the_smaller_indentation_around_them() {
    let text = "a:\n\tb\n\n\tc\n\t\t\n\t\td\ne";
    let lines: Vec<(usize, usize)> =
        indent_guides(text, 4, 0..100, None, options(&["draw_normal"]))
            .into_iter()
            .map(|g| (g.line, g.column))
            .collect();
    assert_eq!(lines, vec![(1, 0), (2, 0), (3, 0), (4, 0), (5, 0), (5, 4)]);
    assert!(options(&["solid", "draw_normal"]).solid);
}
