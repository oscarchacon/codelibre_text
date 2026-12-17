# Roadmap: what to do next (2026-12-02)

Plugins and Package Control are done (`docs/plugins.md`: phases A, B and C). This is the order the rest of the
pending work should go in, most visible in daily use first. The full list of missing commands and settings is
`docs/sublime-gap-analysis.md` (counted again on 2026-12-02: 181 / 285 commands, 74 / 200 settings); check `docs/sublime-native-commands.md` for a command's arguments before writing it,
and ask Sublime itself where it documents nothing (`docs/plugins.md`, "Checking against Sublime itself").

## 1. Multiple cursors (done, 2026-11-24)

The most Sublime-like feature still missing ("Not implemented" in CLAUDE.md). Today `Document` keeps the primary
selection (the only one egui's `TextEdit` knows) and `extra_selections`, painted by `editor_view.rs`; typing,
deleting, Left / Right and Home / End reach every selection through `Document::edit_all`. The gestures to copy
are those of Sublime's mousemaps (`Default (Linux|Windows|OSX).sublime-mousemap`, all `drag_select`):

| Gesture | Linux / Windows | macOS |
|---|---|---|
| Add a caret / selection | Ctrl + click / drag | Cmd + click / drag |
| Take one away | Alt + click / drag | Shift + Cmd + click / drag |
| Add a word / line | Ctrl + double / triple click | Cmd + double / triple click |
| Column | Shift + Alt + drag, Shift + right drag; middle drag (Windows) | Alt + drag, middle drag |
| Add a column | Ctrl + Shift + Alt + drag, Ctrl + Shift + right drag; Ctrl + middle drag (Windows) | Cmd + Alt + drag, Cmd + middle drag |

- [x] **Phase 1 — Entities** (2026-11-21):
  - `selection::add_region` / `merged` / `subtract_region`: Sublime's selection set, checked against Sublime 4215
    (a plugin calling `view.sel().add` / `subtract`). Overlapping selections become one in the newer one's
    direction, selections that only touch stay apart, a caret at or inside a selection goes into it; subtracting
    cuts selections (one piece keeps its direction, two go forward), takes the carets it holds and a caret
    strictly inside a selection splits it.
  - `Document::set_selections` (and so `edit_all`, `replace_range`, `follow_buffer`) merges them.
  - `drag_select::drag_selection` (by characters, words, lines) and `column_selections` (screen columns, tabs to
    the next tab stop; lines ending before the column's left side are left out unless all do, then each gets a
    caret at its end).
- [x] **Phase 2 — The mouse** (2026-11-23): `UiEvent::DragSelect` → `Editor::drag_select`
  (`use_cases/src/editing.rs`) replaces, adds (`add_region`) or subtracts (`subtract_region`) the drag's
  selections from those at the press (`EditorState::drag_base`), the drag's so far replaced on every move; taking
  out the last selection leaves them as they were. `mouse_controller::drag_gesture` is the gestures' table per
  platform; `views/drag_select.rs` counts the clicks (double / triple: words / lines), puts the `TextEdit`'s state
  back after it is shown while a gesture goes on, and turns the pointer into a char plus the columns past its
  line's end (`entities::drag_select::screen_point` adds the tabs). GUI script: `multiple_cursors_as_drawn`.
  Since 2026-11-25 the gestures come from the mousemaps, not a table: ours
  (`assets/Default/Default (Windows|Linux|OSX).sublime-mousemap`, Sublime's without what we lack), then
  every package's `Default.sublime-mousemap` / `Default (<platform>).sublime-mousemap`, `User` last
  (`entities::mousemap`, `mouse_controller::press_action`). A `drag_select` press makes the selections unless the
  widget does (replacing by characters / words / lines, `extend`); other `press_command`s run at the press and a
  `command` when the button goes up, after the widget's click (Ctrl + click → `goto_definition` works); the side
  buttons switch tabs. `context_menu` stays the views' own.
  Since 2026-11-25 column drags go by the rows drawn (`entities::drag_select::Rows`, from the view's
  `ViewGeometry`): a wrapped line gives a selection per row, columns count from the row's start, and past a wrapped
  row's end the pointer stays on it (`DragPoint::after_row`, `screen_point_after_row`). GUI script:
  `multiple_cursors_over_wrapped_lines_as_drawn`.
  Left for later: the scroll wheel's bindings (`scroll_up` / `scroll_down`: Ctrl + wheel font size), chords
  (another button held), `context`, the scroll bar's mousemaps, `paste_selection_clipboard` (Linux middle click),
  bindings outside a view's text; checking a zero-width column drag over an empty line, and column drags over
  wrapped lines, against Sublime (they cannot be driven by a plugin here; try with `ydotool` on Wayland).
- [x] **Phase 3 — Moving every caret** (2026-11-23): with extra selections, caret keys go to `move` / `move_to`
  instead of the widget: bound ones in `keyboard_controller::bound_command`, unbound ones (Up / Down, Page Up / Down
  and Shift + them) through `command_controller::moves_every_selection` (`app.rs::dispatch_keys`).
  `move {by: lines | pages}` is `text_commands::move_vertically`: a screen column (tabs to the next stop) each
  selection keeps across shorter lines, `Document::goal_column` (Sublime's `xpos`, forgotten at any other
  selection change); carets that meet merge. GUI script: `multiple_cursors_as_drawn` (m07–m09).
  Since 2026-11-25 they move by the rows drawn, the goal column counted from the row's start, as Sublime 4215 does
  (a portable copy with a probe plugin: `word_wrap`, `wrap_width` 20; its answers are in
  `moving_vertically_goes_by_the_rows_of_wrapped_lines_as_sublime_does`). Two differences, both from how the view
  draws: past a wrapped row's end Sublime puts the caret where the next row begins (drawn at the row's end, the row
  remembered), egui would draw it at the next row's start, so ours stays before the space the row broke after; and
  Sublime indents a wrapped line's rows (`indent_subsequent_lines`), the view does not. GUI script:
  `multiple_cursors_over_wrapped_lines_as_drawn`.
- [x] **Phase 4 — Clipboard** (2026-11-23): with extra selections, `copy` / `cut` / `paste` / `paste_from_history`
  are the use cases (`Editor::copy_selections`, `paste_at_selections`, `copy_whole_line`, `paste_whole_line`)
  through `ClipboardGateway`, not the widget (`command_controller`, and `keyboard_controller::clipboard_shortcut`
  for Ctrl+V); the rules are `entities::clipboard`. Copy joins the selected texts with newlines (carets left out);
  with only carets and `copy_with_empty_selection`, each caret's line once, and their paste goes above each caret's
  line (a line each when the counts match); `paste` puts one line in each selection when the clipboard has as many
  lines as there are selections, else the whole text in each. One undo step each. With a single selection the
  widget still does them (its IME, its replays). GUI script: `multiple_cursors_as_drawn` (m10, m11).
  Left for later: Sublime may remember how many selections were copied instead of counting lines; check it.
- [x] **Phase 5 — Keys** (2026-11-24): `find_under_expand_skip` (Ctrl+K Ctrl+D, Cmd+K Cmd+D;
  `Editor::skip_to_next_occurrence`, Find > Quick Skip Next / Quick Add Next). Checked against Sublime 4215 (a
  plugin in a portable copy running both commands on scratch views; the answers are the tables in
  `use_cases/tests/find_replace.rs` and `entities/tests/text.rs`), which also corrected Ctrl+D:
  - Carets first select their word: Sublime's `view.word` (`text::view_word_at`: the word, else the runs of
    blanks / punctuation on each side and a single line break; nothing on an empty line). Ctrl+D then adds nothing.
  - Then both work on the **last selection by position** (not the newest) and look for its text after it,
    wrapping around. Ctrl+D adds the occurrence; Ctrl+K Ctrl+D replaces the last selection with it, or, when every
    occurrence is selected, only takes it away (unless it is the only selection).
  - Whole words only after Ctrl+D started from carets (`EditorState::whole_word_occurrences`, each view its own,
    with `\b`, so `+=` from a caret finds nothing). A selection made by hand matches inside words.
    `find_all_under` (Alt+F3): whole words only from a caret.
  - Since 2026-11-25 Sublime's rule for when they end (two probe plugins in a portable copy, 40 commands): while
    the last command in the view's history (`command_history(0)`) is `find_under_expand` or
    `find_under_expand_skip`. It records a command only when it changes the view's text, selections or regions
    (`move`, `select_lines`, `set_mark`, `single_selection` with several selections, a plugin's command setting
    the selection), and `copy` and `insert` (even empty) always; commands that change nothing (`scroll_lines`,
    `single_selection` with one, `toggle_setting`, `fold`, `clear_fields`, an empty or unknown command), window and
    application commands (`show_overlay`, `toggle_side_bar`…) and another view's commands keep them; so does a
    plugin setting the selection outside a command. Ours: `command_controller::run_rewritten` and
    `Editor::plugin_run_command` compare the views before and after (`Editor::occurrence_views`,
    `end_changed_occurrences`); `copy` / `insert` end them in `note_command_for_occurrences`; the widget's own edits,
    caret keys and clicks (`note_text_edited`, `sync_selection_from_view` when it moved, the multi-selection edits,
    `drag_select`) end them. Tests: `ctrl_d_whole_words_*` in `interface_adapters/tests/command_controller.rs`.
  `unselect_others`, `unselect_current`, `unselect_to_left/right` and `select_to_left/right` were listed here, but
  in Sublime's `Default` they are tab commands (Selection > Tab Selection, Ctrl+J chords): see "Multi-selected tabs"
  below.

## 1b. Multi-selected tabs (done, 2026-11-27)

Sublime 4 selects several tabs and shows them side by side in their group (`frameworks/src/app.rs::show_group`, a line between
them; a click in one's text focuses it, `UiEvent::FocusView`). Each group has its own selection:
`Document::tab_selected`, which counts while the group's active tab is selected too (`use_cases/src/tab_selection.rs`;
the rules, `entities::tab_selection`). Checked against Sublime 4215 (two probe plugins in a portable copy, six scratch
views, `select_sheets` / `focus_view`, then each command; real keys sent with `SendKeys`):
- `select_to_left/right` (Ctrl+J Ctrl+Shift+Left/Right) add the tab beside the outermost selected one and focus it;
  `unselect_to_left/right` (Ctrl+J Ctrl+Left/Right) take the selected tabs on that side of the focused one,
  `unselect_others` (Ctrl+J Ctrl+Up) all but it; `unselect_current` gives the focus to the next selected tab to the
  right, else to the left (closing the focused tab does the same); `focus_to_left/right` (Ctrl+J Ctrl+Page Up/Down) and
  `focus_by_index` (Alt+1…0 with the `group_has_multiselect` context) move the focus among them, without wrapping.
- Focusing a selected tab keeps the selection, any other drops it; `select_by_index` and `select_last_tab` (Alt+9) leave
  one tab; `next_view` / `prev_view` first collapse to the selected tab next to the focused one that way; opening a file
  or moving a tab (`set_view_index`) leaves one; `move_to_group` / `new_pane` take every selected tab along.
- `close_selected` / `close_unselected` close the group's selected tabs or the others, whichever tab was clicked.
- Ctrl (Cmd) + click on a tab adds it or takes it away, Shift + click selects from the focused tab to it (not checked
  against Sublime: a plugin cannot click). The tab menu's Split View is `clone_file {add_to_selection}`.
- Join Lines moved to Ctrl+Shift+J (Cmd+Shift+J), as in Sublime 4, so Ctrl+J starts the chords; Ctrl+J Ctrl+J
  (`primary_j_changed`) says so.
- API: `window.selected_sheets()`, `selected_sheets_in_group`, `select_sheets`, `sheet.is_selected()`.
GUI script: `multi_selected_tabs_as_drawn`. Left for later: the session does not keep the selection, a dragged tab
goes alone, and which tab takes the focus after `close_selected` (Sublime: the nearest tab left of the focused one;
ours: the group's most recently used).

## 2. Find panel toggles (done, 2026-11-26)

`toggle_regex`, `toggle_case_sensitive`, `toggle_whole_word`, `toggle_preserve_case` (Alt+R / C / W / A, on macOS
Cmd+Alt+…, with Sublime's context: `panel_type` `find` and `panel_has_focus`, now false while the text has the
focus) are `Editor::toggle_find_option` (`entities::find::FindToggle`); they work with the panel hidden and leave the
focus where it is (`command_controller::FIND_TOGGLES`). The replace and Find in Files panels show a "Preserve case"
button. `cancel_find` was already Find in Files' stop. Checked against Sublime 4215 (a probe plugin in a portable
copy: `slurp_*`, the toggles, then `replace_all`):
- Preserve case (`find::preserve_case`, also in Find in Files): a match with no capital letter makes the whole
  replacement lowercase, one made only of capitals uppercase (`ß` → `ẞ`); otherwise each character takes the case of
  the match's character at its position, and what goes past the match's end stays as written. After `\1` expands.
- `slurp_find_string` keeps the other options (it used to turn regex and whole word off) and escapes the text
  with regex on; `slurp_replace_string` (Ctrl+Shift+E, Find > Use Selection for Replace) takes the selection, or
  the word at the caret, as written.
Since 2026-11-26 also the panel's other options, Sublime's `toggle_wrap`, `toggle_in_selection` and `toggle_highlight`
(no key binds them; `show_panel` takes `in_selection`, `preserve_case` and `highlight` too):
- "In selection" turned on keeps the active view's selections as the area searched (`find_replace::FIND_AREA`, a
  hidden region set, so it moves with the text; outlined while the panel shows); find next / previous wrap inside it,
  and Find All, Replace, Replace All, the count and the highlights keep to it. Carets alone keep no area (the whole
  text). Opening the panel over several lines with `auto_find_in_selection` (or it on already) turns it on with them.
- "Highlight matches" off stops painting the matches; the panel still counts them.
- Opening the panel over a single-line selection escapes it with regex on (Sublime 4215 does).
- Replace All replaces empty regex matches too (`^`, `$`, `x*`), as Sublime 4215 does; before, `^` changed nothing.
Left for later: when Sublime takes the area exactly (its find panel follows the selection through UI events a
plugin cannot cause, so the probe could not tell toggle time from panel opening).

## 3. Encodings (done, 2026-11-30)

`default_encoding`, `fallback_encoding`, `set_encoding`, `reopen {encoding}`, `detect_indentation`: about files
opening and saving right, not only comfort. Before, a file was UTF-8, UTF-8 with BOM or else ISO 8859-1, and one with a
null byte in its first 8 KB did not open ("looks like a binary file"), so UTF-16 files did not open at all. Done in
three phases (2026-11-30), each a commit of its own (released in 0.1.13.1-alpha):

- [x] **Phase 1 — Reading and saving** (2026-11-30; `entities::encoding`, `Document::from_bytes` / `to_bytes`):
  - Sublime's encodings by its names (`view.encoding()`, the menus' `encoding` arguments, ignoring case): UTF-8 and
    UTF-16 LE / BE, each with or without BOM, the 32 legacy ones of File > Save with Encoding (`encoding_rs` for the
    WHATWG ones; tables in `entities/src/code_pages.rs`, generated from Python's codecs, for CP 437, CP 862,
    Windows 865, Mac Central European and ISO 8859-9, which WHATWG lacks or maps to others), `Hexadecimal` and
    `Undefined`.
  - Detection as `fallback_encoding`'s comment says: a byte order mark, else UTF-16 by its zero bytes, else null
    bytes → `Hexadecimal` (`enable_hexadecimal_encoding`, default true; off: the file does not open), else plain
    ASCII → `Undefined` (saved with `default_encoding`), else valid UTF-8, else `fallback_encoding` (default Western
    (Windows 1252)). A reload keeps an encoding detection would not find again (`Decoding::reloading`).
  - Saving: text an encoding cannot hold is written as UTF-8 with a message, as Sublime does; hexadecimal text that
    is not pairs of digits is not saved.
  - The three settings in `assets/Default/Preferences.sublime-settings`, the new messages in every `.po`, tests in
    `entities/tests/encoding.rs`, `entities/tests/document.rs` and the use cases' (open, reload, save, session).
  - Checked against Sublime 4215 (2026-12-01, a portable copy run with a probe plugin, as "Checking against Sublime
    itself" in `docs/plugins.md` says): `view.encoding()` is `Undefined` for a new view (even after non-ASCII typing)
    and for plain ASCII, as ours; its hexadecimal layout is 16 bytes a line in groups of two lowercase bytes, each whole
    group followed by a space or, the eighth, by a line break, an odd last byte alone (ours since then); a byte its
    encoding has no character for (0xA1 in ISO 8859-6) reads as U+0000 and is written back as a null byte, the
    encoding kept (ours since then; it was U+FFFD, which made the save fall back to UTF-8); "Reopen File as Text" on a
    PNG shows it as hexadecimal (ours since then; it stayed a picture).
- [x] **Phase 2 — Commands and menus** (2026-11-30; `use_cases/src/encodings.rs`):
  - `save {encoding}` (File > Save with Encoding, 39 entries), `reopen {encoding}` (File > Reopen with Encoding, 36:
    no "with BOM"; it reads the file again in that encoding, discarding changes, undoable as a revert, and listeners
    hear `on_reload`), `set_encoding {encoding}` (the next save's encoding; the text stays). An unknown name changes
    nothing and the status bar says so.
  - `view.set_encoding()` in the plugin API (`view_set_encoding`; an unknown name is ignored).
  - The session keeps each file's encoding (`encoding`, Sublime's name; none for `Undefined`), read again with
    `Decoding::reloading`, so one chosen with Reopen survives a restart.
  - The menus' captions (encoding names: the region translated, the code page kept) in every `.po`.
  - The status bar as Sublime's (2026-12-01): a click on the encoding, the line endings or the indentation opens
    `Encoding`, `Line Endings` or `Indentation.sublime-menu` (Sublime's own files, in `assets/Default`; their
    checkboxes are the active view's), as a menu of `ContextMenuTarget::StatusBar`; `show_encoding` and
    `show_line_endings` (default false, Sublime's), `show_indentation` and `show_syntax` (default true) say what it
    shows. `reopen {"encoding": "Undefined"}` detects with the user's `fallback_encoding` and
    `enable_hexadecimal_encoding`.
  - Find in Files reads each file as opening it does (2026-12-01; `find_in_files::file_text`, the request's
    `detection`): UTF-16 with or without a byte order mark is searched (it was skipped as binary for its zero
    bytes), a file not in UTF-8 is read in `fallback_encoding` (its accented letters were U+FFFD, so searching for
    them found nothing), and classic Mac (CR) files are searched line by line, as Sublime 4215's Find in Files does
    (checked 2026-12-01).
  - `set_encoding` (the command and `view.set_encoding()`) makes the file dirty until it is saved, as in Sublime
    4215 (`Document`'s saved encoding, like its saved line endings); on a hexadecimal view it keeps the digits, which
    the next save writes as text, as Sublime does.
- [x] **Phase 3 — `detect_indentation`** (2026-11-30; fixed 2026-12-01):
  - The setting (default true): on load, tabs or spaces and `tab_size` from the file's leading white space, as the
    view's own settings; the `detect_indentation` command (View > Indentation > Guess Settings From Buffer). The rule is
    `entities::indentation`, as Sublime 4215 answered on probe files (2026-12-01): the first 16 384 chars
    (`SAMPLE_CHARS`); blank lines and block-comment middle lines are left out; the lines indented with a tab and those
    with two spaces or more are counted, and the more common wins (tabs on a tie), so a stray line does not decide;
    a text indented only with one space says nothing; the tab size is the most common rise between the levels of
    space-indented lines (a smaller one on a tie, not a rise of one space nor the line after a tab-indented one),
    also when tabs win. `use_cases::indentation` puts it in the view's settings on open (`documents.rs`), on session
    restore (`session.rs`) and on "Reopen File as Text". The command with `show_message` (default true; not on load)
    says "Detect Indentation: Setting indentation to tabs" or "… to N spaces" (Sublime's words, from its binary; the
    end of its message is inferred).
  - The session keeps each view's own settings (`settings`, as Sublime's session): on restore the indentation is
    guessed again and the saved settings come back over it, so a Tab Width or Word Wrap chosen by hand survives.
  - View > Indentation as in Sublime (Indent Using Spaces, Tab Width 1–8, Convert Indentation) and View > Line Endings
    (Windows / Unix / Mac OS 9), which our View menu lacked. `set_setting` / `toggle_setting` set the active view's
    setting (`use_cases::preferences::set_view_setting` / `toggle_view_setting`), as Sublime's are view-specific; with no
    view they set the window's for the session. `expand_tabs` / `unexpand_tabs` with `set_translate_tabs` also flip
    `translate_tabs_to_spaces` after converting.
  - Line endings gain Mac OS 9 (CR): `LineEnding::Cr` (`label()` "CR", `set_line_ending` `type: "cr"`), detected only
    when no line ends in `\n`; a lone `\r` in a Unix or Windows file stays text (2026-12-01: it used to turn the whole
    file into CR, rewriting every line ending on save).
  - GUI script: `indentation_and_line_endings_as_drawn` (also the status bar's three menus).
  - Nothing of this point is left unchecked against Sublime. The file settings the gap analysis counted with it
    (`reload_file_on_change`, `save_on_focus_lost`…) are not encodings: they go with points 5 and 6.

## 4. Display settings and the status bar

The "Display" and "Status bar" settings of `docs/sublime-gap-analysis.md` (about 35; `show_encoding`,
`show_line_endings`, `show_indentation` and `show_syntax` done 2026-12-01 with the encodings). They touch parts of
different risk: some only paint over the text, others change how it is laid out, which `drag_select::Rows`, wrapped
lines' rows and the plugins' geometry (`entities/src/view_geometry.rs`) depend on. In five phases, least risky first,
each a commit of its own; before each, check its settings' defaults and behavior against Sublime 4215 (a portable
copy with a probe plugin, "Checking against Sublime itself" in `docs/plugins.md`), and extend the GUI script.

- [x] **Phase 1 — Status bar and window title** (2026-12-02; presenters only: `presenters::status_bar`,
  `presenters::window`). Checked against Sublime 4215 (a portable copy with a probe plugin setting selections and
  settings, the status bar captured from the screen and the title read from the window; a status bar refreshes on a
  settings change, not on a plugin's selection, so the probe touched a view setting after each step):
  - The selection description: several selections (carets too) are "2 selection regions"; one selection only "3
    characters selected", with "2 lines, " before it when it spans lines (a selection ending at a line's start counts
    that line); a caret "Line 1, Column 6". It used to be "Line 1, Column 4; 3 characters selected" for any selection.
  - `show_line_column` (`"enabled"`, the default, or `true`; `"compact"`: "1, 6"; `false`, `"disabled"` or any
    other value: nothing) only changes a caret's position; selections are described whatever it says.
  - `selection_description_column_type`: `"virtual"` (default) takes a tab to the next tab stop
    (`text::line_virtual_col`); anything else counts chars. An emoji or a wide char is one column either way.
  - The title is `<file>[ •] [(<project>)] - CodeLibre Text`: `show_full_path` (default true, false on macOS) the
    path or the name; `show_rel_path` the path from the folder holding the file, with `/`, after the folder's name
    when the window has several (`proj2/deep/b.txt`), else `show_full_path` says. `•` also on any untitled view that
    is not scratch (Sublime marks an empty one). The project file's name, or the folders' names (their `name` in the
    project data, else their own) separated by commas. `set_project_data` used to drop the folders' `name` and
    other keys (`Project::set_folder_paths` keeps the entries of folders that stay).
  - Not checked: a file inside two nested folders with `show_rel_path` (Sublime showed the full path, but it may have
    been before the side bar read the folders, as it did for a file in a folder just added).
  GUI script: `selection_description_as_drawn` (the title is the system's, not drawn by egui).
- [x] **Phase 2 — Painting** (2026-12-02; rules in `entities::white_space` and `entities::indent_guides`, settings
  into `EditorViewModel`, drawn by `views/editor_view.rs`). Checked against Sublime 4215 (a portable copy with a probe
  plugin setting each option on a probe file, screenshots of the window; the text is `DISPLAY_TEXT` in
  `frameworks/tests/app.rs`):
  - `draw_white_space` (default `["selection"]`, a string is one option): `selection`, `leading`, `enclosed`,
    `trailing`, `isolated` (a line of white space only), `all`, each with `_none`, `_tabs`, `_spaces`, `_mixed`
    (against the view's `translate_tabs_to_spaces`), `_mixed_tabs`, `_mixed_spaces`, `_all`; applied in order, a
    later option wins where both apply. A space is a dot, a tab a line to its end; drawn over the selection.
  - Control characters are always a label in a box, `<0x07>` or with `control_character_style: "names"` `<BEL>`;
    `draw_unicode_white_space` `punctuation` (default) labels the no-break, narrow and zero-width spaces (`<0xa0>`,
    `<NBSP>`, `<ZWS>`), `all` the ideographic space too (`<FWSP>`), `none` none. The label takes the char's place
    (the char gets a tiny font, the next one moves aside), so this one changes the layout a little: the plugins'
    `text_to_layout` does not count it yet (phase 5). Names other than NBSP, ZWS, FWSP, BEL, ESC and DEL follow the
    same pattern, unchecked. egui's font has no ideographic space: unlabelled it shows a box, Sublime a blank.
  - Indent guides (`draw_indent_guides`, `indent_guide_options`: `draw_normal`, `draw_active`, `draw_active_single`,
    `solid`): a guide at every multiple of `tab_size` below a line's indentation, from column 0; a blank line takes
    the smaller indentation around it; the active guides are, at each guide column of the caret's line, the run of
    lines holding it (`draw_active_single`: the innermost), in the scheme's `active_guide` color. Stippled (dots one
    pixel apart) unless `solid`.
  - `rulers` entries may be `[column, style, width]`; `ruler_style` (`dotted` by default, `stippled`, `solid`) and
    `ruler_width` (1) for the others. Dots and dashes are a mesh of rectangles: egui's `dashed_line` loses dashes
    of a pixel or two to anti-aliasing.
  - The gutter: every caret's line (a selection's head line too) gets the line highlight color with
    `highlight_gutter` and a brighter number with `highlight_line_number` (both default true); `highlight_line` now
    paints every caret's line. `relative_line_numbers`: the distance from the caret's line, which shows its own
    number; with several selections Sublime showed absolute numbers, and so do we.
  - `inactive_sheet_dimming` (default true): a view whose group has not the focus. Sublime's theme blends its
    background towards the tab bar's (Mariana: #303841 → #3a424a, 5% towards white); ours: 5% towards white on a dark
    scheme, towards black on a light one.
  - `fold_style` is how folding finds blocks, not when the buttons show: `auto` and `force_indentation` fold by
    indentation (the only folding there is), `scope_only` folds only selections (Sublime 4215's `fold_by_level`
    folded nothing in a Python file with it) and shows no fold buttons.
  Checked since (2026-12-03, with phase 3's probe): `highlight_line` paints only the lines of empty selections (a
  selection's line, one or several, gets the gutter of its head's line only), and its default is `false`, as in
  Sublime 4215 (ours was `true`); `relative_line_numbers` counts from the head of a single selection that is not empty
  too, and with two carets shows absolute numbers. GUI scripts:
  `display_settings_as_drawn`, `display_settings_changed_as_drawn`.
- [x] **Phase 3 — Matching** (2026-12-03; rules in `entities::matching`, scopes and a cache in
  `use_cases::matching`, colors from the scheme in `views/editor_view.rs`). Checked against Sublime 4215 (a portable
  copy with a probe plugin setting selections and settings on probe files, screenshots of the window; four rounds,
  the probe's texts are in `frameworks/tests/app.rs` and `entities/tests/matching.rs`). Nothing is marked with
  several selections, nor brackets or tags with a selection that is not empty.
  - `match_brackets`: next to a bracket, it and its match are underlined in `brackets_foreground` /
    `brackets_options` (Mariana: orange); the first that matches of an opening one after the caret, a closing one
    before it, an opening one before it, a closing one after it (`)|[` marks the `[`, `[(a)|]` the parentheses).
    `match_brackets_content` (default true): elsewhere the innermost brackets around the caret, in
    `bracket_contents_*` (Mariana: teal). Brackets in strings and comments (scope `string, comment`) are not
    brackets, not even with their match in the same string; one with no match is not marked (no error color); a
    bracket matches the next of its kind at its depth (other kinds do not count). `_square` and `_braces` (true)
    and `_angle` (false) say which kinds count besides parentheses; angle brackets are matched by char, operators
    too. Looked for within 1000 lines of the caret.
  - `match_tags` (HTML and XML, `text.html, text.xml` at the caret): with the caret in a tag, from before its `<` to
    before its `>` (its name, attributes or values), its name and its match's are stippled in `tags_*` (Mariana:
    pink); tags match the next or previous one of their name at their depth, so an unclosed `<p>` inside a `<div>`
    leaves the div matched and matches nothing itself. In an empty tag (`<x/>`, HTML's void elements: `<br>`,
    `<img>`…) the element around it is marked. `<?xml…?>`, `<!…>` and content between tags mark nothing. Where
    tags start is the syntax's (`meta.tag punctuation.definition.tag.begin`).
  - `match_selection`: a single selection that is a whole word (word chars as `word_separators` says, no word char
    on either side) outlines its other whole-word occurrences, case and all (not `Foo`, `foobar`, `foo_bar`), in the
    scheme's `highlight` (Celeste's magenta), else the foreground at half (Monokai has none); none for part of a
    word, two words, punctuation, or a caret. On the lines on screen and a screen's worth around them.
  - The schemes' `*_options` are read (`underline`, `stippled_underline`, `squiggly_underline`; `foreground`,
    `bold`, `glow` color the text instead); unset, brackets are underlined and tags stippled. Underlines are a
    pixel line (stippled: one pixel in two, as Sublime draws them), on the row's last pixels: Sublime's rows have
    2 more pixels under the glyphs (phase 5's `line_padding_*`). Plugins' region underlines are drawn the same way.
  - Checked since (2026-12-03, rounds 5 to 8, each caret put by the probe on a fresh step): which tag the caret
    is in. Inside one from after its `<` to before its `>`; just before a `<`, the tag that ends there (`</b>|</p>`
    marks `b`, `</i>|<b>` marks `i`, `<a>|<b>` marks `a`), else a closing tag (`x|</b>`), never an opening one
    (`x|<b>`, `|<a>` at a line's start); after a `>` followed by text, nothing (`<b>|bold`, `<i>|x`, `</b>|yy`).
    Sublime also keeps the last tags marked when the caret moves one char from them (`<a|>` then `<a>|x` still
    marks `a`; from `</b>|</a>` into `</a>` still `b`): ours does not keep them. Brackets are looked for within
    4000 chars of the caret, not lines (a match 3950 chars away was marked, 4000 not, either way; 1100 short lines
    were); tags within 1000 lines, unchecked.
  GUI script: `matching_as_drawn`.
- Phase 4 — The caret, in three parts. Checked against Sublime 4215 (rounds 6 and 7 of the probe, Mariana at 100%
  scale; `caret_style` timed with bursts of screenshots):
  - [x] **4a — Shape and blinking** (2026-12-03; `presenters::editor::present_caret`, `CaretViewModel`, painted by
    `editor_view::paint_carets`: egui's caret is hidden, every caret is ours). `caret_extra_width` (1): the caret is
    1 + that many pixels wide from the char's left edge; `caret_extra_top` / `_bottom` (4): pixels past the row's
    top and bottom. `caret_style`: `solid` (default) never blinks; `wide` is solid and a pixel wider; `blink` is on
    530 ms and off 530 ms (Windows' caret blink time); `smooth` the same with quick fades (most of it in 150 ms);
    `phase` fades in and out on a cosine of 1060 ms. Blinking restarts when a caret moves. Only the view with the
    focus draws its carets, its gutter highlight and `highlight_line` (none in another group, nor with the find
    panel focused). GUI script: `caret_as_drawn`.
  - [x] **4b — `block_caret`** (2026-12-06; `CaretViewModel::block`, the scheme's globals in
    `SyntaxEngine::block_caret`, a side table as syntect's `ThemeSettings` has no field for them, patched like the
    other globals; painted by `editor_view::block_caret_shapes` / `block_caret_underlines`): a box the width of the
    next char as laid out (one char at a line's end; a tab's width as we draw it, unchecked against Sublime), the
    row's height (it ignores `caret_extra_*`), drawn under the text: filled with the scheme's `block_caret` (unset:
    `selection`), bordered with `block_caret_border` (unset: `caret` at half over the fill), corners rounded 2 px
    unless `block_caret_corner_style` is `square`. With a selection no box: a 2 px line in `block_caret_underline`
    (unset: `caret`) under the selected char next to the head (`hello|`: under `o`; reversed: under `h`), over the
    selection. Both blink as `caret_style` says. Not in `view.style()` (unchecked whether Sublime's has them).
    GUI scripts: `block_caret_as_drawn`, `block_caret_in_the_schemes_colors_as_drawn`.
  - [x] **4c — `hide_pointer_while_typing`** (2026-12-08; `EditorViewModel::hide_pointer_while_typing`,
    `editor_view::hide_pointer_while_typing`; default true; no effect on macOS): typing in the focused text (chars,
    Enter, Tab, Backspace, Delete) hides the pointer (`CursorIcon::None`) until it moves or a button is pressed;
    one flag for the window. Screenshots do not show the pointer, so unchecked beyond Sublime's description;
    the GUI scripts `typing_hides_the_pointer` and `the_pointer_stays_when_told_to` check the window's icon.
- Phase 5 — Font and layout (the riskiest: the text's geometry changes), in six parts, least risky first, each a
  commit of its own. In every part that changes the layout, `ViewGeometry` (`entities/src/view_geometry.rs`),
  `drag_select::Rows` and the plugins' `text_to_layout` / `layout_to_text` must keep matching what is drawn: extend
  `entities/tests/view_geometry.rs` with the new rows and positions, and the GUI script with pictures of them.
  - [x] **5a — Scrolling** (2026-12-17; `views/scrolling.rs`, defaults from Sublime 4215's own
    `Preferences.sublime-settings`): `scroll_context_lines` (default 0; it was a fixed 4 rows for commands) keeps
    that many lines in sight above and below the caret after every selection change, a command's or the
    widget's (keys, clicks, drags; the widget scrolls to the caret alone, then `scrolling::reveal_rect` adds the
    lines), never so many that the caret's row leaves the viewport. `scroll_speed` (default 1) multiplies the
    wheel's delta while the pointer is over the text (`scrolling::with_scroll_speed`; what the text area leaves
    unused goes back for the panels around it); 0 takes egui's raw delta, the whole step in one frame with no
    smoothing. `minimap_horizontal_scrolling` (default false) shifts the minimap by the text's horizontal scroll
    (`minimap::Text::scroll_x`). How far one wheel step goes is egui's (`line_scroll_speed`), unchecked against
    Sublime. GUI scripts: `scrolling_as_drawn`, `the_wheel_as_drawn`, `minimap_horizontal_scrolling_as_drawn`.
  - [ ] **5b — Row height**: `line_padding_top` / `line_padding_bottom` (pixels added above and below each row).
    Changes `ViewGeometry::line_height` and every row; the caret (`caret_extra_*` count from the padded row or
    the glyphs: check), `block_caret`'s box and the underlines of phase 3 (now on the row's last pixels, with
    Sublime's 2 pixels under the glyphs only approximated) must follow. egui's `TextFormat::line_height` may
    give the room.
  - [ ] **5c — Wrapping and tabs**: `wrap_width` (columns, 0: the view's width), `wrap_width_style` (Sublime
    4: `"min"` / `"exact"`, check), `indent_subsequent_lines` (a wrapped line's next rows start at its
    indentation). Changes `ViewGeometry::rows` / `wrap_columns`, `drag_select::Rows` and the gutter's numbers;
    with `indent_subsequent_lines` a continuation row starts after a gap, which `layout_to_text` and column
    drags must skip. Also here: **tabs**. egui lays a tab out as a fixed 4 spaces (`epaint::text::TAB_SIZE`,
    its `advance_width`), neither `tab_size` nor to the next tab stop (`abc\tdef` puts `def` at column 7, Sublime
    at 4; `ViewGeometry::tab_width` passes egui's constant on), while `draw_white_space` and the status bar's
    virtual columns count tab stops of `tab_size`: the layouter must size each tab itself (as
    `make_room_for_labels` does for labels). And the labels of `draw_unicode_white_space` (phase 2), which
    `text_to_layout` does not count yet.
  - [ ] **5d — Horizontal placement**: `margin` (pixels between the gutter and the text, today the widget's
    fixed 4) and `draw_centered` (the text centered at `wrap_width`, so after 5c). Changes
    `ViewGeometry::text_origin`, clicks, column drags and where plugins' popups and phantoms go.
  - [ ] **5e — Fonts**: `font_face`, `font_options` and `theme_font_options` (the interface's). Needs an external
    system: a gateway trait in `use_cases/src/gateways.rs` that finds the system's fonts by name (the font
    files), its implementation in `frameworks/src/gateways/`, wired in `compose()`, a fake in `test_support`;
    `app.rs` loads them into egui's `FontDefinitions` (as it does San Francisco on macOS), again when the
    setting changes. The riskiest: `ViewGeometry` takes the text as monospace (`em_width` per char), so a
    proportional font makes it disagree with what is drawn; read positions from the galley there, or document
    the limit. Of `font_options`, egui can do `no_bold` / `no_italic`; ligatures, `gray_antialias`,
    `subpixel_antialias`, `no_round` and the rest are probably known limits (check each against egui).
  - [ ] **5f — `draw_unicode_bidi`**: egui has no bidirectional text (right-to-left runs are laid out left to
    right). Check what Sublime 4215 does with it on and off; likely a known limit, written down in
    "Not implemented" unless a crate (`unicode-bidi`) can reorder each row's runs before egui lays them out.

## 5. Small commands

`wrap_lines` (Alt+Q), bookmarks (`toggle_bookmark`, `next_bookmark`…), `expand_selection_to_paragraph`,
`switch_file` (Alt+O), `close_tag`, `toggle_overwrite`, the mark (`set_mark`, `select_to_mark`…), and the file
settings `reload_file_on_change`, `reload_file_in_background`, `always_prompt_for_file_reload`, `save_on_focus_lost`
(Sublime's is `Default/save_on_focus_lost.py`) and `image_file_patterns`.

## 6. Larger features, later

Macro recording (`toggle_record_macro`, `save_macro`), the symbol index (`goto_definition`,
`goto_symbol_in_project`), `mini_diff` and git, spell checking, themes (`select_theme`, `ui_scale`), projects and
workspaces, several windows (with `close_windows_when_empty`, `open_files_in_new_window`, `create_window_at_startup`),
highlighting above 4 MB.

## Infrastructure

- Run the network tests of `sublime_packages.rs` (`-- --ignored`, last on 2026-11-04) before the next release.
- CI: the SonarQube job (`ci.yml`, needs `SONAR_TOKEN` / `SONAR_HOST_URL`); merge `main` back into `develop`
  after a release (`to-main.yml`).
- Package Control's known limits (`docs/plugins.md`, "Known limits") are taken up when a package needs them.
