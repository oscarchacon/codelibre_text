//! Entities: which white space a view draws (Sublime's `draw_white_space`) and how it shows
//! control characters and Unicode white space (`control_character_style`,
//! `draw_unicode_white_space`, `draw_unicode_bidi`), as Sublime 4215 draws them (checked 2026-12-02
//! and, bidi, 2026-12-17 with a portable copy, screenshots of each setting).
//!
//! Positions are chars.

use std::ops::Range;

use crate::selection::Selection;

/// Where a white space char is in its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Before the line's first other char.
    Leading,
    /// Between other chars.
    Enclosed,
    /// After the line's last other char.
    Trailing,
    /// On a line with no other char.
    Isolated,
}

/// Which of the places an option is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Where {
    Selection,
    Place(Place),
    All,
}

/// Which white space an option draws there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    None,
    Tabs,
    Spaces,
    /// What does not match the indentation style (tabs when it is spaces, spaces otherwise).
    Mixed,
    MixedTabs,
    MixedSpaces,
    All,
}

/// `draw_white_space`: options applied in order, a later one overriding an earlier one where both
/// apply ("selection", "leading", "enclosed", "trailing", "isolated", "all", each optionally
/// followed by `_none`, `_tabs`, `_spaces`, `_mixed`, `_mixed_tabs`, `_mixed_spaces` or `_all`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WhiteSpaceOptions {
    options: Vec<(Where, What)>,
}

impl WhiteSpaceOptions {
    /// From the setting's values (a string is one option); unknown options are left out.
    pub fn parse<'a>(values: impl IntoIterator<Item = &'a str>) -> Self {
        let options = values
            .into_iter()
            .filter_map(|value| {
                let (place, what) = match value.split_once('_') {
                    Some((place, what)) => (place, what),
                    None => (value, "all"),
                };
                let place = match place {
                    "selection" => Where::Selection,
                    "leading" => Where::Place(Place::Leading),
                    "enclosed" => Where::Place(Place::Enclosed),
                    "trailing" => Where::Place(Place::Trailing),
                    "isolated" => Where::Place(Place::Isolated),
                    "all" => Where::All,
                    _ => return None,
                };
                let what = match what {
                    "none" => What::None,
                    "tabs" => What::Tabs,
                    "spaces" => What::Spaces,
                    "mixed" => What::Mixed,
                    "mixed_tabs" => What::MixedTabs,
                    "mixed_spaces" => What::MixedSpaces,
                    "all" => What::All,
                    _ => return None,
                };
                Some((place, what))
            })
            .collect();
        Self { options }
    }

    /// Whether it draws nothing anywhere.
    pub fn is_empty(&self) -> bool {
        self.options.iter().all(|&(_, what)| what == What::None)
    }
}

/// The spaces and tabs of the lines `lines` (0-based, end excluded) that `options` draws, as
/// chars in order; `spaces_style` is the view's `translate_tabs_to_spaces` (for the `mixed`
/// options). A selection's white space is that between its start and end.
pub fn drawn_white_space(
    text: &str,
    lines: Range<usize>,
    selections: &[Selection],
    options: &WhiteSpaceOptions,
    spaces_style: bool,
) -> Vec<usize> {
    if options.is_empty() {
        return Vec::new();
    }
    let mut drawn = Vec::new();
    let mut start = 0;
    for (number, line) in text.split('\n').enumerate() {
        let len = line.chars().count();
        if number >= lines.end {
            break;
        }
        if number >= lines.start {
            let chars: Vec<char> = line.chars().collect();
            let first = chars.iter().position(|c| !is_blank(*c));
            let last = chars.iter().rposition(|c| !is_blank(*c));
            for (i, &c) in chars.iter().enumerate() {
                if !is_blank(c) {
                    continue;
                }
                let place = match (first, last) {
                    (None, _) | (_, None) => Place::Isolated,
                    (Some(first), _) if i < first => Place::Leading,
                    (_, Some(last)) if i > last => Place::Trailing,
                    _ => Place::Enclosed,
                };
                let point = start + i;
                let selected = selections
                    .iter()
                    .any(|s| s.start() <= point && point < s.end());
                let mut draw = false;
                for &(at, what) in &options.options {
                    let applies = match at {
                        Where::Selection => selected,
                        Where::Place(p) => p == place,
                        Where::All => true,
                    };
                    if applies {
                        draw = shows(what, c, spaces_style);
                    }
                }
                if draw {
                    drawn.push(point);
                }
            }
        }
        start += len + 1;
    }
    drawn
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn shows(what: What, c: char, spaces_style: bool) -> bool {
    let tab = c == '\t';
    match what {
        What::None => false,
        What::Tabs => tab,
        What::Spaces => !tab,
        What::Mixed => tab == spaces_style,
        What::MixedTabs => tab && spaces_style,
        What::MixedSpaces => !tab && !spaces_style,
        What::All => true,
    }
}

/// `control_character_style`: hex (`<0x7>` style, `<0x07>`) or abbreviations (`<BEL>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlStyle {
    Hex,
    Names,
}

/// `draw_unicode_white_space`: which non-ASCII white space is drawn as a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnicodeWhiteSpace {
    /// None: drawn as the font draws it (a zero-width space shows nothing).
    None,
    /// Those Unicode counts as punctuation-like spacing: no-break and the narrow and zero-width
    /// spaces, not the ideographic space (the default).
    Punctuation,
    /// Every non-ASCII space.
    All,
}

/// How a view draws control characters, Unicode white space and the Unicode bidi controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlCharacters {
    /// `control_character_style`.
    pub style: ControlStyle,
    /// `draw_unicode_white_space`.
    pub unicode_white_space: UnicodeWhiteSpace,
    /// `draw_unicode_bidi`: the bidi controls drawn as labels; else they are hidden (no room, and
    /// no effect: Sublime 4215 never reorders text, right-to-left runs included, either way).
    pub bidi: bool,
}

impl Default for ControlCharacters {
    /// Sublime's defaults: hex, `punctuation`, bidi controls drawn.
    fn default() -> Self {
        Self {
            style: ControlStyle::Hex,
            unicode_white_space: UnicodeWhiteSpace::Punctuation,
            bidi: true,
        }
    }
}

/// What a view draws for a char.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drawn {
    /// A label in place of the char (`<0x07>`, `<NBSP>`).
    Label(String),
    /// Nothing, and the char takes no room (a bidi control with `draw_unicode_bidi` false).
    Hidden,
}

/// The label a view draws in place of `c`, as Sublime 4215 does: control chars (but tab and line
/// feed) always, Unicode white space as `unicode_white_space` says, the bidi controls with
/// `bidi`. `None` for a char drawn as itself, or hidden.
pub fn control_label(c: char, options: ControlCharacters) -> Option<String> {
    match drawn_as(c, options) {
        Some(Drawn::Label(label)) => Some(label),
        _ => None,
    }
}

/// What a view draws for `c` instead of the char itself; `None` for a char drawn as itself.
pub fn drawn_as(c: char, options: ControlCharacters) -> Option<Drawn> {
    let control = (c < ' ' && c != '\t' && c != '\n') || ('\u{7f}'..='\u{9f}').contains(&c);
    let bidi = is_bidi_control(c);
    if bidi && !options.bidi {
        return Some(Drawn::Hidden);
    }
    let shown = control
        || bidi
        || match options.unicode_white_space {
            UnicodeWhiteSpace::None => false,
            UnicodeWhiteSpace::Punctuation => is_punctuation_space(c),
            UnicodeWhiteSpace::All => is_punctuation_space(c) || c == '\u{3000}',
        };
    if !shown {
        return None;
    }
    let name = match options.style {
        ControlStyle::Names => name_of(c),
        ControlStyle::Hex => None,
    };
    Some(Drawn::Label(match name {
        Some(name) => format!("<{name}>"),
        // An even number of hex digits: `<0x07>`, `<0x061c>`, `<0x200b>`.
        None => {
            let hex = format!("{:x}", c as u32);
            let pad = if hex.len() % 2 == 1 { "0" } else { "" };
            format!("<0x{pad}{hex}>")
        }
    }))
}

/// The chars of `text` drawn other than as themselves, by char.
pub fn control_labels(text: &str, options: ControlCharacters) -> Vec<(usize, Drawn)> {
    text.chars()
        .enumerate()
        .filter(|&(_, c)| (c < ' ' && c != '\n' && c != '\t') || c >= '\u{7f}')
        .filter_map(|(i, c)| Some((i, drawn_as(c, options)?)))
        .collect()
}

/// The Unicode bidi controls `draw_unicode_bidi` is about (Sublime 4215 labels these twelve): the
/// Arabic letter mark, the left-to-right and right-to-left marks, the embeddings, overrides and
/// isolates and their ends.
pub fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

fn is_punctuation_space(c: char) -> bool {
    matches!(
        c,
        '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200d}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{2060}'
                | '\u{feff}'
    )
}

/// Abbreviations: the ASCII control codes' and C1's, Unicode white space's (`NBSP`, `ZWS` and
/// `FWSP` as Sublime 4215 writes them; the others by the same pattern, not checked) and the bidi
/// controls' (all twelve checked).
fn name_of(c: char) -> Option<&'static str> {
    const C0: [&str; 32] = [
        "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "HT", "LF", "VT", "FF", "CR",
        "SO", "SI", "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB",
        "ESC", "FS", "GS", "RS", "US",
    ];
    const C1: [&str; 32] = [
        "PAD", "HOP", "BPH", "NBH", "IND", "NEL", "SSA", "ESA", "HTS", "HTJ", "VTS", "PLD", "PLU",
        "RI", "SS2", "SS3", "DCS", "PU1", "PU2", "STS", "CCH", "MW", "SPA", "EPA", "SOS", "SGCI",
        "SCI", "CSI", "ST", "OSC", "PM", "APC",
    ];
    let code = c as u32;
    Some(match c {
        _ if code < 0x20 => C0[code as usize],
        '\u{7f}' => "DEL",
        _ if (0x80..0xa0).contains(&code) => C1[code as usize - 0x80],
        '\u{a0}' => "NBSP",
        '\u{1680}' => "OGSP",
        '\u{2000}' => "NQSP",
        '\u{2001}' => "MQSP",
        '\u{2002}' => "ENSP",
        '\u{2003}' => "EMSP",
        '\u{2004}' => "3/MSP",
        '\u{2005}' => "4/MSP",
        '\u{2006}' => "6/MSP",
        '\u{2007}' => "FSP",
        '\u{2008}' => "PSP",
        '\u{2009}' => "THSP",
        '\u{200a}' => "HSP",
        '\u{200b}' => "ZWS",
        '\u{200c}' => "ZWNJ",
        '\u{200d}' => "ZWJ",
        '\u{2028}' => "LSEP",
        '\u{2029}' => "PSEP",
        '\u{202f}' => "NNBSP",
        '\u{205f}' => "MMSP",
        '\u{2060}' => "WJ",
        '\u{3000}' => "FWSP",
        '\u{61c}' => "ALM",
        '\u{200e}' => "LRM",
        '\u{200f}' => "RLM",
        '\u{202a}' => "LRE",
        '\u{202b}' => "RLE",
        '\u{202c}' => "PDF",
        '\u{202d}' => "LRO",
        '\u{202e}' => "RLO",
        '\u{2066}' => "LRI",
        '\u{2067}' => "RLI",
        '\u{2068}' => "FSI",
        '\u{2069}' => "PDI",
        '\u{feff}' => "ZWNBSP",
        _ => return None,
    })
}
