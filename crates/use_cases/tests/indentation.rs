//! Tests for `detect_indentation` (`use_cases::indentation`) and the per-view settings the
//! View > Indentation menu sets.

use serde_json::json;
use test_support::{open, World};

#[test]
fn a_file_opened_takes_the_indentation_it_uses() {
    let world = World::new()
        .with_file("/p/a.yaml", "a:\n  b:\n    c: 1\n")
        .with_file("/p/b.c", "int a() {\n\treturn 1;\n}\n");
    let mut editor = world.editor();

    open(&mut editor, "/p/a.yaml");
    assert!(editor
        .view_settings()
        .bool("translate_tabs_to_spaces", false));
    assert_eq!(editor.view_settings().usize("tab_size", 0), 2);

    open(&mut editor, "/p/b.c");
    assert!(!editor
        .view_settings()
        .bool("translate_tabs_to_spaces", true));
    assert_eq!(
        editor.view_settings().usize("tab_size", 0),
        4,
        "tabs keep the tab size"
    );
}

#[test]
fn nothing_is_guessed_with_detect_indentation_off() {
    let world = World::new()
        .with_preferences(json!({ "detect_indentation": false }))
        .with_file("/p/a.yaml", "a:\n  b: 1\n");
    let mut editor = world.editor();
    open(&mut editor, "/p/a.yaml");

    assert!(!editor
        .view_settings()
        .bool("translate_tabs_to_spaces", false));
    assert_eq!(editor.view_settings().usize("tab_size", 0), 4);

    // The command guesses all the same, and says what it set as Sublime does.
    editor.detect_indentation(true);
    assert!(editor
        .view_settings()
        .bool("translate_tabs_to_spaces", false));
    assert_eq!(editor.view_settings().usize("tab_size", 0), 2);
    assert_eq!(
        status(&editor),
        "Detect Indentation: Setting indentation to 2 spaces"
    );
}

fn status(editor: &use_cases::Editor) -> String {
    editor
        .state()
        .status
        .as_ref()
        .map(|s| s.text.clone())
        .unwrap_or_default()
}

#[test]
fn the_command_says_tabs_and_only_when_asked() {
    let world = World::new().with_file("/p/b.c", "int a() {\n\treturn 1;\n}\n");
    let mut editor = world.editor();
    open(&mut editor, "/p/b.c");

    editor.detect_indentation(false);
    assert_eq!(status(&editor), "");
    editor.detect_indentation(true);
    assert_eq!(
        status(&editor),
        "Detect Indentation: Setting indentation to tabs"
    );
}

#[test]
fn opening_a_file_shows_no_message() {
    let world = World::new().with_file("/p/a.yaml", "a:\n  b: 1\n");
    let mut editor = world.editor();
    open(&mut editor, "/p/a.yaml");
    assert_eq!(status(&editor), "");
}

#[test]
fn the_setting_commands_change_the_active_view_only() {
    let world = World::new()
        .with_file("/p/a.txt", "a")
        .with_file("/p/b.txt", "b");
    let mut editor = world.editor();
    open(&mut editor, "/p/a.txt");
    open(&mut editor, "/p/b.txt");

    editor.set_view_setting("tab_size", json!(8));
    editor.toggle_view_setting("translate_tabs_to_spaces");
    assert_eq!(editor.view_settings().usize("tab_size", 0), 8);
    assert!(editor
        .view_settings()
        .bool("translate_tabs_to_spaces", false));

    open(&mut editor, "/p/a.txt");
    assert_eq!(editor.view_settings().usize("tab_size", 0), 4);
    assert!(!editor
        .view_settings()
        .bool("translate_tabs_to_spaces", true));
}

#[test]
fn without_a_view_the_setting_commands_change_the_window() {
    let world = World::new();
    let mut editor = world.editor();
    editor.close_all_documents();
    editor.set_view_setting("tab_size", json!(3));
    assert_eq!(editor.global_settings().usize("tab_size", 0), 3);
}
