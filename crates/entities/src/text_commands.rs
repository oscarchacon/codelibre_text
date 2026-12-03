//! Text commands (Sublime's `duplicate_line`, `swap_line_up`, `toggle_comment`, …) as pure
//! functions: they take the text and the current selection, change the text, and return the
//! selection that should follow.

use std::collections::HashSet;

use crate::selection::Selection;
use crate::text::{
    byte_to_char, char_to_byte, is_word_char, line_end, line_start, selected_text, word_at,
};
use crate::view_geometry::ViewGeometry;

/// Byte range of the whole lines touched by the selection (without the last newline).
/// A selection that ends at column 0 does not include that last line, as in Sublime.
fn selected_lines(text: &str, selection: Selection) -> (usize, usize) {
    let start = char_to_byte(text, selection.start());
    let mut end = char_to_byte(text, selection.end());
    if end > start && text[..end].ends_with('\n') {
        end -= 1;
    }
    (line_start(text, start), line_end(text, end))
}

/// Start byte of every line between `start` and `end` (as returned by `selected_lines`).
fn line_starts(text: &str, start: usize, end: usize) -> Vec<usize> {
    let mut starts = vec![start];
    let mut pos = start;
    loop {
        let le = line_end(text, pos);
        if le >= end {
            return starts;
        }
        pos = le + 1;
        starts.push(pos);
    }
}

fn leading_whitespace(line: &str) -> &str {
    let n = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..n]
}

fn indent_unit(tab_size: usize, use_spaces: bool) -> String {
    if use_spaces {
        " ".repeat(tab_size)
    } else {
        "\t".into()
    }
}

fn visual_column(line_prefix: &str, tab_size: usize) -> usize {
    line_prefix.chars().fold(0, |col, c| {
        if c == '\t' {
            col + tab_size - col % tab_size
        } else {
            col + 1
        }
    })
}

/// One replacement of the byte range `start..end` with `insert`.
struct Edit {
    start: usize,
    end: usize,
    insert: String,
}

/// Applies non-overlapping edits and moves the selection along with the text.
fn apply_edits(text: &mut String, mut edits: Vec<Edit>, selection: Selection) -> Selection {
    edits.sort_by_key(|e| e.start);
    let map = |text: &str, char_pos: usize, edits: &[Edit]| -> usize {
        let pos = char_to_byte(text, char_pos);
        let mut delta: isize = 0;
        for e in edits {
            if e.end <= pos {
                delta += e.insert.len() as isize - (e.end - e.start) as isize;
            } else if e.start < pos {
                return (e.start as isize + delta) as usize + e.insert.len();
            } else {
                break;
            }
        }
        (pos as isize + delta) as usize
    };
    let anchor = map(text, selection.anchor, &edits);
    let head = map(text, selection.head, &edits);
    for e in edits.iter().rev() {
        text.replace_range(e.start..e.end, &e.insert);
    }
    Selection::new(byte_to_char(text, anchor), byte_to_char(text, head))
}

/// Replaces the selection with `insert`; the caret ends after the inserted text.
pub fn replace_selection(text: &mut String, selection: Selection, insert: &str) -> Selection {
    let start = char_to_byte(text, selection.start());
    let end = char_to_byte(text, selection.end());
    text.replace_range(start..end, insert);
    Selection::caret(selection.start() + insert.chars().count())
}

/// Sublime's `insert_snippet`: replaces the selection with `snippet`, where `$SELECTION` is the
/// selected text, `${1:default}` its default and `$1` / `$0` nothing. The first field (`$1`, else
/// `$0`) ends selected (its default) or as the caret; with no field, the caret ends after the
/// text. `\$` is a `$`; other variables stay as written. (The fields to visit with Tab:
/// [`insert_snippet_fields`].)
pub fn insert_snippet(text: &mut String, selection: Selection, snippet: &str) -> Selection {
    let (selection, _) = insert_snippet_fields(text, selection, snippet);
    selection
}

/// [`insert_snippet`], and the snippet's fields in the order Tab visits them: `$1`, `$2`… then
/// `$0` (where the caret ends; the end of the snippet when it has none). Each field is its
/// regions (several when the field is mirrored, `$1 … $1`), in chars of the new text. Nothing
/// to visit when the snippet has no numbered field.
pub fn insert_snippet_fields(
    text: &mut String,
    selection: Selection,
    snippet: &str,
) -> (Selection, Vec<Vec<(usize, usize)>>) {
    let selected = selected_text(text, selection).to_string();
    let mut out = String::new();
    let mut found = Vec::new();
    expand_snippet(
        &mut snippet.chars().peekable(),
        &selected,
        &mut out,
        &mut found,
        false,
    );
    let inserted = replace_selection(text, selection, &out);
    let start = selection.start();
    if found.is_empty() {
        return (inserted, Vec::new());
    }
    let mut numbers: Vec<u32> = found.iter().map(|(n, _, _)| *n).collect();
    // Field 0 is where the caret ends after the others: it goes last.
    numbers.sort_by_key(|n| if *n == 0 { u32::MAX } else { *n });
    numbers.dedup();
    let mut fields: Vec<Vec<(usize, usize)>> = numbers
        .iter()
        .map(|number| {
            found
                .iter()
                .filter(|(n, _, _)| n == number)
                .map(|&(_, a, b)| (start + a, start + b))
                .collect()
        })
        .collect();
    if numbers.last() != Some(&0) {
        let end = start + out.chars().count();
        fields.push(vec![(end, end)]);
    }
    let (a, b) = fields[0][0];
    (Selection::new(a, b), fields)
}

/// A completion committed with several carets (sorted by position): at each one, the `prefix`
/// typed before it (when the text there is that prefix; with `keep_prefix`, never) is replaced
/// by what `insert` puts in its place. The new selections, in the same order.
pub fn complete_at_each(
    text: &mut String,
    selections: &[Selection],
    prefix: &str,
    keep_prefix: bool,
    mut insert: impl FnMut(&mut String, Selection) -> Selection,
) -> Vec<Selection> {
    let prefix_len = prefix.chars().count();
    let mut offset: isize = 0;
    let mut new = Vec::with_capacity(selections.len());
    for selection in selections {
        let shift = |p: usize| (p as isize + offset).max(0) as usize;
        let (start, end) = (shift(selection.start()), shift(selection.end()));
        let typed = start >= prefix_len && {
            let (a, b) = (
                char_to_byte(text, start - prefix_len),
                char_to_byte(text, start),
            );
            &text[a..b] == prefix
        };
        let from = if selection.is_empty() && typed && !keep_prefix {
            start - prefix_len
        } else {
            start
        };
        let before = text.chars().count();
        new.push(insert(text, Selection::new(from, end)));
        offset += text.chars().count() as isize - before as isize;
    }
    new
}

/// Appends the expansion of `chars` to `out` until the end, or the `}` that closes a field
/// (`in_field`). `fields` gets (number, start, end) in chars of `out`.
fn expand_snippet(
    chars: &mut std::iter::Peekable<std::str::Chars>,
    selected: &str,
    out: &mut String,
    fields: &mut Vec<(u32, usize, usize)>,
    in_field: bool,
) {
    while let Some(c) = chars.next() {
        match c {
            '}' if in_field => return,
            '\\' if matches!(chars.peek(), Some('$' | '}' | '\\')) => {
                out.push(chars.next().unwrap_or(c))
            }
            '$' => {
                let braced = chars.peek() == Some(&'{');
                if braced {
                    chars.next();
                }
                let mut name = String::new();
                while let Some(&n) = chars
                    .peek()
                    .filter(|n| n.is_ascii_alphanumeric() || **n == '_')
                {
                    name.push(n);
                    chars.next();
                }
                let start = out.chars().count();
                if name == "SELECTION" || name == "TM_SELECTED_TEXT" {
                    out.push_str(selected);
                    if braced {
                        skip_to_closing_brace(chars);
                    }
                } else if let Ok(number) = name.parse::<u32>() {
                    if braced && chars.peek() == Some(&':') {
                        chars.next();
                        expand_snippet(chars, selected, out, fields, true);
                    } else if braced {
                        skip_to_closing_brace(chars);
                    }
                    fields.push((number, start, out.chars().count()));
                } else {
                    out.push('$');
                    if braced {
                        out.push('{');
                    }
                    out.push_str(&name);
                }
            }
            _ => out.push(c),
        }
    }
}

/// Skips the rest of a `${…}` (a transformation we do not apply), nested braces included.
fn skip_to_closing_brace(chars: &mut std::iter::Peekable<std::str::Chars>) {
    let mut depth = 0;
    for c in chars.by_ref() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => return,
            '}' => depth -= 1,
            _ => {}
        }
    }
}

/// Tab key: indents a multi-line selection, otherwise inserts a tab (or spaces up to the next tab stop).
pub fn insert_tab(
    text: &mut String,
    selection: Selection,
    tab_size: usize,
    use_spaces: bool,
) -> Selection {
    let (s, e) = selected_lines(text, selection);
    if text[s..e].contains('\n') {
        return indent(text, selection, tab_size, use_spaces);
    }
    let insert = if use_spaces {
        let start = char_to_byte(text, selection.start());
        let column = visual_column(&text[line_start(text, start)..start], tab_size);
        " ".repeat(tab_size - column % tab_size)
    } else {
        "\t".to_string()
    };
    replace_selection(text, selection, &insert)
}

/// Enter with `auto_indent`: keeps the indentation, adds a level after an opening bracket or a
/// trailing `:` (Python, YAML) and moves a matching closing bracket to its own line.
pub fn newline_auto_indent(
    text: &mut String,
    selection: Selection,
    tab_size: usize,
    use_spaces: bool,
) -> Selection {
    let start = char_to_byte(text, selection.start());
    let end = char_to_byte(text, selection.end());
    let ls = line_start(text, start);
    let indent = leading_whitespace(&text[ls..start]).to_string();
    let opener = text[ls..start].trim_end().chars().last();
    let closer = text[end..line_end(text, end)].trim_start().chars().next();
    let opens = matches!(opener, Some('{' | '[' | '(' | ':'));
    let pairs = matches!(
        (opener, closer),
        (Some('{'), Some('}')) | (Some('['), Some(']')) | (Some('('), Some(')'))
    );

    if opens {
        let inner = format!("{indent}{}", indent_unit(tab_size, use_spaces));
        let insert = if pairs {
            format!("\n{inner}\n{indent}")
        } else {
            format!("\n{inner}")
        };
        replace_selection(text, selection, &insert);
        Selection::caret(selection.start() + 1 + inner.chars().count())
    } else {
        replace_selection(text, selection, &format!("\n{indent}"))
    }
}

pub fn indent(
    text: &mut String,
    selection: Selection,
    tab_size: usize,
    use_spaces: bool,
) -> Selection {
    let (s, e) = selected_lines(text, selection);
    let unit = indent_unit(tab_size, use_spaces);
    let single_line = s == e;
    let edits = line_starts(text, s, e)
        .into_iter()
        .filter(|&pos| single_line || line_end(text, pos) > pos)
        .map(|pos| Edit {
            start: pos,
            end: pos,
            insert: unit.clone(),
        })
        .collect();
    apply_edits(text, edits, selection)
}

pub fn unindent(text: &mut String, selection: Selection, tab_size: usize) -> Selection {
    let (s, e) = selected_lines(text, selection);
    let edits = line_starts(text, s, e)
        .into_iter()
        .filter_map(|pos| {
            let line = &text[pos..line_end(text, pos)];
            let remove = if line.starts_with('\t') {
                1
            } else {
                line.chars()
                    .take(tab_size)
                    .take_while(|c| *c == ' ')
                    .count()
            };
            (remove > 0).then(|| Edit {
                start: pos,
                end: pos + remove,
                insert: String::new(),
            })
        })
        .collect();
    apply_edits(text, edits, selection)
}

/// Duplicates the selected lines (or the selected text, if any) below.
pub fn duplicate_line(text: &mut String, selection: Selection) -> Selection {
    if !selection.is_empty() {
        let copy = selected_text(text, selection).to_string();
        let at = char_to_byte(text, selection.end());
        text.insert_str(at, &copy);
        return selection;
    }
    let (s, e) = selected_lines(text, selection);
    let block = format!("{}\n", &text[s..e]);
    let shift = block.chars().count();
    text.insert_str(s, &block);
    Selection::new(selection.anchor + shift, selection.head + shift)
}

/// Moves the selected lines one line up or down. Returns `None` at the top/bottom.
pub fn swap_line(text: &mut String, selection: Selection, up: bool) -> Option<Selection> {
    let (s, e) = selected_lines(text, selection);
    let block = text[s..e].to_string();
    if up {
        if s == 0 {
            return None;
        }
        let ps = line_start(text, s - 1);
        let previous = text[ps..s - 1].to_string();
        text.replace_range(ps..e, &format!("{block}\n{previous}"));
        let shift = previous.chars().count() + 1;
        Some(Selection::new(
            selection.anchor - shift,
            selection.head - shift,
        ))
    } else {
        if e >= text.len() {
            return None;
        }
        let ne = line_end(text, e + 1);
        let next = text[e + 1..ne].to_string();
        text.replace_range(s..ne, &format!("{next}\n{block}"));
        let shift = next.chars().count() + 1;
        Some(Selection::new(
            selection.anchor + shift,
            selection.head + shift,
        ))
    }
}

pub fn delete_line(text: &mut String, selection: Selection) -> Selection {
    let (s, e) = selected_lines(text, selection);
    let (from, to) = if e < text.len() {
        (s, e + 1)
    } else if s > 0 {
        (s - 1, e)
    } else {
        (s, e)
    };
    text.replace_range(from..to, "");
    let caret = line_start(text, from.min(text.len()));
    Selection::caret(byte_to_char(text, caret))
}

/// Opens a new line after (or before) the current one with the same indentation.
pub fn add_line(text: &mut String, selection: Selection, before: bool) -> Selection {
    let (s, e) = selected_lines(text, selection);
    let indent = leading_whitespace(&text[s..e]).to_string();
    if before {
        text.insert_str(s, &format!("{indent}\n"));
        Selection::caret(byte_to_char(text, s + indent.len()))
    } else {
        text.insert_str(e, &format!("\n{indent}"));
        Selection::caret(byte_to_char(text, e + 1 + indent.len()))
    }
}

/// Deletes from the caret to the end (or start) of the line.
pub fn delete_to_line_edge(text: &mut String, selection: Selection, to_end: bool) -> Selection {
    if !selection.is_empty() {
        return replace_selection(text, selection, "");
    }
    let caret = char_to_byte(text, selection.head);
    let (from, to) = if to_end {
        let le = line_end(text, caret);
        // At the end of a line, delete the newline (joins with the next line).
        (
            caret,
            if le == caret {
                (le + 1).min(text.len())
            } else {
                le
            },
        )
    } else {
        (line_start(text, caret), caret)
    };
    text.replace_range(from..to, "");
    Selection::caret(byte_to_char(text, from))
}

/// Selects whole lines; repeating extends the selection by one more line.
pub fn expand_selection_to_line(text: &str, selection: Selection) -> Selection {
    let (s, e) = selected_lines(text, selection);
    let full_end = if e < text.len() { e + 1 } else { e };
    let (start, end) = (byte_to_char(text, s), byte_to_char(text, full_end));
    if selection.start() == start && selection.end() == end && full_end < text.len() {
        let next_end = line_end(text, full_end);
        let next_end = if next_end < text.len() {
            next_end + 1
        } else {
            next_end
        };
        return Selection::new(start, byte_to_char(text, next_end));
    }
    Selection::new(start, end)
}

/// `expand_selection {"to": "line_prev"}` (Alt+L): whole lines with the caret at the top;
/// repeating adds the line above.
pub fn expand_selection_to_line_upward(text: &str, selection: Selection) -> Selection {
    let (s, e) = selected_lines(text, selection);
    let full_end = if e < text.len() { e + 1 } else { e };
    let (start, end) = (byte_to_char(text, s), byte_to_char(text, full_end));
    if selection.start() == start && selection.end() == end && s > 0 {
        return Selection::new(end, byte_to_char(text, line_start(text, s - 1)));
    }
    Selection::new(end, start)
}

/// `expand_selection {"to": "line_without_eol"}` (and `line_strict`): the selected lines without
/// their final newline.
pub fn expand_selection_to_line_content(text: &str, selection: Selection) -> Selection {
    let (s, e) = selected_lines(text, selection);
    Selection::new(byte_to_char(text, s), byte_to_char(text, e))
}

const BRACKETS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

/// The innermost brackets around the chars `start..end`: the positions of the opening and the
/// closing bracket. (Brackets inside strings and comments count too: there are no scopes here.)
fn enclosing_brackets(chars: &[char], start: usize, end: usize) -> Option<(usize, usize)> {
    let mut closed = Vec::new();
    for open in (0..start.min(chars.len())).rev() {
        let c = chars[open];
        if BRACKETS.iter().any(|&(_, close)| close == c) {
            closed.push(c);
        } else if let Some(&(_, close)) = BRACKETS.iter().find(|&&(o, _)| o == c) {
            if closed.last() == Some(&close) {
                closed.pop();
            } else if let Some(close_at) = matching_close(chars, open) {
                if close_at >= end {
                    return Some((open, close_at));
                }
            }
        }
    }
    None
}

/// The bracket that opens the one at `close`.
fn matching_open(chars: &[char], close: usize) -> Option<usize> {
    let (o, c) = *BRACKETS.iter().find(|&&(_, c)| c == chars[close])?;
    let mut depth = 0usize;
    for i in (0..close).rev() {
        if chars[i] == c {
            depth += 1;
        } else if chars[i] == o {
            if depth == 0 {
                return Some(i);
            }
            depth -= 1;
        }
    }
    None
}

/// `move_to {"to": "brackets"}` (Ctrl+M): where the caret at `head` goes. Next to a bracket, to
/// the same side of the one that matches it (just inside or just outside the pair); otherwise
/// to the closing bracket of the brackets around it. `None` when there are none.
fn bracket_target(text: &str, head: usize) -> Option<usize> {
    let chars: Vec<char> = text.chars().collect();
    let is_open = |i: usize| BRACKETS.iter().any(|&(o, _)| chars.get(i) == Some(&o));
    let is_close = |i: usize| BRACKETS.iter().any(|&(_, c)| chars.get(i) == Some(&c));
    if head > 0 && is_open(head - 1) {
        return matching_close(&chars, head - 1);
    }
    if is_close(head) {
        return matching_open(&chars, head).map(|o| o + 1);
    }
    if is_open(head) {
        return matching_close(&chars, head).map(|c| c + 1);
    }
    if head > 0 && is_close(head - 1) {
        return matching_open(&chars, head - 1);
    }
    enclosing_brackets(&chars, head, head).map(|(_, close)| close)
}

/// The bracket that closes the one at `open`.
fn matching_close(chars: &[char], open: usize) -> Option<usize> {
    let (o, c) = *BRACKETS.iter().find(|&&(o, _)| o == chars[open])?;
    let mut depth = 0usize;
    for (i, &ch) in chars.iter().enumerate().skip(open + 1) {
        if ch == o {
            depth += 1;
        } else if ch == c {
            if depth == 0 {
                return Some(i);
            }
            depth -= 1;
        }
    }
    None
}

/// `expand_selection {"to": "brackets"}` (Ctrl+Shift+M): the text inside the nearest brackets,
/// then the brackets too, then the next brackets out.
pub fn expand_selection_to_brackets(text: &str, selection: Selection) -> Selection {
    let chars: Vec<char> = text.chars().collect();
    let (start, end) = (selection.start(), selection.end());
    match enclosing_brackets(&chars, start, end) {
        Some((open, close)) if (start, end) == (open + 1, close) => Selection::new(open, close + 1),
        Some((open, close)) => Selection::new(open + 1, close),
        None => selection,
    }
}

/// `expand_selection {"to": "indentation"}`: the lines around the selection indented at least as
/// much as it (blank lines in between included); repeating goes out one indentation level.
pub fn expand_selection_to_indentation(
    text: &str,
    selection: Selection,
    tab_size: usize,
) -> Selection {
    let lines: Vec<(usize, usize)> = line_starts(text, 0, text.len())
        .into_iter()
        .map(|s| (s, line_end(text, s)))
        .collect();
    let indent = |i: usize| {
        let line = &text[lines[i].0..lines[i].1];
        (!line.trim().is_empty()).then(|| visual_column(leading_whitespace(line), tab_size))
    };
    let line_of = |byte: usize| lines.partition_point(|&(s, _)| s <= byte) - 1;
    let (s, e) = selected_lines(text, selection);
    let (first, last) = (line_of(s), line_of(e));
    // On blank lines only, the next line with text (or else the previous one) decides.
    let mut level = (first..=last)
        .filter_map(indent)
        .min()
        .or_else(|| (last + 1..lines.len()).find_map(indent))
        .or_else(|| (0..first).rev().find_map(indent))
        .unwrap_or(0);
    loop {
        let fits = |i: usize| indent(i).is_none_or(|n| n >= level);
        let (mut top, mut bottom) = (first, last);
        while top > 0 && fits(top - 1) {
            top -= 1;
        }
        while bottom + 1 < lines.len() && fits(bottom + 1) {
            bottom += 1;
        }
        while top < bottom && indent(top).is_none() {
            top += 1;
        }
        while bottom > top && indent(bottom).is_none() {
            bottom -= 1;
        }
        let block = Selection::new(
            byte_to_char(text, lines[top].0),
            byte_to_char(text, lines[bottom].1),
        );
        if (block.start(), block.end()) != (selection.start(), selection.end()) || level == 0 {
            return block;
        }
        // Already the whole block: go out to the indentation of the lines around it.
        let outer = [
            top.checked_sub(1),
            Some(bottom + 1).filter(|&b| b < lines.len()),
        ]
        .into_iter()
        .flatten()
        .filter_map(indent)
        .filter(|&n| n < level)
        .max();
        level = outer.unwrap_or(0);
    }
}

/// The quotes around the chars `start..end` on one line, as (opening quote, closing quote).
fn enclosing_quotes(chars: &[char], start: usize, end: usize) -> Option<(usize, usize)> {
    let line_begin = chars[..start]
        .iter()
        .rposition(|&c| c == '\n')
        .map_or(0, |i| i + 1);
    let line_end = chars[end..]
        .iter()
        .position(|&c| c == '\n')
        .map_or(chars.len(), |i| end + i);
    let mut best: Option<(usize, usize)> = None;
    for quote in ['"', '\'', '`'] {
        let mut open = None;
        let mut i = line_begin;
        while i < line_end {
            if chars[i] == '\\' {
                i += 2;
                continue;
            }
            if chars[i] == quote {
                match open {
                    None => open = Some(i),
                    Some(o) => {
                        if o < start && i >= end && best.is_none_or(|(b, _)| o > b) {
                            best = Some((o, i));
                        }
                        open = None;
                    }
                }
            }
            i += 1;
        }
    }
    best
}

/// `expand_selection {"to": "smart"}` (Ctrl+Shift+A): the next bigger unit around the selection:
/// word, the inside of quotes or brackets, then with the quotes or brackets, the line, the
/// indentation block, the whole text.
pub fn expand_selection_smart(text: &str, selection: Selection, tab_size: usize) -> Selection {
    let chars: Vec<char> = text.chars().collect();
    let (start, end) = (selection.start(), selection.end());
    let mut candidates = vec![word_at(text, start), word_at(text, end)];
    if let Some((open, close)) = enclosing_quotes(&chars, start, end) {
        candidates.extend([
            Selection::new(open + 1, close),
            Selection::new(open, close + 1),
        ]);
    }
    let (mut from, mut to) = (start, end);
    while let Some((open, close)) = enclosing_brackets(&chars, from, to) {
        candidates.extend([
            Selection::new(open + 1, close),
            Selection::new(open, close + 1),
        ]);
        (from, to) = (open, close + 1);
    }
    candidates.push(expand_selection_to_line_content(text, selection));
    candidates.push(expand_selection_to_line(text, selection));
    candidates.push(expand_selection_to_indentation(text, selection, tab_size));
    candidates.push(Selection::new(0, chars.len()));
    candidates
        .into_iter()
        .filter(|c| c.start() <= start && c.end() >= end && c.len() > selection.len())
        .min_by_key(|c| c.len())
        .unwrap_or(selection)
}

/// Joins the selected lines (or the current line with the next one) with single spaces.
pub fn join_lines(text: &mut String, selection: Selection) -> Selection {
    let (s, mut e) = selected_lines(text, selection);
    if !text[s..e].contains('\n') {
        if e >= text.len() {
            return selection;
        }
        e = line_end(text, e + 1);
    }
    let mut edits = Vec::new();
    for (i, _) in text[s..e].match_indices('\n') {
        let newline = s + i;
        let next = &text[newline + 1..];
        let next_ws = next.len() - next.trim_start_matches([' ', '\t']).len();
        let trailing_ws =
            text[..newline].len() - text[..newline].trim_end_matches([' ', '\t']).len();
        let next_is_empty = next[next_ws..].starts_with('\n') || next_ws == next.len();
        edits.push(Edit {
            start: newline - trailing_ws,
            end: newline + 1 + next_ws,
            insert: if next_is_empty {
                String::new()
            } else {
                " ".into()
            },
        });
    }
    apply_edits(text, edits, selection)
}

pub enum Case {
    Upper,
    Lower,
    Title,
    Swap,
}

/// Changes the case of the selection (or of the word under the caret).
pub fn change_case(text: &mut String, selection: Selection, case: Case) -> Selection {
    let selection = if selection.is_empty() {
        word_at(text, selection.head)
    } else {
        selection
    };
    let source = selected_text(text, selection).to_string();
    let changed: String = match case {
        Case::Upper => source.to_uppercase(),
        Case::Lower => source.to_lowercase(),
        Case::Swap => source
            .chars()
            .map(|c| {
                if c.is_uppercase() {
                    c.to_lowercase().collect::<String>()
                } else {
                    c.to_uppercase().collect()
                }
            })
            .collect(),
        Case::Title => {
            let mut inside_word = false;
            source
                .chars()
                .map(|c| {
                    let s: String = if inside_word {
                        c.to_lowercase().collect()
                    } else {
                        c.to_uppercase().collect()
                    };
                    inside_word = is_word_char(c);
                    s
                })
                .collect()
        }
    };
    let start = char_to_byte(text, selection.start());
    let end = char_to_byte(text, selection.end());
    text.replace_range(start..end, &changed);
    Selection::new(
        selection.start(),
        selection.start() + changed.chars().count(),
    )
}

/// Swaps the characters around the caret.
pub fn transpose(text: &mut String, selection: Selection) -> Option<Selection> {
    if !selection.is_empty() || selection.head == 0 {
        return None;
    }
    let mut chars: Vec<char> = text.chars().collect();
    let at = selection.head.min(chars.len() - 1);
    if at == 0 {
        return None;
    }
    chars.swap(at - 1, at);
    *text = chars.into_iter().collect();
    Some(Selection::caret(at + 1))
}

/// Line and block comment markers for a syntax name.
/// (Sublime reads them from `Comments.tmPreferences`; these are the common ones.)
pub fn comment_tokens(
    syntax: &str,
) -> (Option<&'static str>, Option<(&'static str, &'static str)>) {
    match syntax.to_lowercase().as_str() {
        "python"
        | "ruby"
        | "perl"
        | "yaml"
        | "toml"
        | "makefile"
        | "r"
        | "dockerfile"
        | "powershell"
        | "coffeescript"
        | "nim"
        | "elixir"
        | "julia"
        | "cmake"
        | "nginx"
        | "git ignore"
        | "git config"
        | "bourne again shell (bash)"
        | "shell-unix-generic"
        | "shell script" => (Some("# "), None),
        "sql" | "lua" | "haskell" | "ada" | "elm" => (Some("-- "), None),
        "lisp" | "clojure" | "scheme" | "ini" | "assembly" | "asm" => (Some("; "), None),
        "latex" | "tex" | "erlang" | "matlab" | "bibtex" => (Some("% "), None),
        "batch file" => (Some("REM "), None),
        "vimscript" | "viml" => (Some("\" "), None),
        "html" | "xml" | "markdown" | "multimarkdown" | "vue component" | "svg" => {
            (None, Some(("<!--", "-->")))
        }
        "css" => (None, Some(("/*", "*/"))),
        "plain text" => (None, None),
        _ => (Some("// "), Some(("/*", "*/"))),
    }
}

/// Syntaxes whose blocks are marked by brackets, the ones `reindent` knows how to indent.
/// (Sublime reads indentation rules from `.tmPreferences`.) Python is not here on purpose: its
/// indentation is the meaning of the code, and cannot be worked out from the text.
const BRACKET_SYNTAXES: &[&str] = &[
    "c",
    "c++",
    "c#",
    "java",
    "javascript",
    "javascript (babel)",
    "typescript",
    "typescriptreact",
    "tsx",
    "jsx",
    "rust",
    "go",
    "css",
    "scss",
    "sass",
    "less",
    "json",
    "php",
    "swift",
    "kotlin",
    "scala",
    "objective-c",
    "objective-c++",
    "dart",
    "d",
    "groovy",
    "graphql",
    "glsl",
];

/// Syntaxes with lines that stay at the left margin whatever the depth (`#include`).
const PREPROCESSOR_SYNTAXES: &[&str] = &["c", "c++", "c#", "objective-c", "objective-c++", "glsl"];

pub fn can_reindent(syntax: &str) -> bool {
    BRACKET_SYNTAXES.contains(&syntax.to_lowercase().as_str())
}

/// The brackets of one line, outside strings and comments.
#[derive(Default)]
struct LineBrackets {
    /// Closers before anything else: the line itself goes one level out (`} else {`).
    leading_closers: isize,
    opens: isize,
    closes: isize,
    /// The line starts inside a block comment.
    starts_in_comment: bool,
}

/// Reads a text line by line, remembering whether a block comment is open.
struct BracketScanner {
    line_comment: Option<&'static str>,
    block_comment: Option<(&'static str, &'static str)>,
    /// In Rust a `'` also starts a lifetime, which never closes.
    lifetimes: bool,
    in_block_comment: bool,
}

impl BracketScanner {
    fn new(syntax: &str) -> Self {
        let (line_comment, block_comment) = comment_tokens(syntax);
        Self {
            line_comment: line_comment.map(str::trim_end),
            block_comment,
            lifetimes: syntax.eq_ignore_ascii_case("rust"),
            in_block_comment: false,
        }
    }

    fn scan(&mut self, line: &str) -> LineBrackets {
        let mut brackets = LineBrackets {
            starts_in_comment: self.in_block_comment,
            ..Default::default()
        };
        let mut only_closers = true;
        let mut rest = line;
        while let Some(c) = rest.chars().next() {
            if self.in_block_comment {
                let close = self.block_comment.map_or("", |(_, close)| close);
                match rest.find(close) {
                    Some(at) => {
                        self.in_block_comment = false;
                        rest = &rest[at + close.len()..];
                        continue;
                    }
                    None => break,
                }
            }
            if self
                .line_comment
                .is_some_and(|token| rest.starts_with(token))
            {
                break;
            }
            if let Some(after) = self
                .block_comment
                .and_then(|(open, _)| rest.strip_prefix(open))
            {
                self.in_block_comment = true;
                rest = after;
                continue;
            }
            rest = &rest[c.len_utf8()..];
            match c {
                '"' | '`' | '\'' => {
                    only_closers = false;
                    rest = skip_string(c, rest, self.lifetimes);
                }
                '{' | '(' | '[' => {
                    only_closers = false;
                    brackets.opens += 1;
                }
                '}' | ')' | ']' => {
                    brackets.closes += 1;
                    brackets.leading_closers += isize::from(only_closers);
                }
                c if c.is_whitespace() => {}
                _ => only_closers = false,
            }
        }
        brackets
    }
}

/// What follows a string that started just before `rest`; strings end with their line.
fn skip_string(quote: char, rest: &str, lifetimes: bool) -> &str {
    if quote == '\'' && lifetimes {
        let mut chars = rest.chars();
        let is_char = matches!(
            (chars.next(), chars.next()),
            (Some('\\'), _) | (_, Some('\''))
        );
        if !is_char {
            return rest;
        }
    }
    let mut chars = rest.char_indices();
    while let Some((at, c)) = chars.next() {
        if c == '\\' {
            chars.next();
        } else if c == quote {
            return &rest[at + c.len_utf8()..];
        }
    }
    ""
}

/// Sublime's `reindent`: each selected line gets the indentation of its bracket depth. With no
/// selection, the caret's line, or every line with `whole_file`. Blank lines and comment blocks
/// stay as they are. With `force` false, so do lines that have some indentation already. `None`
/// when nothing changed or the syntax has no rules ([`can_reindent`]).
pub fn reindent(
    text: &mut String,
    selection: Selection,
    syntax: &str,
    indent: (usize, bool),
    whole_file: bool,
    force: bool,
) -> Option<Selection> {
    if !can_reindent(syntax) {
        return None;
    }
    let (start, end) = if selection.is_empty() && whole_file {
        (0, text.len())
    } else {
        selected_lines(text, selection)
    };
    let preprocessor = PREPROCESSOR_SYNTAXES.contains(&syntax.to_lowercase().as_str());
    let unit = indent_unit(indent.0, indent.1);
    let mut scanner = BracketScanner::new(syntax);
    let mut depth: isize = 0;
    let mut edits = Vec::new();
    for pos in line_starts(text, 0, end) {
        let line = &text[pos..line_end(text, pos)];
        let brackets = scanner.scan(line);
        let content = line.trim_start_matches([' ', '\t']);
        let old_indent = &line[..line.len() - content.len()];
        let keep = content.is_empty()
            || brackets.starts_in_comment
            || (preprocessor && content.starts_with('#'))
            || (!force && !old_indent.is_empty());
        if pos >= start && !keep {
            let wanted = unit.repeat((depth - brackets.leading_closers).max(0) as usize);
            if wanted != old_indent {
                edits.push(Edit {
                    start: pos,
                    end: pos + old_indent.len(),
                    insert: wanted,
                });
            }
        }
        depth = (depth + brackets.opens - brackets.closes).max(0);
    }
    (!edits.is_empty()).then(|| apply_edits(text, edits, selection))
}

/// Comments or uncomments the selected lines (`block = false`) or the selection (`block = true`).
pub fn toggle_comment(
    text: &mut String,
    selection: Selection,
    syntax: &str,
    block: bool,
) -> Option<Selection> {
    match (block, comment_tokens(syntax)) {
        (false, (Some(token), _)) => Some(toggle_line_comment(text, selection, token)),
        (_, (_, Some((open, close)))) => Some(toggle_block_comment(text, selection, open, close)),
        (true, (Some(token), None)) => Some(toggle_line_comment(text, selection, token)),
        _ => None,
    }
}

fn toggle_line_comment(text: &mut String, selection: Selection, token: &str) -> Selection {
    let (s, e) = selected_lines(text, selection);
    let bare = token.trim_end();
    let lines: Vec<(usize, &str)> = line_starts(text, s, e)
        .into_iter()
        .map(|pos| (pos, &text[pos..line_end(text, pos)]))
        .collect();
    let non_empty: Vec<&(usize, &str)> =
        lines.iter().filter(|(_, l)| !l.trim().is_empty()).collect();
    let all_commented = !non_empty.is_empty()
        && non_empty
            .iter()
            .all(|(_, l)| l.trim_start().starts_with(bare));

    let mut edits = Vec::new();
    if all_commented {
        for (pos, line) in &non_empty {
            let ws = leading_whitespace(line).len();
            let len = if line[ws..].starts_with(token) {
                token.len()
            } else {
                bare.len()
            };
            edits.push(Edit {
                start: pos + ws,
                end: pos + ws + len,
                insert: String::new(),
            });
        }
    } else {
        // Comment markers go at the smallest indentation, so the block stays aligned.
        let min_indent = non_empty
            .iter()
            .map(|(_, l)| leading_whitespace(l).len())
            .min()
            .unwrap_or(0);
        for (pos, line) in &lines {
            if line.trim().is_empty() && !non_empty.is_empty() {
                continue;
            }
            let at = min_indent.min(line.len());
            edits.push(Edit {
                start: pos + at,
                end: pos + at,
                insert: token.to_string(),
            });
        }
    }
    apply_edits(text, edits, selection)
}

fn toggle_block_comment(
    text: &mut String,
    selection: Selection,
    open: &str,
    close: &str,
) -> Selection {
    let (s, e) = if selection.is_empty() {
        let (s, e) = selected_lines(text, selection);
        (s + leading_whitespace(&text[s..e]).len(), e)
    } else {
        (
            char_to_byte(text, selection.start()),
            char_to_byte(text, selection.end()),
        )
    };
    let region = &text[s..e];
    let trimmed = region.trim();
    let edits = if trimmed.starts_with(open)
        && trimmed.ends_with(close)
        && trimmed.len() >= open.len() + close.len()
    {
        let open_start = s + (region.len() - region.trim_start().len());
        let close_end = e - (region.len() - region.trim_end().len());
        let mut open_end = open_start + open.len();
        if text[open_end..].starts_with(' ') {
            open_end += 1;
        }
        let mut close_start = close_end - close.len();
        if close_start > open_end && text[..close_start].ends_with(' ') {
            close_start -= 1;
        }
        vec![
            Edit {
                start: open_start,
                end: open_end,
                insert: String::new(),
            },
            Edit {
                start: close_start,
                end: close_end,
                insert: String::new(),
            },
        ]
    } else {
        vec![
            Edit {
                start: s,
                end: s,
                insert: format!("{open} "),
            },
            Edit {
                start: e,
                end: e,
                insert: format!(" {close}"),
            },
        ]
    };
    apply_edits(text, edits, selection)
}

pub enum LineOrder {
    Sort { case_sensitive: bool },
    Reverse,
    Unique,
}

/// Sorts / reverses / de-duplicates the selected lines, or the whole text if nothing is selected.
pub fn reorder_lines(text: &mut String, selection: Selection, order: LineOrder) -> Selection {
    let (s, e) = if selection.is_empty() {
        (0, text.len())
    } else {
        selected_lines(text, selection)
    };
    let region = &text[s..e];
    let trailing_newline = region.ends_with('\n');
    let mut lines: Vec<&str> = region.lines().collect();
    match order {
        LineOrder::Sort {
            case_sensitive: true,
        } => lines.sort(),
        LineOrder::Sort {
            case_sensitive: false,
        } => lines.sort_by_key(|l| l.to_lowercase()),
        LineOrder::Reverse => lines.reverse(),
        LineOrder::Unique => {
            let mut seen = HashSet::new();
            lines.retain(|l| seen.insert(*l));
        }
    }
    let mut reordered = lines.join("\n");
    if trailing_newline {
        reordered.push('\n');
    }
    text.replace_range(s..e, &reordered);
    if selection.is_empty() {
        Selection::caret(selection.head.min(text.chars().count()))
    } else {
        Selection::new(
            byte_to_char(text, s),
            byte_to_char(text, s + reordered.len()),
        )
    }
}

pub fn trim_trailing_whitespace(text: &mut String, selection: Selection) -> Selection {
    trim_trailing_whitespace_with(text, selection, &TrimOptions::default())
}

/// Which lines `trim_trailing_white_space` may change (Sublime's `only_modified` and
/// `trim_on_caret` arguments).
#[derive(Debug, Clone, Copy)]
pub struct TrimOptions<'a> {
    /// Only lines that are not in this text (the last saved version), i.e. lines the user changed.
    pub only_modified_since: Option<&'a str>,
    /// Also trim the line with the caret.
    pub trim_on_caret: bool,
}

impl Default for TrimOptions<'_> {
    fn default() -> Self {
        Self {
            only_modified_since: None,
            trim_on_caret: true,
        }
    }
}

/// Indices of the lines of `text` that are not in `saved` (each saved line matches once).
fn modified_lines(text: &str, saved: &str) -> HashSet<usize> {
    let mut unmatched: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for line in saved.split('\n') {
        *unmatched.entry(line).or_default() += 1;
    }
    text.split('\n')
        .enumerate()
        .filter_map(|(i, line)| match unmatched.get_mut(line) {
            Some(count) if *count > 0 => {
                *count -= 1;
                None
            }
            _ => Some(i),
        })
        .collect()
}

pub fn trim_trailing_whitespace_with(
    text: &mut String,
    selection: Selection,
    options: &TrimOptions,
) -> Selection {
    let modified = options
        .only_modified_since
        .map(|saved| modified_lines(text, saved));
    let caret_line = text[..char_to_byte(text, selection.head)]
        .matches('\n')
        .count();
    let edits = line_starts(text, 0, text.len())
        .into_iter()
        .enumerate()
        .filter(|&(i, _)| {
            modified.as_ref().is_none_or(|m| m.contains(&i))
                && (options.trim_on_caret || i != caret_line)
        })
        .filter_map(|(_, pos)| {
            let le = line_end(text, pos);
            let kept = text[pos..le].trim_end_matches([' ', '\t']).len();
            (pos + kept < le).then(|| Edit {
                start: pos + kept,
                end: le,
                insert: String::new(),
            })
        })
        .collect();
    apply_edits(text, edits, selection)
}

/// Converts leading indentation to spaces (`to_spaces`) or to tabs.
pub fn convert_indentation(
    text: &mut String,
    selection: Selection,
    tab_size: usize,
    to_spaces: bool,
) -> Selection {
    let edits = line_starts(text, 0, text.len())
        .into_iter()
        .filter_map(|pos| {
            let ws = leading_whitespace(&text[pos..line_end(text, pos)]);
            let width = visual_column(ws, tab_size);
            let replacement = if to_spaces {
                " ".repeat(width)
            } else {
                format!(
                    "{}{}",
                    "\t".repeat(width / tab_size),
                    " ".repeat(width % tab_size)
                )
            };
            (replacement != ws).then(|| Edit {
                start: pos,
                end: pos + ws.len(),
                insert: replacement,
            })
        })
        .collect();
    apply_edits(text, edits, selection)
}

/// Typing with several selections (Ctrl+D): each one is replaced by `insert`.
/// `selections` are sorted by position; the carets come back in the same order.
pub fn replace_selections(
    text: &mut String,
    selections: &[Selection],
    insert: &str,
) -> Vec<Selection> {
    let ranges: Vec<(usize, usize)> = selections.iter().map(|s| (s.start(), s.end())).collect();
    replace_char_ranges(text, &ranges, insert)
}

/// Backspace (Delete when `forward`) at every selection: removes the selected text, or the
/// character before (after) an empty selection.
pub fn delete_at_selections(
    text: &mut String,
    selections: &[Selection],
    forward: bool,
) -> Vec<Selection> {
    let len = text.chars().count();
    let ranges: Vec<(usize, usize)> = selections
        .iter()
        .map(|s| match (s.is_empty(), forward) {
            (false, _) => (s.start(), s.end()),
            (true, false) => (s.head.saturating_sub(1), s.head),
            (true, true) => (s.head, (s.head + 1).min(len)),
        })
        .collect();
    replace_char_ranges(text, &ranges, "")
}

/// `delete_word` at every selection: removes the selected text, or from the caret to the next
/// (or previous) word boundary — the blanks before the caret go too when deleting backwards.
pub fn delete_word_at_selections(
    text: &mut String,
    selections: &[Selection],
    forward: bool,
) -> Vec<Selection> {
    let ranges: Vec<(usize, usize)> = selections
        .iter()
        .map(|s| {
            if s.is_empty() {
                let at = word_boundary(text, s.head, forward, !forward);
                (s.head.min(at), s.head.max(at))
            } else {
                (s.start(), s.end())
            }
        })
        .collect();
    replace_char_ranges(text, &ranges, "")
}

/// Replaces sorted char ranges with `insert`; a range overlapping the previous one is cut to fit.
fn replace_char_ranges(
    text: &mut String,
    ranges: &[(usize, usize)],
    insert: &str,
) -> Vec<Selection> {
    let ranges: Vec<(usize, usize, &str)> = ranges.iter().map(|&(s, e)| (s, e, insert)).collect();
    replace_char_ranges_each(text, &ranges)
}

/// Each selection (sorted by position) replaced by its own text, `pieces[i]` for the i-th (a
/// paste of as many lines as there are selections); a caret after each.
pub fn replace_selections_each(
    text: &mut String,
    selections: &[Selection],
    pieces: &[&str],
) -> Vec<Selection> {
    let ranges: Vec<(usize, usize, &str)> = selections
        .iter()
        .zip(pieces)
        .map(|(s, &piece)| (s.start(), s.end(), piece))
        .collect();
    replace_char_ranges_each(text, &ranges)
}

/// Replaces sorted char ranges, each with its text; a range overlapping the previous one is cut
/// to fit. A caret after each inserted text.
pub(crate) fn replace_char_ranges_each(
    text: &mut String,
    ranges: &[(usize, usize, &str)],
) -> Vec<Selection> {
    let added: usize = ranges.iter().map(|(_, _, insert)| insert.len()).sum();
    let mut out = String::with_capacity(text.len() + added);
    let mut carets = Vec::with_capacity(ranges.len());
    let (mut copied_char, mut copied_byte) = (0, 0);
    let mut shift = 0isize;
    for &(start, end, insert) in ranges {
        let inserted = insert.chars().count();
        let start = start.max(copied_char);
        let end = end.max(start);
        let (start_byte, end_byte) = (char_to_byte(text, start), char_to_byte(text, end));
        out.push_str(&text[copied_byte..start_byte]);
        out.push_str(insert);
        carets.push(Selection::caret(
            (start as isize + shift) as usize + inserted,
        ));
        shift += inserted as isize - (end - start) as isize;
        (copied_char, copied_byte) = (end, end_byte);
    }
    out.push_str(&text[copied_byte..]);
    *text = out;
    carets
}

/// [`move_to`] in a view that wraps lines: `bol` and `eol` go to the ends of the row drawn
/// (`bol` on a line's first row does as on a line). Without wrap, the same as [`move_to`].
pub fn move_to_in_view(
    text: &str,
    selection: Selection,
    to: &str,
    extend: bool,
    geometry: &ViewGeometry,
) -> Option<Selection> {
    let row = geometry.wrapped_row(text, selection.head);
    match (to, row) {
        ("bol", Some((start, _))) if !is_line_start(text, start) => {
            Some(moved(selection, start, extend))
        }
        ("eol", Some((start, end))) => Some(moved(selection, row_end(text, start, end), extend)),
        _ => move_to(text, selection, to, extend),
    }
}

/// Whether the char `point` starts a line.
fn is_line_start(text: &str, point: usize) -> bool {
    point == 0 || text.chars().nth(point - 1) == Some('\n')
}

/// Where a caret at the end of a row stays on it: a wrapped row (not its line's last) ends at the
/// space it broke after, which is where the next row begins, so the caret goes before that space.
fn row_end(text: &str, start: usize, end: usize) -> usize {
    let line_goes_on = text.chars().nth(end).is_some_and(|c| c != '\n');
    let space_before = end > start && text.chars().nth(end - 1).is_some_and(char::is_whitespace);
    if line_goes_on && space_before {
        end - 1
    } else {
        end
    }
}

/// Sublime's `move_to`: where the selection's moving end goes for `to` (`bol` is the first char of
/// the line, or its start when already there). `None` for targets not supported.
pub fn move_to(text: &str, selection: Selection, to: &str, extend: bool) -> Option<Selection> {
    let head = char_to_byte(text, selection.head);
    let (start, end) = (line_start(text, head), line_end(text, head));
    let target = match to {
        "bof" => 0,
        "eof" => text.len(),
        "hardbol" => start,
        "eol" | "hardeol" => end,
        "bol" => {
            let first = start + text[start..end].len() - text[start..end].trim_start().len();
            if head == first {
                start
            } else {
                first
            }
        }
        "brackets" => {
            return bracket_target(text, selection.head)
                .map(|target| moved(selection, target, extend))
        }
        _ => return None,
    };
    Some(moved(selection, byte_to_char(text, target), extend))
}

/// The arguments of `move {"by": ...}`: the unit, plus what `stops` stops at and how many lines
/// a page is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MoveBy {
    pub by: String,
    pub forward: bool,
    pub extend: bool,
    pub stops: Stops,
    /// Lines that `pages` moves (the lines the view shows).
    pub page_lines: usize,
    /// What separates words and sub-words for `stops` and sub-words.
    pub separators: Separators,
    /// Sublime's `move_to_limit_on_up_down`: `lines` from the first line up (or the last down)
    /// goes to the start (end) of the text; else the caret stays.
    pub limit_on_up_down: bool,
}

/// What separates words and sub-words: Sublime's `word_separators` and `sub_word_separators`
/// settings (or the `separators` / `sub_word_separators` a command or `find_by_class` gives).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Separators {
    /// The chars that are punctuation: other chars that are not blanks are word chars. `None`:
    /// the usual word chars (letters, digits, `_`).
    pub word: Option<String>,
    /// The chars inside a word that separate its sub-words. `None`: `_`, Sublime's default.
    pub sub_word: Option<String>,
}

impl Separators {
    fn word(&self) -> Option<&str> {
        self.word.as_deref().filter(|s| !s.is_empty())
    }

    fn is_sub_word(&self, c: char) -> bool {
        match self.sub_word.as_deref() {
            Some(separators) => separators.contains(c),
            None => c == '_',
        }
    }
}

/// Where `move {"by": "stops"}` may stop, as Sublime's arguments of the same names say.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stops {
    pub word_begin: bool,
    pub word_end: bool,
    pub punct_begin: bool,
    pub punct_end: bool,
    pub sub_word_begin: bool,
    pub sub_word_end: bool,
    pub line_begin: bool,
    pub line_end: bool,
    pub empty_line: bool,
}

impl Stops {
    /// Sublime's `CLASS_*` flags (`view.classify`, `find_by_class`) as stops.
    pub fn from_classes(classes: u32) -> Self {
        let has = |flag: u32| classes & flag != 0;
        Self {
            word_begin: has(1),
            word_end: has(2),
            punct_begin: has(4),
            punct_end: has(8),
            sub_word_begin: has(16),
            sub_word_end: has(32),
            line_begin: has(64),
            line_end: has(128),
            empty_line: has(256),
        }
    }

    /// Whether the boundary between `before` and `after` (`None` at an end of the text) is a stop.
    /// `separators`, when given, are the chars that are punctuation (Sublime's `word_separators`):
    /// other chars that are not blanks are word chars.
    fn at(&self, before: Option<char>, after: Option<char>, separators: &Separators) -> bool {
        let class = |c: Option<char>| c.map(|c| class_with(c, separators.word()));
        let (b, a) = (class(before), class(after));
        let line_begin = matches!(b, None | Some(CharClass::Newline));
        let line_end = matches!(a, None | Some(CharClass::Newline));
        let begins = |kind: CharClass| a == Some(kind) && b != Some(kind);
        let ends = |kind: CharClass| b == Some(kind) && a != Some(kind);
        // Inside a word: "camelCase" and "snake_case" have sub-word boundaries.
        let is_sub = |c: Option<char>| c.is_some_and(|c| separators.is_sub_word(c));
        let sub_word = match (before, after) {
            (Some(x), Some(y)) if b == Some(CharClass::Word) && a == Some(CharClass::Word) => {
                let (x_sub, y_sub) = (separators.is_sub_word(x), separators.is_sub_word(y));
                (x.is_lowercase() && y.is_uppercase())
                    || x_sub != y_sub
                    || (x.is_alphanumeric()
                        && y.is_alphanumeric()
                        && x.is_alphabetic() != y.is_alphabetic())
            }
            _ => false,
        };
        (self.word_begin && begins(CharClass::Word))
            || (self.word_end && ends(CharClass::Word))
            || (self.punct_begin && begins(CharClass::Punctuation))
            || (self.punct_end && ends(CharClass::Punctuation))
            || (self.sub_word_begin && (begins(CharClass::Word) || (sub_word && !is_sub(after))))
            || (self.sub_word_end && (ends(CharClass::Word) || (sub_word && !is_sub(before))))
            || (self.line_begin && line_begin)
            || (self.line_end && line_end)
            || (self.empty_line && line_begin && line_end)
    }
}

/// The first stop after (or before) `position`, or the end (or start) of the text.
fn next_stop(
    text: &str,
    position: usize,
    forward: bool,
    stops: &Stops,
    separators: &Separators,
) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let boundary = |p: usize| {
        stops.at(
            p.checked_sub(1).map(|i| chars[i]),
            chars.get(p).copied(),
            separators,
        )
    };
    if forward {
        (position + 1..=chars.len())
            .find(|&p| boundary(p))
            .unwrap_or(chars.len())
    } else {
        (0..position).rev().find(|&p| boundary(p)).unwrap_or(0)
    }
}

/// `view.classify(point)`: the `CLASS_*` flags of the boundary at `point` (chars).
pub fn classify(text: &str, point: usize, separators: &Separators) -> u32 {
    let before = point.checked_sub(1).and_then(|i| text.chars().nth(i));
    let after = text.chars().nth(point);
    (0..9)
        .map(|bit| 1u32 << bit)
        .filter(|&flag| Stops::from_classes(flag).at(before, after, separators))
        .sum()
}

/// `view.find_by_class(point, forward, classes)`: the next point after (or before) `point` whose
/// boundary has one of `classes`; the end (or start) of the text when none has.
pub fn find_by_class(
    text: &str,
    point: usize,
    forward: bool,
    classes: u32,
    separators: &Separators,
) -> usize {
    next_stop(
        text,
        point,
        forward,
        &Stops::from_classes(classes),
        separators,
    )
}

/// [`char_class`], with `separators` as the punctuation when given.
/// Whether `c` is a word char: not a blank and not one of `separators` (Sublime's
/// `word_separators`; `None`: letters, digits and `_`).
pub fn is_word(c: char, separators: Option<&str>) -> bool {
    class_with(c, separators) == CharClass::Word
}

fn class_with(c: char, separators: Option<&str>) -> CharClass {
    match separators {
        Some(separators) if !separators.is_empty() && c != '\n' && !c.is_whitespace() => {
            if separators.contains(c) {
                CharClass::Punctuation
            } else {
                CharClass::Word
            }
        }
        _ => char_class(c),
    }
}

/// Sublime's `move`: by `characters`, `lines`, `pages`, `words`, `word_ends`, `subwords`,
/// `subword_ends` or `stops`. `None` for units not supported.
pub fn move_by(text: &str, selection: Selection, how: &MoveBy) -> Option<Selection> {
    let (forward, head) = (how.forward, selection.head);
    let target = match how.by.as_str() {
        "characters" if !how.extend && !selection.is_empty() => {
            return Some(Selection::caret(if forward {
                selection.end()
            } else {
                selection.start()
            }))
        }
        "characters" if forward => (head + 1).min(text.chars().count()),
        "characters" => head.saturating_sub(1),
        "lines" => line_above_or_below(text, head, forward, how.limit_on_up_down),
        "pages" => (0..how.page_lines.max(1))
            .fold(head, |at, _| line_above_or_below(text, at, forward, true)),
        "words" => word_boundary(text, head, forward, !forward),
        "word_ends" => word_boundary(text, head, forward, forward),
        "subwords" | "subword_ends" => {
            // `subwords` stops where sub-words begin, `subword_ends` where they end, both ways.
            let begins = how.by == "subwords";
            let stops = Stops {
                sub_word_begin: begins,
                sub_word_end: !begins,
                punct_begin: begins,
                punct_end: !begins,
                line_begin: !forward,
                line_end: forward,
                ..Stops::default()
            };
            next_stop(text, head, forward, &stops, &how.separators)
        }
        "stops" => next_stop(text, head, forward, &how.stops, &how.separators),
        _ => return None,
    };
    Some(moved(selection, target, how.extend))
}

/// Up / Down (`lines: 1`) and Page Up / Down: `move {by: "lines" | "pages"}` by the rows the view
/// draws (a wrapped line has several), keeping a screen column from the row's start (tabs to the
/// next tab stop) across shorter rows, Sublime's `xpos`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerticalMove {
    pub lines: usize,
    pub forward: bool,
    pub extend: bool,
    /// Past the first (last) line: to the start (end) of the text; else the caret stays.
    pub to_limit: bool,
    pub tab_size: usize,
}

/// Moves `selection`'s caret `how.lines` rows of `rows` up or down, to the screen column `goal`
/// (None: the caret's own). Gives the moved selection and the column it aims for, to keep for
/// the next move.
pub fn move_vertically(
    text: &str,
    rows: &crate::drag_select::Rows,
    selection: Selection,
    goal: Option<usize>,
    how: &VerticalMove,
) -> (Selection, usize) {
    let here = crate::drag_select::screen_point(text, rows, selection.head, 0, how.tab_size);
    let goal = goal.unwrap_or(here.column);
    let last = rows.len() - 1;
    let row = if how.forward {
        Some(here.row + how.lines.max(1)).filter(|&row| row <= last)
    } else {
        here.row.checked_sub(how.lines.max(1))
    };
    let head = match row {
        Some(row) => crate::drag_select::point_at_column(text, rows, row, goal, how.tab_size),
        None if how.to_limit && how.forward => text.chars().count(),
        None if how.to_limit => 0,
        None => selection.head,
    };
    (moved(selection, head, how.extend), goal)
}

fn moved(selection: Selection, head: usize, extend: bool) -> Selection {
    if extend {
        Selection::new(selection.anchor, head)
    } else {
        Selection::caret(head)
    }
}

/// The same column of the next or previous line; the end or start of the text from the last or first.
/// The point on the next (or previous) line at the same column. From the last (or first) line,
/// the end (or start) of the text with `to_limit`, else `position` itself.
fn line_above_or_below(text: &str, position: usize, forward: bool, to_limit: bool) -> usize {
    let head = char_to_byte(text, position);
    let (start, end) = (line_start(text, head), line_end(text, head));
    let column = text[start..head].chars().count();
    let line = if forward {
        if end == text.len() {
            return if to_limit {
                text.chars().count()
            } else {
                position
            };
        }
        end + 1
    } else {
        if start == 0 {
            return if to_limit { 0 } else { position };
        }
        line_start(text, start - 1)
    };
    let length = text[line..line_end(text, line)].chars().count();
    byte_to_char(text, line) + column.min(length)
}

/// What kind of text a char is, for moving by words.
#[derive(PartialEq, Clone, Copy)]
enum CharClass {
    Word,
    Punctuation,
    Space,
    Newline,
}

fn char_class(c: char) -> CharClass {
    match c {
        '\n' => CharClass::Newline,
        c if c.is_whitespace() => CharClass::Space,
        c if is_word_char(c) => CharClass::Word,
        _ => CharClass::Punctuation,
    }
}

/// The next stop from `position`: past the run of word chars or punctuation and the spaces
/// around it. `spaces_first` skips the spaces before the run (ends of words forward, starts
/// backward); otherwise after it (starts forward, ends backward). A line break is a stop.
fn word_boundary(text: &str, position: usize, forward: bool, spaces_first: bool) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let step = |at: usize| {
        if forward {
            (at < chars.len()).then(|| (chars[at], at + 1))
        } else {
            (at > 0).then(|| (chars[at - 1], at - 1))
        }
    };
    let skip_spaces = |mut at: usize| {
        while let Some((c, next)) = step(at) {
            if char_class(c) != CharClass::Space {
                break;
            }
            at = next;
        }
        at
    };
    let mut at = if spaces_first {
        skip_spaces(position)
    } else {
        position
    };
    let Some((first, next)) = step(at) else {
        return at;
    };
    let class = char_class(first);
    if class == CharClass::Newline {
        return next;
    }
    at = next;
    while let Some((c, next)) = step(at) {
        if char_class(c) != class {
            break;
        }
        at = next;
    }
    if spaces_first {
        at
    } else {
        skip_spaces(at)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaretMotion {
    Left,
    Right,
    LineStart,
    LineEnd,
}

/// Moves every caret one step; a non-empty selection collapses to its start (Left) or end (Right).
/// The ends of a line are those of the row drawn when the view wraps lines (`geometry`).
pub fn move_carets(
    text: &str,
    selections: &[Selection],
    motion: CaretMotion,
    geometry: &ViewGeometry,
) -> Vec<Selection> {
    let len = text.chars().count();
    selections
        .iter()
        .map(|s| {
            let head = char_to_byte(text, s.head);
            let row = geometry.wrapped_row(text, s.head);
            Selection::caret(match motion {
                CaretMotion::Left if s.is_empty() => s.head.saturating_sub(1),
                CaretMotion::Left => s.start(),
                CaretMotion::Right if s.is_empty() => (s.head + 1).min(len),
                CaretMotion::Right => s.end(),
                CaretMotion::LineStart => match row {
                    Some((start, _)) => start,
                    None => byte_to_char(text, line_start(text, head)),
                },
                CaretMotion::LineEnd => match row {
                    Some((start, end)) => row_end(text, start, end),
                    None => byte_to_char(text, line_end(text, head)),
                },
            })
        })
        .collect()
}

/// `split_selection_into_lines`: one selection per line the selection touches. A selection that
/// ends at column 0 does not include that last line; an empty selection stays as it is.
pub fn split_into_lines(text: &str, selection: Selection) -> Vec<Selection> {
    if selection.is_empty() {
        return vec![selection];
    }
    let start = char_to_byte(text, selection.start());
    let mut end = char_to_byte(text, selection.end());
    if text[..end].ends_with('\n') {
        end -= 1;
    }
    let mut lines = Vec::new();
    let (mut pos, mut char_pos) = (start, selection.start());
    loop {
        let le = line_end(text, pos).min(end);
        let chars = text[pos..le].chars().count();
        lines.push(Selection::new(char_pos, char_pos + chars));
        if le >= end {
            return lines;
        }
        pos = le + 1;
        char_pos += chars + 1;
    }
}

/// `select_lines`: a new caret on the line below (`forward`) or above every selection whose next
/// line has no selection yet. The column is the one the run of carets started from, so a short
/// line in between does not lose it. Returns only the new carets.
pub fn carets_on_next_line(text: &str, selections: &[Selection], forward: bool) -> Vec<Selection> {
    // (first char, length in chars) of every line
    let mut lines = Vec::new();
    let mut first = 0;
    for line in text.split('\n') {
        let chars = line.chars().count();
        lines.push((first, chars));
        first += chars + 1;
    }
    let line_of = |position: usize| lines.partition_point(|&(first, _)| first <= position) - 1;
    let mut columns = std::collections::BTreeMap::new();
    for s in selections {
        let line = line_of(s.head);
        columns.entry(line).or_insert(s.head - lines[line].0);
    }
    // The column each caret's run started from, walking the lines in the direction of the move.
    let mut goal = std::collections::HashMap::new();
    let ordered: Vec<(usize, usize)> = if forward {
        columns.into_iter().collect()
    } else {
        columns.into_iter().rev().collect()
    };
    for &(line, column) in &ordered {
        let previous = if forward {
            line.checked_sub(1)
        } else {
            Some(line + 1)
        };
        let column = previous
            .and_then(|p| goal.get(&p).copied())
            .unwrap_or(column);
        goal.insert(line, column);
    }
    ordered
        .iter()
        .filter_map(|&(line, _)| {
            let next = if forward {
                line + 1
            } else {
                line.checked_sub(1)?
            };
            let &(first, chars) = lines.get(next)?;
            (!goal.contains_key(&next)).then(|| Selection::caret(first + goal[&line].min(chars)))
        })
        .collect()
}

pub fn ensure_trailing_newline(text: &mut String) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
}
