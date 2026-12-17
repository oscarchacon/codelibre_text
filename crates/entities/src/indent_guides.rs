//! Entities: the indentation guides a view draws (`draw_indent_guides`, `indent_guide_options`),
//! as Sublime 4215 draws them (checked 2026-12-02 with screenshots of a portable copy).
//!
//! A line indented to column `n` (tabs to the next multiple of `tab_size`) has a guide at each
//! multiple of `tab_size` below `n`, from column 0. A blank line (empty or only white space) takes
//! the smaller indentation of the lines around it that are not blank, so guides run through it.
//! The active guides are those around the caret: at each guide column of the caret's line, the
//! run of lines that have that guide and hold the caret's line; `draw_active_single` keeps only
//! the innermost.

use std::ops::Range;

/// What `indent_guide_options` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuideOptions {
    /// `draw_normal`: every guide.
    pub normal: bool,
    /// `draw_active`: the guides around the caret, in the active color.
    pub active: bool,
    /// `draw_active_single`: only the innermost of those.
    pub active_single: bool,
    /// `solid`: solid lines, not stippled.
    pub solid: bool,
}

impl GuideOptions {
    pub fn parse<'a>(values: impl IntoIterator<Item = &'a str>) -> Self {
        let mut options = Self::default();
        for value in values {
            match value {
                "draw_normal" => options.normal = true,
                "draw_active" => options.active = true,
                "draw_active_single" => options.active_single = true,
                "solid" => options.solid = true,
                _ => {}
            }
        }
        options
    }
}

/// A guide on one line, at a column (Sublime's: tabs reach the next multiple of `tab_size`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guide {
    pub line: usize,
    pub column: usize,
    pub active: bool,
}

/// The guides of the lines `lines` (0-based, end excluded) that `options` draws, by line then
/// column. `caret_line` is the primary caret's line.
pub fn indent_guides(
    text: &str,
    tab_size: usize,
    lines: Range<usize>,
    caret_line: Option<usize>,
    options: GuideOptions,
) -> Vec<Guide> {
    let tab_size = tab_size.max(1);
    let indents = line_indents(text, tab_size);
    let lines = lines.start.min(indents.len())..lines.end.min(indents.len());
    // The active guides: per column, the run of lines holding the caret's line.
    let mut active: Vec<(usize, Range<usize>)> = Vec::new();
    if options.active || options.active_single {
        if let Some(caret) = caret_line.filter(|&l| l < indents.len()) {
            let mut column = 0;
            while column < indents[caret] {
                let has = |l: usize| indents[l] > column;
                let first = (0..caret)
                    .rev()
                    .take_while(|&l| has(l))
                    .last()
                    .unwrap_or(caret);
                let last = (caret + 1..indents.len())
                    .take_while(|&l| has(l))
                    .last()
                    .unwrap_or(caret);
                active.push((column, first..last + 1));
                column += tab_size;
            }
            if options.active_single && !options.active {
                active.drain(..active.len().saturating_sub(1));
            }
        }
    }
    let mut guides = Vec::new();
    for line in lines {
        let mut column = 0;
        while column < indents[line] {
            let is_active = active
                .iter()
                .any(|(c, run)| *c == column && run.contains(&line));
            if is_active || options.normal {
                guides.push(Guide {
                    line,
                    column,
                    active: is_active,
                });
            }
            column += tab_size;
        }
    }
    guides
}

/// Each line's indentation in columns, a blank line's taken from the lines around it.
fn line_indents(text: &str, tab_size: usize) -> Vec<usize> {
    let measured: Vec<Option<usize>> = text
        .split('\n')
        .map(|line| {
            let mut column = 0;
            for c in line.chars() {
                match c {
                    ' ' => column += 1,
                    '\t' => column = (column / tab_size + 1) * tab_size,
                    _ => return Some(column),
                }
            }
            None
        })
        .collect();
    let mut before = vec![0; measured.len()];
    let mut last = 0;
    for (i, indent) in measured.iter().enumerate() {
        if let Some(indent) = indent {
            last = *indent;
        }
        before[i] = last;
    }
    let mut after = 0;
    let mut indents = vec![0; measured.len()];
    for i in (0..measured.len()).rev() {
        indents[i] = match measured[i] {
            Some(indent) => {
                after = indent;
                indent
            }
            None => before[i].min(after),
        };
    }
    indents
}
