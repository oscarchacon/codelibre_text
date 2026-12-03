//! Entities: what a view marks around its caret, as Sublime 4215 draws it (checked 2026-12-03 with
//! screenshots of a portable copy): the brackets it is next to or inside (`match_brackets`,
//! `match_brackets_content`, `_square`, `_braces`, `_angle`), the tags of the element it is in
//! (`match_tags`) and the other occurrences of the selected word (`match_selection`). All of them
//! only for a single selection: with several, nothing is marked.
//!
//! Points are char indices of the text given (the use cases give a window of the document).

use std::ops::Range;

use crate::text_commands::is_word;

/// Which brackets `match_brackets` looks at. Parentheses always.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BracketOptions {
    /// `match_brackets_content`: inside brackets, mark the innermost ones.
    pub content: bool,
    /// `match_brackets_square`: `[` `]`.
    pub square: bool,
    /// `match_brackets_braces`: `{` `}`.
    pub braces: bool,
    /// `match_brackets_angle`: `<` `>` (operators too: Sublime does not look at their scope).
    pub angle: bool,
}

impl Default for BracketOptions {
    /// Sublime's defaults: all but angle brackets.
    fn default() -> Self {
        Self {
            content: true,
            square: true,
            braces: true,
            angle: false,
        }
    }
}

/// Two matching brackets: the caret is next to one of them, or inside them (`content`), which
/// the color scheme marks apart (`brackets_*`, `bracket_contents_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BracketPair {
    pub open: usize,
    pub close: usize,
    pub content: bool,
}

const PAIRS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];

/// The kind (index in `PAIRS`) of a bracket `options` looks at, and whether it opens.
fn bracket_kind(c: char, options: BracketOptions) -> Option<(usize, bool)> {
    let enabled = [true, options.square, options.braces, options.angle];
    PAIRS.iter().enumerate().find_map(|(kind, &(open, close))| {
        if !enabled[kind] {
            None
        } else if c == open {
            Some((kind, true))
        } else if c == close {
            Some((kind, false))
        } else {
            None
        }
    })
}

/// The brackets Sublime marks for a caret at `caret`. `counts(i)` says whether the bracket at
/// `i` is code: brackets in strings and comments are not brackets, not even with others in the
/// same string. A bracket matches the next one of its kind at the same depth (brackets of other
/// kinds do not count); one with no match is not marked.
///
/// Next to brackets, the first that matches of: an opening one after the caret, a closing one
/// before it, an opening one before it, a closing one after it (`)|[` marks the `[`, `[(a)|]`
/// the parentheses). Otherwise, with `options.content`, the innermost brackets around it.
pub fn matching_brackets(
    chars: &[char],
    caret: usize,
    options: BracketOptions,
    counts: impl Fn(usize) -> bool,
) -> Option<BracketPair> {
    let partners = partners(chars, options, &counts);
    let kind_at = |i: usize| {
        let c = *chars.get(i)?;
        bracket_kind(c, options).filter(|_| counts(i))
    };
    let after = kind_at(caret).map(|(_, open)| (caret, open));
    let before = caret
        .checked_sub(1)
        .and_then(|i| kind_at(i).map(|(_, open)| (i, open)));
    let candidates = [
        after.filter(|&(_, open)| open),
        before.filter(|&(_, open)| !open),
        before.filter(|&(_, open)| open),
        after.filter(|&(_, open)| !open),
    ];
    for (at, _) in candidates.into_iter().flatten() {
        if let Some(other) = partners[at] {
            return Some(BracketPair {
                open: at.min(other),
                close: at.max(other),
                content: false,
            });
        }
    }
    if !options.content {
        return None;
    }
    (0..caret.min(chars.len())).rev().find_map(|i| {
        let close = partners[i].filter(|&close| close > i && close >= caret)?;
        Some(BracketPair {
            open: i,
            close,
            content: true,
        })
    })
}

/// For each char, the bracket it matches (one pass, a stack per kind).
fn partners(
    chars: &[char],
    options: BracketOptions,
    counts: &impl Fn(usize) -> bool,
) -> Vec<Option<usize>> {
    let mut partners = vec![None; chars.len()];
    let mut stacks: [Vec<usize>; 4] = Default::default();
    for (i, &c) in chars.iter().enumerate() {
        let Some((kind, open)) = bracket_kind(c, options) else {
            continue;
        };
        if !counts(i) {
            continue;
        }
        if open {
            stacks[kind].push(i);
        } else if let Some(opening) = stacks[kind].pop() {
            partners[opening] = Some(i);
            partners[i] = Some(opening);
        }
    }
    partners
}

/// A tag of the text: from its `<` to its `>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    /// The `<`.
    pub start: usize,
    /// The `>` (the text's end when it has none).
    pub end: usize,
    /// Its name's chars.
    pub name: Range<usize>,
    /// `</name>`.
    pub closing: bool,
    /// `<name/>`, or an HTML void element (`<br>`): it has no closing tag.
    pub empty: bool,
}

/// HTML's void elements: they never have a closing tag.
const VOID_ELEMENTS: [&str; 16] = [
    "area", "base", "br", "col", "command", "embed", "hr", "img", "input", "keygen", "link",
    "meta", "param", "source", "track", "wbr",
];

/// The tags of `chars` whose `<` `is_tag_start` says starts a tag (the syntax knows: not in a
/// comment, a string or a script). `<!…>` and `<?…?>` are not tags. With `html`, void elements
/// (`<br>`, `<img …>`) are empty, as `<x/>` always is.
pub fn tags(chars: &[char], is_tag_start: impl Fn(usize) -> bool, html: bool) -> Vec<Tag> {
    let mut tags = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '<' || !is_tag_start(i) {
            i += 1;
            continue;
        }
        let start = i;
        let closing = chars.get(i + 1) == Some(&'/');
        let name_start = start + 1 + usize::from(closing);
        let mut name_end = name_start;
        while name_end < chars.len()
            && !chars[name_end].is_whitespace()
            && !matches!(chars[name_end], '/' | '>' | '<')
        {
            name_end += 1;
        }
        // The `>`, past quoted attribute values.
        let mut end = name_end;
        let mut quote = None;
        while end < chars.len() {
            match (quote, chars[end]) {
                (None, '>') => break,
                (None, '<') if end > name_end => break,
                (None, q @ ('"' | '\'')) => quote = Some(q),
                (Some(q), c) if c == q => quote = None,
                _ => {}
            }
            end += 1;
        }
        let name: String = chars[name_start..name_end].iter().collect();
        if name_end > name_start && !name.starts_with(['!', '?']) {
            let self_closing = end > 0 && chars.get(end) == Some(&'>') && chars[end - 1] == '/';
            let void = html && VOID_ELEMENTS.contains(&name.to_ascii_lowercase().as_str());
            tags.push(Tag {
                start,
                end: end.min(chars.len()),
                name: name_start..name_end,
                closing,
                empty: !closing && (self_closing || void),
            });
        }
        i = end.max(start + 1);
    }
    tags
}

/// The names of two tags that match: what `match_tags` marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagPair {
    pub open: Range<usize>,
    pub close: Range<usize>,
}

/// The tags `match_tags` marks for a caret at `caret`, of `tags` (in order, from [`tags`]): with
/// the caret in a tag (from after its `<` to before its `>`), that tag and the one it matches,
/// the next (or previous) of its name at the same depth (tags of other names do not count, so
/// an unclosed `<p>` inside a `<div>` leaves the div matched). Just before a `<`: the tag that
/// ends there (`</b>|</p>` and `</i>|<b>` mark the `b` and the `i`), else a closing tag
/// (`x|</b>`), not an opening one (`x|<b>`). In an empty tag (`<br>`, `<x/>`), the element
/// around it. Nothing with the caret between tags, after a `>` (`<b>|bold`) included.
pub fn matching_tags(chars: &[char], tags: &[Tag], caret: usize) -> Option<TagPair> {
    let at = tags
        .iter()
        .position(|t| t.start < caret && caret <= t.end)
        .or_else(|| {
            let next = tags.iter().position(|t| t.start == caret)?;
            let ending = tags
                .iter()
                .position(|t| t.end + 1 == caret && chars.get(t.end) == Some(&'>'));
            ending.or(tags[next].closing.then_some(next))
        })?;
    let name = |t: &Tag| chars[t.name.clone()].iter().collect::<String>();
    let pair = |a: &Tag, b: &Tag| TagPair {
        open: a.name.clone(),
        close: b.name.clone(),
    };
    let tag = &tags[at];
    if tag.closing {
        let opening = matching_opening(tags, at, &name)?;
        return Some(pair(&tags[opening], tag));
    }
    if !tag.empty {
        let closing = matching_closing(tags, at, &name)?;
        return Some(pair(tag, &tags[closing]));
    }
    // An empty tag: the innermost element that holds it.
    let mut depth: Vec<(String, usize)> = Vec::new();
    for i in (0..at).rev() {
        let t = &tags[i];
        if t.empty {
            continue;
        }
        let n = name(t);
        let entry = match depth.iter().position(|(d, _)| *d == n) {
            Some(index) => index,
            None => {
                depth.push((n, 0));
                depth.len() - 1
            }
        };
        if t.closing {
            depth[entry].1 += 1;
        } else if depth[entry].1 > 0 {
            depth[entry].1 -= 1;
        } else if let Some(closing) = matching_closing(tags, i, &name).filter(|&c| c > at) {
            return Some(pair(t, &tags[closing]));
        }
    }
    None
}

fn matching_closing(tags: &[Tag], at: usize, name: &impl Fn(&Tag) -> String) -> Option<usize> {
    let wanted = name(&tags[at]);
    let mut depth = 0;
    for (i, t) in tags.iter().enumerate().skip(at + 1) {
        if t.empty || name(t) != wanted {
            continue;
        }
        if !t.closing {
            depth += 1;
        } else if depth == 0 {
            return Some(i);
        } else {
            depth -= 1;
        }
    }
    None
}

fn matching_opening(tags: &[Tag], at: usize, name: &impl Fn(&Tag) -> String) -> Option<usize> {
    let wanted = name(&tags[at]);
    let mut depth = 0;
    for i in (0..at).rev() {
        let t = &tags[i];
        if t.empty || name(t) != wanted {
            continue;
        }
        if t.closing {
            depth += 1;
        } else if depth == 0 {
            return Some(i);
        } else {
            depth -= 1;
        }
    }
    None
}

/// `match_selection`: the other occurrences of the selected word, `selection` (chars, start
/// before end) in `chars`. Only a whole word (word chars, `separators` as `word_separators`
/// says, with no word char just before or after it) has them, and only whole words match, case
/// and all: `foo` selected outlines the other `foo`s, not `Foo`, `foobar` nor `foo_bar`.
pub fn selection_matches(
    chars: &[char],
    selection: Range<usize>,
    separators: Option<&str>,
) -> Vec<Range<usize>> {
    let word = |i: usize| chars.get(i).is_some_and(|&c| is_word(c, separators));
    let Range { start, end } = selection;
    if start >= end
        || end > chars.len()
        || !(start..end).all(word)
        || (start > 0 && word(start - 1))
        || word(end)
    {
        return Vec::new();
    }
    let needle = &chars[start..end];
    let len = needle.len();
    let mut found = Vec::new();
    let mut i = 0;
    while i + len <= chars.len() {
        if chars[i..i + len] == *needle && i != start && (i == 0 || !word(i - 1)) && !word(i + len)
        {
            found.push(i..i + len);
            i += len;
        } else {
            i += 1;
        }
    }
    found
}
