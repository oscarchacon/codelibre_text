//! Tests for `controllers::command_controller` (Sublime command names → use cases).

use std::path::PathBuf;

use entities::command::Command;
use entities::document::LineEnding;
use entities::selection::Selection;
use interface_adapters::controllers::command_controller::{
    close_quick_panel, hooked_widget_input, poll_plugins, run, run_during_event,
};
use interface_adapters::gateways::{builtin_resources, sublime_json};
use interface_adapters::view_state::{ViewRequest, ViewState, WidgetEdit, WidgetKey};
use serde_json::{json, Value};
use test_support::{active_text, open, plugin_call, status, World};
use use_cases::editing::TextCommand;
use use_cases::gateways::{PluginCommandKind, PluginMessage, ProcessEvent};
use use_cases::search::{CandidateTarget, SearchKind};
use use_cases::Editor;

fn cmd(name: &str) -> Command {
    Command::new(name)
}

fn cmd_with(name: &str, args: Value) -> Command {
    Command::with_args(name, args)
}

/// An editor showing `text` with `selection`, plus a fresh view state.
fn setup(world: &World, text: &str, selection: Selection) -> (Editor, ViewState) {
    let mut editor = world.editor();
    editor.run_text_command(TextCommand::Insert(text.into()));
    let id = editor.active_document().unwrap().id;
    editor.sync_selection_from_view(id, selection);
    (editor, ViewState::default())
}

fn text_after(command: Command, text: &str, selection: Selection) -> String {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, text, selection);
    run(&mut editor, &mut view, &command);
    active_text(&editor)
}

#[test]
fn each_command_is_one_undo_step_and_undo_runs_at_once() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "hello", Selection::caret(5));

    run(&mut editor, &mut view, &cmd("left_delete"));
    run(&mut editor, &mut view, &cmd("left_delete"));
    assert_eq!(active_text(&editor), "hel");

    run(&mut editor, &mut view, &cmd("undo"));
    assert_eq!(active_text(&editor), "hell", "one command taken back");
    assert!(
        view.take_requests().is_empty(),
        "nothing left for the widget"
    );
    run(&mut editor, &mut view, &cmd("soft_undo"));
    assert_eq!(active_text(&editor), "hello");
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::caret(5)
    );
    run(&mut editor, &mut view, &cmd("redo"));
    assert_eq!(active_text(&editor), "hell");
}

#[test]
fn undo_runs_during_plugin_events_too() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "hello", Selection::caret(5));
    run(&mut editor, &mut view, &cmd("left_delete"));

    assert!(run_during_event(&mut editor, &cmd("undo")));
    assert_eq!(active_text(&editor), "hello", "at once, not a frame later");
    assert!(run_during_event(&mut editor, &cmd("redo_or_repeat")));
    assert_eq!(active_text(&editor), "hell");
}

#[test]
fn a_focused_field_undoes_its_own_typing() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "hello", Selection::caret(5));
    run(&mut editor, &mut view, &cmd("left_delete"));
    view.field_has_focus = true;

    run(&mut editor, &mut view, &cmd("undo"));
    assert_eq!(active_text(&editor), "hell", "the text keeps its edit");
    assert!(matches!(
        view.take_requests().as_slice(),
        [ViewRequest::WidgetEdit(WidgetEdit::Undo)]
    ));
}

// ----- files ---------------------------------------------------------------------------------------

#[test]
fn new_file_and_close() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "", Selection::caret(0));
    run(&mut editor, &mut view, &cmd("new_file"));
    assert_eq!(editor.state().documents.len(), 2);
    run(&mut editor, &mut view, &cmd("close"));
    run(&mut editor, &mut view, &cmd("close_file"));
    assert!(editor.state().documents.is_empty());
}

#[test]
fn save_and_save_as() {
    let world = World::new().with_file("/p/a.txt", "a");
    *world.dialogs.save_path.borrow_mut() = Some(PathBuf::from("/p/b.txt"));
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.txt");
    editor.run_text_command(TextCommand::Insert("1".into()));
    run(&mut editor, &mut view, &cmd("save"));
    assert_eq!(world.file_text("/p/a.txt"), "1a");
    run(&mut editor, &mut view, &cmd("prompt_save_as"));
    assert_eq!(world.file_text("/p/b.txt"), "1a");
}

#[test]
fn open_folder_expands_it_and_shows_the_side_bar() {
    let world = World::new().with_dir("/p");
    *world.dialogs.folder_to_open.borrow_mut() = Some(PathBuf::from("/p"));
    let mut editor = world.editor();
    let mut view = ViewState::default();
    view.show_side_bar = false;
    run(&mut editor, &mut view, &cmd("prompt_open_folder"));
    assert!(view.show_side_bar);
    assert!(view.expanded_folders.contains(&PathBuf::from("/p")));
    assert_eq!(editor.state().folders, vec![PathBuf::from("/p")]);
}

#[test]
fn open_file_and_open_dir_expand_package_paths() {
    let world = World::new().with_file("/packages/User/a.txt", "hi");
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with("open_file", json!({ "file": "${packages}/User/a.txt" })),
    );
    assert_eq!(active_text(&editor), "hi");
    run(
        &mut editor,
        &mut view,
        &cmd_with("open_dir", json!({ "dir": "${packages}" })),
    );
    assert_eq!(
        *world.opened_folders.borrow(),
        vec![PathBuf::from("/packages")]
    );
}

#[test]
fn open_url_and_report_issue_open_the_browser() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with("open_url", json!({ "url": "https://example.com" })),
    );
    run(&mut editor, &mut view, &cmd("report_issue"));
    let urls = world.opened_urls.borrow();
    assert_eq!(urls[0], "https://example.com");
    assert!(urls[1].contains("template=bug_report.yml&version="));
}

#[test]
fn close_window_and_exit_ask_the_window_to_close() {
    for (name, request) in [
        ("close_window", ViewRequest::CloseWindow),
        ("exit", ViewRequest::Exit),
    ] {
        let world = World::new();
        let mut editor = world.editor();
        let mut view = ViewState::default();
        run(&mut editor, &mut view, &cmd(name));
        assert_eq!(view.take_requests(), vec![request]);
    }
}

#[test]
fn new_window_and_clone_file() {
    let world = World::new().with_file("/p/a.txt", "abc");
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.txt");
    run(&mut editor, &mut view, &cmd("clone_file"));
    assert_eq!(editor.state().documents.len(), 2, "two views of a.txt");
    let (original, clone) = (
        editor.state().documents[0].id,
        editor.state().documents[1].id,
    );
    assert_eq!(editor.clones_of(original), vec![clone]);

    run(&mut editor, &mut view, &cmd("new_window"));
    assert_eq!(editor.window_ids(), vec![1, 2]);
    assert_eq!(editor.current_window(), 2);
    assert!(editor.state().documents.is_empty(), "a new window is empty");
    assert_eq!(editor.window_of_view(clone), Some(1));
}

#[test]
fn refresh_folder_list_reindexes() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let before = world.file_index.rebuilds.borrow().len();
    run(&mut editor, &mut view, &cmd("refresh_folder_list"));
    assert_eq!(world.file_index.rebuilds.borrow().len(), before + 1);
}

#[test]
fn reopen_revert_and_close_all() {
    let world = World::new().with_file("/p/a.txt", "a");
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.txt");
    editor.run_text_command(TextCommand::Insert("x".into()));
    run(&mut editor, &mut view, &cmd("revert"));
    assert_eq!(active_text(&editor), "a");
    run(&mut editor, &mut view, &cmd("close_all"));
    assert!(editor.state().documents.is_empty());
    run(&mut editor, &mut view, &cmd("reopen_last_file"));
    assert_eq!(active_text(&editor), "a");
}

// ----- quick panel ---------------------------------------------------------------------------------

#[test]
fn show_overlay_opens_the_palette_or_goto_with_preset_text() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    view.focus_editor = false;
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_overlay", json!({ "overlay": "command_palette" })),
    );
    assert_eq!(
        view.quick_panel.as_ref().unwrap().kind,
        SearchKind::Commands
    );

    run(
        &mut editor,
        &mut view,
        &cmd_with("show_overlay", json!({ "overlay": "goto", "text": ":" })),
    );
    let panel = view.quick_panel.as_ref().unwrap();
    assert_eq!(panel.kind, SearchKind::Goto);
    assert_eq!(panel.query, ":");
    assert!(panel.focus_requested);
    assert!(!view.focus_editor, "the quick panel keeps the focus");
}

#[test]
fn unknown_overlays_are_reported() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_overlay", json!({ "overlay": "minimap" })),
    );
    assert!(view.quick_panel.is_none());
    assert_eq!(status(&editor), "Overlay not supported: minimap");
}

#[test]
fn select_color_scheme_starts_on_the_current_scheme_and_cancelling_restores_it() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(&mut editor, &mut view, &cmd("select_color_scheme"));
    let panel = view.quick_panel.as_ref().unwrap();
    assert_eq!(panel.kind, SearchKind::ColorSchemes);
    assert_eq!(panel.results[panel.selected].caption, "Monokai");

    editor.preview_color_scheme("Daylight");
    run(&mut editor, &mut view, &cmd("hide_overlay"));
    assert!(view.quick_panel.is_none());
    assert_eq!(editor.color_scheme_name(), "Monokai");
    assert!(view.focus_editor);
}

#[test]
fn select_language_starts_on_the_current_language() {
    let world = World::new()
        .with_language("es", "Español", &[])
        .with_preferences(serde_json::json!({ "language": "es" }));
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(&mut editor, &mut view, &cmd("select_language"));
    let panel = view.quick_panel.as_ref().unwrap();
    assert_eq!(panel.kind, SearchKind::Languages);
    assert_eq!(panel.results[panel.selected].caption, "Español");
}

#[test]
fn closing_a_normal_quick_panel_changes_no_setting() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_overlay", json!({ "overlay": "goto" })),
    );
    close_quick_panel(&mut editor, &mut view);
    assert!(view.quick_panel.is_none());
    assert_eq!(editor.color_scheme_name(), "Monokai");
}

// ----- find panel ----------------------------------------------------------------------------------

#[test]
fn show_panel_use_buffer_sends_the_results_to_a_tab() {
    let world = World::new();
    world.disk.put("/p/a.txt", "a foo\n");
    let mut editor = world.editor();
    editor.add_folder(PathBuf::from("/p"));
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "show_panel",
            json!({ "panel": "find_in_files", "use_buffer": true }),
        ),
    );
    assert!(editor.find_use_buffer());
    let mut options = editor.state().find.clone();
    options.query = "foo".into();
    editor.set_find_options(options);
    run(&mut editor, &mut view, &cmd("find_all"));
    editor.poll_find_in_files();
    assert!(editor.shown_output_panel().is_none());
    assert_eq!(
        editor.active_document().map(|d| d.id),
        editor.find_results_tab()
    );
    assert!(active_text(&editor).contains("/p/a.txt:\n    1: a foo\n"));
    run(&mut editor, &mut view, &cmd("next_result"));
    assert_eq!(active_text(&editor), "a foo\n");
}

#[test]
fn find_in_files_searches_into_the_results_panel() {
    let world = World::new();
    world.disk.put("/p/a.txt", "a foo\n");
    world.disk.put("/p/b.txt", "nothing\n");
    let mut editor = world.editor();
    editor.add_folder(PathBuf::from("/p"));
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "show_panel",
            json!({ "panel": "find_in_files", "where": "/p, *.txt", "case_sensitive": true }),
        ),
    );
    assert!(view.find_panel.visible && view.find_panel.in_files);
    assert_eq!(editor.find_where(), "/p, *.txt");
    assert!(editor.state().find.case_sensitive);
    let mut options = editor.state().find.clone();
    options.query = "foo".into();
    editor.set_find_options(options);
    run(&mut editor, &mut view, &cmd("find_all"));
    assert!(!view.find_panel.visible, "the results take its place");
    editor.poll_find_in_files();
    let panel = editor.shown_output_panel().unwrap();
    assert_eq!(panel.name, "find_results");
    assert_eq!(
        panel.document.text,
        "Searching 2 files for \"foo\" (case sensitive)\n\n/p/a.txt:\n    1: a foo\n    2  \n\n1 match in 1 file\n"
    );
    run(&mut editor, &mut view, &cmd("next_result"));
    assert_eq!(active_text(&editor), "a foo\n");

    // The same panel toggles; another one replaces it.
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "find_in_files" })),
    );
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "find", "toggle": true })),
    );
    assert!(view.find_panel.visible && !view.find_panel.in_files);
}

#[test]
fn find_all_selects_every_match_in_the_find_panel() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "cat dog cat", Selection::caret(0));
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "find" })),
    );
    let mut options = editor.state().find.clone();
    options.query = "cat".into();
    editor.set_find_options(options);
    run(&mut editor, &mut view, &cmd("find_all"));
    let doc = editor.active_document().unwrap();
    assert_eq!(
        doc.selections(),
        vec![Selection::new(0, 3), Selection::new(8, 11)]
    );
    assert!(!view.find_panel.visible, "close_find_after_find_all");
}

#[test]
fn find_in_folder_opens_find_in_files_on_the_folders() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with("find_in_folder", json!({ "dirs": ["/p/src"] })),
    );
    assert!(view.find_panel.visible && view.find_panel.in_files);
    assert_eq!(editor.find_where(), "/p/src,<project filters>");
    run(
        &mut editor,
        &mut view,
        &cmd_with("add_where_snippet", json!({ "snippet": "-*.${0:txt}" })),
    );
    assert_eq!(editor.find_where(), "/p/src,<project filters>,-*.txt");
    run(&mut editor, &mut view, &cmd("clear_location"));
    assert_eq!(editor.find_where(), "");
}

#[test]
fn show_panel_find_and_replace() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "cat dog", Selection::new(0, 3));
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "find" })),
    );
    assert!(
        view.find_panel.visible && view.find_panel.focus_requested && !view.find_panel.replace_mode
    );
    assert_eq!(
        editor.state().find.query,
        "cat",
        "the selection becomes the query"
    );

    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "replace" })),
    );
    assert!(view.find_panel.replace_mode);

    run(&mut editor, &mut view, &cmd("hide_panel"));
    assert!(!view.find_panel.visible);
    assert!(view.focus_editor);
}

#[test]
fn missing_output_panels_are_reported() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "output.exec" })),
    );
    assert!(!view.find_panel.visible);
    assert_eq!(status(&editor), "Panel not supported: output.exec");
}

#[test]
fn output_panels_take_the_place_of_the_find_panel() {
    let world = World::new().with_plugin_commands(&[("my_build", PluginCommandKind::Window)]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    world.plugins.then([
        plugin_call("window_create_output_panel", json!([1, "exec"])),
        plugin_call(
            "run_command",
            json!(["window", 1, "show_panel", {"panel": "output.exec"}]),
        ),
        PluginMessage::Done { error: None },
    ]);
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "find" })),
    );
    run(&mut editor, &mut view, &cmd("my_build"));
    assert_eq!(
        editor.shown_output_panel().map(|p| p.name.as_str()),
        Some("exec")
    );
    assert!(!view.find_panel.visible, "one panel at a time");

    let show = cmd_with(
        "show_panel",
        json!({ "panel": "output.exec", "toggle": true }),
    );
    run(&mut editor, &mut view, &show);
    assert!(editor.shown_output_panel().is_none(), "toggled off");
    run(&mut editor, &mut view, &show);
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "find" })),
    );
    assert!(editor.shown_output_panel().is_none() && view.find_panel.visible);
    run(&mut editor, &mut view, &show);
    run(&mut editor, &mut view, &cmd("hide_panel"));
    assert!(editor.shown_output_panel().is_none());
}

#[test]
fn find_next_without_a_query_opens_the_find_panel() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(&mut editor, &mut view, &cmd("find_next"));
    assert!(view.find_panel.visible && view.find_panel.focus_requested);
}

#[test]
fn find_under_searches_the_word_at_the_caret() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "foo bar foo", Selection::caret(1));
    run(&mut editor, &mut view, &cmd("find_under"));
    assert_eq!(editor.state().find.query, "foo");
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::new(8, 11)
    );
    run(&mut editor, &mut view, &cmd("find_under_prev"));
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::new(0, 3)
    );
}

#[test]
fn slurp_find_string_and_find_under_expand() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "ab ab ab", Selection::new(0, 2));
    run(&mut editor, &mut view, &cmd("slurp_find_string"));
    assert_eq!(editor.state().find.query, "ab");
    run(&mut editor, &mut view, &cmd("find_under_expand"));
    assert_eq!(
        editor.active_document().unwrap().selections(),
        vec![Selection::new(0, 2), Selection::new(3, 5)]
    );
    run(&mut editor, &mut view, &cmd("find_under_expand_skip"));
    assert_eq!(
        editor.active_document().unwrap().selections(),
        vec![Selection::new(0, 2), Selection::new(6, 8)],
        "the newest selection (3..5) is left out for the next occurrence"
    );
    run(&mut editor, &mut view, &cmd("single_selection"));
    assert!(editor
        .active_document()
        .unwrap()
        .extra_selections()
        .is_empty());
}

const OCCURRENCES_TEXT: &str = "ab abc ab\nsecond line\nthird line";

/// After Ctrl+D from a caret, whether the first view's next occurrences are still whole words
/// (Sublime's probe then selected the first "ab" again from the plugin, with no command, and
/// ran Ctrl+D: it added the last "ab" with whole words, "abc"'s with a plain search).
fn occurrences_mode(editor: &mut Editor, _view: &mut ViewState) -> &'static str {
    let first = editor.state().documents[0].id;
    if editor.state().whole_word_occurrences.contains(&first) {
        "whole"
    } else {
        "plain"
    }
}

/// Ctrl+D on the caret in the first "ab" (it selects it, whole words from then on), then
/// `commands`: whether the occurrences are still whole words.
fn occurrences_after(commands: &[Command]) -> &'static str {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, OCCURRENCES_TEXT, Selection::caret(1));
    run(&mut editor, &mut view, &cmd("find_under_expand"));
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::new(0, 2)
    );
    for command in commands {
        run(&mut editor, &mut view, command);
    }
    occurrences_mode(&mut editor, &mut view)
}

/// Sublime 4215's answers (a probe plugin in a portable copy): Ctrl+D's whole words last while
/// the view's last recorded command is Ctrl+D (or Ctrl+K Ctrl+D), and it records a command that
/// changes the view's text, selections or regions, `copy` and `insert` always.
#[test]
fn ctrl_d_whole_words_last_until_a_command_changes_the_view() {
    let right = cmd_with("move", json!({ "by": "characters", "forward": true }));
    for (commands, mode) in [
        (vec![], "whole"),
        (vec![right.clone()], "plain"),
        (vec![cmd_with("move_to", json!({ "to": "eol" }))], "plain"),
        (vec![cmd("find_all_under")], "plain"),
        (
            vec![cmd_with("select_lines", json!({ "forward": true }))],
            "plain",
        ),
        (vec![cmd("copy")], "plain"),
        (
            vec![cmd_with("insert", json!({ "characters": "" }))],
            "plain",
        ),
        // One selection: nothing to change.
        (vec![cmd("single_selection")], "whole"),
        (vec![cmd("find_under_expand_skip")], "whole"),
        (
            vec![cmd_with("scroll_lines", json!({ "amount": 1.0 }))],
            "whole",
        ),
        (vec![cmd("swap_line_up")], "whole"),
        (vec![cmd("clear_fields")], "whole"),
        (vec![cmd("unfold_all")], "whole"),
        (
            vec![cmd_with(
                "toggle_setting",
                json!({ "setting": "word_wrap" }),
            )],
            "whole",
        ),
        // Window commands change no view.
        (
            vec![cmd_with(
                "show_overlay",
                json!({ "overlay": "command_palette" }),
            )],
            "whole",
        ),
        (vec![cmd("hide_overlay")], "whole"),
        (
            vec![cmd("toggle_side_bar"), cmd("toggle_side_bar")],
            "whole",
        ),
    ] {
        let names: Vec<&str> = commands.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(occurrences_after(&commands), mode, "after {names:?}");
    }
}

#[test]
fn ctrl_d_whole_words_are_each_view_s_own() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, OCCURRENCES_TEXT, Selection::caret(1));
    run(&mut editor, &mut view, &cmd("find_under_expand"));
    // Another view's commands, then back.
    run(&mut editor, &mut view, &cmd("new_file"));
    run(
        &mut editor,
        &mut view,
        &cmd_with("insert", json!({ "characters": "xyz" })),
    );
    run(&mut editor, &mut view, &cmd("prev_view"));
    assert_eq!(occurrences_mode(&mut editor, &mut view), "whole");

    // Two selections: `single_selection` changes them, and so ends the whole words.
    let (mut editor, mut view) = setup(&world, OCCURRENCES_TEXT, Selection::caret(1));
    run(&mut editor, &mut view, &cmd("find_under_expand"));
    run(&mut editor, &mut view, &cmd("find_under_expand"));
    assert_eq!(editor.active_document().unwrap().selections().len(), 2);
    run(&mut editor, &mut view, &cmd("single_selection"));
    assert_eq!(occurrences_mode(&mut editor, &mut view), "plain");
}

#[test]
fn the_text_widget_s_own_edits_and_caret_moves_end_ctrl_d_whole_words() {
    let world = World::new();
    // The widget moves the caret: the view reports it.
    let (mut editor, mut view) = setup(&world, OCCURRENCES_TEXT, Selection::caret(1));
    run(&mut editor, &mut view, &cmd("find_under_expand"));
    let id = editor.active_document().unwrap().id;
    editor.sync_selection_from_view(id, Selection::caret(5));
    assert_eq!(occurrences_mode(&mut editor, &mut view), "plain");
    // The view reporting the same selection is no move.
    let (mut editor, mut view) = setup(&world, OCCURRENCES_TEXT, Selection::caret(1));
    run(&mut editor, &mut view, &cmd("find_under_expand"));
    editor.sync_selection_from_view(id, Selection::new(0, 2));
    assert_eq!(occurrences_mode(&mut editor, &mut view), "whole");
    // Typing in the widget.
    let (mut editor, mut view) = setup(&world, OCCURRENCES_TEXT, Selection::caret(1));
    run(&mut editor, &mut view, &cmd("find_under_expand"));
    editor.note_text_edited(id);
    assert_eq!(occurrences_mode(&mut editor, &mut view), "plain");
    // `select_all` with one selection is the widget's: the view reports what it selected.
    let (mut editor, mut view) = setup(&world, OCCURRENCES_TEXT, Selection::caret(1));
    run(&mut editor, &mut view, &cmd("find_under_expand"));
    run(&mut editor, &mut view, &cmd("select_all"));
    assert!(matches!(
        view.take_requests().as_slice(),
        [ViewRequest::WidgetEdit(_)]
    ));
    let all = OCCURRENCES_TEXT.chars().count();
    editor.sync_selection_from_view(id, Selection::new(0, all));
    assert_eq!(occurrences_mode(&mut editor, &mut view), "plain");
}

#[test]
fn replace_commands() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "a a a", Selection::new(0, 1));
    editor.set_find_options(entities::find::FindOptions {
        query: "a".into(),
        ..Default::default()
    });
    editor.set_replacement("b".into());
    run(&mut editor, &mut view, &cmd("replace_next"));
    assert_eq!(active_text(&editor), "b a a");
    run(&mut editor, &mut view, &cmd("replace_all"));
    assert_eq!(active_text(&editor), "b b b");
}

// ----- view ----------------------------------------------------------------------------------------

#[test]
fn toggling_side_bar_status_bar_and_full_screen() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(&mut editor, &mut view, &cmd("toggle_side_bar"));
    run(&mut editor, &mut view, &cmd("toggle_status_bar"));
    run(&mut editor, &mut view, &cmd("toggle_full_screen"));
    assert!(!view.show_side_bar && !view.show_status_bar && view.fullscreen);
    assert_eq!(view.take_requests(), vec![ViewRequest::SetFullscreen(true)]);
    run(&mut editor, &mut view, &cmd("toggle_distraction_free"));
    assert_eq!(
        view.take_requests(),
        vec![ViewRequest::SetFullscreen(false)]
    );
}

#[test]
fn toggle_minimap_hides_and_shows_the_minimap() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(&mut editor, &mut view, &cmd("toggle_minimap"));
    assert!(!view.show_minimap);
    run(&mut editor, &mut view, &cmd("toggle_minimap"));
    assert!(view.show_minimap);
}

#[test]
fn toggle_tabs_and_toggle_menu_hide_and_show_them() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(&mut editor, &mut view, &cmd("toggle_tabs"));
    run(&mut editor, &mut view, &cmd("toggle_menu"));
    assert!(!view.show_tabs && !view.show_menu);
    run(&mut editor, &mut view, &cmd("toggle_tabs"));
    assert!(view.show_tabs);
}

#[test]
fn font_size_commands() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(&mut editor, &mut view, &cmd("increase_font_size"));
    run(&mut editor, &mut view, &cmd("increase_font_size"));
    run(&mut editor, &mut view, &cmd("decrease_font_size"));
    assert_eq!(editor.global_settings().f32("font_size", 0.0), 12.0);
    run(&mut editor, &mut view, &cmd("reset_font_size"));
    assert_eq!(editor.global_settings().f32("font_size", 0.0), 11.0);
}

#[test]
fn toggle_and_set_setting() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with("toggle_setting", json!({ "setting": "word_wrap" })),
    );
    assert!(editor.view_settings().bool("word_wrap", false));
    run(
        &mut editor,
        &mut view,
        &cmd_with("set_setting", json!({ "setting": "tab_size", "value": 2 })),
    );
    assert_eq!(editor.view_settings().usize("tab_size", 0), 2);
}

#[test]
fn switching_tabs() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    editor.new_file();
    editor.new_file();
    run(
        &mut editor,
        &mut view,
        &cmd_with("select_by_index", json!({ "index": 0 })),
    );
    assert_eq!(editor.state().active, 0);
    run(&mut editor, &mut view, &cmd("next_view"));
    assert_eq!(editor.state().active, 1);
    run(&mut editor, &mut view, &cmd("prev_view"));
    assert_eq!(editor.state().active, 0);
    // Recently used, newest first: 0, 1, 2.
    run(&mut editor, &mut view, &cmd("next_view_in_stack"));
    assert_eq!(editor.state().active, 1, "back to the previous document");
    run(&mut editor, &mut view, &cmd("prev_view_in_stack"));
    assert_eq!(
        editor.state().active,
        2,
        "to the least recently used document"
    );
}

#[test]
fn set_file_type_and_line_endings() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "set_file_type",
            json!({ "syntax": "Packages/Rust/Rust.sublime-syntax" }),
        ),
    );
    assert_eq!(editor.active_document().unwrap().syntax, "Rust");
    run(
        &mut editor,
        &mut view,
        &cmd_with("set_line_ending", json!({ "type": "windows" })),
    );
    assert_eq!(
        editor.active_document().unwrap().line_ending,
        LineEnding::Windows
    );
    run(
        &mut editor,
        &mut view,
        &cmd_with("set_line_ending", json!({ "type": "unix" })),
    );
    assert_eq!(
        editor.active_document().unwrap().line_ending,
        LineEnding::Unix
    );
}

// ----- text ----------------------------------------------------------------------------------------

#[test]
fn text_commands_by_sublime_name() {
    let caret = Selection::caret;
    let cases: Vec<(Command, &str, Selection, &str)> = vec![
        (cmd("duplicate_line"), "a", caret(0), "a\na"),
        (cmd("swap_line_up"), "a\nb", caret(2), "b\na"),
        (cmd("swap_line_down"), "a\nb", caret(0), "b\na"),
        (cmd("indent"), "a", caret(0), "\ta"),
        (cmd("unindent"), "\ta", caret(0), "a"),
        (cmd("join_lines"), "a\nb", caret(0), "a b"),
        (cmd("upper_case"), "ab", caret(0), "AB"),
        (cmd("lower_case"), "AB", caret(0), "ab"),
        (cmd("title_case"), "ab cd", Selection::new(0, 5), "Ab Cd"),
        (cmd("swap_case"), "aB", caret(0), "Ab"),
        (cmd("transpose"), "ab", caret(1), "ba"),
        (cmd("delete_word"), "one two", caret(7), "one "),
        (
            cmd_with("delete_word", json!({ "forward": true })),
            "one two",
            caret(4),
            "one ",
        ),
        (cmd("expand_tabs"), "\tx", caret(0), "    x"),
        (cmd("unexpand_tabs"), "    x", caret(0), "\tx"),
        (cmd("trim_trailing_white_space"), "a  ", caret(0), "a"),
        (
            cmd_with("sort_lines", json!({ "case_sensitive": false })),
            "b\nA",
            caret(0),
            "A\nb",
        ),
        (
            cmd_with("permute_lines", json!({ "operation": "reverse" })),
            "1\n2",
            caret(0),
            "2\n1",
        ),
        (
            cmd_with("permute_lines", json!({ "operation": "unique" })),
            "1\n1",
            caret(0),
            "1",
        ),
        (
            cmd_with("insert", json!({ "characters": "!" })),
            "a",
            caret(1),
            "a!",
        ),
        (
            cmd_with(
                "insert_snippet",
                json!({ "contents": "fn ${1:name}() {$0}" }),
            ),
            "",
            caret(0),
            "fn name() {}",
        ),
        (
            cmd_with("toggle_comment", json!({ "block": true })),
            "x",
            Selection::new(0, 1),
            "x",
        ),
    ];
    for (command, text, selection, expected) in cases {
        let name = command.name.clone();
        assert_eq!(
            text_after(command, text, selection),
            expected,
            "{name} on {text:?}"
        );
    }
}

#[test]
fn expand_selection_to_line_and_word() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "ab cd\nx", Selection::caret(1));
    run(
        &mut editor,
        &mut view,
        &cmd_with("expand_selection", json!({ "to": "word" })),
    );
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::new(0, 2)
    );
    run(
        &mut editor,
        &mut view,
        &cmd_with("expand_selection", json!({ "to": "line" })),
    );
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::new(0, 6)
    );
    run(
        &mut editor,
        &mut view,
        &cmd_with("expand_selection", json!({ "to": "scope" })),
    );
    assert_eq!(
        status(&editor),
        "expand_selection to scope is not supported"
    );
}

#[test]
fn expand_selection_to_brackets_indentation_smart_and_line_variants() {
    let expand = |to: &str, text: &str, selection: Selection| {
        let world = World::new();
        let (mut editor, mut view) = setup(&world, text, selection);
        run(
            &mut editor,
            &mut view,
            &cmd_with("expand_selection", json!({ "to": to })),
        );
        editor.active_document().unwrap().selection()
    };
    assert_eq!(
        expand("brackets", "f(a, b)", Selection::caret(3)),
        Selection::new(2, 6)
    );
    assert_eq!(
        expand("smart", "f(abc)", Selection::caret(3)),
        Selection::new(2, 5),
        "the word first"
    );
    assert_eq!(
        expand("line_prev", "a\nb", Selection::caret(3)),
        Selection::new(3, 2)
    );
    assert_eq!(
        expand("line_without_eol", "ab\nc", Selection::caret(1)),
        Selection::new(0, 2)
    );
    assert_eq!(
        expand("line_strict", "ab\nc", Selection::caret(1)),
        Selection::new(0, 2)
    );
    assert_eq!(
        expand("indentation", "a\n  b\n  c\nd", Selection::caret(4)),
        Selection::new(2, 9)
    );
}

#[test]
fn trim_trailing_white_space_arguments() {
    let world = World::new().with_file("/p/a.txt", "old  \nkeep  ");
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.txt");
    editor.run_text_command(TextCommand::Insert("new  \n".into()));
    let id = editor.active_document().unwrap().id;
    editor.sync_selection_from_view(id, Selection::caret(17));
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "trim_trailing_white_space",
            json!({ "only_modified": true }),
        ),
    );
    assert_eq!(
        active_text(&editor),
        "new\nold  \nkeep  ",
        "only the line typed since the save"
    );
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "trim_trailing_white_space",
            json!({ "trim_on_caret": false }),
        ),
    );
    assert_eq!(
        active_text(&editor),
        "new\nold\nkeep  ",
        "not the caret's line"
    );
}

#[test]
fn show_panel_toggle_hides_an_open_panel_and_the_console() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "", Selection::caret(0));
    let find = cmd_with("show_panel", json!({ "panel": "find", "toggle": true }));
    run(&mut editor, &mut view, &find);
    assert!(view.find_panel.visible);
    run(&mut editor, &mut view, &find);
    assert!(!view.find_panel.visible);
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "find" })),
    );
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "find" })),
    );
    assert!(view.find_panel.visible, "without toggle it stays open");

    let console = cmd_with("show_panel", json!({ "panel": "console", "toggle": true }));
    let active = editor.active_document().unwrap().id;
    run(&mut editor, &mut view, &console);
    assert_eq!(editor.shown_output_panel().unwrap().name, "console");
    assert_eq!(editor.active_document().unwrap().id, active);
    run(&mut editor, &mut view, &console);
    assert!(editor.shown_output_panel().is_none());
    assert!(editor
        .state()
        .documents
        .iter()
        .all(|d| d.name() != "Console"));
}

#[test]
fn file_dialogs_start_in_initial_directory_and_open_file_goes_to_a_position() {
    let world = World::new().with_file("/p/a.txt", "one\ntwo\nthree");
    let (mut editor, mut view) = setup(&world, "", Selection::caret(0));
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "prompt_open_file",
            json!({ "initial_directory": "${packages}/User" }),
        ),
    );
    assert_eq!(
        world.dialogs.last_open_dir.borrow().as_deref(),
        Some(std::path::Path::new("/packages/User"))
    );
    run(
        &mut editor,
        &mut view,
        &cmd_with("prompt_open_folder", json!({ "initial_directory": "/p" })),
    );
    assert_eq!(
        world.dialogs.last_folder_dir.borrow().as_deref(),
        Some(std::path::Path::new("/p"))
    );

    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "open_file",
            json!({ "file": "/p/a.txt:2:3", "encoded_position": true }),
        ),
    );
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::caret(6)
    );
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "open_file",
            json!({ "file": "/p/a.txt:3", "encoded_position": true }),
        ),
    );
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::caret(8)
    );
}

#[test]
fn unsupported_permutations_are_reported() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "b\na", Selection::caret(0));
    run(
        &mut editor,
        &mut view,
        &cmd_with("permute_lines", json!({ "operation": "shuffle" })),
    );
    assert_eq!(active_text(&editor), "b\na");
    assert!(status(&editor).contains("only reverse and unique"));
}

#[test]
fn sublime_line_macros() {
    let macro_cmd = |name: &str| {
        cmd_with(
            "run_macro_file",
            json!({ "file": format!("res://Packages/Default/{name}.sublime-macro") }),
        )
    };
    let caret = Selection::caret;
    assert_eq!(text_after(macro_cmd("Delete Line"), "a\nb", caret(0)), "b");
    assert_eq!(text_after(macro_cmd("Add Line"), "a", caret(0)), "a\n");
    assert_eq!(
        text_after(macro_cmd("Add Line Before"), "a", caret(0)),
        "\na"
    );
    assert_eq!(
        text_after(macro_cmd("Add Line in Braces"), "{}", caret(1)),
        "{\n\t\n}"
    );
    assert_eq!(
        text_after(macro_cmd("Delete to Hard EOL"), "abc", caret(1)),
        "a"
    );
    assert_eq!(
        text_after(macro_cmd("Delete to Hard BOL"), "abc", caret(2)),
        "c"
    );
}

#[test]
fn unknown_macros_are_reported() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "a", Selection::caret(0));
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "run_macro_file",
            json!({ "file": "res://Packages/X/Dance.sublime-macro" }),
        ),
    );
    assert_eq!(
        status(&editor),
        "Macro not supported: res://Packages/X/Dance.sublime-macro"
    );
}

#[test]
fn goto_line_is_one_based() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "a\nb\nc", Selection::caret(0));
    run(
        &mut editor,
        &mut view,
        &cmd_with("goto_line", json!({ "line": 3 })),
    );
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::caret(4)
    );
}

// ----- widget edits --------------------------------------------------------------------------------

#[test]
fn select_all_and_clipboard_commands_are_left_to_the_text_widget() {
    let world = World::new().with_preferences(json!({ "copy_with_empty_selection": false }));
    *world.clipboard.borrow_mut() = Ok("clip".into());
    let mut editor = world.editor();
    let mut view = ViewState::default();
    for name in ["select_all", "copy", "cut", "paste", "paste_and_indent"] {
        run(&mut editor, &mut view, &cmd(name));
    }
    let edits: Vec<WidgetEdit> = view
        .take_requests()
        .into_iter()
        .map(|r| match r {
            ViewRequest::WidgetEdit(edit) => edit,
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    use WidgetEdit::*;
    assert_eq!(
        edits,
        vec![
            SelectAll,
            Copy,
            Cut,
            Paste("clip".into()),
            Paste("clip".into())
        ]
    );
    assert!(view.focus_editor);
}

#[test]
fn copy_and_cut_with_nothing_selected_take_the_whole_line_and_paste_puts_it_above() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "one\ntwo", Selection::caret(5));
    run(&mut editor, &mut view, &cmd("copy"));
    assert_eq!(*world.clipboard.borrow(), Ok("two\n".to_string()));
    assert_eq!(active_text(&editor), "one\ntwo");

    let id = editor.active_document().unwrap().id;
    editor.sync_selection_from_view(id, Selection::caret(1));
    run(&mut editor, &mut view, &cmd("paste"));
    assert_eq!(
        active_text(&editor),
        "two\none\ntwo",
        "inserted above the caret's line"
    );
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::caret(5),
        "the caret stays on its line"
    );

    run(&mut editor, &mut view, &cmd("cut"));
    assert_eq!(active_text(&editor), "two\ntwo");
    assert_eq!(*world.clipboard.borrow(), Ok("one\n".to_string()));
    assert!(
        view.take_requests().is_empty(),
        "the text widget did nothing"
    );

    // Something else on the clipboard is pasted normally.
    *world.clipboard.borrow_mut() = Ok("x".into());
    run(&mut editor, &mut view, &cmd("paste"));
    assert_eq!(
        view.take_requests(),
        vec![ViewRequest::WidgetEdit(WidgetEdit::Paste("x".into()))]
    );
}

#[test]
fn paste_from_history_lists_what_was_copied_and_pastes_the_choice() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "alpha beta\ngamma", Selection::new(0, 5));
    run(&mut editor, &mut view, &cmd("paste_from_history"));
    assert!(view.quick_panel.is_none(), "nothing copied yet: no panel");

    run(&mut editor, &mut view, &cmd("copy"));
    let id = editor.active_document().unwrap().id;
    editor.sync_selection_from_view(id, Selection::new(6, 10));
    run(&mut editor, &mut view, &cmd("cut"));
    editor.sync_selection_from_view(id, Selection::caret(2));
    run(&mut editor, &mut view, &cmd("copy"));
    run(&mut editor, &mut view, &cmd("copy"));
    assert_eq!(
        editor.clipboard_history(),
        ["alpha beta\n", "beta", "alpha"],
        "newest first, each once"
    );
    view.take_requests();

    run(&mut editor, &mut view, &cmd("paste_from_history"));
    let panel = view.quick_panel.as_ref().expect("the history's panel");
    assert_eq!(panel.kind, SearchKind::ClipboardHistory);
    let captions: Vec<_> = editor
        .search(SearchKind::ClipboardHistory, "")
        .into_iter()
        .map(|c| c.caption)
        .collect();
    assert_eq!(captions, ["alpha beta", "beta", "alpha"]);

    let chosen = editor.search(SearchKind::ClipboardHistory, "").remove(2);
    let CandidateTarget::Command(paste) = chosen.target else {
        panic!("a command")
    };
    run(&mut editor, &mut view, &paste);
    assert_eq!(*world.clipboard.borrow(), Ok("alpha".to_string()));
    assert_eq!(
        view.take_requests(),
        vec![ViewRequest::WidgetEdit(WidgetEdit::Paste("alpha".into()))]
    );
    assert_eq!(
        editor.clipboard_history()[0],
        "alpha",
        "the choice comes first"
    );
}

#[test]
fn reset_font_size_uses_default_font_size() {
    let world = World::new().with_preferences(json!({ "default_font_size": 13 }));
    let (mut editor, mut view) = setup(&world, "", Selection::caret(0));
    run(&mut editor, &mut view, &cmd("increase_font_size"));
    run(&mut editor, &mut view, &cmd("reset_font_size"));
    assert_eq!(
        world.resources.user_settings.borrow()["font_size"],
        json!(13)
    );
}

#[test]
fn paste_without_clipboard_access_does_nothing() {
    let world = World::new();
    *world.clipboard.borrow_mut() = Err("busy".into());
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(&mut editor, &mut view, &cmd("paste"));
    assert!(view.take_requests().is_empty());
}

// ----- preferences and help ------------------------------------------------------------------------

#[test]
fn edit_settings_reload_packages_and_help_windows() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "edit_settings",
            json!({ "base_file": "${packages}/Default/Preferences.sublime-settings", "default": "{}" }),
        ),
    );
    assert!(world.file_exists("/packages/User/Preferences.sublime-settings"));
    run(&mut editor, &mut view, &cmd("reload_packages"));
    assert!(status(&editor).starts_with("Packages reloaded"));
    run(&mut editor, &mut view, &cmd("show_load_errors"));
    run(&mut editor, &mut view, &cmd("show_about_window"));
    assert!(view.show_load_errors && view.show_about);
}

#[test]
fn unknown_commands_are_reported() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(&mut editor, &mut view, &cmd("git_blame"));
    assert_eq!(status(&editor), "Command not available: git_blame");
}

#[test]
fn other_commands_go_to_the_plugins_which_can_run_built_in_ones() {
    let world = World::new().with_plugin_commands(&[("shout", PluginCommandKind::Text)]);
    let (mut editor, mut view) = setup(&world, "abc", Selection::new(0, 3));
    world.plugins.then([
        plugin_call("run_command", json!(["window", 1, "upper_case", null])),
        PluginMessage::Done { error: None },
    ]);
    run(&mut editor, &mut view, &cmd("shout"));
    assert_eq!(world.plugins.runs.borrow()[0].1, "shout");
    assert_eq!(
        active_text(&editor),
        "ABC",
        "the plugin ran upper_case through this controller"
    );
}

#[test]
fn listeners_rewrite_commands_before_they_run_and_hear_about_them_after() {
    let world = World::new().with_plugins(
        &[],
        &[
            "on_text_command",
            "on_post_text_command",
            "on_window_command",
        ],
    );
    let (mut editor, mut view) = setup(&world, "abc", Selection::new(0, 3));
    world.plugins.then([
        PluginMessage::Answer(json!(["upper_case", null])),
        PluginMessage::Answer(Value::Null),
    ]);
    run(&mut editor, &mut view, &cmd("title_case"));
    assert_eq!(
        active_text(&editor),
        "ABC",
        "the listener's command ran instead"
    );
    let queries = world.plugins.queries.borrow();
    assert_eq!(
        queries.iter().map(|q| q.0.as_str()).collect::<Vec<_>>(),
        ["on_text_command", "on_post_text_command"]
    );
    assert_eq!(
        queries[1].2,
        json!(["upper_case", null]),
        "the post event names the command that ran"
    );
    drop(queries);

    world.plugins.then([PluginMessage::Answer(Value::Null)]);
    run(&mut editor, &mut view, &cmd("toggle_side_bar"));
    assert_eq!(
        world.plugins.queries.borrow().last().unwrap().0,
        "on_window_command",
        "a window command"
    );
}

#[test]
fn a_listener_s_replacement_is_undone_to_the_original_text() {
    let world = World::new().with_plugins(&[], &["on_text_command", "on_post_text_command"]);
    let (mut editor, mut view) = setup(&world, "abc", Selection::new(0, 3));
    world.plugins.then([
        PluginMessage::Answer(json!(["upper_case", null])),
        PluginMessage::Answer(Value::Null),
    ]);

    run(&mut editor, &mut view, &cmd("title_case"));
    poll_plugins(&mut editor, &mut view);

    assert_eq!(active_text(&editor), "ABC");
    world.plugins.then([
        PluginMessage::Answer(Value::Null),
        PluginMessage::Answer(Value::Null),
    ]);
    run(&mut editor, &mut view, &cmd("undo"));
    assert_eq!(active_text(&editor), "abc");
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::new(0, 3)
    );
}

#[test]
fn show_panel_console_opens_the_console() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "", Selection::caret(0));
    let active = editor.active_document().unwrap().id;
    editor.log("hello from a plugin\n");
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({"panel": "console", "toggle": true})),
    );
    let panel = editor.shown_output_panel().unwrap();
    assert_eq!(panel.name, "console");
    assert_eq!(panel.document.text, "hello from a plugin\n");
    assert!(editor.is_output_panel_focused(panel.document.id));
    assert_eq!(editor.active_document().unwrap().id, active);
}

#[test]
fn every_command_in_the_builtin_resources_is_implemented() {
    let mut commands = Vec::new();
    for source in [
        builtin_resources::PC_KEYMAP,
        builtin_resources::OSX_KEYMAP,
        builtin_resources::MAIN_MENU,
        builtin_resources::PALETTE_COMMANDS,
    ] {
        collect_commands(&sublime_json::parse(source).unwrap(), &mut commands);
    }
    // `$build_systems` is not a command: the menu presenter puts the build systems there.
    for command in commands.into_iter().filter(|c| !c.name.starts_with('$')) {
        let world = World::new();
        let mut editor = world.editor();
        let mut view = ViewState::default();
        run(&mut editor, &mut view, &command);
        assert!(
            !status(&editor).starts_with("Command not available"),
            "{} is not implemented",
            command.name
        );
    }
}

fn collect_commands(value: &Value, out: &mut Vec<Command>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(name)) = map.get("command") {
                out.push(Command::with_args(
                    name,
                    map.get("args").cloned().unwrap_or(Value::Null),
                ));
            }
            map.values().for_each(|v| collect_commands(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| collect_commands(v, out)),
        _ => {}
    }
}

const BUILD: &str =
    r#"{ "selector": "source.python", "cmd": ["python", "$file"], "file_regex": "^(.*):(\\d+)$" }"#;

fn build_world() -> World {
    World::new()
        .with_file("/p/a.py", "one\ntwo\n")
        .with_resource("Packages/U/Py.sublime-build", BUILD)
}

#[test]
fn build_runs_the_target_and_shows_the_results_in_place_of_the_find_panel() {
    let world = build_world();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.py");
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "find" })),
    );
    run(&mut editor, &mut view, &cmd("build"));
    assert_eq!(world.processes.started.borrow().len(), 1);
    assert_eq!(
        editor.shown_output_panel().map(|p| p.name.as_str()),
        Some("exec")
    );
    assert!(!view.find_panel.visible);
}

#[test]
fn show_panel_on_build_can_be_turned_off() {
    let world = build_world().with_preferences(json!({ "show_panel_on_build": false }));
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.py");
    run(&mut editor, &mut view, &cmd("build"));
    assert_eq!(world.processes.started.borrow().len(), 1);
    assert!(editor.shown_output_panel().is_none());
}

#[test]
fn build_with_opens_the_picker_and_a_choice_runs_it() {
    let world = build_world();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.py");
    run(
        &mut editor,
        &mut view,
        &cmd_with("build", json!({ "select": true })),
    );
    let panel = view.quick_panel.as_ref().expect("the picker");
    assert_eq!(panel.kind, SearchKind::BuildSystems);
    assert!(world.processes.started.borrow().is_empty());

    let results = editor.search(SearchKind::BuildSystems, "");
    let CandidateTarget::Command(command) = &results[0].target else {
        panic!("choosing a build runs a command");
    };
    run(&mut editor, &mut view, &command.clone());
    assert_eq!(world.processes.started.borrow().len(), 1);
}

#[test]
fn several_builds_ask_which_one() {
    let world = build_world().with_resource(
        "Packages/U/Other.sublime-build",
        r#"{ "selector": "source.python", "cmd": ["x"] }"#,
    );
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.py");
    run(&mut editor, &mut view, &cmd("build"));
    assert_eq!(
        view.quick_panel.as_ref().map(|p| p.kind),
        Some(SearchKind::BuildSystems)
    );
}

#[test]
fn cancel_build_stops_the_process() {
    let world = build_world();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.py");
    run(&mut editor, &mut view, &cmd("build"));
    run(&mut editor, &mut view, &cmd("cancel_build"));
    assert_eq!(world.processes.kills.get(), 1);
}

#[test]
fn a_plugin_exec_command_replaces_the_built_in_one() {
    let world = World::new().with_plugin_commands(&[("exec", PluginCommandKind::Window)]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    world.plugins.then([PluginMessage::Done { error: None }]);
    run(
        &mut editor,
        &mut view,
        &cmd_with("exec", json!({ "cmd": ["x"] })),
    );
    assert!(world.processes.started.borrow().is_empty());
    assert_eq!(world.plugins.runs.borrow()[0].1, "exec");
}

#[test]
fn next_result_goes_to_the_file_and_hides_the_find_panel() {
    let world = build_world();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.py");
    run(&mut editor, &mut view, &cmd("build"));
    world
        .processes
        .events
        .borrow_mut()
        .push_back(ProcessEvent::Output("a.py:2\n".into()));
    editor.poll_builds();
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "find" })),
    );
    run(&mut editor, &mut view, &cmd("next_result"));
    assert!(!view.find_panel.visible && editor.shown_output_panel().is_some());
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::caret(4)
    );
}

fn listening_world(events: &[&str]) -> World {
    let commands = [("probe", PluginCommandKind::Text)];
    World::new()
        .with_file("/p/a.txt", "quiet")
        .with_file("/p/b.txt", "other")
        .with_plugins(&commands, events)
}

#[test]
fn a_listener_s_editing_command_reaches_the_file_being_saved() {
    let world = listening_world(&["on_pre_save"]);
    let mut editor = world.editor();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.txt");
    let id = editor.active_document().unwrap().id;
    editor.text_for_editing(id).unwrap().push('!');
    world.plugins.then([
        plugin_call("view_selection_set", json!([id, [[0, 6]]])),
        PluginMessage::Done { error: None },
    ]);
    editor.run_plugin_command(&cmd("probe"), &mut |_, _| {});
    world.plugins.then([
        plugin_call("run_command", json!(["view", id, "upper_case", null])),
        PluginMessage::Done { error: None },
    ]);
    assert!(editor.save_active(false));
    assert_eq!(world.file_text("/p/a.txt"), "QUIET!");
}

#[test]
fn a_listener_s_command_runs_on_the_view_it_named() {
    let world = listening_world(&["on_post_save"]);
    let mut editor = world.editor();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/b.txt");
    open(&mut editor, "/p/a.txt");
    let a = editor.active_document().unwrap().id;
    let b = editor
        .state()
        .documents
        .iter()
        .find(|d| d.name() == "b.txt")
        .unwrap()
        .id;
    editor.text_for_editing(a).unwrap().push('!');
    world.plugins.then([
        plugin_call(
            "run_command",
            json!(["view", b, "insert", { "characters": "x" }]),
        ),
        PluginMessage::Done { error: None },
    ]);
    assert!(editor.save_active(false));
    let text = |id| {
        editor
            .state()
            .documents
            .iter()
            .find(|d| d.id == id)
            .unwrap()
            .text
            .clone()
    };
    assert!(text(b).contains('x'), "{}", text(b));
    assert_eq!(text(a), "quiet!");
    assert_eq!(
        editor.active_document().unwrap().id,
        a,
        "the active view stays"
    );
}

#[test]
fn a_listener_s_command_that_needs_the_view_waits_for_the_next_frame() {
    let world = listening_world(&["on_pre_save"]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.txt");
    let id = editor.active_document().unwrap().id;
    world.plugins.then([
        plugin_call(
            "run_command",
            json!(["window", id, "show_panel", { "panel": "find" }]),
        ),
        PluginMessage::Done { error: None },
    ]);
    editor.text_for_editing(id).unwrap().push('!');
    assert!(editor.save_active(false));
    assert!(!view.find_panel.visible);
    poll_plugins(&mut editor, &mut view);
    assert!(view.find_panel.visible);
}

#[test]
fn a_listener_s_output_panel_is_shown_during_the_event() {
    let world = listening_world(&["on_post_save"]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.txt");
    let id = editor.active_document().unwrap().id;
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "find" })),
    );
    world.plugins.then([
        plugin_call("window_create_output_panel", json!([1, "tool"])),
        plugin_call(
            "run_command",
            json!(["window", id, "show_panel", { "panel": "output.tool" }]),
        ),
        plugin_call("window_active_panel", json!([1])),
        PluginMessage::Done { error: None },
    ]);
    editor.text_for_editing(id).unwrap().push('!');
    assert!(editor.save_active(false));
    assert_eq!(
        world.plugins.replies.borrow().last(),
        Some(&Ok(json!("output.tool"))),
        "shown before the listener asks"
    );
    // The view's part: the find panel makes room, next frame.
    assert!(view.find_panel.visible);
    poll_plugins(&mut editor, &mut view);
    assert!(!view.find_panel.visible);
    assert_eq!(editor.shown_output_panel().unwrap().name, "tool");
}

#[test]
fn a_listener_s_find_panel_is_shown_during_the_event() {
    let world = listening_world(&["on_post_save"]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.txt");
    let id = editor.active_document().unwrap().id;
    run(
        &mut editor,
        &mut view,
        &cmd_with("show_panel", json!({ "panel": "output.exec" })),
    );
    world.plugins.then([
        plugin_call(
            "run_command",
            json!(["window", id, "show_panel", { "panel": "replace", "regex": true }]),
        ),
        plugin_call("window_active_panel", json!([1])),
        PluginMessage::Done { error: None },
    ]);
    editor.text_for_editing(id).unwrap().push('!');
    assert!(editor.save_active(false));
    assert_eq!(
        world.plugins.replies.borrow().last(),
        Some(&Ok(json!("replace"))),
        "shown before the listener asks"
    );
    assert!(editor.state().find.regex, "its arguments are taken at once");
    assert!(
        editor.shown_output_panel().is_none(),
        "it takes the output panel's place"
    );
    // The view's part, next frame: what the view reports before it does is not taken.
    assert!(!view.find_panel.visible);
    editor.sync_find_panel(None);
    assert_eq!(editor.find_panel_shown(), Some("replace"));
    poll_plugins(&mut editor, &mut view);
    assert!(view.find_panel.visible && view.find_panel.replace_mode);
    assert_eq!(editor.find_panel_shown(), Some("replace"));
    // From then on the view's report counts again.
    view.find_panel.visible = false;
    editor.sync_find_panel(view.find_panel_name());
    assert_eq!(editor.find_panel_shown(), None);
}

#[test]
fn a_listener_s_hide_panel_closes_the_input_panel_during_the_event() {
    let world = listening_world(&["on_post_save"]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.txt");
    let id = editor.active_document().unwrap().id;
    world.plugins.meanwhile([plugin_call(
        "window_show_input_panel",
        json!([1, "Name:", "x", 7, false]),
    )]);
    poll_plugins(&mut editor, &mut view);
    assert!(view.input_panel.is_some());
    world.plugins.then([
        plugin_call("run_command", json!(["window", id, "hide_panel", null])),
        plugin_call("window_active_panel", json!([1])),
        PluginMessage::Done { error: None },
    ]);
    editor.text_for_editing(id).unwrap().push('!');
    assert!(editor.save_active(false));
    assert_eq!(
        world.plugins.replies.borrow().last(),
        Some(&Ok(Value::Null)),
        "closed before the listener asks"
    );
    assert!(editor.plugin_input_panel().is_none());
    assert!(
        world.plugins.callbacks.borrow().is_empty(),
        "its on_cancel waits until the event is over"
    );
    world.plugins.then([PluginMessage::Done { error: None }]);
    poll_plugins(&mut editor, &mut view);
    assert_eq!(
        *world.plugins.callbacks.borrow(),
        vec![(7, "cancel".to_string(), json!([]))]
    );
    assert!(view.input_panel.is_none());
}

#[test]
fn a_listener_s_build_runs_during_the_event() {
    let world = build_world().with_plugins(&[], &["on_post_save"]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.py");
    let id = editor.active_document().unwrap().id;
    world.plugins.then([
        plugin_call("run_command", json!(["window", id, "build", null])),
        plugin_call("window_active_panel", json!([1])),
        PluginMessage::Done { error: None },
    ]);
    editor.text_for_editing(id).unwrap().push('!');
    assert!(editor.save_active(false));
    assert_eq!(world.processes.started.borrow().len(), 1, "started at once");
    assert_eq!(
        world.plugins.replies.borrow().last(),
        Some(&Ok(json!("output.exec")))
    );
    poll_plugins(&mut editor, &mut view);
    assert_eq!(
        world.processes.started.borrow().len(),
        1,
        "not started again"
    );
}

#[test]
fn a_listener_s_build_picker_waits_for_the_next_frame() {
    let world = build_world()
        .with_resource(
            "Packages/U/Other.sublime-build",
            r#"{ "selector": "source.python", "cmd": ["other"] }"#,
        )
        .with_plugins(&[], &["on_post_save"]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.py");
    let id = editor.active_document().unwrap().id;
    world.plugins.then([
        plugin_call("run_command", json!(["window", id, "build", null])),
        PluginMessage::Done { error: None },
    ]);
    editor.text_for_editing(id).unwrap().push('!');
    assert!(editor.save_active(false));
    assert!(view.quick_panel.is_none());
    poll_plugins(&mut editor, &mut view);
    assert_eq!(
        view.quick_panel.as_ref().map(|p| p.kind),
        Some(SearchKind::BuildSystems)
    );
    assert!(world.processes.started.borrow().is_empty());
}

#[test]
fn a_listener_s_waiting_command_runs_on_the_view_that_asked() {
    let world = listening_world(&["on_post_save"]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/b.txt");
    open(&mut editor, "/p/a.txt");
    let a = editor.active_document().unwrap().id;
    let b = editor
        .state()
        .documents
        .iter()
        .find(|d| d.name() == "b.txt")
        .unwrap()
        .id;
    editor.text_for_editing(a).unwrap().push('!');
    // `clone_file` needs the controller: it waits for the next frame, and then clones b, not the active a.
    world.plugins.then([
        plugin_call("run_command", json!(["view", b, "clone_file", null])),
        PluginMessage::Done { error: None },
    ]);
    assert!(editor.save_active(false));
    assert!(editor.clones_of(b).is_empty());
    poll_plugins(&mut editor, &mut view);
    assert_eq!(editor.clones_of(b).len(), 1);
    assert!(editor.clones_of(a).is_empty());
}

#[test]
fn a_listener_saves_another_view_during_the_event() {
    let world = listening_world(&["on_post_save"]);
    let mut editor = world.editor();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/b.txt");
    open(&mut editor, "/p/a.txt");
    let a = editor.active_document().unwrap().id;
    let b = editor
        .state()
        .documents
        .iter()
        .find(|d| d.name() == "b.txt")
        .unwrap()
        .id;
    editor.text_for_editing(a).unwrap().push('!');
    editor.text_for_editing(b).unwrap().push('?');
    world.plugins.then([
        plugin_call("run_command", json!(["view", b, "save", null])),
        // b's own on_post_save.
        PluginMessage::Done { error: None },
        PluginMessage::Done { error: None },
    ]);
    assert!(editor.save_active(false));
    // Done before the next frame.
    assert_eq!(world.file_text("/p/b.txt"), "other?");
    assert_eq!(
        editor.active_document().unwrap().id,
        a,
        "the active view stays"
    );
}

#[test]
fn a_listener_that_saves_the_view_being_saved_does_not_save_it_again() {
    let world = listening_world(&["on_pre_save"]);
    let mut editor = world.editor();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.txt");
    let id = editor.active_document().unwrap().id;
    editor.text_for_editing(id).unwrap().push('!');
    // A second `on_pre_save` would take the `Done` of the first and leave it waiting: the save
    // in progress writes the file, once.
    world.plugins.then([
        plugin_call("run_command", json!(["view", id, "save", null])),
        PluginMessage::Done { error: None },
    ]);
    assert!(editor.save_active(false));
    assert_eq!(world.file_text("/p/a.txt"), "quiet!");
    assert_eq!(
        world
            .plugins
            .events
            .borrow()
            .iter()
            .filter(|(name, _)| name == "on_pre_save")
            .count(),
        1
    );
}

#[test]
fn save_all_goes_on_when_a_listener_closes_a_view() {
    let world = listening_world(&["on_pre_save"]).with_file("/p/c.txt", "third");
    let mut editor = world.editor();
    editor.set_event_command_runner(run_during_event);
    for path in ["/p/a.txt", "/p/b.txt", "/p/c.txt"] {
        open(&mut editor, path);
    }
    let id = |editor: &Editor, name: &str| {
        editor
            .state()
            .documents
            .iter()
            .find(|d| d.name() == name)
            .unwrap()
            .id
    };
    let (a, b, c) = (
        id(&editor, "a.txt"),
        id(&editor, "b.txt"),
        id(&editor, "c.txt"),
    );
    editor.text_for_editing(a).unwrap().push('!');
    editor.text_for_editing(c).unwrap().push('?');
    world.plugins.then([
        // a's on_pre_save closes b (no changes: no question), which comes before c.
        plugin_call("run_command", json!(["view", b, "close", null])),
        PluginMessage::Done { error: None },
        // c's on_pre_save.
        PluginMessage::Done { error: None },
    ]);
    editor.save_all();
    assert!(
        editor.state().documents.iter().all(|d| d.id != b),
        "closed at once"
    );
    assert_eq!(world.file_text("/p/a.txt"), "quiet!");
    assert_eq!(world.file_text("/p/c.txt"), "third?");
    assert_eq!(
        editor.active_document().unwrap().id,
        c,
        "the active view stays"
    );
}

#[test]
fn a_listener_s_select_all_and_clipboard_commands_run_during_the_event() {
    let world = listening_world(&["on_pre_save"]);
    let mut editor = world.editor();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.txt");
    let id = editor.active_document().unwrap().id;
    editor.text_for_editing(id).unwrap().push('!');
    world.plugins.then([
        plugin_call("run_command", json!(["view", id, "select_all", null])),
        plugin_call("run_command", json!(["view", id, "copy", null])),
        plugin_call(
            "run_command",
            json!(["view", id, "move_to", { "to": "eof" }]),
        ),
        plugin_call("run_command", json!(["view", id, "paste", null])),
        PluginMessage::Done { error: None },
    ]);
    assert!(editor.save_active(false));
    assert_eq!(world.file_text("/p/a.txt"), "quiet!quiet!");
    assert_eq!(*world.clipboard.borrow(), Ok("quiet!".to_string()));
    assert_eq!(editor.clipboard_history(), ["quiet!"]);

    editor.text_for_editing(id).unwrap().push('?');
    world.plugins.then([
        plugin_call("run_command", json!(["view", id, "select_all", null])),
        plugin_call("run_command", json!(["view", id, "cut", null])),
        PluginMessage::Done { error: None },
    ]);
    assert!(editor.save_active(false));
    assert_eq!(world.file_text("/p/a.txt"), "");
    assert_eq!(*world.clipboard.borrow(), Ok("quiet!quiet!?".to_string()));
}

#[test]
fn a_listener_s_settings_and_selection_commands_run_during_the_event() {
    let world = listening_world(&["on_post_save"]).with_file("/p/c.txt", "one\ntwo\n");
    let mut editor = world.editor();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/c.txt");
    let id = editor.active_document().unwrap().id;
    editor.text_for_editing(id).unwrap().push('!');
    world.plugins.then([
        plugin_call("view_selection_set", json!([id, [[0, 7]]])),
        plugin_call(
            "run_command",
            json!(["view", id, "split_selection_into_lines", null]),
        ),
        plugin_call(
            "run_command",
            json!(["window", id, "set_setting", { "setting": "tab_size", "value": 7 }]),
        ),
        PluginMessage::Done { error: None },
    ]);
    assert!(editor.save_active(false));
    // Done before the next frame: nothing was left for `poll_plugins`.
    assert_eq!(editor.active_document().unwrap().selections().len(), 2);
    // `set_setting` is view-specific, as in Sublime.
    assert_eq!(editor.view_settings().get("tab_size"), Some(&json!(7)));
}

#[test]
fn a_listener_s_editing_command_goes_through_the_hooks() {
    let world = listening_world(&["on_pre_save", "on_text_command", "on_post_text_command"]);
    let mut editor = world.editor();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.txt");
    let id = editor.active_document().unwrap().id;
    editor.text_for_editing(id).unwrap().push('!');
    world.plugins.then([
        plugin_call("run_command", json!(["view", id, "lower_case", null])),
        PluginMessage::Answer(json!(["insert", { "characters": ">" }])),
        PluginMessage::Answer(Value::Null),
        PluginMessage::Done { error: None },
    ]);
    assert!(editor.save_active(false));
    assert!(
        world.file_text("/p/a.txt").contains('>'),
        "the listener replaced it"
    );
    let queries = world.plugins.queries.borrow();
    let names: Vec<&str> = queries.iter().map(|(name, _, _)| name.as_str()).collect();
    assert_eq!(names, ["on_text_command", "on_post_text_command"]);
    assert_eq!(queries[1].2[0], "insert");
}

#[test]
fn reindent_uses_the_view_s_settings_and_defaults_to_the_caret_s_line() {
    let world = World::new()
        .with_file("/p/a.rs", "fn f() {\ng();\nh();\n}\n")
        .with_preferences(json!({ "translate_tabs_to_spaces": true, "tab_size": 2 }));
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.rs");
    editor.go_to_line(1);
    run(&mut editor, &mut view, &cmd("reindent"));
    assert_eq!(active_text(&editor), "fn f() {\n  g();\nh();\n}\n");
    run(
        &mut editor,
        &mut view,
        &cmd_with("reindent", json!({ "single_line": false })),
    );
    assert_eq!(active_text(&editor), "fn f() {\n  g();\n  h();\n}\n");
}

#[test]
fn reindent_says_when_a_syntax_has_no_rules() {
    let world = World::new().with_file("/p/a.py", "if a:\nb\n");
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/a.py");
    run(&mut editor, &mut view, &cmd("reindent"));
    assert_eq!(active_text(&editor), "if a:\nb\n");
    assert_eq!(status(&editor), "No indentation rules for Python");
}

#[test]
fn reindent_in_on_pre_save_reaches_the_file() {
    let world = listening_world(&["on_pre_save"]).with_file("/p/a.rs", "fn f() {\ng();\n}\n");
    let mut editor = world.editor();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.rs");
    let id = editor.active_document().unwrap().id;
    editor.text_for_editing(id).unwrap().push('\n');
    world.plugins.then([
        plugin_call(
            "run_command",
            json!(["view", id, "reindent", { "single_line": false }]),
        ),
        PluginMessage::Done { error: None },
    ]);
    assert!(editor.save_active(false));
    assert!(
        world.file_text("/p/a.rs").contains("\n\tg();\n"),
        "{}",
        world.file_text("/p/a.rs")
    );
}

#[test]
fn motions_and_deletes_run_as_commands_on_every_selection() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "ab\ncd\n", Selection::caret(0));
    run(
        &mut editor,
        &mut view,
        &cmd_with("move_to", json!({ "to": "eof" })),
    );
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::caret(6)
    );
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "move",
            json!({ "by": "lines", "forward": false, "extend": true }),
        ),
    );
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::new(6, 3)
    );
    run(&mut editor, &mut view, &cmd("right_delete"));
    assert_eq!(active_text(&editor), "ab\n");

    run(
        &mut editor,
        &mut view,
        &cmd_with("move_to", json!({ "to": "brackets" })),
    );
    assert_eq!(status(&editor), "move_to to brackets is not supported");
}

#[test]
fn a_listener_s_move_runs_during_the_event() {
    let world = listening_world(&["on_pre_save"]);
    let mut editor = world.editor();
    editor.set_event_command_runner(run_during_event);
    open(&mut editor, "/p/a.txt");
    let id = editor.active_document().unwrap().id;
    editor.text_for_editing(id).unwrap().push('!');
    world.plugins.then([
        plugin_call(
            "run_command",
            json!(["view", id, "move_to", { "to": "eof" }]),
        ),
        plugin_call("run_command", json!(["view", id, "left_delete", null])),
        PluginMessage::Done { error: None },
    ]);
    assert!(editor.save_active(false));
    assert_eq!(world.file_text("/p/a.txt"), "quiet");
}

#[test]
fn the_default_keymaps_bind_what_the_hooks_must_hear() {
    for (source, primary) in [
        (builtin_resources::PC_KEYMAP, "ctrl"),
        (builtin_resources::OSX_KEYMAP, "super"),
    ] {
        let Value::Array(bindings) = sublime_json::parse(source).unwrap() else {
            panic!("a keymap is a list");
        };
        let bound = |key: &str| {
            bindings
                .iter()
                .find(|b| b["keys"] == json!([key]))
                .map(|b| b["command"].as_str().unwrap())
        };
        assert_eq!(bound(&format!("{primary}+z")), Some("undo"));
        assert_eq!(bound(&format!("{primary}+y")), Some("redo_or_repeat"));
        assert_eq!(bound(&format!("{primary}+a")), Some("select_all"));
    }
}

#[test]
fn typing_asks_the_listener_and_replays_it_to_the_widget() {
    let world = World::new().with_plugins(&[], &["on_text_command", "on_post_text_command"]);
    let (mut editor, mut view) = setup(&world, "", Selection::caret(0));
    world.plugins.then([
        PluginMessage::Answer(Value::Null),
        PluginMessage::Answer(Value::Null),
    ]);
    let typed = Command::with_args("insert", json!({ "characters": "a" }));
    assert!(hooked_widget_input(
        &mut editor,
        &mut view,
        typed,
        WidgetEdit::Insert("a".into())
    ));
    assert_eq!(
        view.take_requests(),
        [ViewRequest::WidgetEdit(WidgetEdit::Insert("a".into()))]
    );
    let queries = world.plugins.queries.borrow();
    assert_eq!(queries[0].0, "on_text_command");
    assert_eq!(queries[0].2, json!(["insert", { "characters": "a" }]));
    drop(queries);

    poll_plugins(&mut editor, &mut view);
    assert_eq!(
        world.plugins.queries.borrow().len(),
        1,
        "the widget has not typed it yet"
    );
    world.plugins.then([PluginMessage::Answer(Value::Null)]);
    poll_plugins(&mut editor, &mut view);
    let queries = world.plugins.queries.borrow();
    assert_eq!(queries[1].0, "on_post_text_command");
    assert_eq!(queries[1].2, json!(["insert", { "characters": "a" }]));
}

#[test]
fn a_listener_replaces_the_typed_characters_the_widget_receives() {
    let world = World::new().with_plugins(&[], &["on_text_command"]);
    let (mut editor, mut view) = setup(&world, "", Selection::caret(0));
    world.plugins.then([PluginMessage::Answer(
        json!(["insert", { "characters": "()" }]),
    )]);
    let typed = Command::with_args("insert", json!({ "characters": "(" }));
    assert!(hooked_widget_input(
        &mut editor,
        &mut view,
        typed,
        WidgetEdit::Insert("(".into())
    ));
    assert_eq!(
        view.take_requests(),
        [ViewRequest::WidgetEdit(WidgetEdit::Insert("()".into()))]
    );
}

#[test]
fn typing_with_several_selections_edits_all_of_them() {
    let world = World::new().with_plugins(&[], &["on_text_command"]);
    let (mut editor, mut view) = setup(&world, "abc\nabc", Selection::caret(1));
    editor.add_carets_on_next_line(true);
    world.plugins.then([PluginMessage::Answer(Value::Null)]);
    let typed = Command::with_args("insert", json!({ "characters": "x" }));
    assert!(hooked_widget_input(
        &mut editor,
        &mut view,
        typed,
        WidgetEdit::Insert("x".into())
    ));
    assert_eq!(active_text(&editor), "axbc\naxbc");
    assert!(
        view.take_requests().is_empty(),
        "the use case did it, not the widget"
    );
}

#[test]
fn deleting_and_moving_replay_the_widget_key_when_nobody_replaces_them() {
    let world = World::new().with_plugins(&[], &["on_text_command"]);
    let (mut editor, mut view) = setup(&world, "", Selection::caret(0));
    world.plugins.then([
        PluginMessage::Answer(Value::Null),
        PluginMessage::Answer(Value::Null),
    ]);
    let backspace = WidgetEdit::Key {
        key: WidgetKey::Backspace,
        shift: false,
    };
    assert!(hooked_widget_input(
        &mut editor,
        &mut view,
        Command::new("left_delete"),
        backspace.clone()
    ));
    assert_eq!(view.take_requests(), [ViewRequest::WidgetEdit(backspace)]);
    let right = WidgetEdit::Key {
        key: WidgetKey::Right,
        shift: true,
    };
    let command = Command::with_args(
        "move",
        json!({ "by": "characters", "forward": true, "extend": true }),
    );
    assert!(hooked_widget_input(
        &mut editor,
        &mut view,
        command,
        right.clone()
    ));
    assert_eq!(view.take_requests(), [ViewRequest::WidgetEdit(right)]);
}

#[test]
fn enter_and_tab_replay_their_key_so_indentation_still_applies() {
    let world = World::new().with_plugins(&[], &["on_text_command"]);
    let (mut editor, mut view) = setup(&world, "", Selection::caret(0));
    world.plugins.then([
        PluginMessage::Answer(Value::Null),
        PluginMessage::Answer(Value::Null),
        PluginMessage::Answer(Value::Null),
    ]);
    let enter = WidgetEdit::Key {
        key: WidgetKey::Enter,
        shift: false,
    };
    let command = Command::with_args("insert", json!({ "characters": "\n" }));
    assert!(hooked_widget_input(
        &mut editor,
        &mut view,
        command,
        enter.clone()
    ));
    assert_eq!(view.take_requests(), [ViewRequest::WidgetEdit(enter)]);
    let tab = WidgetEdit::Key {
        key: WidgetKey::Tab,
        shift: false,
    };
    let command = Command::with_args("insert", json!({ "characters": "\t" }));
    assert!(hooked_widget_input(
        &mut editor,
        &mut view,
        command,
        tab.clone()
    ));
    assert_eq!(view.take_requests(), [ViewRequest::WidgetEdit(tab)]);
    let unindent = WidgetEdit::Key {
        key: WidgetKey::Tab,
        shift: true,
    };
    assert!(hooked_widget_input(
        &mut editor,
        &mut view,
        Command::new("unindent"),
        unindent.clone()
    ));
    assert_eq!(view.take_requests(), [ViewRequest::WidgetEdit(unindent)]);

    // A listener that changes them gets its characters typed instead.
    world.plugins.then([PluginMessage::Answer(
        json!(["insert", { "characters": "  " }]),
    )]);
    let enter = WidgetEdit::Key {
        key: WidgetKey::Enter,
        shift: false,
    };
    let command = Command::with_args("insert", json!({ "characters": "\n" }));
    assert!(hooked_widget_input(&mut editor, &mut view, command, enter));
    assert_eq!(
        view.take_requests(),
        [ViewRequest::WidgetEdit(WidgetEdit::Insert("  ".into()))]
    );
}

// ----- side bar commands ---------------------------------------------------------------------------

/// A world whose side bar menu is the built-in `Side Bar.sublime-menu`.
fn side_bar_world() -> World {
    use entities::menu::ContextMenus;
    let items = match sublime_json::parse(builtin_resources::SIDE_BAR_MENU).unwrap() {
        Value::Array(items) => items,
        other => panic!("not a menu: {other}"),
    };
    let side_bar = items
        .iter()
        .map(|item| entities::menu::MenuItem {
            caption: item["caption"].as_str().unwrap_or_default().to_string(),
            id: item["id"].as_str().map(String::from),
            command: item["command"].as_str().map(|name| {
                Command::with_args(name, item.get("args").cloned().unwrap_or(json!({})))
            }),
            checkbox: false,
            children: vec![],
        })
        .collect();
    World::new().with_context_menus(ContextMenus {
        side_bar,
        ..ContextMenus::default()
    })
}

/// The commands the side bar menu shows on `path`.
fn side_bar_menu_commands(editor: &mut Editor, path: &str, is_dir: bool) -> Vec<String> {
    use entities::menu::ContextMenuTarget;
    use interface_adapters::controllers::ui_controller::{handle, UiEvent};
    use interface_adapters::presenters::menu::present_context_menu;
    let mut view = ViewState::default();
    let target = ContextMenuTarget::SideBar {
        path: PathBuf::from(path),
        is_dir,
        root: false,
    };
    handle(editor, &mut view, UiEvent::ContextMenu(Some(target)));
    present_context_menu(editor, &view)
        .unwrap()
        .entries
        .iter()
        .filter_map(|e| e.command.as_ref().map(|c| c.name.clone()))
        .collect()
}

#[test]
fn the_side_bar_menu_shows_the_commands_for_a_file_or_a_folder() {
    let world = side_bar_world();
    let mut editor = world.editor();
    assert_eq!(
        side_bar_menu_commands(&mut editor, "/p/a.md", false),
        ["rename_path", "delete_file", "open_containing_folder"]
    );
    assert_eq!(
        side_bar_menu_commands(&mut editor, "/p/src", true),
        [
            "new_file_at",
            "rename_path",
            "open_containing_folder",
            "new_folder",
            "delete_folder",
            "find_in_folder"
        ]
    );
}

#[test]
fn new_folder_opens_the_input_panel_and_its_answer_makes_the_folder() {
    let world = World::new();
    world.disk.mkdir("/p");
    let mut editor = world.editor();
    let mut view = ViewState::default();
    run(
        &mut editor,
        &mut view,
        &cmd_with("new_folder", json!({ "dirs": ["/p"] })),
    );
    assert!(view.input_panel.is_some(), "the panel shows at once");
    interface_adapters::controllers::command_controller::change_plugin_input(
        &mut editor,
        &mut view,
        "made",
    );
    interface_adapters::controllers::command_controller::finish_plugin_input(
        &mut editor,
        &mut view,
        true,
    );
    assert!(world.disk.is_dir("/p/made"));
    assert!(view.input_panel.is_none());
}

#[test]
fn a_plugin_side_bar_command_replaces_the_built_in_one() {
    let world = World::new().with_plugin_commands(&[("delete_file", PluginCommandKind::Window)]);
    world.disk.put("/p/a.md", "a");
    let mut editor = world.editor();
    let mut view = ViewState::default();
    world.plugins.then([PluginMessage::Done { error: None }]);
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "delete_file",
            json!({ "files": ["/p/a.md"], "prompt": false }),
        ),
    );
    assert!(world.disk.trashed.borrow().is_empty());
    assert_eq!(world.plugins.runs.borrow()[0].1, "delete_file");
}

#[test]
fn reveal_in_side_bar_opens_the_folders_down_to_the_file_and_selects_it() {
    let world = World::new();
    world.disk.put("/p/sub/deep/a.txt", "a");
    world.disk.put("/elsewhere/b.txt", "b");
    let mut editor = world.editor();
    editor.add_folder(PathBuf::from("/p"));
    let mut view = ViewState::default();
    view.show_side_bar = false;
    open(&mut editor, "/p/sub/deep/a.txt");
    run(&mut editor, &mut view, &cmd("reveal_in_side_bar"));
    assert!(view.show_side_bar);
    for folder in ["/p", "/p/sub", "/p/sub/deep"] {
        assert!(
            view.expanded_folders.contains(&PathBuf::from(folder)),
            "{folder}"
        );
    }
    let file = PathBuf::from("/p/sub/deep/a.txt");
    assert_eq!(view.side_bar_selection, std::slice::from_ref(&file));
    let presented = interface_adapters::presenters::side_bar::present(&editor, &mut view);
    let row = presented
        .folders
        .iter()
        .find(|row| row.path == file)
        .unwrap();
    assert!(row.reveal && row.selected, "scrolled to, once");
    let again = interface_adapters::presenters::side_bar::present(&editor, &mut view);
    assert!(!again.folders.iter().any(|row| row.reveal));

    open(&mut editor, "/elsewhere/b.txt");
    run(&mut editor, &mut view, &cmd("reveal_in_side_bar"));
    assert_eq!(
        view.side_bar_selection,
        [file],
        "not in the window's folders"
    );
}

#[test]
fn with_several_selections_copy_and_paste_are_the_use_cases_not_the_widget() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "one\ntwo", Selection::new(0, 7));
    run(&mut editor, &mut view, &cmd("split_selection_into_lines"));
    view.take_requests();
    run(&mut editor, &mut view, &cmd("copy"));
    assert_eq!(*world.clipboard.borrow(), Ok("one\ntwo".to_string()));
    *world.clipboard.borrow_mut() = Ok("A\nB".into());
    run(&mut editor, &mut view, &cmd("paste"));
    assert_eq!(active_text(&editor), "A\nB");
    assert!(
        view.take_requests()
            .iter()
            .all(|r| !matches!(r, ViewRequest::WidgetEdit(_))),
        "the text widget did nothing"
    );
}

#[test]
fn find_panel_toggles_and_slurp_replace_string() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "foo Foo bar", Selection::new(8, 11));
    view.focus_editor = false;
    for name in [
        "toggle_regex",
        "toggle_case_sensitive",
        "toggle_whole_word",
        "toggle_preserve_case",
    ] {
        run(&mut editor, &mut view, &cmd(name));
    }
    let find = &editor.state().find;
    assert!(find.regex && find.case_sensitive && find.whole_word && find.preserve_case);
    assert!(
        !view.focus_editor,
        "the toggles leave the focus in the panel"
    );
    run(&mut editor, &mut view, &cmd("toggle_regex"));
    run(&mut editor, &mut view, &cmd("toggle_case_sensitive"));
    run(&mut editor, &mut view, &cmd("toggle_whole_word"));

    run(&mut editor, &mut view, &cmd("slurp_replace_string"));
    assert_eq!(editor.state().replacement, "bar");
    let id = editor.active_document().unwrap().id;
    editor.sync_selection_from_view(id, Selection::new(0, 3));
    run(&mut editor, &mut view, &cmd("slurp_find_string"));
    run(&mut editor, &mut view, &cmd("replace_all"));
    assert_eq!(active_text(&editor), "bar Bar bar");
}

#[test]
fn wrap_in_selection_and_highlight_toggles_keep_the_focus() {
    let world = World::new();
    let (mut editor, mut view) = setup(&world, "foo foo foo", Selection::new(4, 11));
    view.focus_editor = false;
    for name in ["toggle_wrap", "toggle_in_selection", "toggle_highlight"] {
        run(&mut editor, &mut view, &cmd(name));
    }
    let find = &editor.state().find;
    assert!(!find.wrap && find.in_selection && !find.highlight_matches);
    assert!(!view.focus_editor);

    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "show_panel",
            json!({ "panel": "replace", "highlight": true }),
        ),
    );
    assert!(editor.state().find.highlight_matches);
    let mut options = editor.state().find.clone();
    options.query = "foo".into();
    editor.set_find_options(options);
    editor.set_replacement("bar".into());
    run(&mut editor, &mut view, &cmd("replace_all"));
    assert_eq!(active_text(&editor), "foo bar bar");
}

#[test]
fn tab_selection_commands_split_view_and_the_join_lines_notice() {
    let world = World::new()
        .with_file("/p/a", "a")
        .with_file("/p/b", "b")
        .with_file("/p/c", "c");
    let mut editor = world.editor();
    let mut view = ViewState::default();
    for file in ["/p/a", "/p/b", "/p/c"] {
        open(&mut editor, file);
    }
    let selected = |editor: &Editor| -> Vec<String> {
        editor
            .selected_indexes_in_group(0)
            .into_iter()
            .map(|i| editor.state().documents[i].name())
            .collect()
    };
    // The tab menu's Split View on the first tab: a clone beside it.
    run(
        &mut editor,
        &mut view,
        &cmd_with(
            "clone_file",
            json!({ "add_to_selection": true, "group": 0, "index": 0 }),
        ),
    );
    assert_eq!(selected(&editor), ["a", "a"]);
    run(&mut editor, &mut view, &cmd("select_to_right"));
    assert_eq!(selected(&editor), ["a", "a", "b"]);
    run(
        &mut editor,
        &mut view,
        &cmd_with("focus_by_index", json!({ "index": 0 })),
    );
    assert_eq!(editor.active_document().unwrap().name(), "a");
    run(&mut editor, &mut view, &cmd("unselect_others"));
    assert_eq!(selected(&editor).len(), 1);
    run(&mut editor, &mut view, &cmd("select_last_tab"));
    assert_eq!(editor.active_document().unwrap().name(), "c");

    run(&mut editor, &mut view, &cmd("primary_j_changed"));
    let messages = world.dialogs.messages.borrow();
    assert!(messages
        .last()
        .is_some_and(|m| m.text.contains("Ctrl+Shift+J") || m.text.contains("Cmd+Shift+J")));
}
