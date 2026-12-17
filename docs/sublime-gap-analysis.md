# Sublime Text gap analysis (2026-12-01)

What CodeLibre Text still lacks of Sublime Text 4, by feature. The order to take it in is `docs/roadmap.md`;
`docs/sublime-native-commands.md` lists the native commands with the arguments and settings each one reads (check it
before writing a command), and `docs/plugins.md` ("Known limits") what Package Control still lacks.

**How it was counted.** Sublime's `Packages/Default.sublime-package` (Sublime Text 4, `C:\Program Files\Sublime Text`)
gives the commands (every `"command"` of the Windows keymap and mousemap, the menus, the command palette and the
macros, and every `*Command` class of its `.py` files) and the settings (the keys of `Preferences.sublime-settings`).
A command counts as handled when its name is a string literal in `crates/*/src` (outside tests; checked by hand
against the controllers) or a command class in `assets/python`; a setting, when its key is a string literal there
(by hand: `theme` matches other things and is not read; `auto_match_enabled` is read by the keymaps'
contexts). The first count, on 2026-10-26 by a looser method, was 88 / 287 commands and 17 / 200 settings.

Totals: **181 / 285** commands handled, **74 / 200** settings read (on 2026-12-02; on 2026-11-30, before the encodings: 178 and 50).

"Native" = built into `sublime_text.exe` (`docs/sublime-native-commands.md`); "Python" = a command of Sublime's
`Default` package, to port as a Rust use case (Sublime's `Default` is not loaded as a plugin).

## Done since the first count

Multiple cursors (`select_lines`, `split_selection_into_lines`, `find_all_under`, `find_under_expand_skip`, the mouse's
`drag_select` from the mousemaps, `find_all`), folding (`fold`, `unfold`, `fold_by_level`, `unfold_all`,
`fold_tag_attributes`), the jump history, split layouts (`set_layout`, `focus_group`, `move_to_group`,
`*_neighboring_group`, `new_pane`, `close_pane`, `set_max_columns`, `clone_file`, dragging the borders between
groups), the tab commands (`close_*_by_index`, `close_unmodified*`, `close_deleted_files`, `close_selected`,
`close_unselected`, `focus_by_index`, `select_last_tab`, multi-selected tabs, `toggle_tabs`), the find panel's toggles,
Find in Files (results in a tab, side by side), snippet fields, `paste_from_history`, the side bar's commands, recent
files and folders, `toggle_minimap`, `toggle_menu`, `open_url`, build systems, completions, plugins and Package Control,
and the encodings (`set_encoding`, `reopen` and `save` with an encoding, `detect_indentation`, the status bar's menus);
since 2026-12-02 the status bar's selection description and the window title (`show_line_column`,
`selection_description_column_type`, `show_full_path`, `show_rel_path`). Then roadmap 4 phase 2 (painting): `draw_white_space`,
`draw_unicode_white_space`, `control_character_style`, `draw_indent_guides`, `indent_guide_options`, `ruler_style`,
`ruler_width`, `relative_line_numbers`, `highlight_line_number`, `highlight_gutter`, `fold_style`,
`inactive_sheet_dimming`.

## Commands, grouped by feature

| Feature | Missing commands | Origin | Roadmap |
|---|---|---|---|
| Text editing | `wrap_lines` (Alt+Q), `close_tag`, `auto_indent_tag`, `wrap_block`, `toggle_overwrite` (`overwrite`), `scroll_lines` (Ctrl+Up/Down), `show_at_center`, `sort_selection`, `permute_selection`, `convert_ident_case`, `arithmetic`, `rot13`, `encode_html_entities` | native / py | 5 |
| Selection | `expand_selection_to_paragraph`, `expand_selection` with `to: scope / tag` (the rest is done), `invert_selection` | native | 5 |
| Bookmarks | `toggle_bookmark`, `next_bookmark`, `prev_bookmark`, `clear_bookmarks`, `select_all_bookmarks`, `select_bookmark` | native | 5 |
| Mark & kill ring | `set_mark`, `select_to_mark`, `delete_to_mark`, `swap_with_mark`, `yank`, `add_to_kill_ring` | py | 5 |
| Navigation | `switch_file` (Alt+O), `prompt_goto_line`, `__jump`, `focus_side_bar`, `toggle_show_open_files` | native / py | 5 |
| Snippets | `expand_snippet` | native | — |
| Folding | `fold_unfold` | py | — |
| Macros | `toggle_record_macro`, `run_macro`, `save_macro`, `run_inline_macro` (only `run_macro_file` exists) | native | 6 |
| Symbols / indexing | `goto_definition`, `goto_reference`, `goto_symbol_in_project` (Ctrl+Shift+R) | native | 6 |
| Git / modifications | `next_modification`, `prev_modification`, `revert_modification`, `revert_hunk`, `toggle_inline_diff` (need `mini_diff`) | native | 6 |
| Spelling | `next_misspelling`, `prev_misspelling`, `add_word`, `ignore_word`, `correct_spelling` | native | 6 |
| Themes / UI | `select_theme`, `customize_theme`, `customize_color_scheme`, `convert_color_scheme`, `choose_font`, `show_scope_name` | native / py | 6 |
| Projects / windows | `open_recent_project_or_workspace`, `prompt_select_workspace`, `prompt_switch_project_or_workspace`, `save_workspace_as`, `save_project_and_workspace_as`, `close_workspace`, `new_window_for_project`, `clear_recent_projects_and_workspaces`, `clear_missing_recent_projects_and_workspaces`, `open_folder`; `new_window` opens a second process, there are no windows of ours yet | native / py | 6 |
| Files | `prompt_open` (file or folder in one dialog, macOS), `rename_file`, `copy_path_sidebar`, `open_file_settings`, `close_transient`, `toggle_save_all_on_build` | native / py | — |
| Misc | `open_in_browser`, `open_context_url`, `open_terminal`, `copy_as_html`, `html_print`, `view_resource`, `edit_syntax_settings`, `convert_syntax`, `chain`, `hide_popup` (as a command), `reveal_link_source`, `auto_complete_open_link`, `set_user_setting`, `resize_window`, `close_by_indices`, `echo` | native / py | — |
| Tools > Developer | `new_snippet`, `new_syntax`, `new_build_system`, `show_changelog`, `show_attribution`, `show_progress_window` | py | — |
| Out of scope | `sublime_merge_*`, license and update commands (`purchase_license`, `upgrade_license`, `remove_license`, `show_license_window`, `update_check`), `enable_package_control` (ours: `install_package_control`), `new_plugin`, `profile_plugins`, `profile_syntax_definition`, `run_syntax_tests`, `syntax_definition_compatibility`, `console_python_version`, `old_*` | — | — |

## Settings not yet read (most user-visible first)

- Files (roadmap 3, the encodings, is done: `default_encoding`, `fallback_encoding`, `enable_hexadecimal_encoding` and
  `detect_indentation`): `reload_file_on_change`, `reload_file_in_background`, `always_prompt_for_file_reload`,
  `save_on_focus_lost`, `image_file_patterns` (roadmap 5); `close_windows_when_empty`, `open_files_in_new_window`,
  `create_window_at_startup` (roadmap 6, with several windows).
- Display (roadmap 4; phase 2, the painting, done 2026-12-02; phase 3, `match_brackets` and its `_angle`, `_braces`,
  `_content`, `_square`, `match_tags` and `match_selection`, and phase 4a, `caret_style` and `caret_extra_*`,
  2026-12-03; phase 4b, `block_caret`, 2026-12-06; phase 4c, `hide_pointer_while_typing`, 2026-12-08; phase 5a,
  `scroll_context_lines`, `scroll_speed` and `minimap_horizontal_scrolling`, phase 5b, `line_padding_top/bottom`,
  phase 5c, `wrap_width`, `wrap_width_style` and `indent_subsequent_lines`, phase 5d, `margin` and
  `draw_centered`, phase 5e, `font_face`, `font_options` (`no_bold`, `no_italic`; the rest are known
  limits) and `theme_font_options` (known limits only), and phase 5f, `draw_unicode_bidi`, 2026-12-17):
  none left.
- Status bar and title (roadmap 4): none left (`show_encoding`, `show_line_endings`, `show_syntax` and
  `show_indentation` done 2026-12-01; `show_line_column`, `selection_description_column_type`, `show_full_path` and
  `show_rel_path` 2026-12-02).
- Editing: `smart_indent`, `auto_close_tags`, `shift_tab_unindent`, `indent_to_bracket`, `use_tab_stops`,
  `trim_automatic_white_space`, `drag_text`, `ignored_snippets`.
- Find: `find_selected_text`, `close_find_after_replace_all`, `find_in_files_max_result_size`, `use_find_clipboard`,
  `regex_auto_escape`, `highlight_find_results_in_scrollbar`, `find_highlight_matches_max_size`,
  `find_regex_highlight_matches_max_size`, `find_scroll_highlights_limit`.
- Tabs, side bar and window: `show_tab_close_buttons`, `show_tab_close_buttons_on_left`, `file_tab_style`,
  `hide_new_tab_button`, `highlight_modified_tabs`, `enable_tab_scrolling`, `hide_tab_scrolling_buttons`,
  `open_tabs_after_current`, `preview_on_click`, `select_across_groups`, `sidebar_on_right`, `show_sidebar_button`,
  `bold_folder_labels`, `file_icon_theme`, `tree_animation_enabled`, `auto_hide_menu`, `auto_hide_tabs`,
  `auto_hide_status_bar`, `reveal_menu`, `reveal_tabs_with_timeout`, `show_navigation_bar`, `focus_on_file_drop`,
  `remember_full_screen`, `themed_title_bar`, `native_tabs`, `adaptive_dividers`, `overlay_scroll_bars`,
  `popup_shadows`, `animation_enabled`, `hardware_acceleration`, `click_through`, `update_system_recent_files`,
  `show_project_first`.
- Themes: `theme`, `ui_scale`, `light_theme`, `dark_theme`, `light_color_scheme`, `dark_color_scheme`.
- Completion: `auto_complete_commit_on_tab`, `auto_complete_with_fields`, `auto_complete_include_snippets`,
  `auto_complete_include_snippets_when_typing`, `auto_complete_preserve_order`, `auto_complete_trailing_symbols`,
  `auto_complete_trailing_spaces`, `auto_complete_use_index`, `show_definitions`.
- Feature-bound (need the feature first): `spell_check`, `dictionary`, `spelling_selector`, `show_spelling_errors`,
  `mini_diff`, `git_diff_target`, `show_git_status`, `show_git_status_in_status_bar`, `allow_git_home_dir`,
  `index_files`, `index_workers`, `index_exclude_patterns`, `index_exclude_gitignore`, `index_skip_unknown_extensions`,
  `goto_anything_exclude_gitignore`, `goto_anything_file_preview`, `hot_exit_projects`, `remember_layout`,
  `remember_workspace`, `show_errors_inline`, `terminal_command`, `shell_environment`, `io_workers`,
  `syntax_detection_size_limit`, `console_max_history_lines`, `sublime_merge_path`, `vintage_*`.

## Left for later in work already done

From `docs/roadmap.md`: the scroll wheel's bindings (`scroll_up` / `scroll_down`, Ctrl + wheel font size), mouse chords,
the scroll bar's mousemaps, `paste_selection_clipboard` (Linux middle click), mouse bindings outside a view's text;
the session does not keep multi-selected tabs, a dragged tab goes alone, and the focus after `close_selected`.
