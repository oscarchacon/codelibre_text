//! Tests for how the text area lays its text out (`views::text_layout`): tabs to their stops,
//! word wrap and `indent_subsequent_lines`, as Sublime 4215 does (its probe texts).

use codelibre_text::views::text_layout::{fit_tabs, lay_out, shift, size_tabs, Wrap};
use egui::text::{CCursor, LayoutJob};
use egui::{Color32, Context, FontId, Galley, RawInput};

/// `text` laid out in a monospace font with tabs of `tab_size`, wrapped at `columns` (with
/// `indent`); and the font's char width.
fn laid_out(text: &str, tab_size: usize, columns: Option<usize>, indent: bool) -> (Galley, f32) {
    let ctx = Context::default();
    let mut out = None;
    let _ = ctx.run(RawInput::default(), |ctx| {
        let font = FontId::monospace(16.0);
        let char_width = ctx.fonts(|f| f.glyph_width(&font, '0')).round();
        let tab_advance = ctx.fonts(|f| f.glyph_width(&font, '\t'));
        let mut job = LayoutJob::simple(text.to_owned(), font, Color32::WHITE, f32::INFINITY);
        size_tabs(&mut job, text, tab_size, char_width, tab_advance);
        let wrap = columns.map(|c| Wrap {
            width: c as f32 * char_width,
            indent_subsequent_lines: indent,
            char_width,
        });
        let mut galley = ctx.fonts(|f| lay_out(f, job, wrap));
        fit_tabs(&mut galley, tab_size, char_width);
        out = Some((galley, char_width));
    });
    out.unwrap()
}

/// Where each point is drawn, in (column, row).
fn at(galley: &Galley, char_width: f32, point: usize) -> (usize, usize) {
    let rect = galley.pos_from_ccursor(CCursor::new(point));
    let row_height = galley.rows[0].rect.height();
    (
        (rect.left() / char_width).round() as usize,
        (rect.top() / row_height).round() as usize,
    )
}

#[test]
fn tabs_go_to_their_stops() {
    let text = "abc\tdef\n\tx\nab\t\tz\na\t\n";
    let (galley, w) = laid_out(text, 4, None, false);
    assert_eq!(at(&galley, w, 4), (4, 0));
    assert_eq!(at(&galley, w, 9), (4, 1));
    assert_eq!(at(&galley, w, 14), (4, 2));
    assert_eq!(at(&galley, w, 15), (8, 2));
    assert_eq!(at(&galley, w, 19), (4, 3), "a tab at a line's end");
    let (galley, w) = laid_out("abc\tdef\n", 8, None, false);
    assert_eq!(at(&galley, w, 4), (8, 0));
    // A click in a tab's left half is before it, in its right half after it.
    let (galley, w) = laid_out("a\tb", 8, None, false);
    let y = 2.0;
    assert_eq!(
        galley.cursor_from_pos(egui::vec2(w * 3.0, y)).ccursor.index,
        1
    );
    assert_eq!(
        galley.cursor_from_pos(egui::vec2(w * 6.0, y)).ccursor.index,
        2
    );
}

#[test]
fn wrapped_rows_hold_wrap_width_columns() {
    let text = "aaa bbb ccc ddd eee fff\nabcdefghijklmnopqrstuvwxyz\n";
    let (galley, w) = laid_out(text, 4, Some(12), false);
    assert_eq!(galley.rows.len(), 6);
    assert_eq!(at(&galley, w, 13), (1, 1));
    assert_eq!(at(&galley, w, 23), (11, 1));
    assert_eq!(at(&galley, w, 25), (1, 2));
    assert_eq!(at(&galley, w, 37), (1, 3));
    assert_eq!(at(&galley, w, 50), (2, 4));
    assert_eq!(at(&galley, w, 51), (0, 5));
    // Rows that go on in the next do not end their line: the text is the same.
    let ends: Vec<bool> = galley.rows.iter().map(|r| r.ends_with_newline).collect();
    assert_eq!(ends, [false, true, false, false, true, false]);
    assert_eq!(galley.text(), text);
}

#[test]
fn a_wrapped_lines_next_rows_start_at_its_indentation() {
    let text = "    aaa bbb ccc ddd eee\n\taaa bbb ccc ddd eee\n          aaaa bbbb\n";
    let (galley, w) = laid_out(text, 4, Some(12), true);
    assert_eq!(galley.rows.len(), 12);
    for (point, expected) in [
        (13, (5, 1)),
        (21, (5, 2)),
        (23, (7, 2)),
        (25, (4, 3)),
        (34, (5, 4)),
        (55, (10, 6)),
        (56, (11, 6)),
        (58, (11, 7)),
        (60, (11, 8)),
        (62, (11, 9)),
        (64, (11, 10)),
        (65, (0, 11)),
    ] {
        assert_eq!(at(&galley, w, point), expected, "point {point}");
    }
    let (galley, w) = laid_out(text, 4, Some(12), false);
    assert_eq!(
        at(&galley, w, 13),
        (1, 1),
        "without indent_subsequent_lines"
    );
}

#[test]
fn a_line_that_fits_is_one_row() {
    let (galley, _) = laid_out("short\n\nline", 4, Some(12), true);
    assert_eq!(galley.rows.len(), 3);
    assert!(
        galley.rows[1].rect.height() > 0.0,
        "an empty line has its height"
    );
}

#[test]
fn shifted_text_starts_further_right_and_a_click_left_of_it_is_at_its_rows_start() {
    let (galley, w) = laid_out("ab\n    cd", 4, None, false);
    let shifted = shift(&galley, 100.0);
    let at = |point| shifted.pos_from_ccursor(CCursor::new(point)).left();
    assert_eq!(at(0), 100.0);
    assert_eq!(at(7), 100.0 + 4.0 * w);
    assert_eq!(
        shifted.rect.left(),
        0.0,
        "the widget makes room for the shift"
    );
    assert_eq!(shifted.rect.width(), galley.rect.width() + 100.0);
    let row_two = shifted.rows[1].rect.center().y;
    assert_eq!(
        shifted
            .cursor_from_pos(egui::vec2(10.0, row_two))
            .ccursor
            .index,
        3
    );
    assert_eq!(shifted.text(), galley.text());
}
