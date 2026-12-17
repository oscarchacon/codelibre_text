//! `line_padding_top` / `line_padding_bottom`: pixels added above and below the glyphs of every
//! row of the text, as Sublime 4215 draws them. The padded row is what the selection, the line
//! highlight, `block_caret`'s box and the plugins' regions cover; the caret (`caret_extra_*`
//! count from the glyphs), the underlines of brackets, tags and regions, the gutter's numbers
//! and the white space marks keep to the glyphs.
//!
//! egui gives rows their height through `TextFormat::line_height` but puts the glyphs at the top
//! of a row as tall as their own `line_height`: [`RowPadding::lower_glyphs`] moves them down
//! into place once the text is laid out.

use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Galley, Rect, Vec2};

/// The height of the font's rows and the padding around them, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowPadding {
    /// The font's own row height (the glyphs').
    pub glyphs: f32,
    pub top: f32,
    pub bottom: f32,
}

impl RowPadding {
    /// A row's height: the glyphs' and the padding.
    pub fn row_height(&self) -> f32 {
        self.glyphs + self.top + self.bottom
    }

    fn is_padded(&self) -> bool {
        self.top > 0.0 || self.bottom > 0.0
    }

    /// Gives every section of the text the padded row's height (before phantoms and folds give
    /// some their own).
    pub fn apply(&self, job: &mut LayoutJob) {
        if !self.is_padded() {
            return;
        }
        for section in &mut job.sections {
            section.format.line_height = Some(self.row_height());
        }
    }

    /// Moves the glyphs of every row down by the top padding (egui leaves them at the top).
    pub fn lower_glyphs(&self, galley: Arc<Galley>) -> Arc<Galley> {
        if self.top <= 0.0 {
            return galley;
        }
        let mut galley = Arc::unwrap_or_clone(galley);
        let down = Vec2::new(0.0, self.top);
        let mut bounds = Rect::NOTHING;
        for row in &mut galley.rows {
            for glyph in &mut row.glyphs {
                glyph.pos.y += self.top;
            }
            row.visuals.mesh.translate(down);
            row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(down);
            // Glyphs and meshes are in the galley's coordinates, as the rows' rectangles.
            bounds = bounds.union(row.visuals.mesh_bounds);
        }
        if bounds.is_positive() {
            galley.mesh_bounds = bounds;
        }
        Arc::new(galley)
    }

    /// The glyphs' part of a row (or of a char's rectangle in it) that starts at `row.top()`.
    pub fn glyphs_in(&self, row: Rect) -> Rect {
        let top = row.top() + self.top;
        Rect::from_min_max(
            egui::pos2(row.left(), top),
            egui::pos2(row.right(), (top + self.glyphs).min(row.bottom()).max(top)),
        )
    }
}
