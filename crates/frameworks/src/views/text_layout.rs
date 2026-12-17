//! How the text area lays its text out, where egui alone does not as Sublime 4215 does:
//! - tabs go to the next multiple of `tab_size` columns from their line's start (egui draws a
//!   tab as 4 spaces wherever it is): [`size_tabs`] before the layout, [`fit_tabs`] after it;
//! - with word wrap, a line breaks after the last white space that fits (after some text of
//!   the row; anywhere when none does) and, with `indent_subsequent_lines`, its next rows start at
//!   its indentation, which egui cannot do: [`lay_out`] lays each line out, breaks it, and lays
//!   each piece out as a row of its own, moved to its place;
//! - `margin` and `draw_centered` move the text right of the gutter: [`shift`].
//!
//! `entities::view_geometry` lays the text out by the same rules, in columns, for the plugins and
//! the caret moves.

use std::ops::Range;
use std::sync::Arc;

use egui::text::{LayoutJob, LayoutSection};
use egui::{Galley, Pos2, Rect, Vec2};

/// Splits the job's sections so that one starts at `byte` (and, with `one_char`, ends after that
/// char); its index.
pub fn isolate(job: &mut LayoutJob, byte: usize, one_char: bool) -> Option<usize> {
    let split = |job: &mut LayoutJob, at: usize| -> Option<usize> {
        let index = job
            .sections
            .iter()
            .position(|s| s.byte_range.start <= at && at < s.byte_range.end)?;
        if job.sections[index].byte_range.start == at {
            return Some(index);
        }
        let mut second = job.sections[index].clone();
        second.byte_range.start = at;
        second.leading_space = 0.0;
        job.sections[index].byte_range.end = at;
        job.sections.insert(index + 1, second);
        Some(index + 1)
    };
    let index = split(job, byte)?;
    if one_char {
        let next = job.text[byte..]
            .chars()
            .next()
            .map_or(byte, |c| byte + c.len_utf8());
        if next < job.text.len() {
            split(job, next);
        }
    }
    Some(index)
}

/// The columns a tab at `column` of its line takes.
pub fn tab_columns(column: usize, tab_size: usize) -> usize {
    let size = tab_size.max(1);
    size - column % size
}

/// Moves the char after each tab to the tab's stop: egui lays a tab out `tab_advance` wide, the
/// char after it gets the difference as leading space (less than none when the stop is nearer).
/// A tab at a line's end is widened by [`fit_tabs`].
pub fn size_tabs(
    job: &mut LayoutJob,
    text: &str,
    tab_size: usize,
    char_width: f32,
    tab_advance: f32,
) {
    let mut column = 0;
    for (byte, c) in text.char_indices() {
        match c {
            '\n' => column = 0,
            '\t' => {
                let columns = tab_columns(column, tab_size);
                column += columns;
                let next = byte + 1;
                if next < text.len() && !text[next..].starts_with('\n') {
                    if let Some(section) = isolate(job, next, false) {
                        job.sections[section].leading_space +=
                            columns as f32 * char_width - tab_advance;
                    }
                }
            }
            _ => column += 1,
        }
    }
}

/// Gives each tab its width: up to the next glyph on its row, or at a row's end the columns to
/// its stop (the row as wide).
pub fn fit_tabs(galley: &mut Galley, tab_size: usize, char_width: f32) {
    let mut column = 0;
    for row in &mut galley.rows {
        let count = row.glyphs.len();
        for index in 0..count {
            let c = row.glyphs[index].chr;
            if c != '\t' {
                column += 1;
                continue;
            }
            let columns = tab_columns(column, tab_size);
            column += columns;
            let x = row.glyphs[index].pos.x;
            row.glyphs[index].advance_width = match row.glyphs.get(index + 1) {
                Some(next) => next.pos.x - x,
                None => {
                    let width = columns as f32 * char_width;
                    row.rect.max.x = x + width;
                    width
                }
            };
        }
        if row.ends_with_newline {
            column = 0;
        }
    }
    galley.rect.max.x = galley.rows.iter().map(|r| r.rect.max.x).fold(0.0, f32::max);
}

/// Word wrap: the width rows may take, and whether a wrapped line's next rows start at its
/// indentation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wrap {
    pub width: f32,
    pub indent_subsequent_lines: bool,
    /// A char's width: a wrapped row keeps at least this much room past its indentation.
    pub char_width: f32,
}

/// The text of `job` laid out, its lines broken as [`Wrap`] says (the job's own wrap is not
/// used). Without wrap, egui's layout.
pub fn lay_out(fonts: &egui::text::Fonts, mut job: LayoutJob, wrap: Option<Wrap>) -> Galley {
    job.wrap.max_width = f32::INFINITY;
    let Some(wrap) = wrap else {
        return Arc::unwrap_or_clone(fonts.layout_job(job));
    };
    let text = job.text.clone();
    let mut rows = Vec::new();
    let mut y = 0.0;
    let mut start = 0;
    let lines: Vec<Range<usize>> = text
        .split('\n')
        .map(|line| {
            let range = start..start + line.len();
            start = range.end + 1;
            range
        })
        .collect();
    let last_line = lines.len() - 1;
    for (number, line) in lines.into_iter().enumerate() {
        let (line_job, map) = slice(&job, line.clone(), false);
        let laid = fonts.layout_job(line_job);
        let whole = &laid.rows[0];
        let pieces = break_row(whole, &text[line.clone()], wrap);
        let count = pieces.len();
        for (index, (glyphs, indent)) in pieces.into_iter().enumerate() {
            let mut row = if count == 1 {
                with_sections(whole.clone(), &map)
            } else {
                let bytes = byte_range(&text[line.clone()], glyphs.clone());
                let from = line.start + bytes.start;
                // The gap of a tab the row starts after stays on the row before.
                let after_tab = text[..from].ends_with('\t');
                let (piece_job, piece_map) = slice(&job, from..line.start + bytes.end, after_tab);
                let piece = fonts.layout_job(piece_job);
                with_sections(piece.rows[0].clone(), &piece_map)
            };
            let height = row.rect.height();
            let top = row.rect.top();
            move_row(&mut row, Vec2::new(indent, y - top));
            row.ends_with_newline = index + 1 == count && number < last_line;
            y += height;
            rows.push(row);
        }
    }
    let right = rows.iter().map(|r| r.rect.right()).fold(0.0, f32::max);
    let mesh_bounds = rows
        .iter()
        .map(|r| r.visuals.mesh_bounds)
        .fold(Rect::NOTHING, |a, b| a.union(b));
    let (num_vertices, num_indices) = rows.iter().fold((0, 0), |(v, i), r| {
        (
            v + r.visuals.mesh.vertices.len(),
            i + r.visuals.mesh.indices.len(),
        )
    });
    Galley {
        job: Arc::new(job),
        rows,
        elided: false,
        rect: Rect::from_min_max(Pos2::ZERO, Pos2::new(right, y)),
        mesh_bounds,
        num_vertices,
        num_indices,
        pixels_per_point: fonts.pixels_per_point(),
    }
}

/// Where a line laid out in one row breaks: each row's glyphs and the x it starts at.
fn break_row(row: &egui::epaint::text::Row, line: &str, wrap: Wrap) -> Vec<(Range<usize>, f32)> {
    let glyphs = &row.glyphs;
    let count = glyphs.len();
    if count == 0 || row.rect.right() <= wrap.width + 0.5 {
        return vec![(0..count, 0.0)];
    }
    let chars: Vec<char> = line.chars().collect();
    // Where each glyph's room ends: where the next one starts (a tab's stop), or its own end.
    let right = |i: usize| -> f32 {
        glyphs
            .get(i + 1)
            .map_or(glyphs[i].pos.x + glyphs[i].advance_width, |next| next.pos.x)
    };
    let indentation = if wrap.indent_subsequent_lines {
        chars
            .iter()
            .position(|c| !c.is_whitespace())
            .map_or(0.0, |first| glyphs[first].pos.x)
    } else {
        0.0
    };
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut indent = 0.0;
    loop {
        let origin = if start == 0 { 0.0 } else { glyphs[start].pos.x };
        let mut end = start;
        let mut last_space = None;
        let mut text_before = false;
        while end < count {
            if indent + right(end) - origin > wrap.width + 0.5 && end > start {
                break;
            }
            // Only white space after some text of the row is a place to break (Sublime 4215:
            // not the indentation, nor a space a row starts with).
            if chars.get(end).is_some_and(|c| c.is_whitespace()) {
                if text_before {
                    last_space = Some(end);
                }
            } else {
                text_before = true;
            }
            end += 1;
        }
        if end >= count {
            pieces.push((start..count, indent));
            return pieces;
        }
        let cut = last_space.map_or(end, |space| space + 1);
        pieces.push((start..cut, indent));
        start = cut;
        // At least a char's room left for the text.
        indent = indentation.min((wrap.width - wrap.char_width).max(0.0));
    }
}

/// The bytes of `line` the chars `chars` take.
fn byte_range(line: &str, chars: Range<usize>) -> Range<usize> {
    let byte = |char_index: usize| {
        line.char_indices()
            .nth(char_index)
            .map_or(line.len(), |(at, _)| at)
    };
    byte(chars.start)..byte(chars.end)
}

/// A job of the bytes `range` of `job`'s text, with its sections (a section cut at the start
/// loses its leading space, as does the first with `no_leading_space`), and for each of them the
/// index of the section of `job` it comes from. An empty range keeps the format of the line
/// break before it, which gives an empty row its height.
fn slice(job: &LayoutJob, range: Range<usize>, no_leading_space: bool) -> (LayoutJob, Vec<u32>) {
    let mut out = LayoutJob {
        text: job.text[range.clone()].to_owned(),
        halign: job.halign,
        round_output_to_gui: job.round_output_to_gui,
        ..Default::default()
    };
    out.wrap.max_width = f32::INFINITY;
    let mut map = Vec::new();
    for (index, section) in job.sections.iter().enumerate() {
        let from = section.byte_range.start.max(range.start);
        let to = section.byte_range.end.min(range.end);
        if from >= to {
            continue;
        }
        let leading_space = if section.byte_range.start >= range.start {
            section.leading_space
        } else {
            0.0
        };
        out.sections.push(LayoutSection {
            leading_space,
            byte_range: from - range.start..to - range.start,
            format: section.format.clone(),
        });
        map.push(index as u32);
    }
    if out.sections.is_empty() {
        let before = range.start.checked_sub(1);
        let index = before
            .and_then(|b| job.sections.iter().position(|s| s.byte_range.contains(&b)))
            .unwrap_or(0);
        if let Some(section) = job.sections.get(index) {
            out.sections.push(LayoutSection {
                leading_space: 0.0,
                byte_range: 0..0,
                format: section.format.clone(),
            });
            map.push(index as u32);
        }
    }
    if no_leading_space {
        if let Some(first) = out.sections.first_mut().filter(|s| s.byte_range.start == 0) {
            first.leading_space = 0.0;
        }
    }
    (out, map)
}

/// A row of a sliced job, its section indices those of the whole job.
fn with_sections(mut row: egui::epaint::text::Row, map: &[u32]) -> egui::epaint::text::Row {
    let global = |local: u32| map.get(local as usize).copied().unwrap_or(local);
    row.section_index_at_start = global(row.section_index_at_start);
    for glyph in &mut row.glyphs {
        glyph.section_index = global(glyph.section_index);
    }
    row
}

/// `galley` with its rows `by` pixels to the right (`margin`, `draw_centered`): the galley still
/// starts at 0, so a click left of a row is at its first char and the widget makes room for it.
pub fn shift(galley: &Galley, by: f32) -> Galley {
    let mut galley = galley.clone();
    let by = Vec2::new(by, 0.0);
    for row in &mut galley.rows {
        move_row(row, by);
    }
    galley.rect.max.x += by.x;
    galley.mesh_bounds = galley.mesh_bounds.translate(by);
    galley
}

fn move_row(row: &mut egui::epaint::text::Row, by: Vec2) {
    row.rect = row.rect.translate(by);
    for glyph in &mut row.glyphs {
        glyph.pos += by;
    }
    row.visuals.mesh.translate(by);
    row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(by);
}
