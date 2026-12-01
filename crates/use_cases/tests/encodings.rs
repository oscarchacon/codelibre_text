//! Tests for the encoding commands (`use_cases::encodings`): `set_encoding`, `save {encoding}`
//! and `reopen {encoding}`.

use entities::encoding::Encoding;
use test_support::{open, status, World};
use use_cases::editing::TextCommand;

fn encoding(editor: &use_cases::editor::Editor) -> Encoding {
    editor.active_document().unwrap().encoding
}

#[test]
fn set_encoding_changes_what_the_next_save_writes() {
    let world = World::new().with_file("/p/a.txt", "\u{e9}");
    let mut editor = world.editor();
    open(&mut editor, "/p/a.txt");

    editor.set_encoding("utf-16 le");
    assert_eq!(encoding(&editor), Encoding::Utf16Le);
    assert_eq!(editor.active_document().unwrap().text, "\u{e9}");
    assert!(editor.save_active(false));
    assert_eq!(world.file_bytes("/p/a.txt"), vec![0xE9, 0]);
}

#[test]
fn set_encoding_makes_the_file_dirty_until_it_is_saved() {
    // As in Sublime 4215, both the command and `view.set_encoding()`.
    let world = World::new().with_file("/p/a.txt", "hello\n");
    let mut editor = world.editor();
    open(&mut editor, "/p/a.txt");
    let dirty = |editor: &use_cases::editor::Editor| editor.active_document().unwrap().is_dirty();
    assert!(!dirty(&editor));

    editor.set_encoding("UTF-16 LE");
    assert!(dirty(&editor));
    assert!(editor.save_active(false));
    assert!(!dirty(&editor));
}

#[test]
fn bytes_an_encoding_has_no_character_for_are_null_and_the_encoding_stays() {
    // 0xA1 means nothing in Arabic (ISO 8859-6): Sublime 4215 reads it as U+0000 and writes a
    // null byte back, still in that encoding.
    let world = World::new().with_file("/p/a.txt", vec![b'a', 0xA1, b'b', 0xC7, b'\n']);
    let mut editor = world.editor();
    open(&mut editor, "/p/a.txt");
    editor.reopen_with_encoding("Arabic (ISO 8859-6)");
    assert_eq!(editor.active_document().unwrap().text, "a\0b\u{627}\n");

    editor.run_text_command(TextCommand::Insert("x".into()));
    assert!(editor.save_active(false));
    assert_eq!(
        world.file_bytes("/p/a.txt"),
        vec![b'x', b'a', 0, b'b', 0xC7, b'\n']
    );
    let arabic = Encoding::from_name("Arabic (ISO 8859-6)").unwrap();
    assert_eq!(encoding(&editor), arabic);
}

#[test]
fn an_unknown_encoding_changes_nothing_and_says_so() {
    let world = World::new().with_file("/p/a.txt", "\u{e9}");
    let mut editor = world.editor();
    open(&mut editor, "/p/a.txt");

    editor.set_encoding("Klingon");
    assert_eq!(encoding(&editor), Encoding::Utf8);
    assert!(status(&editor).contains("Klingon"));
    assert!(!editor.save_with_encoding("Klingon"));
}

#[test]
fn save_with_encoding_saves_in_that_encoding_from_then_on() {
    let world = World::new().with_file("/p/a.txt", "\u{e9}");
    let mut editor = world.editor();
    open(&mut editor, "/p/a.txt");

    assert!(editor.save_with_encoding("Western (Windows 1252)"));
    assert_eq!(world.file_bytes("/p/a.txt"), vec![0xE9]);
    assert_eq!(encoding(&editor), Encoding::WINDOWS_1252);

    editor.run_text_command(TextCommand::Insert("a".into()));
    assert!(editor.save_with_encoding(""));
    assert_eq!(world.file_bytes("/p/a.txt"), vec![b'a', 0xE9]);

    assert!(editor.save_with_encoding("utf-8 with bom"));
    assert_eq!(
        world.file_bytes("/p/a.txt"),
        vec![0xEF, 0xBB, 0xBF, b'a', 0xC3, 0xA9]
    );
}

#[test]
fn reopen_reads_the_file_again_in_the_encoding_chosen() {
    // "Ð¶" in UTF-8 is "ж" read as Windows 1252; the user knows better.
    let world = World::new().with_file("/p/a.txt", vec![0xD0, 0xB6]);
    let mut editor = world.editor();
    open(&mut editor, "/p/a.txt");
    assert_eq!(editor.active_document().unwrap().text, "\u{436}");

    editor.reopen_with_encoding("Western (Windows 1252)");
    let doc = editor.active_document().unwrap();
    assert_eq!(doc.text, "\u{d0}\u{b6}");
    assert_eq!(doc.encoding, Encoding::WINDOWS_1252);
    assert!(!doc.is_dirty());
}

#[test]
fn reopen_discards_the_changes_and_can_be_undone() {
    let world = World::new().with_file("/p/a.txt", "abc");
    let mut editor = world.editor();
    open(&mut editor, "/p/a.txt");
    editor.run_text_command(TextCommand::Insert("x".into()));
    // Each command is a step of its own (the command controller closes them).
    editor.close_undo_steps();

    editor.reopen_with_encoding("Hexadecimal");
    let doc = editor.active_document().unwrap();
    assert_eq!(doc.text, "6162 63");
    assert_eq!(doc.encoding, Encoding::Hexadecimal);

    editor.close_undo_steps();
    editor.undo();
    assert_eq!(editor.active_document().unwrap().text, "xabc");
}

#[test]
fn reopen_as_undefined_detects_with_the_user_s_settings() {
    // 0xE4 0xE0: "да" in Cyrillic (Windows 1251), the fallback chosen; "äà" in Sublime's default.
    let world = World::new()
        .with_preferences(serde_json::json!({ "fallback_encoding": "Cyrillic (Windows 1251)" }))
        .with_file("/p/a.txt", vec![0xE4, 0xE0]);
    let mut editor = world.editor();
    open(&mut editor, "/p/a.txt");
    editor.reopen_with_encoding("Western (Windows 1252)");
    assert_eq!(editor.active_document().unwrap().text, "äà");

    editor.reopen_with_encoding("Undefined");
    assert_eq!(editor.active_document().unwrap().text, "да");
}

#[test]
fn reopen_does_nothing_on_a_view_without_a_file() {
    let world = World::new();
    let mut editor = world.editor();
    editor.run_text_command(TextCommand::Insert("abc".into()));

    editor.reopen_with_encoding("utf-8");
    assert_eq!(editor.active_document().unwrap().text, "abc");
}
