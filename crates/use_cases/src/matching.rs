//! Use cases: what a view marks around its caret (`match_brackets`, `match_tags`,
//! `match_selection`; rules in `entities::matching`), with the syntax's scopes: brackets in
//! strings and comments are not brackets, tags start where the syntax says. Only with a single
//! selection, as in Sublime 4215; kept until the text, the selection, what is on screen or the
//! settings change.

use std::ops::Range;

use entities::document::{DocumentId, SheetKind};
use entities::matching::{
    matching_brackets, matching_tags, selection_matches, tags, BracketOptions, BracketPair, TagPair,
};
use entities::selection::Selection;
use entities::selector::matches_selector;
use entities::text::{byte_to_char, char_to_byte};

use crate::editor::Editor;
use crate::scopes::ScopedRange;

/// How far from the caret brackets are looked for, in chars: Sublime 4215 found a bracket 3950
/// chars away, not one 4000 away (either way).
pub const MATCH_CHARS: usize = 4000;

/// How many lines on each side of the caret tags are looked for in.
pub const MATCH_LINES: usize = 1000;

/// What a view marks: matched brackets, the names of matched tags, and the other occurrences of
/// the selected word (chars of the document).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewMarks {
    pub brackets: Option<BracketPair>,
    pub tags: Option<TagPair>,
    pub selection_matches: Vec<Range<usize>>,
}

/// What the marks were worked out from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MarksKey {
    change_count: u64,
    selection: Selection,
    visible: (usize, usize),
    settings: [bool; 7],
    separators: Option<String>,
}

impl Editor {
    /// What the view of `id` marks now (nothing with several selections or none).
    pub fn view_marks(&mut self, id: DocumentId) -> ViewMarks {
        let Some(doc) = self.any_document(id) else {
            return ViewMarks::default();
        };
        if doc.sheet != SheetKind::Text || !doc.extra_selections().is_empty() {
            return ViewMarks::default();
        }
        let settings = self.settings_of(id);
        let key = MarksKey {
            change_count: doc.change_count(),
            selection: doc.selection(),
            visible: doc.visible_range(),
            settings: [
                settings.bool("match_brackets", true),
                settings.bool("match_brackets_content", true),
                settings.bool("match_brackets_square", true),
                settings.bool("match_brackets_braces", true),
                settings.bool("match_brackets_angle", false),
                settings.bool("match_tags", true),
                settings.bool("match_selection", true),
            ],
            separators: settings.str("word_separators").map(String::from),
        };
        if let Some((cached, marks)) = self.state.view_marks.get(&id) {
            if *cached == key {
                return marks.clone();
            }
        }
        let marks = self.work_out_marks(id, &key);
        self.state.view_marks.insert(id, (key, marks.clone()));
        marks
    }

    fn work_out_marks(&self, id: DocumentId, key: &MarksKey) -> ViewMarks {
        let Some(doc) = self.any_document(id) else {
            return ViewMarks::default();
        };
        let text = &doc.text;
        let [brackets, content, square, braces, angle, match_tags_on, match_selection] =
            key.settings;
        let mut marks = ViewMarks::default();
        let selection = key.selection;
        if match_selection && !selection.is_empty() {
            // The lines on screen and a screen's worth around them.
            let (first, last) = key.visible;
            let around = last.saturating_sub(first);
            let window = lines_window(text, first.saturating_sub(around), last + around, 0);
            let start = byte_to_char(text, window.start);
            let chars: Vec<char> = text[window].chars().collect();
            let (a, b) = (selection.start(), selection.end());
            if a >= start && b <= start + chars.len() {
                marks.selection_matches = selection_matches(
                    &chars,
                    a - start..b - start,
                    key.separators.as_deref().filter(|s| !s.is_empty()),
                )
                .into_iter()
                .map(|r| r.start + start..r.end + start)
                .collect();
            }
        }
        if !selection.is_empty() || !(brackets || match_tags_on) {
            return marks;
        }
        let caret = selection.head;
        if brackets {
            let options = BracketOptions {
                content,
                square,
                braces,
                angle,
            };
            let start = caret.saturating_sub(MATCH_CHARS);
            let window = char_to_byte(text, start)..char_to_byte(text, caret + MATCH_CHARS);
            let (chars, tokens, scope_of) = self.scoped_window(id, text, window);
            let code: Vec<bool> = tokens
                .iter()
                .map(|t| !matches_selector(&t.scope, "string, comment"))
                .collect();
            marks.brackets = matching_brackets(&chars, caret - start, options, |i| {
                code.get(scope_of[i]).copied().unwrap_or(true)
            })
            .map(|p| BracketPair {
                open: p.open + start,
                close: p.close + start,
                content: p.content,
            });
        }
        let caret_scope = self.scope_name(id, caret).unwrap_or_default();
        if match_tags_on && matches_selector(&caret_scope, "text.html, text.xml") {
            let window = lines_window(text, caret, caret, MATCH_LINES);
            let start = byte_to_char(text, window.start);
            let (chars, tokens, scope_of) = self.scoped_window(id, text, window);
            let scope = |i: usize| tokens.get(scope_of[i]).map_or("", |t| t.scope.as_str());
            let found = tags(
                &chars,
                |i| matches_selector(scope(i), "meta.tag punctuation.definition.tag.begin"),
                matches_selector(&caret_scope, "text.html"),
            );
            marks.tags = matching_tags(&chars, &found, caret - start).map(|p| TagPair {
                open: p.open.start + start..p.open.end + start,
                close: p.close.start + start..p.close.end + start,
            });
        }
        marks
    }

    /// The chars of the bytes `window` of `text`, the syntax's scopes over them, and each char's
    /// scope as an index into those (`usize::MAX`: none).
    fn scoped_window(
        &self,
        id: DocumentId,
        text: &str,
        window: Range<usize>,
    ) -> (Vec<char>, Vec<ScopedRange>, Vec<usize>) {
        let start = byte_to_char(text, window.start);
        let chars: Vec<char> = text[window].chars().collect();
        let tokens = self.scoped_ranges(id, start, start + chars.len());
        let mut scope_of = vec![usize::MAX; chars.len()];
        for (index, token) in tokens.iter().enumerate() {
            let a = token.start.max(start) - start;
            let b = (token.end - start).min(chars.len());
            if a < b {
                scope_of[a..b].fill(index);
            }
        }
        (chars, tokens, scope_of)
    }
}

/// The bytes of the lines holding the chars `from` to `to`, and `lines` more on each side.
fn lines_window(text: &str, from: usize, to: usize, lines: usize) -> Range<usize> {
    let (from, to) = (char_to_byte(text, from), char_to_byte(text, to));
    let mut start = text[..from].rfind('\n').map_or(0, |at| at + 1);
    for _ in 0..lines {
        if start == 0 {
            break;
        }
        start = text[..start - 1].rfind('\n').map_or(0, |at| at + 1);
    }
    let mut end = text[to..].find('\n').map_or(text.len(), |at| to + at);
    for _ in 0..lines {
        if end == text.len() {
            break;
        }
        end = text[end + 1..]
            .find('\n')
            .map_or(text.len(), |at| end + 1 + at);
    }
    start..end
}
