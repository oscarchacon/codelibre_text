//! Tests for guessing a file's indentation (`entities::indentation`).

use entities::indentation::{detect, Indentation};

fn spaces(tab_size: usize) -> Option<Indentation> {
    Some(Indentation {
        spaces: true,
        tab_size: Some(tab_size),
    })
}

#[test]
fn lines_indented_with_tabs_say_tabs() {
    assert_eq!(
        detect("fn a() {\n\tb();\n\tif c {\n\t\td();\n\t}\n}\n"),
        Some(Indentation {
            spaces: false,
            tab_size: None,
        })
    );
}

#[test]
fn lines_indented_with_spaces_give_the_step_between_levels() {
    assert_eq!(detect("a:\n  b:\n    c\n  d\n"), spaces(2));
    assert_eq!(
        detect("def a():\n    if b:\n        c()\n    return\n"),
        spaces(4)
    );
}

#[test]
fn alignment_now_and_then_does_not_change_the_step() {
    let text = "a(\n    b,\n    c,\n       d)\n    e\n        f\n";
    assert_eq!(detect(text), spaces(4));
}

#[test]
fn the_middle_of_a_block_comment_and_blank_lines_are_skipped() {
    let text = "/**\n * doc\n *\n */\nfn a() {\n\tb();\n\n\tc();\n}\n";
    assert_eq!(detect(text).map(|i| i.spaces), Some(false));
}

#[test]
fn a_text_with_no_indented_line_says_nothing() {
    assert_eq!(detect("a\nb\n\nc\n"), None);
    assert_eq!(detect(""), None);
    // A whitespace-only line is not an indented line.
    assert_eq!(detect("a\nb\n   \n"), None);
}

#[test]
fn a_stray_line_of_the_other_kind_does_not_decide() {
    let spaces_with_one_tab = "a:\n  b:\n    c\n  d\n\te\n  f\n";
    assert_eq!(detect(spaces_with_one_tab), spaces(2));
    let tabs_with_one_space_line = "a {\n\tb\n\tc\n    d\n\te\n}\n";
    assert_eq!(detect(tabs_with_one_space_line).map(|i| i.spaces), Some(false));
}

#[test]
fn as_many_tab_lines_as_space_lines_say_tabs() {
    assert_eq!(detect("a\n\tb\n  c\n").map(|i| i.spaces), Some(false));
}

#[test]
fn only_the_first_lines_are_looked_at() {
    let mut text = "a\n".repeat(entities::indentation::SAMPLE_LINES);
    text.push_str("\tb\n");
    assert_eq!(detect(&text), None);
}

#[test]
fn spaces_with_no_clear_step_leave_the_tab_size() {
    assert_eq!(
        detect("a\n b\n"),
        Some(Indentation {
            spaces: true,
            tab_size: None,
        })
    );
}
