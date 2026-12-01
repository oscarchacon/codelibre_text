//! Guessing a file's indentation (`detect_indentation`): whether it is indented with tabs or
//! spaces, and with which tab size, from the leading white space of its lines.
//!
//! The rule is what Sublime Text 4215 does, found by running it on probe files (2026-12-01).

use std::collections::BTreeMap;

/// How much of a file is looked at, in chars: Sublime reads its first 16 KB (an indented line
/// that does not fit whole is not seen).
pub const SAMPLE_CHARS: usize = 16_384;

/// What `detect_indentation` reads from a file's text: whether its lines are indented with
/// spaces (`spaces`, so `translate_tabs_to_spaces`), and with which `tab_size` (none when the
/// text shows no clear step, so the current tab size stays).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indentation {
    pub spaces: bool,
    pub tab_size: Option<usize>,
}

/// Sublime's `detect_indentation`, over the first [`SAMPLE_CHARS`] chars of the text. Blank
/// lines and the middle lines of a block comment (`*` as the first non-space character) are
/// left out.
///
/// - Lines indented with a tab and lines indented with two spaces or more are counted; the
///   more common wins, tabs on a tie. One space is alignment: a text indented only that way
///   says nothing.
/// - The tab size is the step between levels of the space-indented lines, whichever wins: the
///   most common rise from one line to the next (a smaller one on a tie), not counting a rise
///   of one space, nor the line after one indented with a tab. None when there is no rise.
pub fn detect(text: &str) -> Option<Indentation> {
    let sample = match text.char_indices().nth(SAMPLE_CHARS) {
        Some((end, _)) => &text[..end],
        None => text,
    };
    // Each line's level in spaces; `None` for one indented with tabs (or a mix).
    let mut levels: Vec<Option<usize>> = Vec::new();
    let mut tab_lines = 0usize;
    let mut space_lines = 0usize;

    for line in sample.lines() {
        let leading = line.len() - line.trim_start_matches([' ', '\t']).len();
        let rest = &line[leading..];
        if rest.is_empty() || rest.starts_with('*') {
            continue;
        }
        let white = &line[..leading];
        if white.contains('\t') {
            if white.starts_with('\t') {
                tab_lines += 1;
            }
            levels.push(None);
        } else {
            if leading > 1 {
                space_lines += 1;
            }
            levels.push(Some(leading));
        }
    }

    if tab_lines == 0 && space_lines == 0 {
        return None;
    }
    Some(Indentation {
        spaces: space_lines > tab_lines,
        tab_size: guess_step(&levels),
    })
}

/// The step between indentation levels: the most common rise between consecutive lines (a
/// rise of one space is left out, as it is alignment, and so is the line after a tab-indented
/// one). A smaller step wins a tie.
fn guess_step(levels: &[Option<usize>]) -> Option<usize> {
    let mut counts = BTreeMap::<usize, usize>::new();
    let mut previous = Some(0usize);
    for &level in levels {
        if let (Some(before), Some(now)) = (previous, level) {
            if now > before + 1 {
                *counts.entry(now - before).or_default() += 1;
            }
        }
        previous = level;
    }
    counts
        .into_iter()
        .max_by_key(|&(diff, count)| (count, std::cmp::Reverse(diff)))
        .map(|(diff, _)| diff)
}
