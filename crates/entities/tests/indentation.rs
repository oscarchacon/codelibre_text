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
fn spaces_with_no_clear_step_leave_the_tab_size() {
    assert_eq!(
        detect("a\n b\n"),
        Some(Indentation {
            spaces: true,
            tab_size: None,
        })
    );
}
