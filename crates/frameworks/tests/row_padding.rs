//! Tests for `line_padding_top` / `line_padding_bottom` (`views::row_padding`).

use std::sync::Arc;

use codelibre_text::views::row_padding::RowPadding;
use egui::text::LayoutJob;
use egui::{Color32, Context, FontId, Galley, Pos2, RawInput, Rect};

/// `text` laid out in a monospace font with the paddings, and the padding used (its `glyphs`
/// the font's own row height).
fn laid_out(text: &str, top: f32, bottom: f32) -> (Arc<Galley>, RowPadding) {
    let ctx = Context::default();
    let mut out = None;
    let _ = ctx.run(RawInput::default(), |ctx| {
        let font = FontId::monospace(16.0);
        let padding = RowPadding {
            glyphs: ctx.fonts(|f| f.row_height(&font)),
            top,
            bottom,
        };
        let mut job = LayoutJob::simple(text.to_owned(), font, Color32::WHITE, f32::INFINITY);
        padding.apply(&mut job);
        let galley = padding.lower_glyphs(ctx.fonts(|f| f.layout_job(job)));
        out = Some((galley, padding));
    });
    out.unwrap()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.0
}

#[test]
fn a_row_is_the_glyphs_and_both_paddings() {
    let padding = RowPadding {
        glyphs: 22.0,
        top: 12.0,
        bottom: 6.0,
    };
    assert_eq!(padding.row_height(), 40.0);
    // The glyphs' part of the second row (Sublime 4215's caret goes from there, `caret_extra_*`).
    let row = Rect::from_min_max(Pos2::new(5.0, 40.0), Pos2::new(5.0, 80.0));
    assert_eq!(
        padding.glyphs_in(row),
        Rect::from_min_max(Pos2::new(5.0, 52.0), Pos2::new(5.0, 74.0))
    );
}

#[test]
fn padded_rows_keep_the_glyphs_between_the_paddings() {
    let (plain, padding) = laid_out("ab\ncd\n", 0.0, 0.0);
    let (padded, _) = laid_out("ab\ncd\n", 12.0, 6.0);
    assert_eq!(padded.rows.len(), 3);
    for (row, (plain, padded)) in plain.rows.iter().zip(&padded.rows).enumerate() {
        assert!(
            close(padded.rect.height(), padding.glyphs + 18.0),
            "row {row} (the empty last one too): {}",
            padded.rect.height()
        );
        for (a, b) in plain.glyphs.iter().zip(&padded.glyphs) {
            // As far below the top padding as it was below its row's top.
            let below_plain = a.pos.y - plain.rect.top();
            let below_padded = b.pos.y - padded.rect.top() - 12.0;
            assert!(close(below_plain, below_padded), "row {row}");
        }
        // The drawn glyphs moved with them.
        let (a, b) = (plain.visuals.mesh_bounds, padded.visuals.mesh_bounds);
        if a.is_positive() {
            let shift = b.top() - a.top();
            let expected = padded.rect.top() + 12.0 - plain.rect.top();
            assert!(close(shift, expected), "row {row}: {shift} for {expected}");
        }
    }
    assert!(padded.mesh_bounds.bottom() > plain.mesh_bounds.bottom() + 12.0);
}

#[test]
fn a_bottom_padding_leaves_the_glyphs_at_their_rows_top() {
    let (plain, _) = laid_out("ab\ncd", 0.0, 0.0);
    let (padded, padding) = laid_out("ab\ncd", 0.0, 6.0);
    assert!(close(plain.rows[0].rect.height(), padding.glyphs));
    assert!(close(padded.rows[0].rect.height(), padding.glyphs + 6.0));
    assert_eq!(padded.rows[0].glyphs[0].pos, plain.rows[0].glyphs[0].pos);
    let below_plain = plain.rows[1].glyphs[0].pos.y - plain.rows[1].rect.top();
    let below_padded = padded.rows[1].glyphs[0].pos.y - padded.rows[1].rect.top();
    assert!(close(below_plain, below_padded));
}
