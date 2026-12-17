//! Gateway interfaces: everything the use cases need from the outside world.
//!
//! They are declared here, in the Use Cases circle, and implemented in the outer circles
//! (Interface Adapters for file formats, Frameworks & Drivers for libraries and the OS).
//! This keeps the dependency arrows pointing inwards.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use entities::document::DocumentId;
use entities::encoding::Detection;
use entities::find::FindOptions;
use entities::find_in_files::{FileHits, PathFilter};
use entities::keymap::Keymap;
use entities::localization::{Catalog, Language};
use entities::menu::{ContextMenus, MenuItem, PaletteCommand};
use entities::meta_info::MetaPreference;
use entities::mousemap::Mousemap;
use entities::settings::SettingsLayers;
use entities::symbol::Symbol;
use serde_json::{Map, Value};

use crate::session::Session;

/// Where packages live: our own `Packages` folder and, if installed, Sublime Text's.
#[derive(Debug, Clone)]
pub struct PackagePaths {
    pub packages: PathBuf,
    pub sublime_packages: Option<PathBuf>,
    /// Where `.sublime-package` files are, in load order.
    pub archive_folders: Vec<ArchiveFolder>,
}

/// A folder of `.sublime-package` files and where the editor keeps them unpacked: a folder of
/// packages like any other, with less priority than the unpacked ones.
#[derive(Debug, Clone)]
pub struct ArchiveFolder {
    pub archives: PathBuf,
    pub unpacked: PathBuf,
    /// It belongs to Sublime Text, so it follows `import_sublime_packages`.
    pub sublime: bool,
    /// The packages that come with Sublime Text. Their tests are left out; their syntaxes are
    /// only parents for the packages' `extends`, the engine has its own for those languages.
    pub shipped: bool,
}

impl PackagePaths {
    /// The folders with one folder per package, in load order: what comes later wins.
    pub fn roots(&self, include_sublime: bool) -> Vec<PathBuf> {
        let unpacked = self
            .archive_folders
            .iter()
            .filter(|f| include_sublime || !f.sublime)
            .map(|f| f.unpacked.clone());
        let sublime = self
            .sublime_packages
            .iter()
            .filter(|_| include_sublime)
            .cloned();
        unpacked
            .chain(sublime)
            .chain([self.packages.clone()])
            .collect()
    }

    pub fn user_dir(&self) -> PathBuf {
        self.packages.join("User")
    }

    pub fn user_settings_file(&self) -> PathBuf {
        self.user_dir().join("Preferences.sublime-settings")
    }

    /// Expands Sublime variables used in command arguments (`${packages}`, `${platform}`, also
    /// without braces: Package Control opens `$packages/User/…`).
    pub fn expand(&self, path: &str) -> PathBuf {
        let packages = self.packages.to_string_lossy();
        let path = expand_variable(path, "packages", &packages);
        PathBuf::from(expand_variable(&path, "platform", platform_name()))
    }
}

/// Replaces `${name}` and `$name` (not followed by a letter, digit or `_`) with `value`.
pub fn expand_variable(text: &str, name: &str, value: &str) -> String {
    let text = text.replace(&format!("${{{name}}}"), value);
    let bare = format!("${name}");
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find(&bare) {
        let after = &rest[at + bare.len()..];
        out.push_str(&rest[..at]);
        if after.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
            out.push_str(&bare);
        } else {
            out.push_str(value);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Sublime's platform name, used in file names such as `Default (Windows).sublime-keymap`.
pub fn platform_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "OSX"
    } else {
        "Linux"
    }
}

pub struct DirectoryEntry {
    pub path: PathBuf,
    pub is_dir: bool,
}

pub trait FileSystemGateway {
    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>>;
    fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()>;
    fn modified(&self, path: &Path) -> Option<SystemTime>;
    fn exists(&self, path: &Path) -> bool;
    fn is_dir(&self, path: &Path) -> bool;
    /// Absolute, normalized form of a path (or the path itself if that fails).
    fn canonicalize(&self, path: &Path) -> PathBuf;
    fn list_dir(&self, path: &Path) -> Vec<DirectoryEntry>;
    /// Makes a folder, and the folders above it that are missing.
    fn create_dir(&self, path: &Path) -> std::io::Result<()>;
    /// Renames (or moves) a file or a folder.
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()>;
    /// Moves a file or a folder to the system's trash (the Recycle Bin), where the user can get it
    /// back: what Sublime's side bar deletes do (`send2trash`).
    fn move_to_trash(&self, path: &Path) -> std::io::Result<()>;
}

/// How serious a message dialog is (its icon).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageLevel {
    Info,
    Warning,
    Error,
}

/// The buttons of a message dialog, with their labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageButtons {
    Ok,
    OkCancel {
        ok: String,
        cancel: String,
    },
    YesNoCancel {
        yes: String,
        no: String,
        cancel: String,
    },
}

/// The button the user pressed: `Ok` is also "Yes"; closing the dialog is `Cancel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageAnswer {
    Ok,
    No,
    Cancel,
}

/// A modal message dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageDialog {
    pub level: MessageLevel,
    pub title: String,
    pub text: String,
    pub buttons: MessageButtons,
}

/// A kind of file a dialog offers (e.g. `Text files`, with `txt` and `md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

/// Native file pickers and message dialogs.
pub trait DialogGateway {
    /// Any file when `filters` is empty.
    fn pick_files(&self, start_dir: Option<&Path>, filters: &[FileFilter]) -> Vec<PathBuf>;
    fn pick_folder(&self, start_dir: Option<&Path>) -> Option<PathBuf>;
    fn pick_folders(&self, start_dir: Option<&Path>) -> Vec<PathBuf>;
    fn pick_save_path(
        &self,
        start_dir: Option<&Path>,
        file_name: &str,
        filters: &[FileFilter],
    ) -> Option<PathBuf>;
    /// Shows a message and waits for the user's answer.
    fn show_message(&self, dialog: &MessageDialog) -> MessageAnswer;
}

pub trait ClipboardGateway {
    fn read_text(&self) -> Result<String, String>;
    fn write_text(&self, text: &str) -> Result<(), String>;
}

/// Opens folders in the operating system's file manager and links in the default browser.
pub trait ShellGateway {
    fn open_in_file_manager(&self, path: &Path);
    /// Opens the folder of `file` with it selected, where the file manager can.
    fn select_in_file_manager(&self, file: &Path);
    fn open_url(&self, url: &str);
    /// The user's home folder, left out of bug reports (it holds their name).
    fn home_folder(&self) -> Option<PathBuf>;
}

/// The error log (`data\Local\Errors.log`): every error the user was told about, with its time,
/// for bug reports.
pub trait ErrorLogGateway {
    /// Adds the errors (each one or more lines) under the current time. Never fails: a log that
    /// cannot be written must not become another error.
    fn append(&self, errors: &[String]);
    fn path(&self) -> PathBuf;
}

/// Key and mouse bindings, menus and command palette entries read from packages.
pub struct UiResources {
    pub keymap: Keymap,
    pub mousemap: Mousemap,
    pub main_menu: Vec<MenuItem>,
    /// The right-click menus (`Context`, `Side Bar`, `Side Bar Mount Point`, `Tab Context`).
    pub context_menus: ContextMenus,
    pub palette: Vec<PaletteCommand>,
}

/// Sublime resources (`.sublime-settings`, `.sublime-keymap`, `.sublime-menu`, `.sublime-commands`).
pub trait ResourceGateway {
    fn paths(&self) -> &PackagePaths;
    /// All settings layers. Problems are appended to `errors`.
    fn load_settings(&self, errors: &mut Vec<String>) -> SettingsLayers;
    fn load_ui_resources(
        &self,
        include_sublime_packages: bool,
        errors: &mut Vec<String>,
    ) -> UiResources;
    /// The user's `Preferences.sublime-settings` as a JSON object.
    fn read_user_settings(&self) -> Map<String, Value>;
    fn write_user_settings(&self, values: &Map<String, Value>) -> Result<(), String>;
    /// Any other settings file (e.g. a plugin's `Foo.sublime-settings`), merged from every
    /// package in load order (`User` last). Problems are appended to `errors`.
    fn load_settings_file(
        &self,
        file_name: &str,
        include_sublime_packages: bool,
        errors: &mut Vec<String>,
    ) -> Map<String, Value>;
    /// The `User` package's copy of a settings file (what `save_settings` changes).
    fn read_user_settings_file(&self, file_name: &str) -> Map<String, Value>;
    fn write_user_settings_file(
        &self,
        file_name: &str,
        values: &Map<String, Value>,
    ) -> Result<(), String>;
    /// Contents of a built-in default resource (e.g. `Preferences.sublime-settings`).
    fn default_resource(&self, file_name: &str) -> Option<String>;
    /// Interface languages: the built-in ones plus those of `Localization/<language>.po` files in packages.
    fn languages(&self, include_sublime_packages: bool) -> Vec<Language>;
    /// Translations into `language`: the built-in ones, then every package's in load order (`User`
    /// last), later ones replacing earlier ones. Problems are appended to `errors`.
    fn load_translations(
        &self,
        language: &str,
        include_sublime_packages: bool,
        errors: &mut Vec<String>,
    ) -> Catalog;
    /// The operating system's language (e.g. `es-CL`), used when the `language` setting is `auto`.
    fn system_language(&self) -> Option<String>;
    /// Every package file whose name matches `pattern` (`*` and `?` wildcards), as resource names
    /// (`Packages/<package>/<path>`), in load order.
    fn find_resources(&self, pattern: &str, include_sublime_packages: bool) -> Vec<String>;
    /// The bytes of a resource named `Packages/<package>/<path>`.
    fn load_resource(&self, name: &str, include_sublime_packages: bool) -> Result<Vec<u8>, String>;
    /// Unpacks the `.sublime-package` files that changed. Problems are appended to `errors`.
    fn unpack_packages(&self, include_sublime_packages: bool, errors: &mut Vec<String>);
    /// The same, without waiting for it (the first start unpacks everything Sublime Text ships,
    /// which takes seconds). False when the gateway does not do that: the caller then unpacks
    /// with [`ResourceGateway::unpack_packages`].
    fn start_unpacking(&self, include_sublime_packages: bool) -> bool;
    /// `None` while the unpacking [`ResourceGateway::start_unpacking`] began goes on; once when
    /// it ends, whether the packages are to be loaded again (some were unpacked or removed, or
    /// one failed, which loading reports).
    fn poll_unpacking(&self) -> Option<bool>;
    /// A resource read as Sublime's relaxed JSON (e.g. a `.sublime-build`).
    fn load_json_resource(
        &self,
        name: &str,
        include_sublime_packages: bool,
    ) -> Result<Value, String>;
    /// The packages' `.tmPreferences` (TextMate metadata: `shellVariables`, symbol lists…), in
    /// load order. Problems are appended to `errors`.
    fn load_meta_preferences(
        &self,
        include_sublime_packages: bool,
        errors: &mut Vec<String>,
    ) -> Vec<MetaPreference>;
}

/// A piece of a line and its scope, e.g. `source.python string.quoted.double.python`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeSpan {
    pub range: std::ops::Range<usize>,
    pub scope: String,
}

/// A context of the syntax's parser at a point, outermost first: Sublime's `ContextStackFrame`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextFrame {
    /// The context's name in its syntax (`main`, `string`…; `anonymous context` for inline ones).
    pub context_name: String,
    /// The syntax's resource (`Packages/Python/Python.sublime-syntax`), empty for built-in ones.
    pub source_file: String,
}

/// A syntax, as `sublime.list_syntaxes()` describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxInfo {
    /// Its resource (`Packages/Python/Python.sublime-syntax`), or its name for built-in ones.
    pub path: String,
    pub name: String,
    pub hidden: bool,
    /// Its base scope (`source.python`).
    pub scope: String,
    /// The file extensions (and names) it is for.
    pub file_extensions: Vec<String>,
}

/// Syntax definitions and color schemes.
pub trait SyntaxGateway {
    /// Reloads syntaxes and color schemes from packages. Problems are appended to `errors`.
    fn reload(&mut self, include_sublime_packages: bool, errors: &mut Vec<String>);
    /// Syntax name for a file, from its name or its first line (`Plain Text` if unknown).
    fn detect(&self, path: &Path, first_line: &str) -> String;
    /// Resolves a syntax name or a `.sublime-syntax` path to a known syntax name.
    fn resolve(&self, name_or_path: &str) -> String;
    /// The resource a syntax is named by in a view's `syntax` setting
    /// (`Packages/JSON/JSON.sublime-syntax`); a built-in one gets the path Sublime's own has.
    fn syntax_path(&self, syntax: &str) -> String;
    /// The scope of a whole file in a syntax (`source.python`); what build `selector`s match.
    fn base_scope(&self, syntax: &str) -> String;
    fn syntax_names(&self) -> Vec<String>;
    fn color_scheme_names(&self) -> Vec<String>;
    /// Functions, classes, headings… of a document, for Goto Symbol.
    fn symbols(&self, document: DocumentId, text: &str, syntax: &str) -> Vec<Symbol>;
    /// The scopes of line `line` of `text` (lines end after `\n`), in order, covering the whole
    /// line. Ranges are bytes of the line. Nothing for a line past the end.
    fn line_scopes(
        &self,
        document: DocumentId,
        text: &str,
        syntax: &str,
        line: usize,
    ) -> Vec<ScopeSpan>;
    /// The scopes of the lines `lines` (as [`line_scopes`](Self::line_scopes) gives each; the range
    /// stops at the last line), from the highlighting cache: nothing is parsed again but what
    /// changed, and only those lines are copied.
    fn lines_scopes(
        &self,
        document: DocumentId,
        text: &str,
        syntax: &str,
        lines: Range<usize>,
    ) -> Vec<Vec<ScopeSpan>>;
    /// The scopes of every line (see [`lines_scopes`](Self::lines_scopes)).
    fn document_scopes(
        &self,
        document: DocumentId,
        text: &str,
        syntax: &str,
    ) -> Vec<Vec<ScopeSpan>> {
        self.lines_scopes(document, text, syntax, 0..usize::MAX)
    }
    /// The parser's contexts at byte `column` of line `line`, outermost first
    /// (`view.context_backtrace`).
    fn context_backtrace(
        &self,
        document: DocumentId,
        text: &str,
        syntax: &str,
        line: usize,
        column: usize,
    ) -> Vec<ContextFrame>;
    /// Every syntax loaded (`sublime.list_syntaxes()`), hidden ones too.
    fn syntax_infos(&self) -> Vec<SyntaxInfo>;
    /// The document was closed; cached data about it can go.
    fn forget(&self, document: DocumentId);
    /// Highlighting that failed since the last call (syntect panicked and the text went plain), for the error log.
    fn take_failures(&self) -> Vec<String> {
        Vec::new()
    }
    /// A color scheme's global colors (`foreground`, `background`, `caret`, `selection`…), as
    /// `"#rrggbb"` (or `"#rrggbbaa"` when not opaque): Sublime's `view.style()`.
    fn scheme_style(&self, scheme: &str) -> serde_json::Map<String, Value>;
    /// What a color scheme gives the scopes `scope` (several, space-separated, innermost last):
    /// `foreground` (the scheme's if no rule sets it), `background` when a rule sets it, and
    /// `bold` / `italic` / `underline` when true: Sublime's `view.style_for_scope()`.
    fn scope_style(&self, scheme: &str, scope: &str) -> serde_json::Map<String, Value>;
    /// The palette Sublime derives from a color scheme (`ui_info()["color_scheme"]["palette"]`):
    /// its global colors and `redish`, `orangish`…, the closest color it defines for each hue.
    fn scheme_palette(&self, scheme: &str) -> serde_json::Map<String, Value> {
        let _ = scheme;
        serde_json::Map::new()
    }
}

/// Hot-exit storage.
pub trait SessionGateway {
    fn load(&self) -> Option<Session>;
    fn save(&self, session: &Session) -> Result<(), String>;
}

/// A package with Python plugins: its name and its folders (ours and Sublime's can both have one).
#[derive(Debug, Clone, PartialEq)]
pub struct PluginPackage {
    pub name: String,
    pub dirs: Vec<PathBuf>,
}

/// What the plugin host needs to load the plugins.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginLoad {
    pub packages: Vec<PluginPackage>,
    /// Package Control 3's dependencies (`Packages/<dep>` with `dependency-metadata.json`, never
    /// migrated to libraries): the host puts the variant for its Python (`all`, `st3`…) on `sys.path`.
    pub dependencies: Vec<PathBuf>,
    /// `sublime.packages_path()`.
    pub packages_path: PathBuf,
    /// Where packages are unpacked and the folder of their archives: plugins there see the paths
    /// they would have inside the archive.
    pub archives: Vec<(PathBuf, PathBuf)>,
    /// The folder of the packages Sublime Text ships, if it is installed.
    pub shipped_packages: Option<PathBuf>,
    /// The `python_interpreter` setting; `None` finds one.
    pub interpreter: Option<String>,
}

/// Sublime's three kinds of commands (`TextCommand`, `WindowCommand`, `ApplicationCommand`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginCommandKind {
    Text,
    Window,
    Application,
}

impl PluginCommandKind {
    /// From the host's name for it: `text`, `window`, anything else an application command.
    pub fn from_name(name: &str) -> Self {
        match name {
            "text" => Self::Text,
            "window" => Self::Window,
            _ => Self::Application,
        }
    }
}

/// A message from the plugin host.
#[derive(Debug, Clone, PartialEq)]
pub enum PluginMessage {
    /// Plugin code calls the editor: a `sublime_api` function and its arguments.
    /// Answer it with [`PluginHostGateway::reply`].
    Call { function: String, args: Vec<Value> },
    /// Text that plugins printed.
    Log(String),
    /// The plugins are loaded: their commands, the events they listen to (e.g. `on_modified`,
    /// `on_load_async`), and a traceback for each plugin that failed.
    Loaded {
        commands: Vec<(String, PluginCommandKind)>,
        events: Vec<String>,
        errors: Vec<String>,
    },
    /// A command or event finished; `error` is its traceback if it failed.
    Done { error: Option<String> },
    /// The listeners' answer to a [`query`](PluginHostGateway::query) (`Null` when none answered).
    Answer(Value),
}

/// Runs Sublime Text plugins (Python) in a separate process. Every request is answered through
/// [`receive`](Self::receive): first any number of `Call`s and `Log`s, then `Loaded`, `Done` or `Answer`.
/// Between requests, timers and other threads of the plugins may call too
/// ([`try_receive`](Self::try_receive)).
pub trait PluginHostGateway {
    /// Asks the host to load the plugins, starting it when it is not running (or the interpreter
    /// changed). A running host keeps the packages whose files did not change, and their threads.
    /// True when the host started, so nothing of the plugins loaded before is left.
    fn load(&mut self, request: &PluginLoad) -> Result<bool, String>;
    /// Asks the host to run a plugin command on a view (text commands) or the window.
    fn run(
        &mut self,
        kind: PluginCommandKind,
        name: &str,
        args: &Value,
        view: Option<DocumentId>,
    ) -> Result<(), String>;
    /// Tells the listeners about a view event (`on_load`, `on_modified`…).
    fn event(&mut self, name: &str, view: DocumentId) -> Result<(), String>;
    /// Answers a panel a plugin opened: callback `id`, which answer (`select`, `highlight`, `done`,
    /// `change`, `cancel`) and its arguments.
    /// A line typed in the console's input, run as Python (`{"op": "console"}`); what it prints
    /// arrives as `Log` before `Done`.
    fn console(&mut self, code: &str) -> Result<(), String>;
    fn callback(&mut self, id: u64, name: &str, args: &Value) -> Result<(), String>;
    /// Asks the listeners something they answer (`on_query_context`, `on_text_command`,
    /// `on_window_command`; also `on_post_*_command`, which answer nothing): the event, its view
    /// (none for window events) and the event's other arguments. Finished by an `Answer`.
    fn query(&mut self, name: &str, view: Option<DocumentId>, args: &Value) -> Result<(), String>;
    /// The answer to the last `Call` that has not been answered yet.
    fn reply(&mut self, result: Result<Value, String>) -> Result<(), String>;
    /// Waits for the next message; an error means the host died or stopped answering.
    fn receive(&mut self) -> Result<PluginMessage, String>;
    /// The next message if there is one already (calls made outside a request); never waits.
    fn try_receive(&mut self) -> Result<Option<PluginMessage>, String>;
    fn stop(&mut self);
}

/// What a build runs.
#[derive(Debug, Clone, PartialEq)]
pub enum ProcessCommand {
    /// A line for the system's shell.
    Shell(String),
    /// A program and its arguments.
    Program(Vec<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProcessRequest {
    pub command: ProcessCommand,
    pub working_dir: Option<PathBuf>,
    /// Variables to set. `$NAME` and `%NAME%` in their values are the process's own environment.
    pub env: Vec<(String, String)>,
    /// Replaces `PATH`, expanded like `env`.
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProcessEvent {
    /// Text the process wrote to its stdout or stderr.
    Output(String),
    /// It ended; `None` when it has no exit code (it was killed).
    Finished(Option<i32>),
}

/// Runs one external process at a time (a build), without waiting for it.
pub trait ProcessGateway {
    /// Starts a process; events of an earlier one are dropped.
    fn start(&mut self, request: &ProcessRequest) -> Result<(), String>;
    /// What happened since the last call; never waits.
    fn poll(&mut self) -> Vec<ProcessEvent>;
    /// Kills the process and its children. It still reports `Finished`.
    fn kill(&mut self);
}

/// Downloads a file in the background (Package Control's installer).
pub trait DownloadGateway {
    /// Starts downloading `url` to `destination`, which appears only once complete. A download
    /// still running is forgotten.
    fn start(&mut self, url: &str, destination: &Path) -> Result<(), String>;
    /// The download that finished since the last call, once; never waits.
    fn poll(&mut self) -> Option<Result<(), String>>;
}

/// A font file: its bytes, and which face in it (a `.ttc` collection holds several).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFile {
    pub bytes: Vec<u8>,
    pub index: u32,
}

/// The faces of an installed font family (`font_face`): the regular one, and the bold, italic and
/// bold italic ones when the family has them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFaces {
    pub regular: FontFile,
    pub bold: Option<FontFile>,
    pub italic: Option<FontFile>,
    pub bold_italic: Option<FontFile>,
}

/// The system's installed fonts.
pub trait FontGateway {
    /// The family named `family` (case ignored), None when no installed font has that name.
    fn family(&mut self, family: &str) -> Option<FontFaces>;
}

/// Background list of the files in the open folders (for Goto Anything).
pub trait FileIndexGateway {
    fn rebuild(
        &mut self,
        folders: Vec<PathBuf>,
        folder_excludes: Vec<String>,
        file_excludes: Vec<String>,
    );
    /// Picks up a finished scan; true if the list changed.
    fn poll(&mut self) -> bool;
    fn files(&self) -> &[PathBuf];
    fn is_indexing(&self) -> bool;
}

/// What a Find in Files search reads ([`FileSearchGateway::start`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FileSearchRequest {
    /// Folders (searched with their subfolders) and files.
    pub roots: Vec<PathBuf>,
    pub filter: PathFilter,
    /// A valid, non-empty query.
    pub options: FindOptions,
    /// Lines shown around each match (`find_in_files_context_lines`).
    pub context_lines: usize,
    /// Files bigger than this are skipped (`find_in_files_max_file_size`; 0: no limit).
    pub max_file_size: u64,
    /// The text of open files, searched instead of what is on disk.
    pub open_texts: Vec<(PathBuf, String)>,
    /// How files are read (`fallback_encoding`): as opening them would.
    pub detection: Detection,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FileSearchEvent {
    /// How many files will be searched (first, once they are listed).
    Listed(usize),
    /// A file with matches, in path order.
    Found(FileHits),
    /// A file that could not be read.
    Failed(PathBuf, String),
    /// The search ended (not sent after `cancel`).
    Done,
}

/// Searches files in the background (Find in Files).
pub trait FileSearchGateway {
    /// Starts a search; one still running is cancelled.
    fn start(&mut self, request: FileSearchRequest);
    /// What the search found since the last call; never waits.
    fn poll(&mut self) -> Vec<FileSearchEvent>;
    fn cancel(&mut self);
}
