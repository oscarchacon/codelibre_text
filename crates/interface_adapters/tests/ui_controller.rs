//! Tests for `controllers::ui_controller` (what the user does in the views).

use std::path::PathBuf;

use entities::command::Command;
use entities::find::FindOptions;
use entities::selection::Selection;
use interface_adapters::controllers::ui_controller::{handle, UiEvent};
use interface_adapters::view_state::{QuickPanel, ViewRequest, ViewState};
use serde_json::json;
use test_support::{active_text, open, World};
use use_cases::editing::TextCommand;
use use_cases::editor::{CloseChoice, PendingClose};
use use_cases::gateways::{PluginCommandKind, PluginMessage};
use use_cases::search::{Candidate, CandidateTarget, SearchKind};
use use_cases::Editor;

fn queued(view: &mut ViewState) -> Vec<Command> {
    view.take_commands().into_iter().collect()
}

fn candidate(caption: &str, target: CandidateTarget) -> Candidate {
    Candidate {
        caption: caption.into(),
        detail: String::new(),
        hint: String::new(),
        target,
    }
}

fn editor_with_text(world: &World, text: &str) -> Editor {
    let mut editor = world.editor();
    editor.run_text_command(TextCommand::Insert(text.into()));
    editor
}

// ----- menus, tabs and side bar --------------------------------------------------------------------

#[test]
fn menu_commands_are_queued() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    handle(
        &mut editor,
        &mut view,
        UiEvent::RunCommand(Command::new("save")),
    );
    assert_eq!(queued(&mut view), vec![Command::new("save")]);
}

#[test]
fn tab_events() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    handle(&mut editor, &mut view, UiEvent::NewTab);
    assert_eq!(editor.state().documents.len(), 2);
    view.focus_editor = false;
    handle(&mut editor, &mut view, UiEvent::ActivateTab(0));
    assert_eq!(editor.state().active, 0);
    assert!(view.focus_editor);
    handle(&mut editor, &mut view, UiEvent::CloseTab(1));
    assert_eq!(editor.state().documents.len(), 1);
    handle(&mut editor, &mut view, UiEvent::CloseTab(9));
    assert_eq!(
        editor.state().documents.len(),
        1,
        "unknown tabs are ignored"
    );
}

#[test]
fn closing_a_dirty_tab_asks_first() {
    let world = World::new();
    let mut editor = editor_with_text(&world, "draft");
    let mut view = ViewState::default();
    handle(&mut editor, &mut view, UiEvent::CloseTab(0));
    assert!(matches!(
        editor.state().pending_close,
        Some(PendingClose::Documents(_))
    ));
}

#[test]
fn side_bar_events() {
    let world = World::new().with_dir("/p").with_file("/p/a.txt", "a");
    let mut editor = world.editor_opening(&["/p"]);
    let mut view = ViewState::default();
    let folder = PathBuf::from("/p");

    handle(
        &mut editor,
        &mut view,
        UiEvent::ToggleFolder(folder.clone()),
    );
    assert!(view.expanded_folders.contains(&folder));
    handle(
        &mut editor,
        &mut view,
        UiEvent::ToggleFolder(folder.clone()),
    );
    assert!(!view.expanded_folders.contains(&folder));

    handle(
        &mut editor,
        &mut view,
        UiEvent::OpenFile(PathBuf::from("/p/a.txt")),
    );
    assert_eq!(active_text(&editor), "a");
}

#[test]
fn a_context_menu_asks_the_plugins_once_when_it_opens_and_shows_its_filled_entries() {
    use entities::menu::{ContextMenuTarget, ContextMenus, MenuItem};
    use interface_adapters::presenters::menu::present_context_menu;
    let entry = |command: &str, args| MenuItem {
        caption: command.into(),
        id: None,
        command: Some(Command::with_args(command, args)),
        checkbox: false,
        children: vec![],
    };
    let world = World::new()
        .with_context_menus(ContextMenus {
            tab: vec![
                entry("pin", json!({ "group": -1, "index": -1 })),
                entry("close_by_index", json!({ "group": -1, "index": -1 })),
            ],
            ..ContextMenus::default()
        })
        .with_plugins(&[("pin", PluginCommandKind::Window)], &["command_states"]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let target = ContextMenuTarget::Tab { group: 0, index: 3 };

    world
        .plugins
        .then([PluginMessage::Answer(json!([{ "visible": false }]))]);
    handle(
        &mut editor,
        &mut view,
        UiEvent::ContextMenu(Some(target.clone())),
    );
    handle(
        &mut editor,
        &mut view,
        UiEvent::ContextMenu(Some(target.clone())),
    );
    assert_eq!(
        world.plugins.queries.borrow().len(),
        1,
        "asked once, when it opened"
    );

    let menu = present_context_menu(&editor, &view).unwrap();
    assert_eq!(menu.target, target);
    let commands: Vec<Command> = menu
        .entries
        .iter()
        .filter_map(|e| e.command.clone())
        .collect();
    assert_eq!(
        commands,
        [Command::with_args(
            "close_by_index",
            json!({ "group": 0, "index": 3 })
        )],
        "pin is hidden"
    );

    handle(&mut editor, &mut view, UiEvent::ContextMenu(None));
    assert!(present_context_menu(&editor, &view).is_none());
}

// ----- quick panel ---------------------------------------------------------------------------------

#[test]
fn typing_in_the_quick_panel_resets_the_selection() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let mut panel = QuickPanel::new(SearchKind::Commands, String::new());
    panel.selected = 3;
    view.quick_panel = Some(panel);
    handle(
        &mut editor,
        &mut view,
        UiEvent::QuickPanelQueryChanged("sav".into()),
    );
    let panel = view.quick_panel.as_ref().unwrap();
    assert_eq!(panel.query, "sav");
    assert_eq!(panel.selected, 0);
}

#[test]
fn typing_a_line_number_in_goto_moves_the_caret_live() {
    let world = World::new().with_file("/p/a.txt", "a\nb\nc");
    let mut editor = world.editor();
    open(&mut editor, "/p/a.txt");
    let mut view = ViewState::default();
    view.quick_panel = Some(QuickPanel::new(SearchKind::Goto, ":".into()));
    handle(
        &mut editor,
        &mut view,
        UiEvent::QuickPanelQueryChanged(":3".into()),
    );
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::caret(4)
    );
    assert!(view.quick_panel.is_some(), "still open until Enter");
}

#[test]
fn moving_through_color_schemes_previews_them() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let mut panel = QuickPanel::new(SearchKind::ColorSchemes, String::new());
    panel.results = vec![
        candidate("Monokai", CandidateTarget::ColorScheme("Monokai".into())),
        candidate("Daylight", CandidateTarget::ColorScheme("Daylight".into())),
    ];
    view.quick_panel = Some(panel);
    handle(&mut editor, &mut view, UiEvent::QuickPanelHighlighted(1));
    assert_eq!(view.quick_panel.as_ref().unwrap().selected, 1);
    assert_eq!(editor.color_scheme_name(), "Daylight");
}

#[test]
fn highlighting_other_results_does_not_preview() {
    let world = World::new().with_file("/p/a.txt", "a\nb");
    let mut editor = world.editor();
    open(&mut editor, "/p/a.txt");
    let mut view = ViewState::default();
    let mut panel = QuickPanel::new(SearchKind::Goto, String::new());
    panel.results = vec![candidate("x", CandidateTarget::Line(1))];
    view.quick_panel = Some(panel);
    handle(&mut editor, &mut view, UiEvent::QuickPanelHighlighted(0));
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::caret(0)
    );
}

#[test]
fn accepting_a_palette_entry_queues_its_command_and_closes_the_panel() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let mut panel = QuickPanel::new(SearchKind::Commands, String::new());
    panel.results = vec![candidate(
        "File: Save",
        CandidateTarget::Command(Command::new("save")),
    )];
    view.quick_panel = Some(panel);
    view.focus_editor = false;
    handle(&mut editor, &mut view, UiEvent::QuickPanelAccepted(0));
    assert!(view.quick_panel.is_none());
    assert!(view.focus_editor);
    assert_eq!(queued(&mut view), vec![Command::new("save")]);
}

#[test]
fn accepting_a_file_opens_it() {
    let world = World::new().with_file("/p/a.txt", "a");
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let mut panel = QuickPanel::new(SearchKind::Goto, String::new());
    panel.results = vec![candidate(
        "a.txt",
        CandidateTarget::OpenFile(PathBuf::from("/p/a.txt")),
    )];
    view.quick_panel = Some(panel);
    handle(&mut editor, &mut view, UiEvent::QuickPanelAccepted(0));
    assert_eq!(active_text(&editor), "a");
}

#[test]
fn dismissing_the_color_scheme_picker_restores_the_scheme() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let mut panel = QuickPanel::new(SearchKind::ColorSchemes, String::new());
    panel.color_scheme_before = Some("Monokai".into());
    view.quick_panel = Some(panel);
    editor.preview_color_scheme("Daylight");
    handle(&mut editor, &mut view, UiEvent::QuickPanelDismissed);
    assert!(view.quick_panel.is_none());
    assert_eq!(editor.color_scheme_name(), "Monokai");
}

// ----- find panel ----------------------------------------------------------------------------------

#[test]
fn find_panel_edits_update_the_search() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let options = FindOptions {
        query: "x".into(),
        regex: true,
        ..Default::default()
    };
    handle(
        &mut editor,
        &mut view,
        UiEvent::FindOptionsChanged(options.clone()),
    );
    handle(
        &mut editor,
        &mut view,
        UiEvent::ReplacementChanged("y".into()),
    );
    assert_eq!(editor.state().find, options);
    assert_eq!(editor.state().replacement, "y");
}

#[test]
fn find_panel_buttons_queue_sublime_commands() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    for event in [
        UiEvent::FindNext,
        UiEvent::FindPrevious,
        UiEvent::ReplaceNext,
        UiEvent::ReplaceAll,
        UiEvent::CloseFindPanel,
    ] {
        handle(&mut editor, &mut view, event);
    }
    let names: Vec<String> = queued(&mut view).into_iter().map(|c| c.name).collect();
    assert_eq!(
        names,
        vec![
            "find_next",
            "find_prev",
            "replace_next",
            "replace_all",
            "hide_panel"
        ]
    );
}

// ----- status bar ----------------------------------------------------------------------------------

#[test]
fn the_syntax_click_opens_the_palette_on_set_syntax() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    handle(&mut editor, &mut view, UiEvent::SyntaxClicked);
    assert_eq!(
        queued(&mut view),
        vec![Command::with_args(
            "show_overlay",
            json!({ "overlay": "command_palette", "text": "Set Syntax: " })
        )]
    );
}

#[test]
fn the_status_bar_s_menus_check_the_active_view_s_line_endings_and_indentation() {
    use entities::menu::{ContextMenuTarget, ContextMenus, MenuItem, StatusBarMenu};
    use interface_adapters::presenters::menu::present_context_menu;
    let item = |command: &str, args| MenuItem {
        caption: command.into(),
        id: None,
        command: Some(Command::with_args(command, args)),
        checkbox: true,
        children: vec![],
    };
    let world = World::new()
        .with_file("/p/a.yaml", "a:\r\n  b: 1\r\n")
        .with_context_menus(ContextMenus {
            line_endings: vec![
                item("set_line_ending", json!({ "type": "windows" })),
                item("set_line_ending", json!({ "type": "unix" })),
                item("set_line_ending", json!({ "type": "cr" })),
            ],
            indentation: vec![
                item(
                    "toggle_setting",
                    json!({ "setting": "translate_tabs_to_spaces" }),
                ),
                item("set_setting", json!({ "setting": "tab_size", "value": 2 })),
                item("set_setting", json!({ "setting": "tab_size", "value": 4 })),
            ],
            ..ContextMenus::default()
        });
    let mut editor = world.editor();
    open(&mut editor, "/p/a.yaml");
    let mut view = ViewState::default();
    let checked = |editor: &Editor, view: &ViewState| -> Vec<Option<bool>> {
        let menu = present_context_menu(editor, view).unwrap();
        menu.entries.iter().map(|e| e.checked).collect()
    };

    let line_endings = ContextMenuTarget::StatusBar(StatusBarMenu::LineEndings);
    handle(
        &mut editor,
        &mut view,
        UiEvent::ContextMenu(Some(line_endings)),
    );
    assert_eq!(
        checked(&editor, &view),
        [Some(true), Some(false), Some(false)]
    );
    // Its entries run as the main menu's.
    let cr = Command::with_args("set_line_ending", json!({ "type": "cr" }));
    handle(&mut editor, &mut view, UiEvent::RunCommand(cr.clone()));
    assert_eq!(queued(&mut view), vec![cr]);

    // The indentation guessed for this view (two spaces), not the preferences' (tabs, 4).
    let indentation = ContextMenuTarget::StatusBar(StatusBarMenu::Indentation);
    handle(
        &mut editor,
        &mut view,
        UiEvent::ContextMenu(Some(indentation)),
    );
    assert_eq!(
        checked(&editor, &view),
        [Some(true), Some(true), Some(false)]
    );
}

// ----- the text area -------------------------------------------------------------------------------

#[test]
fn caret_moves_in_the_text_widget_are_recorded() {
    let world = World::new();
    let mut editor = editor_with_text(&world, "hello");
    let mut view = ViewState::default();
    let id = editor.active_document().unwrap().id;
    handle(
        &mut editor,
        &mut view,
        UiEvent::SelectionChanged(id, Selection::new(1, 4)),
    );
    assert_eq!(
        editor.active_document().unwrap().selection(),
        Selection::new(1, 4)
    );
}

#[test]
fn tab_shift_tab_and_enter_use_sublime_indentation() {
    let world = World::new();
    let mut editor = editor_with_text(&world, "{}");
    let mut view = ViewState::default();
    let id = editor.active_document().unwrap().id;
    handle(
        &mut editor,
        &mut view,
        UiEvent::SelectionChanged(id, Selection::caret(1)),
    );
    handle(&mut editor, &mut view, UiEvent::EnterPressed);
    assert_eq!(active_text(&editor), "{\n\t\n}");
    handle(&mut editor, &mut view, UiEvent::ShiftTabPressed);
    assert_eq!(active_text(&editor), "{\n\n}");
    handle(&mut editor, &mut view, UiEvent::TabPressed);
    assert_eq!(active_text(&editor), "{\n\t\n}");
}

// ----- dialogs -------------------------------------------------------------------------------------

#[test]
fn answering_the_exit_question_closes_the_window() {
    let world = World::new().with_preferences(json!({ "hot_exit": false }));
    let mut editor = editor_with_text(&world, "unsaved");
    let mut view = ViewState::default();
    editor.request_exit(view.layout());
    handle(
        &mut editor,
        &mut view,
        UiEvent::CloseDialogAnswered(CloseChoice::DontSave),
    );
    assert!(view.exit_confirmed);
    assert_eq!(view.take_requests(), vec![ViewRequest::Exit]);
}

#[test]
fn cancelling_a_close_question_keeps_everything() {
    let world = World::new();
    let mut editor = editor_with_text(&world, "unsaved");
    let mut view = ViewState::default();
    editor.close_active_document();
    handle(
        &mut editor,
        &mut view,
        UiEvent::CloseDialogAnswered(CloseChoice::Cancel),
    );
    assert!(!view.exit_confirmed);
    assert!(view.take_requests().is_empty());
    assert_eq!(editor.state().documents.len(), 1);
}

#[test]
fn closing_the_about_and_errors_windows() {
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    view.show_about = true;
    view.show_load_errors = true;
    handle(&mut editor, &mut view, UiEvent::AboutClosed);
    handle(&mut editor, &mut view, UiEvent::LoadErrorsClosed);
    assert!(!view.show_about && !view.show_load_errors);
}

// ----- panels opened by plugins --------------------------------------------------------------------

fn done() -> use_cases::gateways::PluginMessage {
    use_cases::gateways::PluginMessage::Done { error: None }
}

/// Runs the plugin command `pick`, which opens a quick panel with callback id 7.
fn plugin_quick_panel(
    world: &World,
    items: serde_json::Value,
    wants_highlight: bool,
) -> (Editor, ViewState) {
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let show = test_support::plugin_call(
        "window_show_quick_panel",
        json!([1, items, 0, 1, "Pick one", 7, wants_highlight]),
    );
    world.plugins.then([show, done()]);
    if wants_highlight {
        world.plugins.then([done()]);
    }
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("pick"),
    );
    (editor, view)
}

fn callbacks(world: &World) -> Vec<(u64, String, serde_json::Value)> {
    world.plugins.callbacks.borrow().clone()
}

#[test]
fn a_plugin_quick_panel_lists_its_items_and_answers_the_original_index() {
    use use_cases::gateways::PluginCommandKind::Window;
    let world = World::new().with_plugin_commands(&[("pick", Window)]);
    let items = json!([["alpha", "first", ""], ["beta", "", "b"], ["gamma", "", ""]]);
    let (mut editor, mut view) = plugin_quick_panel(&world, items, true);
    assert_eq!(
        view.quick_panel.as_ref().map(|p| p.kind),
        Some(SearchKind::PluginItems)
    );
    assert_eq!(
        callbacks(&world),
        [(7, "highlight".to_string(), json!([1]))],
        "the first selection is announced"
    );

    let model = interface_adapters::presenters::quick_panel::present(&editor, &mut view).unwrap();
    assert_eq!(
        (model.placeholder.as_str(), model.selected),
        ("Pick one", 1)
    );
    assert_eq!(
        model
            .items
            .iter()
            .map(|i| i.caption.as_str())
            .collect::<Vec<_>>(),
        ["alpha", "beta", "gamma"]
    );
    assert_eq!(model.items[0].details.len(), 1);
    assert_eq!(model.items[0].details[0][0].text, "first");

    // Filtering keeps the plugin's indices.
    handle(
        &mut editor,
        &mut view,
        UiEvent::QuickPanelQueryChanged("gam".into()),
    );
    interface_adapters::presenters::quick_panel::present(&editor, &mut view).unwrap();
    world.plugins.then([done()]);
    handle(&mut editor, &mut view, UiEvent::QuickPanelAccepted(0));
    assert_eq!(callbacks(&world)[1], (7, "select".to_string(), json!([2])));
    assert!(view.quick_panel.is_none() && editor.plugin_quick_panel().is_none());
}

#[test]
fn dismissing_or_replacing_a_plugin_quick_panel_answers_minus_one() {
    use use_cases::gateways::PluginCommandKind::Window;
    let world = World::new().with_plugin_commands(&[("pick", Window)]);
    let (mut editor, mut view) = plugin_quick_panel(&world, json!([["a", "", ""]]), false);
    world.plugins.then([done()]);
    handle(&mut editor, &mut view, UiEvent::QuickPanelDismissed);
    assert_eq!(callbacks(&world), [(7, "select".to_string(), json!([-1]))]);

    let world = World::new().with_plugin_commands(&[("pick", Window)]);
    let (mut editor, mut view) = plugin_quick_panel(&world, json!([["a", "", ""]]), false);
    world.plugins.then([done()]);
    handle(
        &mut editor,
        &mut view,
        UiEvent::RunCommand(Command::with_args(
            "show_overlay",
            json!({"overlay": "command_palette"}),
        )),
    );
    let palette = queued(&mut view).remove(0);
    interface_adapters::controllers::command_controller::run(&mut editor, &mut view, &palette);
    assert_eq!(callbacks(&world), [(7, "select".to_string(), json!([-1]))]);
    assert_eq!(
        view.quick_panel.as_ref().map(|p| p.kind),
        Some(SearchKind::Commands)
    );
}

#[test]
fn a_plugin_input_panel_reports_changes_and_the_final_text() {
    use use_cases::gateways::PluginCommandKind::Window;
    let world = World::new().with_plugin_commands(&[("ask", Window)]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    view.find_panel.visible = true;
    let show = test_support::plugin_call(
        "window_show_input_panel",
        json!([1, "Name:", "bob", 3, true]),
    );
    world.plugins.then([show, done()]);
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("ask"),
    );
    assert!(view.input_panel.is_some());
    let panel = editor.plugin_input_panel().unwrap();
    assert_eq!(
        (panel.caption.as_str(), panel.document.text.as_str()),
        ("Name:", "bob")
    );
    assert_eq!(
        panel.document.selection(),
        Selection::caret(3),
        "the caret after the text"
    );
    assert!(!view.find_panel.visible, "it takes the find panel's place");

    world.plugins.then([done(), done()]);
    handle(
        &mut editor,
        &mut view,
        UiEvent::InputPanelChanged("bobby".into()),
    );
    handle(&mut editor, &mut view, UiEvent::InputPanelDone);
    assert_eq!(
        callbacks(&world),
        [
            (3, "change".to_string(), json!(["bobby"])),
            (3, "done".to_string(), json!(["bobby"]))
        ]
    );
    assert!(view.input_panel.is_none());

    // Esc (hide_panel) cancels it.
    let show =
        test_support::plugin_call("window_show_input_panel", json!([1, "Name:", "", 4, false]));
    world.plugins.then([show, done(), done()]);
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("ask"),
    );
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("hide_panel"),
    );
    assert_eq!(callbacks(&world)[2], (4, "cancel".to_string(), json!([])));
}

#[test]
fn the_caret_of_a_plugin_input_panel_reaches_its_view() {
    use use_cases::gateways::PluginCommandKind::Window;
    let world = World::new().with_plugin_commands(&[("ask", Window)]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let show =
        test_support::plugin_call("window_show_input_panel", json!([1, "", "hello", 3, false]));
    world.plugins.then([show, done()]);
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("ask"),
    );
    handle(
        &mut editor,
        &mut view,
        UiEvent::InputPanelSelected { anchor: 1, head: 4 },
    );
    assert_eq!(
        editor.plugin_input_panel().unwrap().document.selection(),
        Selection::new(1, 4)
    );
}

#[test]
fn double_clicking_a_result_opens_its_file() {
    use use_cases::gateways::PluginCommandKind::Window;
    let world = World::new()
        .with_file("/p/a.py", "one\ntwo\n")
        .with_plugin_commands(&[("ask", Window)]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    editor.exec(&json!({ "cmd": ["x"], "file_regex": "^(.*):(\\d+)$", "working_dir": "/p" }));
    editor.show_output_panel("exec");
    world
        .processes
        .events
        .borrow_mut()
        .push_back(use_cases::gateways::ProcessEvent::Output(
            "building\na.py:2\n".into(),
        ));
    editor.poll_builds();

    view.focus_editor = false;
    handle(&mut editor, &mut view, UiEvent::OutputPanelLineOpened(0));
    assert!(!view.focus_editor, "that line is not a result");
    handle(&mut editor, &mut view, UiEvent::OutputPanelLineOpened(1));
    assert!(view.focus_editor);
    let doc = editor.active_document().unwrap();
    assert_eq!(doc.path.as_deref(), Some(std::path::Path::new("/p/a.py")));
    assert_eq!(doc.selection(), Selection::caret(4));
}

#[test]
fn plugin_commands_are_asked_about_when_a_menu_opens() {
    let world = World::new()
        .with_palette(entities::menu::PaletteCommand {
            caption: "Mine".into(),
            command: Command::new("mine"),
        })
        .with_plugins(&[("mine", PluginCommandKind::Window)], &["command_states"]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    world
        .plugins
        .then([PluginMessage::Answer(json!([{ "visible": false }]))]);
    handle(&mut editor, &mut view, UiEvent::MenuOpen(false));
    handle(&mut editor, &mut view, UiEvent::MenuOpen(true));
    handle(&mut editor, &mut view, UiEvent::MenuOpen(true));
    assert_eq!(
        world.plugins.queries.borrow().len(),
        1,
        "once, however many frames it stays open"
    );
}

#[test]
fn a_palette_command_with_an_input_handler_does_not_run_yet() {
    let world =
        World::new().with_plugins(&[("ask", PluginCommandKind::Window)], &["command_input"]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let palette = || {
        let mut panel = QuickPanel::new(SearchKind::Commands, String::new());
        panel.results = vec![candidate(
            "Ask",
            CandidateTarget::Command(Command::new("ask")),
        )];
        panel
    };
    view.quick_panel = Some(palette());
    world.plugins.then([PluginMessage::Answer(json!(true))]);
    handle(&mut editor, &mut view, UiEvent::QuickPanelAccepted(0));
    assert!(queued(&mut view).is_empty());

    view.quick_panel = Some(palette());
    world.plugins.then([PluginMessage::Answer(json!(false))]);
    handle(&mut editor, &mut view, UiEvent::QuickPanelAccepted(0));
    assert_eq!(queued(&mut view), vec![Command::new("ask")]);
}

#[test]
fn an_input_handler_s_list_shows_its_breadcrumb_and_preview_and_backspace_goes_back() {
    use use_cases::gateways::PluginCommandKind::Window;
    let world = World::new().with_plugin_commands(&[("pick", Window)]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let input = json!({ "breadcrumb": ["Open Recent", "Projects"], "back": true });
    let show = test_support::plugin_call(
        "window_show_quick_panel",
        json!([1, ["a", "b"], 0, 0, "", 7, false, input]),
    );
    let preview = test_support::plugin_call(
        "window_set_input_preview",
        json!([1, "<b>a</b> is <i>new</i>", true]),
    );
    world.plugins.then([show, preview, done()]);
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("pick"),
    );
    let model = interface_adapters::presenters::quick_panel::present(&editor, &mut view).unwrap();
    let input = model.input.expect("asked by an input handler");
    assert_eq!(input.breadcrumb, ["Open Recent", "Projects"]);
    assert!(input.can_go_back);
    let preview: String = input
        .preview
        .iter()
        .flatten()
        .map(|span| span.text.as_str())
        .collect();
    assert_eq!(preview, "a is new");
    assert!(input.preview[0][0].bold, "minihtml for sublime.Html");

    world.plugins.then([done()]);
    handle(&mut editor, &mut view, UiEvent::PluginPanelBack);
    assert_eq!(
        callbacks(&world),
        [(7, "back".to_string(), json!([]))],
        "not select -1: the handler is not cancelled"
    );
    assert!(view.quick_panel.is_none() && editor.plugin_quick_panel().is_none());
    assert!(view.focus_editor);
}

#[test]
fn a_text_input_handler_asks_in_the_palette_s_field_and_hears_how_it_ends() {
    use use_cases::gateways::PluginCommandKind::Window;
    let world = World::new().with_plugin_commands(&[("ask", Window)]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let input = json!({ "breadcrumb": ["Rename"], "back": true });
    let show = test_support::plugin_call(
        "window_show_input_panel",
        json!([1, "Name:", "bob", 3, true, input.clone()]),
    );
    world.plugins.then([show, done()]);
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("ask"),
    );
    assert!(view.input_panel.is_none(), "no panel of its own");
    let model = interface_adapters::presenters::quick_panel::present(&editor, &mut view).unwrap();
    assert!(model.text_input);
    assert_eq!(
        (model.query.as_str(), model.placeholder.as_str()),
        ("bob", "Name:")
    );
    assert!(model.items.is_empty());

    // Typing reaches `on_change`; Enter `on_done` with the modifier keys held.
    world.plugins.then([done(), done()]);
    handle(
        &mut editor,
        &mut view,
        UiEvent::QuickPanelQueryChanged("bobby".into()),
    );
    let event = json!({ "modifier_keys": { "shift": true } });
    handle(
        &mut editor,
        &mut view,
        UiEvent::PluginInputPanelDone(event.clone()),
    );
    assert_eq!(
        callbacks(&world),
        [
            (3, "change".to_string(), json!(["bobby"])),
            (3, "done".to_string(), json!(["bobby", event]))
        ]
    );
    assert!(view.quick_panel.is_none() && editor.plugin_input_panel().is_none());

    // Closing the palette any other way (`hide_overlay`, another overlay) cancels the handler.
    let show = test_support::plugin_call(
        "window_show_input_panel",
        json!([1, "Name:", "", 4, false, input]),
    );
    world.plugins.then([show, done(), done()]);
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("ask"),
    );
    assert!(view.quick_panel.is_some());
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("hide_overlay"),
    );
    assert_eq!(
        callbacks(&world).last(),
        Some(&(4, "cancel".to_string(), json!([])))
    );
    assert!(
        view.quick_panel.is_none() && editor.plugin_input_panel().is_none(),
        "nothing left behind"
    );
}

#[test]
fn plugins_show_and_hide_the_minimap_side_bar_status_bar_tabs_and_menu() {
    use use_cases::gateways::PluginCommandKind::Window;
    let world = World::new().with_plugin_commands(&[("hide", Window)]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("toggle_minimap"),
    );
    assert!(!view.show_minimap);

    let ask = test_support::plugin_call(
        "window_is_ui_visible",
        json!(["minimap", { "__window__": 1 }]),
    );
    let show = test_support::plugin_call(
        "window_set_ui_visible",
        json!(["minimap", true, { "__window__": 1 }]),
    );
    let hide = test_support::plugin_call(
        "window_set_ui_visible",
        json!(["side_bar", false, { "__window__": 1 }]),
    );
    let hide_tabs = test_support::plugin_call(
        "window_set_ui_visible",
        json!(["tabs", false, { "__window__": 1 }]),
    );
    let hide_menu = test_support::plugin_call(
        "window_set_ui_visible",
        json!(["menu", false, { "__window__": 1 }]),
    );
    interface_adapters::controllers::command_controller::poll_plugins(&mut editor, &mut view);
    world
        .plugins
        .then([ask, show, hide, hide_tabs, hide_menu, done()]);
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("hide"),
    );
    assert_eq!(
        world.plugins.replies.borrow()[0],
        Ok(json!(false)),
        "the view's flag, as the last frame reported it"
    );
    interface_adapters::controllers::command_controller::poll_plugins(&mut editor, &mut view);
    assert!(view.show_minimap && !view.show_side_bar && view.show_status_bar);
    assert!(!view.show_tabs && !view.show_menu);
}

#[test]
fn backspace_goes_back_only_in_an_input_handler_s_panel() {
    use use_cases::gateways::PluginCommandKind::Window;
    let world = World::new().with_plugin_commands(&[("ask", Window)]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    let show =
        test_support::plugin_call("window_show_input_panel", json!([1, "Name:", "", 3, false]));
    world.plugins.then([show, done()]);
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("ask"),
    );
    assert_eq!(
        interface_adapters::presenters::quick_panel::present_input_panel(&editor, &mut view)
            .unwrap()
            .input,
        None
    );
    handle(&mut editor, &mut view, UiEvent::PluginPanelBack);
    assert!(view.input_panel.is_some(), "a plain show_input_panel stays");
    assert!(callbacks(&world).is_empty());

    let input = json!({ "breadcrumb": ["Rename"], "back": true });
    let show = test_support::plugin_call(
        "window_show_input_panel",
        json!([1, "Name:", "", 4, false, input]),
    );
    // The plain panel is cancelled when the next one opens; then the new one goes back.
    world.plugins.then([show, done(), done(), done()]);
    interface_adapters::controllers::command_controller::run(
        &mut editor,
        &mut view,
        &Command::new("ask"),
    );
    handle(&mut editor, &mut view, UiEvent::PluginPanelBack);
    assert_eq!(
        callbacks(&world).last(),
        Some(&(4, "back".to_string(), json!([])))
    );
    assert!(view.input_panel.is_none() && editor.plugin_input_panel().is_none());
}

#[test]
fn the_entries_of_an_output_panel_s_context_menu_run_on_the_panel() {
    use entities::menu::ContextMenuTarget;
    let world = World::new();
    let mut editor = editor_with_text(&world, "the file");
    let mut view = ViewState::default();
    editor.log("panel text\n");
    editor.show_console();
    let panel = editor.shown_output_panel().unwrap().document.id;
    let target = ContextMenuTarget::Text {
        document: panel,
        point: 2,
        modifier_keys: Vec::new(),
    };
    handle(&mut editor, &mut view, UiEvent::ContextMenu(Some(target)));
    for name in ["select_all", "copy"] {
        handle(
            &mut editor,
            &mut view,
            UiEvent::RunCommand(Command::new(name)),
        );
    }
    assert!(
        queued(&mut view).is_empty(),
        "they ran on the panel at once"
    );
    assert_eq!(world.clipboard.borrow().as_deref(), Ok("panel text\n"));
    assert_eq!(active_text(&editor), "the file", "the file is untouched");
    // Outside the panel's menu they are the active view's, as usual.
    handle(&mut editor, &mut view, UiEvent::ContextMenu(None));
    handle(
        &mut editor,
        &mut view,
        UiEvent::RunCommand(Command::new("copy")),
    );
    assert_eq!(queued(&mut view), vec![Command::new("copy")]);
}

#[test]
fn the_clipboard_entries_of_a_field_s_context_menu_go_to_the_field() {
    use entities::menu::ContextMenuTarget;
    use interface_adapters::view_state::WidgetEdit;
    let world = World::new();
    let mut editor = world.editor();
    let mut view = ViewState::default();
    *world.clipboard.borrow_mut() = Ok("pasted".into());
    let target = ContextMenuTarget::Widget {
        field: "find_input".into(),
    };
    handle(&mut editor, &mut view, UiEvent::ContextMenu(Some(target)));
    for name in ["copy", "paste", "select_all", "mine"] {
        handle(
            &mut editor,
            &mut view,
            UiEvent::RunCommand(Command::new(name)),
        );
    }
    let field = |edit| ViewRequest::FieldEdit {
        field: "find_input".into(),
        edit,
    };
    assert_eq!(
        view.take_requests(),
        [
            field(WidgetEdit::Copy),
            field(WidgetEdit::Paste("pasted".into())),
            field(WidgetEdit::SelectAll)
        ]
    );
    assert_eq!(
        queued(&mut view),
        vec![Command::new("mine")],
        "a package's entry runs"
    );
}

#[test]
fn clicks_in_the_side_bar_select_one_row_ctrl_adds_and_shift_selects_a_range() {
    let world = World::new();
    for file in ["/p/a.txt", "/p/b.txt", "/p/c.txt", "/p/sub/d.txt"] {
        world.disk.put(file, "x");
    }
    let mut editor = world.editor();
    editor.add_folder(PathBuf::from("/p"));
    let mut view = ViewState::default();
    view.expanded_folders.insert(PathBuf::from("/p"));
    let rows = interface_adapters::presenters::side_bar::visible_paths(&editor, &mut view);
    let at = |name: &str| rows.iter().position(|p| p.ends_with(name)).unwrap();
    let click = |editor: &mut Editor, view: &mut ViewState, name: &str, toggle, range| {
        let path = rows[at(name)].clone();
        handle(
            editor,
            view,
            UiEvent::SideBarSelect {
                path,
                toggle,
                range,
            },
        );
    };
    let names = |view: &ViewState| -> Vec<String> {
        view.side_bar_selection
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    };
    click(&mut editor, &mut view, "a.txt", false, false);
    assert_eq!(names(&view), ["a.txt"]);
    click(&mut editor, &mut view, "c.txt", true, false);
    assert_eq!(names(&view), ["a.txt", "c.txt"], "Ctrl adds");
    click(&mut editor, &mut view, "a.txt", true, false);
    assert_eq!(names(&view), ["c.txt"], "and takes away");
    click(&mut editor, &mut view, "a.txt", false, false);
    click(&mut editor, &mut view, "c.txt", false, true);
    let (from, to) = (at("a.txt").min(at("c.txt")), at("a.txt").max(at("c.txt")));
    assert_eq!(
        view.side_bar_selection,
        rows[from..=to],
        "Shift: the rows between"
    );
    let presented = interface_adapters::presenters::side_bar::present(&editor, &mut view);
    let selected = presented.folders.iter().filter(|row| row.selected).count();
    assert_eq!(selected, to - from + 1);
}

#[test]
fn the_console_s_field_runs_its_line_and_keeps_a_history() {
    let world = World::new().with_plugins(&[], &[]);
    let mut editor = world.editor();
    let mut view = ViewState::default();
    for line in ["1 + 1", "x = 3"] {
        handle(
            &mut editor,
            &mut view,
            UiEvent::ConsoleInputChanged(line.into()),
        );
        world.plugins.then([PluginMessage::Done { error: None }]);
        handle(&mut editor, &mut view, UiEvent::ConsoleInputEntered);
    }
    assert_eq!(*world.plugins.console_lines.borrow(), ["1 + 1", "x = 3"]);
    assert_eq!(view.console_input, "", "the field is emptied");
    assert!(view.console_focus_requested, "and keeps the focus");
    handle(&mut editor, &mut view, UiEvent::ConsoleHistory(true));
    assert_eq!(view.console_input, "x = 3");
    handle(&mut editor, &mut view, UiEvent::ConsoleHistory(true));
    assert_eq!(view.console_input, "1 + 1");
    handle(&mut editor, &mut view, UiEvent::ConsoleHistory(true));
    assert_eq!(view.console_input, "1 + 1", "the oldest stays");
    handle(&mut editor, &mut view, UiEvent::ConsoleHistory(false));
    assert_eq!(view.console_input, "x = 3");
    handle(&mut editor, &mut view, UiEvent::ConsoleHistory(false));
    assert_eq!(view.console_input, "", "past the newest: an empty line");
}

#[test]
fn an_image_s_menu_runs_its_entries_with_the_image_active() {
    let world = World::new()
        .with_file("/p/a.txt", "a")
        .with_file("/p/pic.png", "png");
    let mut editor = world.editor();
    let mut view = ViewState::default();
    open(&mut editor, "/p/pic.png");
    let image = editor.active_document().unwrap().id;
    open(&mut editor, "/p/a.txt");
    let target = entities::menu::ContextMenuTarget::Image { document: image };
    handle(&mut editor, &mut view, UiEvent::ContextMenu(Some(target)));
    handle(
        &mut editor,
        &mut view,
        UiEvent::RunCommand(Command::new("copy_path")),
    );
    assert_eq!(editor.active_document().unwrap().id, image);
    assert_eq!(queued(&mut view), [Command::new("copy_path")]);
}
