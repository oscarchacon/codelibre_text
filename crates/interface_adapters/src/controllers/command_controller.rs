//! Runs a Sublime Text command by name. Key bindings, menus and the command palette all end here,
//! so packages written for Sublime can call these commands with Sublime's arguments.
//!
//! To add a command: add an arm below that calls a use case, then expose it in
//! `assets/Default/` (keymap, menu, command palette). Names without an arm go to the Python plugins.

use entities::command::Command;
use entities::document::{DocumentId, LineEnding};
use entities::find::FindToggle;
use entities::layout::Layout;
use entities::tab_selection::TabSelectionCommand;
use entities::text_commands::{Case, LineOrder};
use use_cases::builds::BuildPlan;
use use_cases::completions::AutoCompleteOptions;
use use_cases::editing::{Expansion, TextCommand};
use use_cases::gateways::PluginCommandKind;
use use_cases::plugin_hooks::CommandTarget;
use use_cases::plugin_panels::PluginPanelRequest;
use use_cases::search::{CandidateTarget, SearchKind};
use use_cases::side_bar;
use use_cases::Editor;

use crate::view_state::{
    InputPanelState, QuickPanel, ViewRequest, ViewState, WidgetEdit, WidgetEditInProgress,
};

/// Every frame: answers what plugins ask outside a command (timers, threads) and tells their
/// listeners about edits; the commands they run come back here.
pub fn poll_plugins(editor: &mut Editor, view: &mut ViewState) {
    for (command, target) in view.take_finished_widget_edits() {
        editor.plugin_command_ran(&command, target);
    }
    editor.sync_window_chrome(view.layout());
    editor.sync_find_panel(view.find_panel_name());
    editor.poll_plugins(&mut |editor: &mut Editor, command: &Command| run(editor, view, command));
    // `window.set_minimap_visible(…)` and the like, from any plugin call since the last frame.
    view.apply_layout(&editor.take_window_chrome_requests());
    editor.sync_window_chrome(view.layout());
    editor.sync_find_panel(view.find_panel_name());
    let focused_panel = editor
        .shown_output_panel()
        .filter(|panel| editor.is_output_panel_focused(panel.document.id))
        .map(|panel| panel.document.id);
    if focused_panel != view.focused_output_panel {
        view.focused_output_panel = focused_panel;
        view.output_panel_focus_requested = focused_panel;
        if focused_panel.is_some() {
            view.focus_editor = false;
        }
    }
    // After the commands and edits of the frame, as Sublime's listener hears them.
    editor.poll_jump_history();
    show_plugin_panels(editor, view);
    // What plugins edited outside a command this frame is one undo step.
    editor.close_plugin_undo_steps();
}

/// Shows the quick / input panels plugins asked for. A plugin's quick panel replaces whatever
/// quick panel is open; its input panel replaces the find panel.
fn show_plugin_panels(editor: &mut Editor, view: &mut ViewState) {
    while let Some(request) = editor.take_plugin_panel_request() {
        // The panel takes the keyboard, even if answering the last one gave it back to the text.
        view.focus_editor = false;
        match request {
            PluginPanelRequest::QuickPanel => {
                let Some(selected) = editor.plugin_quick_panel().map(|p| p.selected) else {
                    continue;
                };
                if view
                    .quick_panel
                    .as_ref()
                    .is_some_and(|p| p.kind != SearchKind::PluginItems)
                {
                    cancel_quick_panel(editor, view);
                } else if palette_asks_text_input(editor, view) {
                    // The text handler's field goes; its handler hears `cancel` (the list stays).
                    editor.finish_plugin_input_panel(
                        false,
                        &mut |editor: &mut Editor, command: &Command| run(editor, view, command),
                    );
                }
                let mut panel = QuickPanel::new(SearchKind::PluginItems, String::new());
                panel.selected = selected;
                view.quick_panel = Some(panel);
                // Like Sublime, the plugin hears about the item selected at first.
                highlight_plugin_item(editor, view, selected);
            }
            PluginPanelRequest::InputPanel => {
                let Some(input) = editor.plugin_input_panel() else {
                    continue;
                };
                view.find_panel.visible = false;
                if input.input.is_some() {
                    // Text command-input handlers reuse the palette's existing query widget.
                    view.input_panel = None;
                    view.quick_panel = Some(QuickPanel::new(
                        SearchKind::PluginItems,
                        input.document.text.clone(),
                    ));
                } else {
                    view.input_panel = Some(InputPanelState {
                        focus_requested: true,
                    });
                }
                // An io panel types next to the output it belongs to; a one-shot one replaces it.
                if input.io.is_none() {
                    editor.hide_output_panel();
                }
            }
        }
    }
}

/// A text input handler asks in the palette's own field: the quick panel is open for a plugin and
/// the plugin's input panel belongs to an input handler (`show_plugin_panels`).
pub fn palette_asks_text_input(editor: &Editor, view: &ViewState) -> bool {
    view.quick_panel
        .as_ref()
        .is_some_and(|p| p.kind == SearchKind::PluginItems)
        && editor
            .plugin_input_panel()
            .is_some_and(|p| p.input.is_some())
}

/// `show_panel {"panel": "output.<name>"}`: the panel takes the place of the find and input panels.
fn show_output_panel(editor: &mut Editor, view: &mut ViewState, name: &str, toggle: bool) {
    if toggle && editor.shown_output_panel().is_some_and(|p| p.name == name) {
        editor.hide_output_panel();
        return;
    }
    if editor.show_output_panel(name) {
        view.find_panel.visible = false;
        finish_plugin_input(editor, view, false);
    } else {
        let panel = format!("output.{name}");
        editor.notify(editor.tr_args("Panel not supported: {name}", &[("name", &panel)]));
    }
}

/// `build {"select": true}`, or several builds for one file: choosing one runs `build` with it.
fn show_build_picker(editor: &mut Editor, view: &mut ViewState) {
    cancel_quick_panel(editor, view);
    editor.refresh_build_options();
    view.quick_panel = Some(QuickPanel::new(SearchKind::BuildSystems, String::new()));
}

/// An entry of a context menu opened on an output panel: it runs on the panel's view (see
/// `Editor::run_in_panel_view`). False when `document` is not a panel's.
pub fn run_in_panel_view(
    editor: &mut Editor,
    view: &mut ViewState,
    document: DocumentId,
    command: &Command,
) -> bool {
    editor.run_in_panel_view(
        document,
        command,
        &mut |editor: &mut Editor, command: &Command| run(editor, view, command),
    )
}

/// The answers to a plugin's panels go back to it; the commands its callbacks run come back here.
pub fn answer_plugin_quick_panel(editor: &mut Editor, view: &mut ViewState, item: Option<usize>) {
    editor.answer_plugin_quick_panel(item, &mut |editor: &mut Editor, command: &Command| {
        run(editor, view, command)
    });
    view.focus_editor = true;
    show_plugin_panels(editor, view);
}

pub fn answer_plugin_quick_panel_with_event(
    editor: &mut Editor,
    view: &mut ViewState,
    item: Option<usize>,
    event: serde_json::Value,
) {
    editor.answer_plugin_quick_panel_with_event(
        item,
        event,
        &mut |editor: &mut Editor, command: &Command| run(editor, view, command),
    );
    view.focus_editor = true;
    show_plugin_panels(editor, view);
}

/// A link clicked in a plugin's popup: its `on_navigate`.
pub fn navigate_plugin_popup(editor: &mut Editor, view: &mut ViewState, href: &str) {
    editor.navigate_plugin_popup(href, &mut |editor: &mut Editor, command: &Command| {
        run(editor, view, command)
    });
    show_plugin_panels(editor, view);
}

/// An item of a plugin's popup menu chosen, or the menu dismissed: its `on_select`.
pub fn choose_plugin_popup_menu(editor: &mut Editor, view: &mut ViewState, index: Option<usize>) {
    editor.choose_plugin_popup_menu(index, &mut |editor: &mut Editor, command: &Command| {
        run(editor, view, command)
    });
    show_plugin_panels(editor, view);
}

/// A link clicked in a plugin's phantom: its `on_navigate`.
pub fn navigate_plugin_phantom(
    editor: &mut Editor,
    view: &mut ViewState,
    phantom: u64,
    href: &str,
) {
    editor.navigate_plugin_phantom(
        phantom,
        href,
        &mut |editor: &mut Editor, command: &Command| run(editor, view, command),
    );
    show_plugin_panels(editor, view);
}

/// A link clicked in an annotation of a plugin's regions: its `on_navigate`.
pub fn navigate_plugin_annotation(
    editor: &mut Editor,
    view: &mut ViewState,
    document: DocumentId,
    key: &str,
    href: &str,
) {
    editor.navigate_plugin_annotation(
        document,
        key,
        href,
        &mut |editor: &mut Editor, command: &Command| run(editor, view, command),
    );
    show_plugin_panels(editor, view);
}

pub fn highlight_plugin_item(editor: &mut Editor, view: &mut ViewState, item: usize) {
    editor
        .highlight_plugin_quick_panel_item(item, &mut |editor: &mut Editor, command: &Command| {
            run(editor, view, command)
        });
}

pub fn change_plugin_input(editor: &mut Editor, view: &mut ViewState, text: &str) {
    editor.change_plugin_input_panel(text, &mut |editor: &mut Editor, command: &Command| {
        run(editor, view, command)
    });
}

/// Enter (`done`) or Esc in a plugin's input panel.
pub fn finish_plugin_input(editor: &mut Editor, view: &mut ViewState, done: bool) {
    finish_plugin_input_inner(editor, view, done, None);
}

pub fn finish_plugin_input_with_event(
    editor: &mut Editor,
    view: &mut ViewState,
    done: bool,
    event: serde_json::Value,
) {
    finish_plugin_input_inner(editor, view, done, Some(event));
}

fn finish_plugin_input_inner(
    editor: &mut Editor,
    view: &mut ViewState,
    done: bool,
    event: Option<serde_json::Value>,
) {
    // An io panel (`create_io_panel`) stays open after Enter, with the focus.
    let stays = done && editor.plugin_input_panel().is_some_and(|p| p.io.is_some());
    let palette_input = palette_asks_text_input(editor, view);
    if view.input_panel.take().is_none() && !palette_input {
        return;
    }
    if palette_input {
        view.quick_panel = None;
    }
    let run_command = &mut |editor: &mut Editor, command: &Command| run(editor, view, command);
    if let Some(event) = event {
        editor.finish_plugin_input_panel_with_event(done, event, run_command);
    } else {
        editor.finish_plugin_input_panel(done, run_command);
    }
    if stays {
        view.input_panel = Some(InputPanelState {
            focus_requested: true,
        });
    } else {
        view.focus_editor = true;
    }
    show_plugin_panels(editor, view);
}

/// Backspace in the empty field of a panel an input handler asks in: the panel closes (without
/// its cancel) and the plugin asks for the previous argument again, or opens the palette.
pub fn go_back_in_plugin_panel(editor: &mut Editor, view: &mut ViewState) {
    let can = |input: Option<&use_cases::plugin_panels::CommandInputPanel>| {
        input.is_some_and(|i| i.can_go_back)
    };
    let in_quick_panel = can(editor.plugin_quick_panel().and_then(|p| p.input.as_ref()))
        && view
            .quick_panel
            .as_ref()
            .is_some_and(|p| p.kind == SearchKind::PluginItems);
    let in_input_panel = can(editor.plugin_input_panel().and_then(|p| p.input.as_ref()))
        && view.input_panel.is_some();
    let in_palette_input = can(editor.plugin_input_panel().and_then(|p| p.input.as_ref()))
        && palette_asks_text_input(editor, view);
    if in_quick_panel || in_palette_input {
        view.quick_panel = None;
    } else if in_input_panel {
        view.input_panel = None;
    } else {
        return;
    }
    editor.go_back_in_plugin_panel(&mut |editor: &mut Editor, command: &Command| {
        run(editor, view, command)
    });
    show_plugin_panels(editor, view);
    if view.quick_panel.is_none() && view.input_panel.is_none() {
        view.focus_editor = true;
    }
}

/// A command chosen in the palette: a plugin command with an input handler first asks for its
/// arguments, in the plugin's panels, and then runs itself.
pub fn run_from_palette(editor: &mut Editor, view: &mut ViewState, command: Command) {
    if editor.start_plugin_command_input(&command) {
        show_plugin_panels(editor, view);
    } else {
        view.queue_command(command);
    }
}

/// Built-in commands that are window commands in Sublime (the others run on the active view), so
/// plugins hear about them in `on_window_command` instead of `on_text_command`.
const WINDOW_COMMANDS: &[&str] = &[
    "new_file",
    "prompt_open_file",
    "prompt_open_folder",
    "prompt_add_folder",
    "open_file",
    "open_dir",
    "save_all",
    "close",
    "close_file",
    "close_all",
    "close_window",
    "exit",
    "reopen_last_file",
    "open_recent_file",
    "open_recent_folder",
    "clear_recent_files",
    "close_folder_list",
    "prompt_open_project",
    "prompt_open_project_or_workspace",
    "open_project",
    "open_project_or_workspace",
    "close_project",
    "refresh_folder_list",
    "show_overlay",
    "hide_overlay",
    "select_color_scheme",
    "select_language",
    "show_panel",
    "hide_panel",
    "cancel_find",
    "add_directory",
    "clear_location",
    "add_where_snippet",
    "find_in_folder",
    "toggle_side_bar",
    "toggle_status_bar",
    "toggle_minimap",
    "toggle_tabs",
    "toggle_menu",
    "toggle_full_screen",
    "toggle_distraction_free",
    "increase_font_size",
    "decrease_font_size",
    "reset_font_size",
    "next_view",
    "prev_view",
    "next_view_in_stack",
    "prev_view_in_stack",
    "select_by_index",
    "select_last_tab",
    "unselect_others",
    "unselect_current",
    "unselect_to_left",
    "unselect_to_right",
    "select_to_left",
    "select_to_right",
    "focus_to_left",
    "focus_to_right",
    "focus_by_index",
    "primary_j_changed",
    "edit_settings",
    "reload_packages",
    "install_package_control",
    "show_load_errors",
    "show_about_window",
    "open_url",
    "report_issue",
    "open_error_log",
    "build",
    "exec",
    "cancel_build",
    "set_build_system",
    "next_result",
    "prev_result",
    "set_layout",
    "focus_group",
    "move_to_group",
    "focus_neighboring_group",
    "move_to_neighboring_group",
    "new_pane",
    "close_pane",
    "set_max_columns",
    "new_window",
    "clone_file",
    "close_by_index",
    "close_others_by_index",
    "close_to_right_by_index",
    "close_selected",
    "close_unselected",
    "close_unmodified",
    "close_unmodified_to_right_by_index",
    "close_deleted_files",
    "remove_folder",
    "open_containing_folder",
    "new_file_at",
    "new_folder",
    "rename_path",
    "delete_file",
    "delete_folder",
];

/// Built-in commands handled by [`run_editing_command`].
const EDITING_COMMANDS: &[&str] = &[
    "toggle_comment",
    "duplicate_line",
    "swap_line_up",
    "swap_line_down",
    "expand_selection",
    "indent",
    "unindent",
    "reindent",
    "join_lines",
    "upper_case",
    "lower_case",
    "title_case",
    "swap_case",
    "transpose",
    "expand_tabs",
    "unexpand_tabs",
    "trim_trailing_white_space",
    "sort_lines",
    "permute_lines",
    "run_macro_file",
    "insert",
    "insert_snippet",
    "goto_line",
    "move",
    "move_to",
    "left_delete",
    "right_delete",
    "delete_word",
];

/// Runs a command. Plugins listening to `on_text_command` / `on_window_command` may replace it
/// first, and hear `on_post_text_command` / `on_post_window_command` after it (for what the text
/// widget does, once it has done it: see [`poll_plugins`]).
pub fn run(editor: &mut Editor, view: &mut ViewState, command: &Command) {
    let command = match hook_target(editor, &command.name) {
        Some(target) => editor.plugin_rewrite_command(command, target),
        None => command.clone(),
    };
    run_rewritten(editor, view, command);
}

/// Runs a command the hooks already answered for: a listener's replacement, or what the text
/// widget is about to do on its own. It is not asked about again.
fn run_rewritten(editor: &mut Editor, view: &mut ViewState, command: Command) {
    let widget_edits = view.widget_edits_requested();
    editor.note_command(&command.name);
    // The command's edits are one undo step: what came before is closed, and so is it.
    editor.close_undo_steps();
    // The views it changes end their whole-word occurrences (Ctrl+D's), as Sublime records it.
    let occurrences = editor.occurrence_views(&command.name);
    run_command(editor, view, &command);
    editor.close_undo_steps();
    editor.end_changed_occurrences(occurrences);
    view.last_command = Some(command.name.clone());
    let Some(target) = hook_target(editor, &command.name) else {
        return;
    };
    if view.widget_edits_requested() > widget_edits {
        // Listeners must see the result: the widget does the edit in the next frame.
        view.widget_edits_in_progress.push(WidgetEditInProgress {
            command,
            target,
            applied_next_frame: true,
        });
    } else {
        editor.plugin_command_ran(&command, target);
    }
}

/// A caret key no binding took (Up / Down, Page Up / Down, with Shift…) while there are several
/// selections: the widget would move the primary one only and drop the others, so `move` /
/// `move_to` move them all. Whether it took the key.
pub fn moves_every_selection(editor: &Editor, view: &mut ViewState, command: &Command) -> bool {
    let several = editor
        .active_document()
        .is_some_and(|doc| !doc.extra_selections().is_empty());
    if !several || !matches!(command.name.as_str(), "move" | "move_to") {
        return false;
    }
    view.queue_command(command.clone());
    true
}

/// Asks `on_text_command` about what the text widget is about to do by itself — typing,
/// deleting or moving the caret — and takes the input when a listener exists. `command` is the
/// command the hooks hear; `replay` is the input the widget gets when nobody replaces it (so
/// undo, IME and the completion list still work). Returns whether the input was taken.
///
/// With several selections the widget only knows the primary one, so the use case does the whole
/// edit instead of replaying it.
pub fn hooked_widget_input(
    editor: &mut Editor,
    view: &mut ViewState,
    command: Command,
    replay: WidgetEdit,
) -> bool {
    if !editor.plugins_hear_text_commands() {
        return false;
    }
    let rewritten = editor.plugin_rewrite_command(&command, CommandTarget::View);
    let several = editor
        .active_document()
        .is_some_and(|doc| !doc.extra_selections().is_empty());
    if several {
        run_rewritten(editor, view, rewritten);
    } else if rewritten.name == "insert" && command.name == "insert" {
        // Typing, Enter or Tab: the widget types the listener's characters, if it changed them.
        // Unchanged, the key itself goes back, so auto-indent and tab expansion still apply.
        let characters = rewritten.str_arg("characters");
        let replay = if characters == command.str_arg("characters") {
            replay
        } else {
            WidgetEdit::Insert(characters.to_string())
        };
        editor.note_command(&rewritten.name);
        view.request(ViewRequest::WidgetEdit(replay));
        view.widget_edits_in_progress.push(WidgetEditInProgress {
            command: rewritten,
            target: CommandTarget::View,
            applied_next_frame: true,
        });
    } else if rewritten.same_as(&command) {
        // What the widget was going to do: give it back the same input, one frame later.
        editor.note_command(&command.name);
        view.request(ViewRequest::WidgetEdit(replay));
        view.widget_edits_in_progress.push(WidgetEditInProgress {
            command,
            target: CommandTarget::View,
            applied_next_frame: true,
        });
    } else {
        run_rewritten(editor, view, rewritten);
    }
    true
}

/// Which hooks hear about a command: plugin commands by their kind (application commands have
/// none), built-in ones by [`WINDOW_COMMANDS`].
fn hook_target(editor: &Editor, name: &str) -> Option<CommandTarget> {
    match editor.plugin_command_kind(name) {
        Some(PluginCommandKind::Text) => Some(CommandTarget::View),
        Some(PluginCommandKind::Window) => Some(CommandTarget::Window),
        Some(PluginCommandKind::Application) => None,
        None if WINDOW_COMMANDS.contains(&name) => Some(CommandTarget::Window),
        None => Some(CommandTarget::View),
    }
}

fn run_command(editor: &mut Editor, view: &mut ViewState, command: &Command) {
    match command.name.as_str() {
        // ----- files ---------------------------------------------------------------------------
        "new_file" => editor.new_file(),
        "prompt_open_file" => editor.prompt_open_files(Some(command.str_arg("initial_directory"))),
        "prompt_open_folder" | "prompt_add_folder" => {
            if let Some(folder) =
                editor.prompt_add_folder(Some(command.str_arg("initial_directory")))
            {
                view.expanded_folders.insert(folder);
                view.show_side_bar = true;
            }
        }
        "open_file" => editor.open_package_file(
            command.str_arg("file"),
            command.bool_arg("encoded_position", false),
        ),
        "open_dir" => editor.open_package_folder(command.str_arg("dir"), command.str_arg("file")),
        "close_by_index"
        | "close_others_by_index"
        | "close_to_right_by_index"
        | "close_selected"
        | "close_unselected"
        | "close_unmodified"
        | "close_unmodified_to_right_by_index"
        | "close_deleted_files" => editor.close_by_index(command),
        "remove_folder" => editor.remove_folders(command),
        "copy_path" => editor.copy_file_path(),
        "force_reopen_as" if command.str_arg("type") == "text" => editor.reopen_as_text(),
        "reveal_in_side_bar" => reveal_in_side_bar(editor, view),
        "open_containing_folder" => editor.open_containing_folder(command),
        // Sublime's side bar commands, unless a plugin (SideBarEnhancements, FileManager) defines them.
        name if side_bar::SIDE_BAR_COMMANDS.contains(&name)
            && editor.plugin_command_kind(name).is_some() =>
        {
            editor.run_plugin_command(command, &mut |editor: &mut Editor, command: &Command| {
                run(editor, view, command)
            });
        }
        "new_file_at" => editor.new_file_at(command),
        "new_folder" => editor
            .new_folder(command, &mut |editor: &mut Editor, command: &Command| {
                run(editor, view, command)
            }),
        "rename_path" => editor
            .rename_path(command, &mut |editor: &mut Editor, command: &Command| {
                run(editor, view, command)
            }),
        "delete_file" => editor.delete_file(command),
        "delete_folder" => editor.delete_folder(command),
        "find_in_folder" => {
            editor.find_in_folder(command);
            let show = Command::with_args(
                "show_panel",
                serde_json::json!({ "panel": "find_in_files" }),
            );
            run(editor, view, &show);
        }
        "save" => {
            editor.save_with_encoding(command.str_arg("encoding"));
        }
        "prompt_save_as" => {
            editor.save_active(true);
        }
        "save_all" => editor.save_all(),
        "revert" => editor.revert_active_document(),
        "reopen" => editor.reopen_with_encoding(command.str_arg("encoding")),
        "close" | "close_file" => editor.close_active_document(),
        "close_all" => editor.close_all_documents(),
        "close_window" => view.request(ViewRequest::CloseWindow),
        "exit" => view.request(ViewRequest::Exit),
        "new_window" => {
            editor.new_window();
        }
        "clone_file" if command.bool_arg("add_to_selection", false) => {
            // The tab menu's Split View: the tab clicked (`group` / `index`), else the active one.
            let group = command.usize_arg("group", editor.active_group());
            if let Some(&at) = editor
                .group_indexes(group)
                .get(command.usize_arg("index", usize::MAX))
            {
                editor.activate(at);
            }
            editor.clone_into_selection();
            view.focus_editor = true;
        }
        "clone_file" => {
            editor.clone_active_document();
        }
        "reopen_last_file" => editor.reopen_closed_file(),
        "open_recent_file" => editor.open_recent_file(command.usize_arg("index", 0)),
        "open_recent_folder" => editor.open_recent_folder(command.usize_arg("index", 0)),
        "clear_recent_files" => editor.clear_recent_files(),
        "close_folder_list" => editor.close_all_folders(),
        "prompt_open_project" | "prompt_open_project_or_workspace" => editor.prompt_open_project(),
        "open_project" | "open_project_or_workspace" => {
            editor.open_project(std::path::Path::new(&command.str_arg("file")));
        }
        "close_project" => editor.close_project(),
        "refresh_folder_list" => {
            view.forget_folder_listings();
            editor.refresh_file_index();
        }

        // ----- quick panel and panels ----------------------------------------------------------
        "show_overlay" => {
            let kind = match command.str_arg("overlay") {
                "command_palette" => SearchKind::Commands,
                "goto" => SearchKind::Goto,
                other => {
                    editor.notify(
                        editor.tr_args("Overlay not supported: {name}", &[("name", &other)]),
                    );
                    return;
                }
            };
            cancel_quick_panel(editor, view);
            if kind == SearchKind::Commands {
                editor.refresh_plugin_command_states();
                // `{"overlay": "command_palette", "command": "foo", "args": {…}}` goes straight to `foo`.
                let chosen = command.str_arg("command");
                if !chosen.is_empty() {
                    let args = command
                        .args
                        .get("args")
                        .cloned()
                        .unwrap_or(serde_json::Value::Null);
                    run_from_palette(editor, view, Command::with_args(chosen, args));
                    return;
                }
            }
            view.quick_panel = Some(QuickPanel::new(kind, command.str_arg("text").to_string()));
        }
        "hide_overlay" => close_quick_panel(editor, view),
        "select_color_scheme" => {
            cancel_quick_panel(editor, view);
            let current = editor.color_scheme_name();
            let mut panel = QuickPanel::new(SearchKind::ColorSchemes, String::new());
            panel.results = editor.search(SearchKind::ColorSchemes, "");
            panel.results_query = Some(String::new());
            panel.selected = panel
                .results
                .iter()
                .position(|c| c.caption == current)
                .unwrap_or(0);
            panel.color_scheme_before = Some(current);
            view.quick_panel = Some(panel);
        }
        "select_language" => {
            cancel_quick_panel(editor, view);
            let current = editor.language_setting();
            let mut panel = QuickPanel::new(SearchKind::Languages, String::new());
            panel.results = editor.search(SearchKind::Languages, "");
            panel.results_query = Some(String::new());
            panel.selected = panel
                .results
                .iter()
                .position(
                    |c| matches!(&c.target, CandidateTarget::Language(code) if *code == current),
                )
                .unwrap_or(0);
            view.quick_panel = Some(panel);
        }
        "show_panel" => {
            let toggle = command.bool_arg("toggle", false);
            if let Some(name) = command.str_arg("panel").strip_prefix("output.") {
                show_output_panel(editor, view, name, toggle);
                return;
            }
            let panel = command.str_arg("panel");
            match panel {
                "find" | "incremental_find" | "find_in_files" | "replace"
                    if toggle
                        && view.find_panel.visible
                        && view.find_panel.replace_mode == (panel == "replace")
                        && view.find_panel.in_files == (panel == "find_in_files") =>
                {
                    view.find_panel.visible = false;
                }
                "find" | "incremental_find" | "find_in_files" | "replace" => {
                    finish_plugin_input(editor, view, false);
                    editor.hide_output_panel();
                    view.find_panel.visible = true;
                    view.find_panel.replace_mode = panel == "replace";
                    view.find_panel.in_files = panel == "find_in_files";
                    view.find_panel.focus_requested = true;
                    editor.use_selection_for_find_panel(panel == "find_in_files");
                    apply_find_panel_args(editor, command);
                }
                "console" if toggle => {
                    editor.toggle_console();
                    view.console_focus_requested = true;
                }
                "console" => {
                    editor.show_console();
                    view.console_focus_requested = true;
                }
                other => editor
                    .notify(editor.tr_args("Panel not supported: {name}", &[("name", &other)])),
            }
            editor.sync_find_panel(view.find_panel_name());
        }
        "hide_panel" => {
            view.find_panel.visible = false;
            finish_plugin_input(editor, view, false);
            editor.hide_output_panel();
            view.focus_editor = true;
            editor.sync_find_panel(None);
        }

        // ----- builds --------------------------------------------------------------------------
        "build" if command.bool_arg("select", false) => show_build_picker(editor, view),
        "build" => match editor.plan_build(command.str_arg("file"), command.str_arg("variant")) {
            BuildPlan::Run(target) => run(editor, view, &target),
            BuildPlan::Choose => show_build_picker(editor, view),
            BuildPlan::Nothing => {}
        },
        // A plugin's own `exec` replaces this one, as it does in Sublime.
        "exec" if editor.plugin_command_kind("exec").is_none() => {
            if editor.exec(&command.args) {
                show_output_panel(editor, view, "exec", false);
            }
        }
        "cancel_build" => {
            let cancel = editor.cancel_build_command();
            run(editor, view, &cancel);
        }
        "set_build_system" => {
            editor.set_build_system(command.str_arg("file"), command.str_arg("variant"))
        }
        "next_result" | "prev_result" => {
            if editor.next_result(command.name == "next_result") {
                view.find_panel.visible = false;
                finish_plugin_input(editor, view, false);
            }
        }

        // ----- find ----------------------------------------------------------------------------
        "find_next" | "find_prev" => find_next(editor, view, command.name == "find_next"),
        "find_under" | "find_under_prev" => {
            editor.use_selection_as_query();
            find_next(editor, view, command.name == "find_under");
        }
        "replace_next" => editor.replace_next(),
        "replace_all" if find_in_files_panel(view) => find_in_files(editor, view, true),
        "replace_all" => editor.replace_all(),
        "find_all" if find_in_files_panel(view) => find_in_files(editor, view, false),
        "find_all" => {
            editor.select_find_matches();
            let close = command.bool_arg("close_panel", false)
                || editor
                    .global_settings()
                    .bool("close_find_after_find_all", true);
            if close && view.find_panel.visible {
                view.find_panel.visible = false;
                view.focus_editor = true;
            }
        }
        "cancel_find" => editor.cancel_find_in_files(),
        "add_directory" => editor.prompt_add_where_folder(),
        "clear_location" => editor.clear_where(),
        "add_where_snippet" => editor.add_where_snippet(command.str_arg("snippet")),

        // ----- auto-complete -------------------------------------------------------------------
        "auto_complete" => editor.show_auto_complete(AutoCompleteOptions {
            api_only: command.bool_arg("api_completions_only", false),
            snippets_only: command.bool_arg("snippets_only", false),
            commit_single: command.bool_arg("commit_single", false),
        }),
        "hide_auto_complete" => editor.hide_auto_complete(),
        "commit_completion" => editor.commit_completion(None),
        "insert_best_completion" => {
            if !editor.insert_best_completion(command.bool_arg("exact", false)) {
                match command.str_arg("default") {
                    "\t" => insert_tab(editor),
                    "" => {}
                    other => editor.run_text_command(TextCommand::Insert(other.to_string())),
                }
            }
        }

        // ----- view ----------------------------------------------------------------------------
        "toggle_side_bar" => view.show_side_bar = !view.show_side_bar,
        "toggle_status_bar" => view.show_status_bar = !view.show_status_bar,
        "toggle_minimap" => view.show_minimap = !view.show_minimap,
        "toggle_tabs" => view.show_tabs = !view.show_tabs,
        "toggle_menu" => view.show_menu = !view.show_menu,
        "toggle_full_screen" | "toggle_distraction_free" => {
            view.fullscreen = !view.fullscreen;
            view.request(ViewRequest::SetFullscreen(view.fullscreen));
        }
        "next_view" => editor.cycle_documents(true),
        "prev_view" => editor.cycle_documents(false),
        "next_view_in_stack" => editor.cycle_recent_documents(true),
        "prev_view_in_stack" => editor.cycle_recent_documents(false),
        "select_by_index" => editor.activate_in_group(command.usize_arg("index", 0)),
        "select_last_tab" => editor.activate_last_in_group(),
        name if TabSelectionCommand::from_name(name, 0).is_some() => {
            if let Some(tabs) = TabSelectionCommand::from_name(name, command.usize_arg("index", 0))
            {
                editor.run_tab_selection_command(tabs);
                view.focus_editor = true;
            }
        }
        "primary_j_changed" => editor.explain_primary_j_changed(),

        // ----- groups --------------------------------------------------------------------------
        "set_layout" => match Layout::from_json(&command.args) {
            Some(layout) => {
                editor.set_layout(layout);
                view.focus_editor = true;
            }
            None => {
                let message = editor
                    .tr("set_layout needs cols, rows and cells")
                    .to_string();
                editor.notify(message);
            }
        },
        "focus_group" => {
            editor.focus_group(command.usize_arg("group", 0));
            view.focus_editor = true;
        }
        "move_to_group" => {
            editor.move_active_to_group(command.usize_arg("group", 0));
            view.focus_editor = true;
        }
        "focus_neighboring_group" => {
            editor.focus_neighboring_group(command.bool_arg("forward", true));
            view.focus_editor = true;
        }
        "move_to_neighboring_group" => {
            editor.move_active_to_neighboring_group(command.bool_arg("forward", true));
            view.focus_editor = true;
        }
        "new_pane" => {
            editor.new_pane(command.bool_arg("move", true));
            view.focus_editor = true;
        }
        "close_pane" => {
            let group = command
                .args
                .get("group")
                .and_then(serde_json::Value::as_i64)
                .filter(|g| *g >= 0)
                .map(|g| g as usize);
            editor.close_pane(group);
            view.focus_editor = true;
        }
        "set_max_columns" => editor.set_max_columns(command.usize_arg("columns", 4)),
        // ----- done by the text widget itself --------------------------------------------------
        // A one-line field (find, replace, the input panel) undoes its own typing; the text, its
        // history (`Editor::undo`).
        name if UNDO_COMMANDS.contains(&name) && view.field_has_focus => {
            let undo = matches!(name, "undo" | "soft_undo");
            view.request(ViewRequest::WidgetEdit(if undo {
                WidgetEdit::Undo
            } else {
                WidgetEdit::Redo
            }))
        }
        name if UNDO_COMMANDS.contains(&name) => run_undo_command(editor, command),
        "select_all" => view.request(ViewRequest::WidgetEdit(WidgetEdit::SelectAll)),
        // With nothing selected, copy and cut take the whole line (`copy_with_empty_selection`).
        "copy" | "cut" if editor.copies_whole_line() => {
            editor.copy_whole_line(command.name == "cut")
        }
        // The widget knows only the primary selection: with several, the use cases copy them all.
        "copy" | "cut" if has_several_selections(editor) && !view.field_has_focus => {
            editor.copy_selections(command.name == "cut")
        }
        "copy" => {
            editor.remember_copied_selections();
            view.request(ViewRequest::WidgetEdit(WidgetEdit::Copy));
        }
        "cut" => {
            editor.remember_copied_selections();
            view.request(ViewRequest::WidgetEdit(WidgetEdit::Cut));
        }
        // With an index (the entry chosen in its panel): pastes that entry; without, lists them.
        "paste_from_history" => match command
            .args
            .get("index")
            .and_then(serde_json::Value::as_u64)
        {
            Some(index) => match editor.take_clipboard_history_entry(index as usize) {
                Some(text) if has_several_selections(editor) && !view.field_has_focus => {
                    editor.paste_text_at_selections(&text)
                }
                Some(text) => view.request(ViewRequest::WidgetEdit(WidgetEdit::Paste(text))),
                None => {}
            },
            None if editor.clipboard_history().is_empty() => {}
            None => {
                cancel_quick_panel(editor, view);
                view.quick_panel =
                    Some(QuickPanel::new(SearchKind::ClipboardHistory, String::new()));
            }
        },
        "paste" | "paste_and_indent" if editor.pastes_whole_line() => editor.paste_whole_line(),
        "paste" | "paste_and_indent" if has_several_selections(editor) && !view.field_has_focus => {
            editor.paste_at_selections()
        }
        "paste" | "paste_and_indent" => {
            if let Some(text) = editor.clipboard_text() {
                view.request(ViewRequest::WidgetEdit(WidgetEdit::Paste(text)));
            }
        }

        // ----- preferences and help ------------------------------------------------------------
        "edit_settings" => {
            editor.edit_settings(command.str_arg("base_file"), command.str_arg("default"))
        }
        "reload_packages" => editor.reload_packages(),
        "install_package_control" => editor.install_package_control(),
        "show_load_errors" => view.show_load_errors = true,
        "show_about_window" => view.show_about = true,
        "open_url" => editor.open_url(command.str_arg("url")),
        "report_issue" => editor.report_issue(),
        "open_error_log" => editor.open_error_log(),

        // ----- Python plugins: they can run other commands, which come back here ---------------
        name if EDITING_COMMANDS.contains(&name) => run_editing_command(editor, command),
        name if EDITOR_COMMANDS.contains(&name) => run_editor_command(editor, command),
        other => {
            if !editor.run_plugin_command(command, &mut |editor: &mut Editor, command: &Command| {
                run(editor, view, command)
            }) {
                editor.notify(editor.tr_args("Command not available: {name}", &[("name", &other)]));
            }
        }
    }

    show_plugin_panels(editor, view);
    // Whatever the command did, typing continues in the text unless a panel took the focus
    // (the find toggles leave it where it was: Alt+C in the find field goes on typing there).
    let output_has_focus = editor
        .shown_output_panel()
        .is_some_and(|panel| editor.is_output_panel_focused(panel.document.id));
    if view.quick_panel.is_none()
        && !FIND_TOGGLES.contains(&command.name.as_str())
        && !view.find_panel.focus_requested
        && view.input_panel.is_none()
        && !output_has_focus
    {
        view.focus_editor = true;
    }
}

/// Commands that only need the text, so they can also run in the middle of a use case.
fn run_editing_command(editor: &mut Editor, command: &Command) {
    match command.name.as_str() {
        "toggle_comment" => editor.run_text_command(TextCommand::ToggleComment {
            block: command.bool_arg("block", false),
        }),
        "duplicate_line" => editor.run_text_command(TextCommand::DuplicateLine),
        "swap_line_up" => editor.run_text_command(TextCommand::SwapLine { up: true }),
        "swap_line_down" => editor.run_text_command(TextCommand::SwapLine { up: false }),
        "expand_selection" => match command.str_arg("to") {
            "line" => editor.run_text_command(TextCommand::ExpandSelectionToLine),
            "word" => editor.run_text_command(TextCommand::SelectWord),
            "line_prev" => {
                editor.run_text_command(TextCommand::ExpandSelection(Expansion::LineUpward))
            }
            "line_without_eol" | "line_strict" => {
                editor.run_text_command(TextCommand::ExpandSelection(Expansion::LineContent))
            }
            "brackets" => {
                editor.run_text_command(TextCommand::ExpandSelection(Expansion::Brackets))
            }
            "indentation" => {
                editor.run_text_command(TextCommand::ExpandSelection(Expansion::Indentation))
            }
            "smart" => editor.run_text_command(TextCommand::ExpandSelection(Expansion::Smart)),
            other => editor.notify(editor.tr_args(
                "expand_selection to {target} is not supported",
                &[("target", &other)],
            )),
        },
        "indent" => editor.run_text_command(TextCommand::Indent),
        "unindent" => editor.run_text_command(TextCommand::Unindent),
        "reindent" => editor.reindent(
            command.bool_arg("single_line", true),
            command.bool_arg("force_indent", true),
        ),
        "join_lines" => editor.run_text_command(TextCommand::JoinLines),
        "upper_case" => editor.run_text_command(TextCommand::ChangeCase(Case::Upper)),
        "lower_case" => editor.run_text_command(TextCommand::ChangeCase(Case::Lower)),
        "title_case" => editor.run_text_command(TextCommand::ChangeCase(Case::Title)),
        "swap_case" => editor.run_text_command(TextCommand::ChangeCase(Case::Swap)),
        "transpose" => editor.run_text_command(TextCommand::Transpose),
        "expand_tabs" | "unexpand_tabs" => {
            let to_spaces = command.name == "expand_tabs";
            editor.run_text_command(TextCommand::ConvertIndentation { to_spaces });
            // The menu's and the palette's: the view indents that way from then on.
            if command.bool_arg("set_translate_tabs", false) {
                editor.set_view_setting("translate_tabs_to_spaces", to_spaces.into());
            }
        }
        "trim_trailing_white_space" => {
            editor.run_text_command(TextCommand::TrimTrailingWhitespace {
                only_modified: command.bool_arg("only_modified", false),
                trim_on_caret: command.bool_arg("trim_on_caret", true),
            })
        }
        "sort_lines" => editor.run_text_command(TextCommand::ReorderLines(LineOrder::Sort {
            case_sensitive: command.bool_arg("case_sensitive", false),
        })),
        "permute_lines" => match command.str_arg("operation") {
            "reverse" => editor.run_text_command(TextCommand::ReorderLines(LineOrder::Reverse)),
            "unique" => editor.run_text_command(TextCommand::ReorderLines(LineOrder::Unique)),
            _ => editor.notify("permute_lines: only reverse and unique are supported"),
        },
        "run_macro_file" => run_macro(editor, command.str_arg("file")),
        "insert" => editor.run_text_command(TextCommand::Insert(
            command.str_arg("characters").to_string(),
        )),
        "insert_snippet" => editor.run_text_command(TextCommand::InsertSnippet(
            command.str_arg("contents").to_string(),
        )),
        "goto_line" => editor.go_to_line(command.usize_arg("line", 1).saturating_sub(1)),
        "move" | "move_to" | "left_delete" | "right_delete" | "delete_word" => {
            editor.run_view_command_on_active(command)
        }
        other => unreachable!("{other} is not in EDITING_COMMANDS"),
    }
}

/// The find panel's option toggles: they keep the focus where it is.
const FIND_TOGGLES: &[&str] = &[
    "toggle_regex",
    "toggle_case_sensitive",
    "toggle_whole_word",
    "toggle_preserve_case",
    "toggle_wrap",
    "toggle_in_selection",
    "toggle_highlight",
];

/// Built-in commands handled by [`run_editor_command`]: they change selections, the find string or
/// settings and need no view state, so they too run at once inside an event.
const EDITOR_COMMANDS: &[&str] = &[
    "slurp_find_string",
    "slurp_replace_string",
    "toggle_regex",
    "toggle_case_sensitive",
    "toggle_whole_word",
    "toggle_preserve_case",
    "toggle_wrap",
    "toggle_in_selection",
    "toggle_highlight",
    "find_under_expand",
    "find_under_expand_skip",
    "find_all_under",
    "select_lines",
    "split_selection_into_lines",
    "single_selection",
    "fold",
    "unfold",
    "unfold_all",
    "fold_by_level",
    "fold_tag_attributes",
    "fold_all",
    "increase_font_size",
    "decrease_font_size",
    "reset_font_size",
    "toggle_setting",
    "set_setting",
    "set_file_type",
    "set_line_ending",
    "set_encoding",
    "detect_indentation",
    "next_field",
    "prev_field",
    "clear_fields",
    "replace_completion_with_next_completion",
    "jump_back",
    "jump_forward",
    "add_jump_record",
];

fn run_editor_command(editor: &mut Editor, command: &Command) {
    match command.name.as_str() {
        "slurp_find_string" => editor.slurp_find_string(),
        "slurp_replace_string" => editor.slurp_replace_string(),
        "toggle_regex" => editor.toggle_find_option(FindToggle::Regex),
        "toggle_case_sensitive" => editor.toggle_find_option(FindToggle::CaseSensitive),
        "toggle_whole_word" => editor.toggle_find_option(FindToggle::WholeWord),
        "toggle_preserve_case" => editor.toggle_find_option(FindToggle::PreserveCase),
        "toggle_wrap" => editor.toggle_find_option(FindToggle::Wrap),
        "toggle_in_selection" => editor.toggle_find_option(FindToggle::InSelection),
        "toggle_highlight" => editor.toggle_find_option(FindToggle::HighlightMatches),
        "find_under_expand" => editor.select_word_or_next_occurrence(),
        "find_under_expand_skip" => editor.skip_to_next_occurrence(),
        "find_all_under" => editor.select_all_occurrences(),
        "select_lines" => editor.add_carets_on_next_line(command.bool_arg("forward", true)),
        "split_selection_into_lines" => editor.split_selection_into_lines(),
        "single_selection" => editor.single_selection(),
        "fold" => editor.fold_selections(),
        "unfold" => editor.unfold_selections(),
        "unfold_all" => editor.unfold_all(),
        "fold_by_level" => editor.fold_by_level(command.usize_arg("level", 1)),
        "fold_all" => editor.fold_by_level(1),
        "fold_tag_attributes" => editor.fold_tag_attributes(),
        "increase_font_size" => editor.change_font_size(1.0),
        "decrease_font_size" => editor.change_font_size(-1.0),
        "reset_font_size" => editor.reset_font_size(),
        "toggle_setting" => editor.toggle_view_setting(command.str_arg("setting")),
        "set_setting" => {
            let value = command.args.get("value").cloned().unwrap_or_default();
            editor.set_view_setting(command.str_arg("setting"), value);
        }
        "set_file_type" => editor.set_syntax(command.str_arg("syntax")),
        "next_field" => editor.move_to_snippet_field(true),
        "prev_field" => editor.move_to_snippet_field(false),
        "clear_fields" => editor.clear_snippet_fields(),
        "replace_completion_with_next_completion" => editor.replace_completion_with_next(),
        "jump_back" => editor.jump_back(),
        "jump_forward" => editor.jump_forward(),
        "add_jump_record" => {
            if let Err(e) = editor.add_jump_record(command.args.get("selection")) {
                editor.log(&format!("add_jump_record: {e}\n"));
            }
        }
        "set_encoding" => editor.set_encoding(command.str_arg("encoding")),
        "detect_indentation" => editor.detect_indentation(command.bool_arg("show_message", true)),
        "set_line_ending" => {
            let system = if cfg!(windows) {
                LineEnding::Windows
            } else {
                LineEnding::Unix
            };
            editor.set_line_ending(LineEnding::from_setting(
                Some(command.str_arg("type")),
                system,
            ));
        }
        other => unreachable!("{other} is not in EDITOR_COMMANDS"),
    }
}

/// Built-in commands that, in an event, run through the use cases instead of the frame's usual
/// path (the text widget or [`run_command`]): saving, closing, select all and the clipboard
/// ([`run_document_command`]). A formatter that saves in `on_modified`, or a plugin that copies
/// and pastes in `on_post_save`, sees their result at once. The use cases that fire events look
/// the views up again afterwards, so closing one meanwhile is safe. Undo / redo stay the
/// widget's (its history) and wait for the next frame, as do panels and builds (view state).
const DOCUMENT_COMMANDS: &[&str] = &[
    "save",
    "prompt_save_as",
    "save_all",
    "revert",
    "close",
    "close_file",
    "select_all",
    "copy",
    "cut",
    "paste",
    "paste_and_indent",
];

/// [`DOCUMENT_COMMANDS`], during an event, on the active view (the one that asked).
fn run_document_command(editor: &mut Editor, command: &Command) {
    match command.name.as_str() {
        "save" => {
            editor.save_with_encoding(command.str_arg("encoding"));
        }
        "prompt_save_as" => {
            editor.save_active(true);
        }
        "save_all" => editor.save_all(),
        "revert" => editor.revert_active_document(),
        "close" | "close_file" => editor.close_active_document(),
        "select_all" => editor.run_view_command_on_active(command),
        "copy" | "cut" if editor.copies_whole_line() => {
            editor.copy_whole_line(command.name == "cut")
        }
        "copy" | "cut" => editor.copy_selections(command.name == "cut"),
        "paste" | "paste_and_indent" if editor.pastes_whole_line() => editor.paste_whole_line(),
        "paste" | "paste_and_indent" => editor.paste_at_selections(),
        other => unreachable!("{other} is not in DOCUMENT_COMMANDS"),
    }
}

/// Whether a built-in command can run in the middle of a use case (it needs no view state).
fn runs_during_event(name: &str) -> bool {
    EDITING_COMMANDS.contains(&name)
        || UNDO_COMMANDS.contains(&name)
        || EDITOR_COMMANDS.contains(&name)
        || DOCUMENT_COMMANDS.contains(&name)
}

/// Runs a built-in command a listener asked for during an event, at once when it needs no view
/// state: a formatter's command in `on_pre_save` must reach the file being saved. The panels
/// (find, output, the console, the input panel they replace), `exec` and `build` do their
/// editor's part at once ([`panel_part_during_event`]). The others answer false and wait for the
/// next frame, which runs them on the view that asked.
pub fn run_during_event(editor: &mut Editor, command: &Command) -> bool {
    let at_once = |name: &str| runs_during_event(name) || PANEL_COMMANDS.contains(&name);
    if !at_once(&command.name) {
        return false;
    }
    let target = hook_target(editor, &command.name).unwrap_or(CommandTarget::View);
    let rewritten = editor.plugin_rewrite_command(command, target);
    if !at_once(&rewritten.name) {
        editor.queue_plugin_command(rewritten);
        return true;
    }
    if PANEL_COMMANDS.contains(&rewritten.name.as_str()) {
        if !panel_part_during_event(editor, &rewritten) {
            editor.queue_plugin_command(rewritten);
        }
        return true;
    }
    editor.close_undo_steps();
    if EDITING_COMMANDS.contains(&rewritten.name.as_str()) {
        run_editing_command(editor, &rewritten);
    } else if UNDO_COMMANDS.contains(&rewritten.name.as_str()) {
        run_undo_command(editor, &rewritten);
    } else if DOCUMENT_COMMANDS.contains(&rewritten.name.as_str()) {
        run_document_command(editor, &rewritten);
    } else {
        run_editor_command(editor, &rewritten);
    }
    editor.close_undo_steps();
    editor.plugin_command_ran(
        &rewritten,
        hook_target(editor, &rewritten.name).unwrap_or(CommandTarget::View),
    );
    true
}

/// Undo and redo, on the documents' own history: at once, also during an event.
const UNDO_COMMANDS: &[&str] = &["undo", "soft_undo", "redo", "redo_or_repeat", "soft_redo"];

fn run_undo_command(editor: &mut Editor, command: &Command) {
    match command.name.as_str() {
        "undo" | "soft_undo" => editor.undo(),
        _ => editor.redo(),
    };
}

/// The panel and build commands whose part in the editor runs during an event.
const PANEL_COMMANDS: &[&str] = &["show_panel", "hide_panel", "exec", "build"];

/// The find panels `show_panel` opens, and the name `window.active_panel()` gives each.
fn find_panel_name(panel: &str) -> Option<&'static str> {
    match panel {
        "find" | "incremental_find" => Some("find"),
        "replace" => Some("replace"),
        "find_in_files" => Some("find_in_files"),
        _ => None,
    }
}

/// The editor's part of a panel command run during an event, at once: a plugin that shows
/// `output.exec` or the find panel in `on_post_save`, or hides them, and then asks
/// `window.active_panel()` or writes to the panel finds it done; the input panel they replace is
/// gone (its `on_cancel` runs next frame). The view's part (which panel it draws, the focus)
/// follows next frame as the same command, which shows again what is already shown. `build`
/// runs its target the same way (`exec` at once); its picker (a quick panel, the view's) waits.
/// False when it must all wait (an unknown panel, a plugin's own `exec`, the build picker).
fn panel_part_during_event(editor: &mut Editor, command: &Command) -> bool {
    match command.name.as_str() {
        "show_panel" => {
            let panel = command.str_arg("panel");
            let toggle = command.bool_arg("toggle", false);
            if let Some(name) = find_panel_name(panel) {
                if toggle && editor.find_panel_shown() == Some(name) {
                    editor.show_find_panel_ahead(None);
                } else {
                    editor.cancel_plugin_input_panel_later();
                    editor.hide_output_panel();
                    editor.show_find_panel_ahead(Some(name));
                    editor.use_selection_for_find_panel(panel == "find_in_files");
                    apply_find_panel_args(editor, command);
                }
                editor.queue_plugin_command(command.clone());
                return true;
            }
            if panel == "console" {
                if toggle {
                    editor.toggle_console();
                } else {
                    editor.show_console();
                }
                return true;
            }
            let Some(name) = panel.strip_prefix("output.") else {
                return false;
            };
            if toggle && editor.shown_output_panel().is_some_and(|p| p.name == name) {
                editor.hide_output_panel();
                return true;
            }
            if !editor.show_output_panel(name) {
                return false;
            }
            // It takes the place of the find and input panels (closed next frame).
            editor.show_find_panel_ahead(None);
            editor.cancel_plugin_input_panel_later();
            let show = serde_json::json!({ "panel": panel });
            editor.queue_plugin_command(Command::with_args("show_panel", show));
            true
        }
        "hide_panel" => {
            editor.hide_output_panel();
            editor.show_find_panel_ahead(None);
            editor.cancel_plugin_input_panel_later();
            editor.queue_plugin_command(Command::new("hide_panel"));
            true
        }
        "exec" if editor.plugin_command_kind("exec").is_none() => {
            if editor.exec(&command.args) && editor.show_output_panel("exec") {
                editor.show_find_panel_ahead(None);
                editor.cancel_plugin_input_panel_later();
                let show = serde_json::json!({ "panel": "output.exec" });
                editor.queue_plugin_command(Command::with_args("show_panel", show));
            }
            true
        }
        "build" if command.bool_arg("select", false) => false,
        "build" => {
            match editor.plan_build(command.str_arg("file"), command.str_arg("variant")) {
                // Its target (`exec`, or a plugin's command, which waits) as a listener's own.
                BuildPlan::Run(target) => {
                    if !run_during_event(editor, &target) {
                        editor.queue_plugin_command(target);
                    }
                }
                // Several builds apply: the picker, next frame.
                BuildPlan::Choose => editor.queue_plugin_command(command.clone()),
                BuildPlan::Nothing => {}
            }
            true
        }
        _ => false,
    }
}

/// `reveal_in_side_bar`: the side bar shows, with the folders down to the active file open,
/// that file selected and scrolled to. A file outside the window's folders is not in the side bar.
fn reveal_in_side_bar(editor: &Editor, view: &mut ViewState) {
    let Some(path) = editor.active_document().and_then(|d| d.path.clone()) else {
        return;
    };
    let Some(root) = editor
        .state()
        .folders
        .iter()
        .filter(|root| path.starts_with(root))
        .max_by_key(|root| root.components().count())
        .cloned()
    else {
        return;
    };
    view.show_side_bar = true;
    for folder in path.ancestors().skip(1) {
        if !folder.starts_with(&root) {
            break;
        }
        view.expanded_folders.insert(folder.to_path_buf());
    }
    view.side_bar_selection = vec![path.clone()];
    view.side_bar_anchor = Some(path.clone());
    view.side_bar_reveal = Some(path);
}

/// What Tab does in the text: a tab (or spaces, or indentation) at every selection.
pub fn insert_tab(editor: &mut Editor) {
    if editor
        .active_document()
        .is_some_and(|d| !d.extra_selections().is_empty())
    {
        editor.insert_at_selections("\t");
    } else {
        editor.run_text_command(TextCommand::InsertTab);
    }
}

/// Closes the quick panel and gives the focus back to the text.
pub fn close_quick_panel(editor: &mut Editor, view: &mut ViewState) {
    cancel_quick_panel(editor, view);
    view.focus_editor = true;
}

/// Takes the quick panel away: a cancelled color scheme preview is reverted, a plugin's list hears -1.
/// A text input handler hears `cancel` too: it asks in the palette's own field.
fn cancel_quick_panel(editor: &mut Editor, view: &mut ViewState) {
    let text_input = palette_asks_text_input(editor, view);
    if let Some(panel) = view.quick_panel.take() {
        if let Some(scheme) = panel.color_scheme_before {
            editor.preview_color_scheme(&scheme);
        }
        if text_input {
            editor
                .finish_plugin_input_panel(false, &mut |editor: &mut Editor, command: &Command| {
                    run(editor, view, command)
                });
            show_plugin_panels(editor, view);
        } else if panel.kind == SearchKind::PluginItems {
            editor
                .answer_plugin_quick_panel(None, &mut |editor: &mut Editor, command: &Command| {
                    run(editor, view, command)
                });
            show_plugin_panels(editor, view);
        }
    }
}

/// The find panel shown is Find in Files'.
fn find_in_files_panel(view: &ViewState) -> bool {
    view.find_panel.visible && view.find_panel.in_files
}

/// Find in Files' Find / Replace: the results panel takes the find panel's place.
fn find_in_files(editor: &mut Editor, view: &mut ViewState, replace: bool) {
    if editor.find_in_files(replace) {
        view.find_panel.visible = false;
        finish_plugin_input(editor, view, false);
        editor.sync_find_panel(None);
    }
}

/// `show_panel`'s `where` and `use_buffer` (Find in Files) and the options `regex`,
/// `case_sensitive` and `whole_word`, when given.
fn apply_find_panel_args(editor: &mut Editor, command: &Command) {
    if let Some(place) = command.args.get("where").and_then(|v| v.as_str()) {
        editor.set_find_where(place.to_string());
    }
    let flag = |key: &str| command.args.get(key).and_then(|v| v.as_bool());
    if let Some(on) = flag("use_buffer") {
        editor.set_find_use_buffer(on);
    }
    let mut options = editor.state().find.clone();
    options.regex = flag("regex").unwrap_or(options.regex);
    options.case_sensitive = flag("case_sensitive").unwrap_or(options.case_sensitive);
    options.whole_word = flag("whole_word").unwrap_or(options.whole_word);
    options.wrap = flag("wrap").unwrap_or(options.wrap);
    options.preserve_case = flag("preserve_case").unwrap_or(options.preserve_case);
    options.in_selection = flag("in_selection").unwrap_or(options.in_selection);
    options.highlight_matches = flag("highlight").unwrap_or(options.highlight_matches);
    if options != editor.state().find {
        editor.set_find_options(options);
    }
}

fn find_next(editor: &mut Editor, view: &mut ViewState, forward: bool) {
    if !editor.find_next(forward) {
        // Nothing to search for yet: open the find panel, as Sublime does.
        view.find_panel.visible = true;
        view.find_panel.focus_requested = true;
    }
}

/// Sublime's built-in line macros (`res://Packages/Default/<Name>.sublime-macro`).
fn run_macro(editor: &mut Editor, file: &str) {
    let name = file
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim_end_matches(".sublime-macro");
    // Backspace between an auto-paired `(` and `)` (or quotes): both go, at every caret.
    if name == "Delete Left Right" {
        editor.run_view_command_on_active(&Command::new("left_delete"));
        editor.run_view_command_on_active(&Command::new("right_delete"));
        return;
    }
    let command = match name {
        "Delete Line" => TextCommand::DeleteLine,
        "Add Line" => TextCommand::AddLine { before: false },
        "Add Line Before" => TextCommand::AddLine { before: true },
        "Add Line in Braces" => TextCommand::NewlineAutoIndent,
        "Delete to Hard EOL" => TextCommand::DeleteToLineEdge { to_end: true },
        "Delete to Hard BOL" => TextCommand::DeleteToLineEdge { to_end: false },
        _ => {
            editor.notify(editor.tr_args("Macro not supported: {file}", &[("file", &file)]));
            return;
        }
    };
    editor.run_text_command(command);
}

/// Whether the active document has more than one selection (the text widget knows one).
fn has_several_selections(editor: &Editor) -> bool {
    editor
        .active_document()
        .is_some_and(|doc| !doc.extra_selections().is_empty())
}
