//! Entities: the geometry of a view as the plugin API sees it (`view.text_to_layout`,
//! `layout_to_text`, `window_to_layout`, `viewport_position`, `line_height`, `em_width`…).
//!
//! Three coordinate spaces, in pixels, as in Sublime:
//! - *layout*: the whole text laid out, (0, 0) at the top left of its first char;
//! - *window*: the view on screen, (0, 0) at its top left (gutter included);
//! - the *viewport* is the part of the layout shown: it starts at `viewport_position`.
//!
//! The text is monospace: a char takes `em_width`, a tab up to the next multiple of `tab_size`
//! columns from its line's start, and a row `line_height`. With word wrap a line breaks after the
//! last white space that fits in `wrap_columns` (after some text of the row: not in the indentation;
//! anywhere when none does), and with `indent_subsequent_lines` its next rows start at its indentation,
//! as Sublime 4215 lays them out (checked with its `text_to_layout`) and the view draws them.

/// What the view measured when it last drew the text; [`Default`] until it has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewGeometry {
    /// A row's height, `line_padding_top` and `line_padding_bottom` included.
    pub line_height: f32,
    /// `line_padding_top`: a char's layout position is its glyph's top, this far below its
    /// row's top (Sublime 4215's `text_to_layout`).
    pub line_padding_top: f32,
    pub em_width: f32,
    /// The layout point at the top left of what is shown (the scroll offset).
    pub viewport_position: (f32, f32),
    /// The size of what is shown.
    pub viewport_extent: (f32, f32),
    /// Where layout (0, 0) is in window coordinates when nothing is scrolled (after the gutter
    /// and [`text_inset`]).
    pub text_origin: (f32, f32),
    /// `tab_size`: a tab goes to the next multiple of it, in columns from its line's start.
    pub tab_size: usize,
    /// Columns per row when the view wraps lines.
    pub wrap_columns: Option<usize>,
    /// `indent_subsequent_lines`: a wrapped line's next rows start at its indentation.
    pub indent_subsequent_lines: bool,
}

impl Default for ViewGeometry {
    fn default() -> Self {
        Self {
            line_height: 16.0,
            line_padding_top: 0.0,
            em_width: 8.0,
            viewport_position: (0.0, 0.0),
            viewport_extent: (800.0, 600.0),
            text_origin: (0.0, 0.0),
            tab_size: 4,
            wrap_columns: None,
            indent_subsequent_lines: false,
        }
    }
}

/// How far right of the gutter the text starts, in pixels: `margin`, or with `draw_centered`
/// (`centered_width`: the text's width) where Sublime 4215 puts it (checked with its
/// `text_to_window`): `floor((extent - width) / 2)` from the view's left edge, `extent` being
/// the text's room (the view's width without the gutter, the margin and the minimap). It centers
/// in the text's room as if that started at the view's edge, so the text sits left of the room's
/// middle by half the gutter; never nearer the gutter than `margin`.
pub fn text_inset(margin: f32, gutter: f32, extent: f32, centered_width: Option<f32>) -> f32 {
    match centered_width {
        Some(width) => margin.max(((extent - width) / 2.0).floor() - gutter),
        None => margin,
    }
}

/// A row drawn: its chars (without the line break) and the column it starts at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub start: usize,
    pub end: usize,
    /// 0, or for a wrapped line's next rows with `indent_subsequent_lines`, its indentation.
    pub indent: usize,
}

impl ViewGeometry {
    /// The layout position of the char at `point` (its glyph's top left: `line_padding_top`
    /// below its row's top).
    pub fn text_to_layout(&self, text: &str, point: usize) -> (f32, f32) {
        let rows = self.rows_drawn(text);
        let index = rows.iter().rposition(|r| r.start <= point).unwrap_or(0);
        let column = rows.get(index).map_or(0, |row| {
            row.indent + self.span(text, row.start, point.min(row.end))
        });
        (
            column as f32 * self.em_width,
            index as f32 * self.line_height + self.line_padding_top,
        )
    }

    /// The char nearest to a layout position (the end of a row past its last char); a row's
    /// padding belongs to it.
    pub fn layout_to_text(&self, text: &str, (x, y): (f32, f32)) -> usize {
        let index = (y / self.line_height).floor().max(0.0) as usize;
        let rows = self.rows_drawn(text);
        let Some(&row) = rows.get(index).or(rows.last()) else {
            return 0;
        };
        if index >= rows.len() {
            return row.end;
        }
        let column = (x / self.em_width - row.indent as f32).max(0.0);
        let mut at = 0.0;
        let mut line_column = self.line_column(text, row.start);
        for (index, c) in text
            .chars()
            .skip(row.start)
            .take(row.end - row.start)
            .enumerate()
        {
            let width = self.char_columns(c, line_column) as f32;
            // Before the middle of a char: that char; past it: the next.
            if column < at + width / 2.0 {
                return row.start + index;
            }
            at += width;
            line_column += width as usize;
        }
        row.end
    }

    /// Width and height of the whole text laid out.
    pub fn layout_extent(&self, text: &str) -> (f32, f32) {
        let rows = self.rows_drawn(text);
        let widest = rows
            .iter()
            .map(|row| row.indent + self.span(text, row.start, row.end))
            .max()
            .unwrap_or(0);
        (
            widest as f32 * self.em_width,
            rows.len().max(1) as f32 * self.line_height,
        )
    }

    pub fn window_to_layout(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (
            x - self.text_origin.0 + self.viewport_position.0,
            y - self.text_origin.1 + self.viewport_position.1,
        )
    }

    pub fn layout_to_window(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (
            x + self.text_origin.0 - self.viewport_position.0,
            y + self.text_origin.1 - self.viewport_position.1,
        )
    }

    /// The row drawn that holds `point` (a char range without its line break), when the view
    /// wraps lines; `None` when it does not (a row is then the whole line). A point where a
    /// wrapped row ends and the next begins belongs to the next.
    pub fn wrapped_row(&self, text: &str, point: usize) -> Option<(usize, usize)> {
        self.wrap_columns.filter(|&l| l > 0)?;
        let rows = self.rows(text);
        let row = rows.iter().rposition(|&(start, _)| start <= point)?;
        rows.get(row).copied()
    }

    /// The rows drawn, as char ranges without their line break: a line each, or more with wrap.
    pub fn rows(&self, text: &str) -> Vec<(usize, usize)> {
        self.rows_drawn(text)
            .into_iter()
            .map(|row| (row.start, row.end))
            .collect()
    }

    /// The rows drawn, with the column each starts at.
    pub fn rows_drawn(&self, text: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut line_start = 0;
        let mut line: Vec<char> = Vec::new();
        for c in text.chars().chain(std::iter::once('\n')) {
            if c == '\n' {
                self.wrap_line(&line, line_start, &mut rows);
                line_start += line.len() + 1;
                line.clear();
            } else {
                line.push(c);
            }
        }
        rows
    }

    fn wrap_line(&self, line: &[char], offset: usize, rows: &mut Vec<Row>) {
        let Some(limit) = self.wrap_columns.filter(|&l| l > 0) else {
            rows.push(Row {
                start: offset,
                end: offset + line.len(),
                indent: 0,
            });
            return;
        };
        // The column each char starts at in its line, and where the line ends.
        let mut columns = Vec::with_capacity(line.len() + 1);
        let mut column = 0;
        for &c in line {
            columns.push(column);
            column += self.char_columns(c, column);
        }
        columns.push(column);
        let indentation = if self.indent_subsequent_lines {
            line.iter()
                .position(|c| !c.is_whitespace())
                .map_or(0, |first| columns[first])
        } else {
            0
        };
        let mut start = 0;
        let mut indent = 0;
        loop {
            let room = limit - indent;
            let mut end = start;
            let mut last_space = None;
            let mut text_before = false;
            while end < line.len() {
                if columns[end + 1] - columns[start] > room && end > start {
                    break;
                }
                // Only white space after some text of the row is a place to break (Sublime
                // 4215: not the indentation, nor a space a row starts with).
                if line[end].is_whitespace() {
                    if text_before {
                        last_space = Some(end);
                    }
                } else {
                    text_before = true;
                }
                end += 1;
            }
            if end >= line.len() {
                rows.push(Row {
                    start: offset + start,
                    end: offset + line.len(),
                    indent,
                });
                return;
            }
            let cut = last_space.map_or(end, |space| space + 1);
            rows.push(Row {
                start: offset + start,
                end: offset + cut,
                indent,
            });
            start = cut;
            // At least a column left for the text.
            indent = indentation.min(limit - 1);
        }
    }

    /// The column `point` is at in its line (tabs to their stops).
    fn line_column(&self, text: &str, point: usize) -> usize {
        let before: Vec<char> = text.chars().take(point).collect();
        let line_start = before
            .iter()
            .rposition(|&c| c == '\n')
            .map_or(0, |at| at + 1);
        before[line_start..]
            .iter()
            .fold(0, |column, &c| column + self.char_columns(c, column))
    }

    /// The columns the chars `start..end` (in one line) take.
    fn span(&self, text: &str, start: usize, end: usize) -> usize {
        let from = self.line_column(text, start);
        let to = text
            .chars()
            .skip(start)
            .take(end.saturating_sub(start))
            .fold(from, |column, c| column + self.char_columns(c, column));
        to - from
    }

    /// The columns `c` takes at `column` of its line.
    fn char_columns(&self, c: char, column: usize) -> usize {
        if c == '\t' {
            let size = self.tab_size.max(1);
            size - column % size
        } else {
            1
        }
    }
}
