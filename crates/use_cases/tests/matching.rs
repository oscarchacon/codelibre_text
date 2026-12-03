//! Tests for `use_cases::matching`: what a view marks around its caret, with the fake syntax's
//! scopes (strings between double quotes; in HTML, tags at each `<`).

use std::path::Path;

use entities::matching::{BracketPair, TagPair};
use entities::selection::Selection;
use test_support::World;
use use_cases::editing::{DragBy, DragCombine, DragPoint, DragSelect};
use use_cases::Editor;

fn open(world: &World, path: &str, text: &str) -> (Editor, u64) {
    world.disk.put(path, text);
    let mut editor = world.editor();
    editor.open_file(Path::new(path));
    let id = editor.active_document().unwrap().id;
    (editor, id)
}

/// Selects `selections`: the first as the view reports it, the others added as Ctrl + click and
/// drag adds them.
fn select(editor: &mut Editor, id: u64, selections: &[Selection]) {
    editor.sync_selection_from_view(id, selections[0]);
    for s in &selections[1..] {
        for pressed in [true, false] {
            editor.drag_select(
                id,
                DragSelect {
                    anchor: DragPoint::at(s.anchor),
                    head: DragPoint::at(s.head),
                    by: DragBy::Characters,
                    combine: DragCombine::Add,
                    pressed,
                },
            );
        }
        editor.end_drag_select();
    }
}

#[test]
fn brackets_next_to_the_caret_and_around_it_are_marked() {
    let world = World::new();
    let (mut editor, id) = open(&world, "/p/a.py", "def f(a, b):\n    x = {\"(\": [1]}\n");
    select(&mut editor, id, &[Selection::caret(6)]);
    assert_eq!(
        editor.view_marks(id).brackets,
        Some(BracketPair {
            open: 5,
            close: 10,
            content: false
        })
    );
    select(&mut editor, id, &[Selection::caret(8)]);
    assert_eq!(
        editor.view_marks(id).brackets,
        Some(BracketPair {
            open: 5,
            close: 10,
            content: true
        })
    );
    // Next to the `(` of a string: the braces around it.
    select(&mut editor, id, &[Selection::caret(23)]);
    assert_eq!(
        editor.view_marks(id).brackets,
        Some(BracketPair {
            open: 21,
            close: 30,
            content: true
        })
    );
}

#[test]
fn brackets_are_looked_for_within_4000_chars_of_the_caret() {
    let world = World::new();
    let line = format!("{}\n", "x".repeat(49));
    // `f(` + 3950 chars + `)`: found; 4000 chars: not, either way.
    let near = format!("f({}{})\n", line.repeat(79), "");
    let far = format!("f({})\n", line.repeat(80));
    let (mut editor, id) = open(&world, "/p/near.py", &near);
    select(&mut editor, id, &[Selection::caret(2)]);
    assert!(editor.view_marks(id).brackets.is_some());
    let end = near.chars().count() - 1;
    select(&mut editor, id, &[Selection::caret(end)]);
    assert!(editor.view_marks(id).brackets.is_some());
    let (mut editor, id) = open(&world, "/p/far.py", &far);
    select(&mut editor, id, &[Selection::caret(2)]);
    assert_eq!(editor.view_marks(id).brackets, None);
    let end = far.chars().count() - 1;
    select(&mut editor, id, &[Selection::caret(end)]);
    assert_eq!(editor.view_marks(id).brackets, None);
}

#[test]
fn the_settings_turn_each_mark_off() {
    let world = World::new();
    let (mut editor, id) = open(&world, "/p/a.py", "f(xy) [y]\n");
    select(&mut editor, id, &[Selection::caret(3)]);
    assert!(editor.view_marks(id).brackets.is_some());
    editor.set_view_setting("match_brackets_content", serde_json::json!(false));
    assert_eq!(editor.view_marks(id).brackets, None);
    editor.set_view_setting("match_brackets", serde_json::json!(false));
    select(&mut editor, id, &[Selection::caret(1)]);
    assert_eq!(editor.view_marks(id).brackets, None);
    editor.set_view_setting("match_brackets", serde_json::json!(true));
    editor.set_view_setting("match_brackets_square", serde_json::json!(false));
    select(&mut editor, id, &[Selection::caret(7)]);
    assert_eq!(editor.view_marks(id).brackets, None);
}

#[test]
fn several_selections_or_a_selection_mark_no_brackets() {
    let world = World::new();
    let (mut editor, id) = open(&world, "/p/a.py", "f(a, b)\ng(c)\nab ab\n");
    select(
        &mut editor,
        id,
        &[Selection::caret(2), Selection::caret(10)],
    );
    assert_eq!(editor.view_marks(id), Default::default());
    select(&mut editor, id, &[Selection::new(2, 3)]);
    assert_eq!(editor.view_marks(id).brackets, None);
}

#[test]
fn a_selected_word_outlines_its_other_occurrences() {
    let world = World::new();
    let (mut editor, id) = open(&world, "/p/a.txt", "foo bar foo foobar\nfoo\n");
    select(&mut editor, id, &[Selection::new(0, 3)]);
    assert_eq!(editor.view_marks(id).selection_matches, vec![8..11, 19..22]);
    select(&mut editor, id, &[Selection::new(1, 3)]);
    assert!(editor.view_marks(id).selection_matches.is_empty());
    select(
        &mut editor,
        id,
        &[Selection::new(0, 3), Selection::new(19, 22)],
    );
    assert!(editor.view_marks(id).selection_matches.is_empty());
    editor.set_view_setting("match_selection", serde_json::json!(false));
    select(&mut editor, id, &[Selection::new(0, 3)]);
    assert!(editor.view_marks(id).selection_matches.is_empty());
}

#[test]
fn the_word_separators_setting_says_what_a_word_is() {
    let world = World::new();
    let (mut editor, id) = open(&world, "/p/a.txt", "a-b x a-b\n");
    select(&mut editor, id, &[Selection::new(0, 3)]);
    assert!(editor.view_marks(id).selection_matches.is_empty());
    editor.set_view_setting("word_separators", serde_json::json!("./()"));
    assert_eq!(editor.view_marks(id).selection_matches, vec![6..9]);
}

#[test]
fn tags_are_matched_in_html_only() {
    let world = World::new();
    let page = "<div class=\"a<b\">\n  <br>\n  <p>x</p>\n</div>\n";
    let (mut editor, id) = open(&world, "/p/a.html", page);
    select(&mut editor, id, &[Selection::caret(2)]);
    assert_eq!(
        editor.view_marks(id).tags,
        Some(TagPair {
            open: 1..4,
            close: 38..41
        })
    );
    // In a void element: the element around it.
    select(&mut editor, id, &[Selection::caret(22)]);
    assert_eq!(
        editor.view_marks(id).tags,
        Some(TagPair {
            open: 1..4,
            close: 38..41
        })
    );
    select(&mut editor, id, &[Selection::caret(30)]);
    assert_eq!(editor.view_marks(id).tags, None, "between tags");
    editor.set_view_setting("match_tags", serde_json::json!(false));
    select(&mut editor, id, &[Selection::caret(2)]);
    assert_eq!(editor.view_marks(id).tags, None);

    let (mut editor, id) = open(&world, "/p/b.py", "x = '<div>' + '</div>'\n");
    select(&mut editor, id, &[Selection::caret(6)]);
    assert_eq!(editor.view_marks(id).tags, None);
}
