//! Entities: which white space a view draws (Sublime's `draw_white_space`) and how it shows
//! control characters and Unicode white space (`control_character_style`,
//! `draw_unicode_white_space`), as Sublime 4215 draws them (checked 2026-12-02 with a portable
//! copy, screenshots of each setting).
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

/// The label a view draws in place of `c`, as Sublime 4215 does: control chars (but tab and line
/// feed) always, Unicode white space as `unicode` says. `None` for a char drawn as itself.
pub fn control_label(c: char, style: ControlStyle, unicode: UnicodeWhiteSpace) -> Option<String> {
    let control = (c < ' ' && c != '\t' && c != '\n') || ('\u{7f}'..='\u{9f}').contains(&c);
    let shown = control
        || match unicode {
            UnicodeWhiteSpace::None => false,
            UnicodeWhiteSpace::Punctuation => is_punctuation_space(c),
            UnicodeWhiteSpace::All => is_punctuation_space(c) || c == '\u{3000}',
        };
    if !shown {
        return None;
    }
    let name = match style {
        ControlStyle::Names => name_of(c),
        ControlStyle::Hex => None,
    };
    Some(match name {
        Some(name) => format!("<{name}>"),
        None => format!("<0x{:02x}>", c as u32),
    })
}

/// The labels of the chars of `text` drawn as labels, by char.
pub fn control_labels(
    text: &str,
    style: ControlStyle,
    unicode: UnicodeWhiteSpace,
) -> Vec<(usize, String)> {
    text.chars()
        .enumerate()
        .filter(|&(_, c)| (c < ' ' && c != '\n' && c != '\t') || c >= '\u{7f}')
        .filter_map(|(i, c)| Some((i, control_label(c, style, unicode)?)))
        .collect()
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

/// Abbreviations: the ASCII control codes' and C1's, and Unicode white space's (`NBSP`, `ZWS` and
/// `FWSP` as Sublime 4215 writes them; the others by the same pattern, not checked).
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
        '\u{feff}' => "ZWNBSP",
        _ => return None,
    })
}
