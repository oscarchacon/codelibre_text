# AGENTS.md

Native desktop text editor compatible with Sublime Text resources, written with **Clean Architecture**
(Robert C. Martin's circles — not DDD, not hexagonal/ports-and-adapters vocabulary). Rust workspace,
edition 2021, egui/eframe 0.31, syntect 5 (`default-fancy`). Read `docs/architecture.md` first.

## Workspace = the four circles (dependencies point inwards only)
- `crates/entities` — business rules, no I/O (`Document`, `Selection`, `text_commands`, `find`, `build`, `project`, `selector`, `Keymap`, `Settings`, `Menu`).
- `crates/use_cases` — `Editor` + use case modules + gateway traits (`gateways.rs`).
- `crates/interface_adapters` — controllers, presenters, view models, `ViewState`, Sublime file-format gateways.
- `crates/frameworks` — package `codelibre_text` = library (`lib.rs`: `compose()` composition root, egui views, `app.rs` loop,
  syntect engine, OS/library gateways) + thin `main.rs` (CLI + window).
- `crates/test_support` — test doubles only (dev-dependency): `World` implements every gateway in memory.
- `assets/Default/` — built-in keymaps, mousemaps (`Default (<platform>).sublime-mousemap`), main and context menus (and the status bar's: `Encoding`, `Indentation`, `Line Endings.sublime-menu`), palette, preferences, color schemes, and `Localization/` (`messages.pot` + one
  gettext `.po` per interface language, parsed by `gateways/po_file.rs`) (`include_str!` in `interface_adapters/src/gateways/builtin_resources.rs`).
- `assets/python/` — the Python plugin host, our own `sublime` / `sublime_plugin` modules and `Default/` (the modules
  of Sublime's `Default` packages import; Sublime's is not loaded) (`include_str!` in
  `frameworks/src/gateways/python_plugin_host.rs`). Design, protocol and the **pending phases B and C**: `docs/plugins.md`.
- `assets/icons/` — app icon (`.png` window icon in `main.rs`, `.ico` embedded in the .exe by `frameworks/build.rs`, `.icns` for macOS);
  `packaging/linux` (`.desktop` + `install.sh`) and `packaging/macos` (`Info.plist` + `make_app.sh`). `.gitattributes` keeps them LF.
- `packaging/python/fetch_python.sh` — the Python 3.13 (python-build-standalone, SHA-256 pinned) every installer bundles (offline) for the
  plugins; `find_interpreter` / `bundled_interpreter` (`python_plugin_host.rs`) look for it next to the executable.

Never add an outer-circle dependency to an inner crate's `Cargo.toml`; use a gateway trait instead.
Keep Clean Architecture names: Entities, Use Cases, Controllers, Presenters, View Models, Gateways.

## Build / verify
- `cargo build` / `cargo run -- <folder-or-file>...` (root `default-members` is the frameworks crate).
- `cargo test --workspace`, `cargo clippy --workspace --all-targets`, plus a manual GUI run for views.
  `cargo test -p codelibre_text --test app -- --ignored --nocapture` (`frameworks/tests/app.rs`, egui_kittest with wgpu,
  needs a GPU or lavapipe) drives the whole window off screen (keys, clicks, a test plugin) and saves pictures to
  `target/tmp/gui-checks` to look at: extend its script when a change is visual. Its tests take turns (a lock in
  `start`, as each points the process's `CODELIBRE_TEXT_DATA` at its own profile), so no `--test-threads=1` is needed.
- CI (`.github/workflows/ci.yml`) builds and runs both on Linux and Windows (clippy with `-D warnings`, in its own job in parallel with the tests) for pushes to `main` / `develop`
  and pull requests into them or a `release/**` branch (SonarQube is a TODO job there). CI compiles through sccache with
  line-tables-only debug info, and Linux links with lld. macOS joins them when the commit has a tag `macos-test*` (pushed
  with it: `git push --atomic -f origin develop macos-test`; the tag starts no run of its own), a manual run with
  `macos` checked, and before every release build.
- A tag `open-release/<version>` (`open-release.yml`) creates `release/<version>` from `main` and opens the pull request
  from `develop` into it (or create the branch from `main` by hand on the web). Creating a `release/**` branch builds nothing.
- `release-pr.yml` writes that pull request's description from its commits and PRs (`.github/scripts/release-pr-body.sh`),
  on open and every push; text outside `<!-- auto:start -->` / `<!-- auto:end -->` is kept.
- Releases (`release.yml`, on a push to `release/**` other than its creation) go to `main` (`to-main.yml`, `release/<version>`
  merged and pushed, no pull request) by `.github/scripts/goes-to-main.sh`: final versions always, any other only with a tag
  `to-main/<version>` or `main/<version>` on develop, staging or the release branch (pushed before the build: merged
  when it ends; after: at once). Versions may have more parts (`0.1.3.1-alpha`; `.github/scripts/version.sh`, which
  gives `Cargo.toml` `0.1.3-alpha+1`). Rulesets: `develop`, `staging`, `release/**` take pull requests only; `main`
  takes only `to-main.yml`'s identity (a GitHub App, `RELEASE_APP_ID` / `RELEASE_APP_PRIVATE_KEY`, else `RELEASE_PUSH_TOKEN`).
  The whole flow, with diagrams, for contributors: `docs/release-flow.md` (keep it in step with the workflows).
- Tests live in each crate's `tests/` folder, one file per tested module (no `#[cfg(test)]` in `src/`).
  Use `test_support::World` for use case / adapter tests and `tempfile` for real file-system tests.
  `use_cases/tests/documents.rs` sleeps 1.6 s (external-change check interval).
  `frameworks/tests/python_plugin_host.rs` runs a real Python 3 (skipped with a message when none is found): the 3.13 the
  installers bring once `sh packaging/python/fetch_python.sh target/debug/python` put it there (CI does), else the installed one.
- `Cargo.lock` is committed (this is an application: reproducible builds, and CI's `rust-cache` keys on it). Dependencies build at `opt-level = 2` in dev (syntect is slow unoptimized).
- Only positional `files` and `--fullscreen` are used from `crates/frameworks/src/cli.rs`.

## Adding things
- Key binding: in both `assets/Default/Default.sublime-keymap` (Windows/Linux, `ctrl`) and `Default (OSX).sublime-keymap`
  (macOS, `super` = Cmd, Sublime's macOS keys); `builtin_resources::KEYMAP` picks one, and a test checks they bind the same commands.
- Text users see: never a bare literal. Use `tr` / `tr_args` / `tr_n` (on `Editor`, or `Translations` in views) with a
  string literal, then `UPDATE_TRANSLATIONS=1 cargo test -p interface_adapters --test builtin_resources` and translate
  the new entries in every `assets/Default/Localization/*.po` (that test fails otherwise). See `docs/translating.md`.
- Sublime command: arm in `interface_adapters/src/controllers/command_controller.rs` → use case → expose in `assets/Default/*`.
- Text transformation: `entities/src/text_commands.rs` + `TextCommand` variant in `use_cases/src/editing.rs`.
- External system: trait in `use_cases/src/gateways.rs`, impl in `frameworks/src/gateways/`, wire in `compose()`
  (`frameworks/src/lib.rs`), and add a fake to `crates/test_support`.
- Plugin API function: method in `assets/python/sublime.py` → arm in `use_cases/src/plugin_api.rs` → test in
  `use_cases/tests/plugin_api.rs` (see `docs/plugins.md`). Command names without a controller arm go to the plugins.
- Views draw view models and push `UiEvent`s; they must not mutate state (exception: the text area, see below).

## Gotchas
- macOS: the menu is the system's menu bar (`views/native_menu.rs`, `muda`, from `presenters::menu::present_for_macos`:
  About / Preferences / Quit go to the app menu); elsewhere egui draws it in the window (`menu_bar.rs`). Shortcuts shown
  there are key equivalents AppKit takes before the window: `app.rs` gives them back to the keymap the next frame.
- The editor view edits `Document::text` in place via `Editor::text_for_editing` (egui `TextEdit` needs `&mut String`).
  Command-made selections reach the widget through `Document::selection_revision`; the view reports carets with `UiEvent::SelectionChanged`.
- Copy/cut/paste/select all are `ViewRequest::WidgetEdit`s replayed as egui input next frame; key bindings to
  them pass through (`WIDGET_COMMANDS` in `keyboard_controller.rs`) unless a plugin listens to text commands (see the
  next bullet); a binding of another key to deleting, typing or moving the caret is replayed as the widget's own key
  (`bound_command` / `widget_replay`), so its undo keeps it. egui sends Ctrl+C/X/V as `Event::Copy/Cut/Paste`
  (no key event): `app.rs::dispatch_keys` asks `keyboard_controller::clipboard_shortcut`, which takes them over for
  whole-line copy/paste (`copy_with_empty_selection`, needs `ViewState::text_has_focus`) and with several selections:
  then `Editor::copy_selections` / `paste_at_selections` / `copy_whole_line` do them (`entities::clipboard`: one line
  per selection, a paste of as many lines as selections shares them out, carets alone copy their whole lines).
- Undo is ours, not the widget's: each `Document` keeps a history of what each edit changed (`entities::undo`;
  the widget's in-place edits are diffed against a kept copy, `Document::note_typed_change`). `undo` / `redo` are use
  cases (`use_cases/src/undo.rs`), at once; `command_controller` closes a step before and after every command, and
  `poll_plugins` after a frame's plugin edits. A focused find / input field undoes its own typing
  (`ViewState::field_has_focus`).- Selections are char indices; edit with byte offsets (`entities::text::char_to_byte` / `byte_to_char`).
- Chrome widgets must use `Sense::CLICK`, not `Sense::click()` (focusable widgets steal arrow keys/Enter).
- `app.rs::dispatch_keys` drops the `Text` event after a consumed key (Alt+1 would type "1"), and asks the keymap about
  a typed symbol (`*`, `"`: egui has no key for most, `input::typed_combo`), as Sublime binds them by character.
- Multiple selections (Ctrl+D, Alt+F3 `find_all_under`, Ctrl+Alt+Up/Down `select_lines`, Ctrl+Shift+L
  `split_selection_into_lines`; commands set them with `Document::set_selections`): the widget only knows the primary one (`Document::selection`); `extra_selections` are painted
  by `editor_view.rs`, whose typing/delete/caret keys become `UiEvent::{TypedAtSelections, DeleteAtSelections, MoveCarets}`
  → `Document::edit_all`; with extras, caret keys no binding takes (Up/Down, Page Up/Down, Shift…) are `move` / `move_to` on all of them (`command_controller::moves_every_selection`, each keeping a goal column: `Document::goal_column`, Sublime's `xpos`). Up/Down and column drags go by the rows drawn (`drag_select::Rows` from `ViewGeometry`: a wrapped line has several, columns count from the view's left: an indented row's from its `indent_subsequent_lines` indent). Any other caret move (a plain click, a command's `set_selection`) drops the extras.
  `set_selections` merges overlapping ones as Sublime does (`selection::add_region` / `subtract_region`; mouse
  drags' selections: `entities::drag_select`). Mouse gestures (Ctrl/Cmd + click, Alt + click, column drags:
  `mouse_controller::press_action`, by the mousemaps: ours, then every package's, `User` last; `entities::mousemap`) are
  `views/drag_select.rs` (also the bound commands: side buttons `prev_view` / `next_view`, a release `command` after the
  widget's click): it puts the widget's state back while one goes on and sends `UiEvent::DragSelect` →
  `Editor::drag_select` (the selections at the press are kept in `EditorState::drag_base`).
- Right clicks: egui's text fields put the caret at any button's press, so each field is shown between
  `context_menu::state_before_right_press` and `keep_selection` (the menu's Copy keeps its selection). An output
  panel's menu runs its entries on the panel (`Editor::run_in_panel_view`); a field's (`Widget Context.sublime-menu`)
  gives its clipboard entries to the field as `ViewRequest::FieldEdit`, injected by `App::raw_input_hook` like the
  widget's replays (egui_kittest does not call that hook: `frameworks/tests/app.rs` calls it in `Checks::step`). Its harness moves time on 0.25 s a frame, so
  a double click there sends each click in one frame (`Checks::double_click`).
- Jump history (`entities/src/jump_history.rs`, `use_cases/src/jump_history.rs`): `Editor::poll_jump_history` (every
  frame, from `command_controller::poll_plugins`) records the active view's places, the commands that ran
  (`note_command`, also for keys the widget does itself and `UiEvent::TextClicked`) decide whether a change merges;
  records are hidden `jump_key_*` region sets, so they move with the text.
- Lines of dots or short dashes (indent guides, rulers): `editor_view::vertical_line`, a mesh of rectangles; egui's
  `Shape::dashed_line` and 1-pixel `rect_filled`s fade away with anti-aliasing. Guides and white space marks are
  painted over the text (the widget paints the selection over the background shapes).
- `font_face`: `app.rs` registers each named family as egui families `font_face:<name>` (`:bold`, `:italic`,
  `:bold_italic`) from the frame after a view asks (`views/text_fonts.rs`); egui panics on a family it lacks, so views take
  fonts from `TextFonts::of` (which checks `ctx.fonts(|f| f.families())`), never a bare `FontFamily::Name`.
- Default fonts lack ▸ ▾ ● ✕; draw shapes or use `×`. On macOS shortcuts show as ⇧+⌘+P (`KeyCombo::display`); `app.rs` adds the
  system's San Francisco (and Apple Symbols) font for ⌘ ⇧ ⌥ ⌃ ⎋ ⌫, which egui's fonts lack or draw thin.
- `persist_setting` re-serializes the user's `Preferences.sublime-settings` (comments are lost), as Sublime does.
- Plugin commands and events run synchronously on the UI thread (20 s timeout kills the host); timers and plugin
  threads call the editor between frames (`Editor::poll_plugins`, every frame in `app.rs`). Python code must never write to the
  host's real stdout (it is the protocol); `codelibre_rpc.setup()` redirects `print` to the console.
- Every `command_controller::run` asks the plugins' `on_text_command` / `on_window_command` (when some listener has them)
  and tells `on_post_*_command` after (a widget edit: once the widget did it, a frame later); with the fake host, script
  one `PluginMessage::Answer` per query. With the text focused those listeners also take select all /
  clipboard keys, typing (`Event::Text`) and the widget's own keys (`app.rs::widget_key_input`: Backspace/Delete,
  Enter/Tab, arrows/Home/End/Page Up/Down): `command_controller::hooked_widget_input` asks, and unless a listener replaces
  them the input goes back to the widget (`WidgetEdit::Insert` / `WidgetEdit::Key`, injected before it draws) so IME
  stays its own. With several selections the use cases edit instead, since the widget only knows the primary one.
- Find in Files (`use_cases/src/find_in_files.rs`, rules in `entities/src/find_in_files.rs`): `FileSearchGateway`
  (`gateways/folder_search.rs`) lists and searches on threads; `Editor::poll_find_in_files` (every frame) writes
  Find Results to the output panel `find_results` in Sublime 4215's exact format (checked by running it), so
  `next_result` / double click work through `result_file_regex` / `result_line_regex`. "Use Buffer" sends them to a "Find Results"
  tab instead (`Editor::find_results_tab`); a double click in any tab with those settings opens a result
  (`UiEvent::TextDoubleClicked`).
- Python `Region` has `__len__`, so a caret is falsy: test `is None`, never `if region:`.
- Multi-selected tabs (`use_cases/src/tab_selection.rs`, rules in `entities::tab_selection`, `docs/roadmap.md` 1b): a
  group shows its selected tabs side by side (`GroupViewModel::editors`); `Document::tab_selected` counts only while
  the group's active tab has it, and `Editor::activate` of an unselected tab clears its group's. Ctrl+J starts their
  chords, so Join Lines is Ctrl+Shift+J, as in Sublime 4.

## Runtime state (Windows)
- Packages: `%APPDATA%\codelibre_text\data\Packages` (`User` inside); Sublime's `%APPDATA%\Sublime Text\Packages`
  is also read unless `import_sublime_packages` is false (its `Default` package and its `User/Package Control*.sublime-settings`,
  which list what Sublime has installed, are skipped).
- `.sublime-package` zips (ours in `data\Installed Packages`, Sublime's installed and shipped ones) are unpacked to
  `data\Cache\Packages` (at startup in a thread: `Editor::poll_unpacking` loads the packages again if it changed them),
  then read as plain folders (`package_archives.rs`, `PackagePaths::roots`); loose files win. Of what
  Sublime ships, syntaxes are only parents for `extends`. `ignored_packages` defaults to `Vintage`. Plugins see paths inside the archive
  (`ArchiveFinder` in `plugin_host.py`): Package Control depends on them and on `executable_path()` (see `docs/plugins.md`).
- Session (hot exit): `%APPDATA%\codelibre_text\data\Local\Session.sublime_session`, written on window close.
- Error log: `…\data\Local\Errors.log` (`FileErrorLog`; Help > Error Log). Errors the user is told about go through
  `Editor::record_errors` (log + `session_errors`, which Help > Report an Issue puts in the bug form, home folder as `~`).
- `CODELIBRE_TEXT_DATA=<folder>` uses that folder instead of all of the above, to try things without touching the
  real profile (setting `APPDATA` does not work: Windows answers the known folder).
- Plugin host modules are rewritten at every start to `%APPDATA%\codelibre_text\data\Lib\python` (`compat.py`: the
  standard library names newer Pythons dropped, applied before the plugins; `shims/`: `imp`, `asyncore`, `asynchat`,
  `distutils.*`, `pipes`, `cgi`, `imghdr`, `uu`, last on `sys.path` for Pythons that dropped them; and `certifi`,
  which Sublime ships for every host and `lsp_utils` imports undeclared).
- A `.sublime-package` added to or removed from our `Installed Packages` reloads the packages
  (`check_installed_packages`); `install_package_control` downloads Package Control there with `curl`.

## Pending work (read before starting new features)
- `docs/roadmap.md` — what to do next, in order (multiple cursors, the find panel toggles, multi-selected tabs and encodings done; display settings done, in five phases: phases 1 and 2, the status bar, the title and the painting, done 2026-12-02, phase 3, matching brackets, tags and the selection, phase 4a, the caret's shape and blinking, 2026-12-03, phase 4b, `block_caret`, 2026-12-06, and phase 4c, `hide_pointer_while_typing`, 2026-12-08; phase 5, font and layout, in six parts: 5a scrolling, 5b row height, 5c wrapping and tabs, 5d horizontal placement, 5e fonts and 5f `draw_unicode_bidi` (the bidi controls as labels, `entities::white_space`) done 2026-12-17 (`views/scrolling.rs`, `views/row_padding.rs`, `views/text_layout.rs`, `views/text_fonts.rs`, `gateways/system_fonts.rs`); point 5, small commands, next).
- `docs/plugins.md` — Python plugins: phases A, B and C done; phase B's core (call ids, timers, view events, quick / input panels,
  dialogs, resources, scratch views, output panels and their results, build systems, the input panel's view, statuses
  and regions drawn, query_context, command hooks, input handlers, command metadata, projects); clones, windows,
  completions, phantoms, groups, `create_io_panel`, `symbol_locations`, `export_to_html` and `reload_plugin` are done;
  since 2026-11-14 also plugins' edits in the undo history (our own since 2026-11-20), text input handlers in the palette's field, modifier keys,
  the console as a panel, the window's `is_*_visible`, `extract_scope` and `score_selector` as Sublime 4215 answers
  them, and the API 4215 has that ours lacked (checked by running Sublime with a throwaway profile and with Ghidra:
  "Checking against Sublime itself" there). Phase C has no unticked item left, and since 2026-11-15 neither has phase A
  (`show_popup_menu`, folding, the view's geometry, `TextSheet` / `ImageSheet`); phase B then got the minimap's glyphs,
  `toggle_tabs` / `toggle_menu` and output panels at once during events, and since 2026-11-21 the find and input panels
  and `build` (its last unticked item). Its "Missing:" notes were closed on 2026-11-21 (wrapped `bol` / `eol`, word
  separators, `move_to_limit_on_up_down`, side bar multi-selection, the image / open-file / console-input menus,
  the console's Python input). What Package Control still lacks are known limits, pending with the project's general
  work: "Known limits" at the end of `docs/plugins.md` (Sublime's profile packages, one Python, modules without a shim,
  the other modules of Sublime's `Default`).
- `docs/sublime-gap-analysis.md` — every Sublime command / setting not implemented yet, by feature.
- `docs/sublime-native-commands.md` — Sublime's native commands (from its binary, via Ghidra) with the arguments and
  settings each reads; check it before implementing a command so its arguments match Sublime's.

## Not implemented
By design no Python 3.3 or 3.8 host: every plugin runs on the
bundled 3.13 (the console runs Python there too).
Highlighting is skipped above 4 MB.
