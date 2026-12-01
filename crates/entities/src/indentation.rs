//! Guessing a file's indentation (`detect_indentation`): whether it is indented with tabs or
//! spaces, and with which tab size, from the leading white space of its lines.

use std::collections::BTreeMap;

/// How many lines of a file are looked at: enough to see how it is indented, without reading
/// a big file whole each time it opens.
pub const SAMPLE_LINES: usize = 10_000;

/// What `detect_indentation` reads from a file's text: whether its lines are indented with
/// spaces (`spaces`, so `translate_tabs_to_spaces`), and with which `tab_size` (none when the
/// text shows no clear step, so the current tab size stays).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indentation {
    pub spaces: bool,
    pub tab_size: Option<usize>,
}

/// Sublime's `detect_indentation`: the text's indentation from the leading white space of its
/// first [`SAMPLE_LINES`] lines. Blank lines and the middle lines of a block comment (`*` as the
/// first non-space character) are left out, as they do not show the code's indentation.
///
/// Lines indented with a tab and lines indented with two spaces or more are counted: the more
/// common wins (tabs on a tie), so a stray line of the other kind does not decide. With spaces,
/// the step between levels is the most common difference between consecutive levels of the
/// space-indented lines; a difference of one space is alignment, not indentation, so it does
/// not change the tab size. With tabs the tab size is left alone.
pub fn detect(text: &str) -> Option<Indentation> {
    let mut levels: Vec<usize> = Vec::new();
    let mut tab_lines = 0usize;
    let mut space_lines = 0usize;

    for line in text.lines().take(SAMPLE_LINES) {
        let leading = line.len() - line.trim_start_matches([' ', '\t']).len();
        // Blank lines and block-comment continuations (`*` as the first non-space character)
        // do not show the code's indentation, so they are left out altogether.
        let rest = &line[leading..];
        if rest.is_empty() || rest.starts_with('*') {
            continue;
        }
        if line.starts_with('\t') {
            tab_lines += 1;
        } else if !line[..leading].contains('\t') {
            if leading > 1 {
                space_lines += 1;
            }
            levels.push(leading);
        }
    }

    if tab_lines > 0 && tab_lines >= space_lines {
        return Some(Indentation {
            spaces: false,
            tab_size: None,
        });
    }
    if levels.iter().all(|&level| level == 0) {
        return None;
    }
    Some(Indentation {
        spaces: true,
        tab_size: guess_step(&levels),
    })
}

/// The step between indentation levels: the most common positive difference between
/// consecutive levels (a single space is left out, as it is alignment). A smaller step wins a
/// tie, since a deeper jump is a multiple of it.
fn guess_step(levels: &[usize]) -> Option<usize> {
    let mut counts = BTreeMap::<usize, usize>::new();
    let mut previous = 0usize;
    for &level in levels {
        if level > previous {
            *counts.entry(level - previous).or_default() += 1;
        }
        previous = level;
    }
    counts
        .into_iter()
        .filter(|&(diff, _)| diff > 1)
        .max_by_key(|&(diff, count)| (count, std::cmp::Reverse(diff)))
        .map(|(diff, _)| diff)
}
