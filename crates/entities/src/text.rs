//! Position helpers over a `&str`.
//!
//! Selections are char indices, but Rust strings are edited with byte offsets, so text commands
//! convert with [`char_to_byte`] / [`byte_to_char`].

use crate::selection::Selection;

pub fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

pub fn byte_to_char(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].chars().count()
}

/// Byte offset of the start of the line containing `byte`.
pub fn line_start(text: &str, byte: usize) -> usize {
    text[..byte].rfind('\n').map(|i| i + 1).unwrap_or(0)
}

/// Byte offset of the end of the line containing `byte` (before its newline).
pub fn line_end(text: &str, byte: usize) -> usize {
    text[byte..]
        .find('\n')
        .map(|i| byte + i)
        .unwrap_or(text.len())
}

/// Zero-based (line, column) of a char index.
pub fn line_col(text: &str, char_index: usize) -> (usize, usize) {
    let byte = char_to_byte(text, char_index);
    let line = text[..byte].matches('\n').count();
    let column = text[line_start(text, byte)..byte].chars().count();
    (line, column)
}

/// Zero-based (line, column) of a char index, the column counting a tab up to the next multiple
/// of `tab_size`: Sublime's virtual column (`selection_description_column_type: "virtual"`).
/// Every other char, wide or not, is one column, as in Sublime 4215's status bar.
pub fn line_virtual_col(text: &str, char_index: usize, tab_size: usize) -> (usize, usize) {
    let tab_size = tab_size.max(1);
    let byte = char_to_byte(text, char_index);
    let line = text[..byte].matches('\n').count();
    let column = text[line_start(text, byte)..byte]
        .chars()
        .fold(0, |column, c| match c {
            '\t' => (column / tab_size + 1) * tab_size,
            _ => column + 1,
        });
    (line, column)
}

/// Char index of the start of a zero-based line (clamped to the end of the text).
pub fn line_to_char(text: &str, line: usize) -> usize {
    if line == 0 {
        return 0;
    }
    match text.match_indices('\n').nth(line - 1) {
        Some((byte, _)) => byte_to_char(text, byte + 1),
        None => text.chars().count(),
    }
}

pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The word around a char index, as a selection (empty if there is no word there).
pub fn word_at(text: &str, position: usize) -> Selection {
    let chars: Vec<char> = text.chars().collect();
    let mut start = position.min(chars.len());
    let mut end = start;
    while start > 0 && is_word_char(chars[start - 1]) {
        start -= 1;
    }
    while end < chars.len() && is_word_char(chars[end]) {
        end += 1;
    }
    Selection::new(start, end)
}

/// Sublime's `view.word(point)` (checked against 4215), which `find_under_expand` selects for a
/// caret: the word around it; else, on each side, the run of the next character's kind (spaces
/// and tabs, or punctuation) or a single line break, so `x |= y` gives ` =`; empty between two
/// line breaks (an empty line) or at the text's ends next to one.
pub fn view_word_at(text: &str, position: usize) -> Selection {
    let word = word_at(text, position);
    if !word.is_empty() {
        return word;
    }
    #[derive(PartialEq)]
    enum Kind {
        Word,
        Blank,
        LineBreak,
        Punctuation,
    }
    let kind = |c: char| match c {
        ' ' | '\t' => Kind::Blank,
        '\n' => Kind::LineBreak,
        c if is_word_char(c) => Kind::Word,
        _ => Kind::Punctuation,
    };
    let chars: Vec<char> = text.chars().collect();
    let position = position.min(chars.len());
    let before = position.checked_sub(1).map(|i| kind(chars[i]));
    let after = chars.get(position).map(|&c| kind(c));
    let breaks = |k: &Option<Kind>| matches!(k, None | Some(Kind::LineBreak));
    if breaks(&before) && breaks(&after) {
        return Selection::caret(position);
    }
    let mut start = position;
    match before {
        Some(Kind::LineBreak) => start -= 1,
        Some(k) => {
            while start > 0 && kind(chars[start - 1]) == k {
                start -= 1;
            }
        }
        None => {}
    }
    let mut end = position;
    match after {
        Some(Kind::LineBreak) => end += 1,
        Some(k) => {
            while end < chars.len() && kind(chars[end]) == k {
                end += 1;
            }
        }
        None => {}
    }
    Selection::new(start, end)
}

/// The selected substring.
pub fn selected_text(text: &str, selection: Selection) -> &str {
    &text[char_to_byte(text, selection.start())..char_to_byte(text, selection.end())]
}
