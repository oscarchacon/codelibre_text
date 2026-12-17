//! View models: ready-to-draw data built by the presenters. Views only read these.

use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use entities::command::Command;
use entities::document::DocumentId;
use entities::keymap::KeyCombo;
use entities::menu::ContextMenuTarget;
use entities::minihtml;
use entities::mousemap::Mousemap;
use entities::selection::Selection;

pub struct TabViewModel {
    /// The document's index in the window (for `UiEvent::ActivateTab` / `CloseTab`).
    pub index: usize,
    pub title: String,
    pub tooltip: String,
    pub dirty: bool,
    pub active: bool,
    /// One of its group's selected tabs (shown side by side with the active one).
    pub selected: bool,
    /// A preview (transient view): its title is in italics.
    pub transient: bool,
}

pub struct OpenFileViewModel {
    /// The document's index in the window (for `UiEvent::ActivateTab` / `CloseTab`).
    pub index: usize,
    /// The group it is in (the side bar lists them by group when there are several).
    pub group: usize,
    /// Its index among the group's tabs (for the tab's context menu).
    pub tab: usize,
    pub name: String,
    pub dirty: bool,
    pub active: bool,
}

pub enum TreeRowKind {
    Folder { expanded: bool, is_root: bool },
    File,
}

/// One visible row of the folder tree (already flattened and indented).
pub struct TreeRowViewModel {
    pub depth: usize,
    pub name: String,
    pub path: PathBuf,
    pub kind: TreeRowKind,
    pub active: bool,
    /// Selected in the side bar (a click, Ctrl / Shift + click): its menu is for all of them.
    pub selected: bool,
    /// `reveal_in_side_bar` asked to show this row: the view scrolls to it (once).
    pub reveal: bool,
}

pub struct SideBarViewModel {
    /// By group, then in tab order.
    pub open_files: Vec<OpenFileViewModel>,
    /// How many groups the window has.
    pub groups: usize,
    pub folders: Vec<TreeRowViewModel>,
}

pub struct StatusBarViewModel {
    /// e.g. `Line 3, Column 7; 5 characters selected`.
    pub position: String,
    /// A plugin put the view in overwrite mode (`view.set_overwrite_status`).
    pub overwrite: bool,
    /// What plugins show for the active view (`view.set_status`), in key order.
    pub plugin_statuses: Vec<String>,
    pub message: Option<String>,
    /// The file's details on the right, each `None` when it is hidden (`show_indentation`,
    /// `show_line_endings`, `show_encoding`, `show_syntax`) or there is no text view. A click on
    /// the first three opens their menu, on the syntax the palette.
    pub indentation: Option<String>,
    pub line_ending: Option<String>,
    pub encoding: Option<String>,
    pub syntax: Option<String>,
}

#[derive(Clone, PartialEq)]
pub struct MenuEntryViewModel {
    pub caption: String,
    /// The `id` packages extend it by (`"preferences"`, `"help"`…).
    pub id: Option<String>,
    pub separator: bool,
    pub shortcut: Option<String>,
    /// The key of `shortcut`, unless it is a chord (native menus take one key).
    pub key: Option<KeyCombo>,
    /// `Some(checked)` for checkbox items.
    pub checked: Option<bool>,
    pub enabled: bool,
    pub command: Option<Command>,
    pub children: Vec<MenuEntryViewModel>,
}

/// The open context menu: what it was opened on (a view draws it only over that) and its entries.
/// A plugin's menu (`view.show_popup_menu`), drawn at the mouse.
#[derive(Clone, PartialEq, Debug)]
pub struct PopupMenuViewModel {
    /// New for every menu shown (the view places each at the mouse once).
    pub serial: u64,
    pub items: Vec<String>,
}

#[derive(Clone, PartialEq)]
pub struct ContextMenuViewModel {
    pub target: ContextMenuTarget,
    pub entries: Vec<MenuEntryViewModel>,
}

/// The menu bar of macOS: the application menu first (About, Preferences, the system's Services /
/// Hide items, Quit), then the main menu without the entries moved there.
#[derive(Clone, PartialEq)]
pub struct MacMenuViewModel {
    pub app_name: String,
    pub about: Option<MenuEntryViewModel>,
    pub preferences: Option<MenuEntryViewModel>,
    pub services: String,
    pub hide: String,
    pub hide_others: String,
    pub show_all: String,
    pub quit: Option<MenuEntryViewModel>,
    pub menus: Vec<MenuEntryViewModel>,
}

pub struct QuickPanelItemViewModel {
    pub caption: String,
    /// The lines under the caption (a plugin's may be styled and have links).
    pub details: Vec<minihtml::Line>,
    pub hint: String,
    /// A letter shown in a badge before the caption; empty for none.
    pub kind: String,
}

pub struct QuickPanelViewModel {
    pub placeholder: String,
    /// A click outside does not close the panel.
    pub keep_open: bool,
    /// Shown instead of the list when nothing matches.
    pub no_matches: String,
    pub query: String,
    pub selected: usize,
    pub items: Vec<QuickPanelItemViewModel>,
    /// Focus the query field (with the caret after any preset text, e.g. `:`).
    pub take_focus: bool,
    /// Items in the monospace font (a plugin's `sublime.MONOSPACE_FONT`).
    pub monospace: bool,
    /// Whether accepting a plugin item includes the current modifier-key event.
    pub wants_event: bool,
    /// A text input handler is being asked in the palette's existing query field.
    pub text_input: bool,
    /// The text handler's selection, with its document revision, for syncing the reused field.
    pub input_selection: Option<(u64, u64, usize, usize)>,
    /// An input handler asks in it: see [`CommandInputViewModel`].
    pub input: Option<CommandInputViewModel>,
}

/// A panel an input handler asks in, as part of the command palette.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandInputViewModel {
    /// The command, then what was answered before, drawn above the field.
    pub breadcrumb: Vec<String>,
    /// Backspace in the empty field sends [`UiEvent::PluginPanelBack`].
    ///
    /// [`UiEvent::PluginPanelBack`]: crate::controllers::ui_controller::UiEvent::PluginPanelBack
    pub can_go_back: bool,
    /// The handler's preview, drawn under the field.
    pub preview: Vec<minihtml::Line>,
}

pub struct InputPanelViewModel {
    /// The panel's view, so the caret of a closed panel is not taken for this one's.
    pub id: u64,
    pub caption: String,
    pub text: String,
    /// In chars. The view moves its caret here when `selection_revision` changes.
    pub selection: (usize, usize),
    pub selection_revision: u64,
    pub take_focus: bool,
    /// An input handler asks in it: see [`CommandInputViewModel`].
    pub input: Option<CommandInputViewModel>,
}

/// The font a view's text is drawn in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FontViewModel {
    /// `font_face`: an installed family's name; empty for the default font (also drawn when no
    /// installed font has the name).
    pub face: String,
    /// `font_options` `"no_bold"` / `"no_italic"`: the color scheme's bold / italic text drawn
    /// regular.
    pub no_bold: bool,
    pub no_italic: bool,
}

/// The output panel shown at the bottom (a build's or a plugin's output).
pub struct OutputPanelViewModel {
    pub id: DocumentId,
    pub name: String,
    /// The console's input field (Python): its text, and whether it takes the focus now. `None`
    /// for other panels.
    pub console_input: Option<(String, bool)>,
    /// The end of the panel's text (at most [`presenters::output_panel::MAX_LINES`] lines).
    ///
    /// [`presenters::output_panel::MAX_LINES`]: crate::presenters::output_panel::MAX_LINES
    pub text: String,
    pub font_size: f32,
    pub font: FontViewModel,
    /// The view's `word_wrap` setting (long lines wrap instead of scrolling sideways).
    pub word_wrap: bool,
    /// The line of the panel's text that `text` starts with.
    pub first_line: usize,
    /// The char of the panel's text that `text` starts with.
    pub first_char: usize,
    /// The line of `text` of the result visited last.
    pub current_line: Option<usize>,
    /// Changes when a result is visited: the view scrolls to it.
    pub result_revision: u64,
    /// The panel's highlighting, when its view has a syntax (`assign_syntax`, the `syntax`
    /// setting): LSP's and SublimeLinter's panels have their own.
    pub highlight: Option<OutputPanelHighlight>,
    /// What is selected in the panel's view (a plugin's `view.sel()`), as bytes of `text`.
    pub selections: Vec<Range<usize>>,
    /// The panel's view currently has focus; only then is its collapsed selection drawn.
    pub focused: bool,
    /// Give the output-panel view keyboard focus on this frame.
    pub take_focus: bool,
    /// The collapsed selection's char index in `text`, shown as a caret when focused.
    pub caret: Option<usize>,
}

/// What the syntax engine needs to highlight an output panel. It highlights the whole text (its
/// cache is per view and grows with appends), of which the panel shows the part from `start`.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputPanelHighlight {
    pub document: DocumentId,
    pub syntax: String,
    pub color_scheme: String,
    pub full_text: String,
    /// The byte of `full_text` where the panel's `text` starts.
    pub start: usize,
}

pub struct FindPanelViewModel {
    pub query: String,
    pub replacement: String,
    pub replace_mode: bool,
    /// Find in Files: the "Where" field shows.
    pub in_files: bool,
    pub where_text: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub wrap: bool,
    /// Shown with the replace field.
    pub preserve_case: bool,
    pub in_selection: bool,
    pub highlight_matches: bool,
    /// Find in Files' "Use Buffer": the results go to a tab.
    pub use_buffer: bool,
    /// e.g. `4 matches`, or the regex error.
    pub status: String,
    pub has_error: bool,
    pub focus_requested: bool,
}

/// One pane of the window's layout: its tabs and the document it shows.
pub struct GroupViewModel {
    pub group: usize,
    /// Where it is, as fractions of the editor area: `[left, top, right, bottom]`.
    pub rect: [f32; 4],
    /// It has the focus.
    pub active: bool,
    /// Its tab bar is drawn (`toggle_tabs`).
    pub show_tabs: bool,
    pub tabs: Vec<TabViewModel>,
    /// The documents it shows side by side, in tab order: its selected tabs (usually only its
    /// active one). None when it has no documents.
    pub editors: Vec<EditorViewModel>,
}

/// A fold arrow in the gutter: on a line (0-based) that heads a block or starts a fold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldButtonViewModel {
    pub line: usize,
    /// Its block is folded (the arrow points right, and shows always).
    pub folded: bool,
}

pub struct EditorViewModel {
    pub document: DocumentId,
    pub group: usize,
    /// The document of the focused group: it takes the keyboard focus. Clicking another group's
    /// text gives that group the focus.
    pub active: bool,
    pub read_only: bool,
    pub syntax: String,
    pub color_scheme: String,
    pub selection: Selection,
    /// Selections besides the primary one (Ctrl+D); the view paints them itself.
    pub extra_selections: Vec<Selection>,
    pub selection_revision: u64,
    /// Font size in points (Sublime's unit).
    pub font_size: f32,
    pub font: FontViewModel,
    pub tab_size: usize,
    pub word_wrap: bool,
    /// `wrap_width` (columns; 0: the view's width) and `wrap_width_style`: with `"min"` the
    /// view's width when it is narrower, with `"constant"` (the default) always `wrap_width`.
    pub wrap_width: usize,
    pub wrap_width_min: bool,
    /// `indent_subsequent_lines`: a wrapped line's next rows start at its indentation.
    pub indent_subsequent_lines: bool,
    pub line_numbers: bool,
    pub highlight_line: bool,
    /// How the carets are drawn: `caret_style`, `caret_extra_width`, `_top`, `_bottom`.
    pub caret: CaretViewModel,
    /// `hide_pointer_while_typing`: typing in the text hides the pointer until it moves.
    pub hide_pointer_while_typing: bool,
    /// The lines (0-based) of every selection's caret: highlighted as these settings say.
    pub caret_lines: Vec<usize>,
    /// `highlight_gutter`: the gutter of the caret lines gets the line highlight color.
    pub highlight_gutter: bool,
    /// `highlight_line_number`: their numbers are drawn brighter.
    pub highlight_line_number: bool,
    /// `relative_line_numbers` (with a single selection): numbers count from the caret's line,
    /// which shows its own.
    pub relative_line_numbers: bool,
    pub scroll_past_end: bool,
    /// `scroll_context_lines`: the lines kept in sight above and below the caret when a
    /// selection change scrolls to it (Sublime's default, 0: the caret's own line).
    pub scroll_context_lines: usize,
    /// `scroll_speed`: the mouse wheel's multiplier; 0 scrolls at once, not smoothly.
    pub scroll_speed: f32,
    /// `line_padding_top` / `line_padding_bottom`: pixels added above and below the glyphs of
    /// every row (never negative).
    pub line_padding: (f32, f32),
    /// `margin`: pixels between the gutter and the text (not negative here; Sublime's default 4).
    pub margin: f32,
    /// `draw_centered`: the text centered in the view, `wrap_width` columns wide when
    /// `word_wrap` has one, else as wide as its longest line.
    pub draw_centered: bool,
    pub rulers: Vec<RulerViewModel>,
    /// The spaces and tabs `draw_white_space` draws (chars), on the lines around the visible ones.
    pub white_space: Vec<usize>,
    /// How control characters, Unicode white space and the bidi controls are drawn: as a label in
    /// a box (`control_character_style`, `draw_unicode_white_space`, `draw_unicode_bidi`), the bidi
    /// controls hidden when not; the view finds them as it lays out.
    pub control_characters: entities::white_space::ControlCharacters,
    /// `draw_indent_guides` / `indent_guide_options`: the guides on the lines around the visible ones.
    pub indent_guides: Vec<entities::indent_guides::Guide>,
    /// `indent_guide_options` has `solid` (else they are stippled).
    pub solid_guides: bool,
    /// `inactive_sheet_dimming` on a view whose group does not have the focus.
    pub dimmed: bool,
    /// `match_brackets`: the brackets the caret is next to or inside (`content`), underlined.
    pub matched_brackets: Option<entities::matching::BracketPair>,
    /// `match_tags`: the names of the tags the caret is in (or of the element around an empty
    /// one) and of the tags they match.
    pub matched_tags: Option<entities::matching::TagPair>,
    /// `match_selection`: the other occurrences of the selected word (chars), outlined.
    pub selection_matches: Vec<Range<usize>>,
    /// Enter is handled by the `auto_indent` text command instead of the widget.
    pub auto_indent: bool,
    /// Byte ranges to highlight (find panel matches).
    pub find_matches: Vec<Range<usize>>,
    /// Regions plugins marked (`view.add_regions`), except hidden ones.
    pub regions: Vec<RegionViewModel>,
    /// A plugin's `view.show`: the char to scroll to, whether centered, and a counter that
    /// changes with each request.
    pub show: Option<(usize, bool, u64)>,
    /// A plugin's `set_viewport_position`: the layout point to scroll to the top left, and the
    /// `show` revision it came with.
    pub scroll_to: Option<((f32, f32), u64)>,
    /// Folded regions (chars), sorted and apart: hidden, a "…" marker in their place.
    pub folds: Vec<(usize, usize)>,
    /// The gutter's fold arrows on the lines around the visible ones; `None` without the
    /// `fold_buttons` setting (no column for them).
    pub fold_buttons: Option<Vec<FoldButtonViewModel>>,
    /// Only the arrows of folded blocks show unless the mouse is over the gutter.
    pub fade_fold_buttons: bool,
    /// An HTML or image sheet: its tab shows this instead of the text.
    pub sheet: Option<SheetViewModel>,
    pub take_focus: bool,
    /// A plugin's popup on this view.
    pub popup: Option<PopupViewModel>,
    /// Plugins' phantoms, by position.
    pub phantoms: Vec<PhantomViewModel>,
    /// Some plugin listens to `on_hover`: the view reports where the mouse rests.
    pub report_hover: bool,
    pub auto_complete: Option<AutoCompleteViewModel>,
    /// The minimap right of the text, unless `toggle_minimap` hid it.
    pub minimap: Option<MinimapViewModel>,
    /// The mouse bindings, for the presses in the text (`mouse_controller::press_action`).
    pub mousemap: Rc<Mousemap>,
}

/// A ruler (`rulers`: a column, or `[column, style, width]`; `ruler_style` and `ruler_width`
/// otherwise).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RulerViewModel {
    pub column: usize,
    pub style: RulerStyle,
    /// In pixels.
    pub width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulerStyle {
    /// Dots one pixel apart (the default).
    Dotted,
    /// Dashes.
    Stippled,
    Solid,
}

/// The minimap's settings (Sublime's `always_show_minimap_viewport` and `draw_minimap_border`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MinimapViewModel {
    /// The box of the visible part is drawn always, not only while the mouse is over the minimap.
    pub always_show_viewport: bool,
    /// That box has a border (the color scheme's `minimap_border`).
    pub draw_border: bool,
    /// `minimap_horizontal_scrolling`: the minimap scrolls sideways with the text.
    pub horizontal_scrolling: bool,
}

/// minihtml as the view draws it: its boxes, and the bytes of its images by `src` (those that
/// could be read).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HtmlViewModel {
    pub block: minihtml::Block,
    pub images: Vec<(String, std::rc::Rc<Vec<u8>>)>,
}

/// What an HTML or image sheet shows in place of the text.
#[derive(Debug, Clone, PartialEq)]
pub enum SheetViewModel {
    Html(HtmlViewModel),
    /// A picture file; `bytes` is `None` when it cannot be read.
    Image {
        src: String,
        bytes: Option<std::rc::Rc<Vec<u8>>>,
    },
}

/// The auto-complete list, under the typed word.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoCompleteViewModel {
    /// The char where the typed word starts: the list opens below it.
    pub location: usize,
    /// The first rows (a long list is cut: typing narrows it).
    pub items: Vec<CompletionViewModel>,
    pub selected: usize,
    /// The selected completion's `details` (minihtml), shown under the list.
    pub details: Vec<minihtml::Line>,
    pub details_html: HtmlViewModel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompletionViewModel {
    pub trigger: String,
    /// Chars of `trigger` the typed text matched (drawn highlighted).
    pub matched: Vec<usize>,
    pub annotation: String,
    /// The badge's letter (empty: no badge) and the kind's name.
    pub kind_letter: String,
    pub kind_name: String,
    /// Sublime's `KindId`, which picks the badge's color.
    pub kind_id: u8,
}

/// A plugin's popup (`view.show_popup`), its minihtml read into lines.
#[derive(Debug, Clone, PartialEq)]
pub struct PopupViewModel {
    /// The char it points at: it opens below it.
    pub location: usize,
    pub lines: Vec<minihtml::Line>,
    pub html: HtmlViewModel,
    /// In pixels.
    pub max_width: f32,
    pub max_height: f32,
    /// It goes when the mouse moves away from it (`HIDE_ON_MOUSE_MOVE*`).
    pub hide_on_mouse_move_away: bool,
}

/// A plugin's phantom (`view.add_phantom`): `LAYOUT_INLINE` at its point (the text after it moves
/// aside), `LAYOUT_BELOW` / `LAYOUT_BLOCK` under its line (the lines after it move down).
#[derive(Debug, Clone, PartialEq)]
pub struct PhantomViewModel {
    pub id: u64,
    pub point: usize,
    pub lines: Vec<minihtml::Line>,
    pub html: HtmlViewModel,
    pub layout: PhantomLayout,
}

/// Sublime's `LAYOUT_INLINE`, `LAYOUT_BELOW` and `LAYOUT_BLOCK`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhantomLayout {
    /// In the line, at its point.
    Inline,
    /// Under its line, starting at the point's column.
    Below,
    /// Under its line, at the left edge.
    Block,
}

/// How a plugin's region set is drawn (from Sublime's `DRAW_*` flags).
#[derive(Debug, Clone, PartialEq)]
pub struct RegionViewModel {
    /// Char ranges, sorted by start.
    pub ranges: Vec<Range<usize>>,
    /// The color comes from this scope in the color scheme (the view resolves it).
    pub scope: String,
    /// Gutter icon on each region's first line: `dot`, `circle`, `bookmark`… (any other name is drawn as a dot).
    pub icon: String,
    /// The picture of an icon that is a resource (`Packages/…/x.png`), tinted with the region's color.
    pub icon_image: Option<std::rc::Rc<Vec<u8>>>,
    pub fill: bool,
    /// Drawn on the minimap too (no `HIDE_ON_MINIMAP`).
    pub on_minimap: bool,
    pub outline: bool,
    pub underline: Option<Underline>,
    /// Empty regions are drawn (as a bar where the caret would be).
    pub draw_empty: bool,
    /// `DRAW_EMPTY_AS_OVERWRITE`: an empty region is drawn as a block, like an overwrite caret.
    pub overwrite_empty: bool,
    /// The set's key (a link in its annotations tells it).
    pub key: String,
    /// Annotations, by the start of their region: shown at the right of that line.
    pub annotations: Vec<AnnotationViewModel>,
    /// The plugin's `annotation_color` (empty: the scope's color).
    pub annotation_color: String,
}

/// One annotation of a region (`add_regions(annotations=…)`), its minihtml read into lines.
#[derive(Debug, Clone, PartialEq)]
pub struct AnnotationViewModel {
    pub point: usize,
    pub lines: Vec<minihtml::Line>,
    pub html: HtmlViewModel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Underline {
    Solid,
    Stippled,
    Squiggly,
}

pub enum DialogViewModel {
    SaveChanges { document_name: String },
    ExitWithUnsavedChanges,
}

pub struct AboutViewModel {
    pub version: &'static str,
    pub packages: String,
    pub sublime_packages: Option<String>,
}

/// How `caret_style` makes the carets blink (Sublime 4215, measured on Windows: half periods of
/// 530 ms, the system's caret blink time).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaretBlink {
    /// `solid` (the default) and `wide`: always shown.
    #[default]
    Solid,
    /// `blink`: on and off.
    Blink,
    /// `smooth`: on and off, fading quickly at each change.
    Smooth,
    /// `phase`: fading in and out all the time.
    Phase,
}

/// The carets' shape and blinking, from the view's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaretViewModel {
    pub blink: CaretBlink,
    /// Pixels wide: 1 + `caret_extra_width`, one more with `caret_style: "wide"`.
    pub width: f32,
    /// `caret_extra_top` / `caret_extra_bottom`: pixels past the row's top and bottom.
    pub extra_top: f32,
    pub extra_bottom: f32,
    /// `block_caret`: a box over the next char (the row's height, `extra_*` and `width` ignored),
    /// or with a selection a line under its char next to the head.
    pub block: bool,
}

impl Default for CaretViewModel {
    fn default() -> Self {
        Self {
            blink: CaretBlink::Solid,
            width: 2.0,
            extra_top: 4.0,
            extra_bottom: 4.0,
            block: false,
        }
    }
}
