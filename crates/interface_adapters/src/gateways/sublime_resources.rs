//! [`ResourceGateway`] for Sublime Text's settings, key bindings, menus and command palette files.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use entities::command::Command;
use entities::keymap::{Binding, KeyCombo, Keymap};
use entities::localization::{normalize_language_code, Catalog, Language};
use entities::menu::{merge_menu, ContextMenus, MenuItem, PaletteCommand};
use entities::meta_info::MetaPreference;
use entities::mousemap::{MouseBinding, MouseModifiers, Mousemap};
use entities::settings::SettingsLayers;
use serde_json::{Map, Value};
use use_cases::gateways::{platform_name, PackagePaths, ResourceGateway, UiResources};
use use_cases::project::matches_pattern;

use super::package_files::{find_resources, is_in_default_package, resource_name, resource_path};
use super::{builtin_resources, package_archives, plist, po_file, sublime_json};

const PREFERENCES: &str = "Preferences.sublime-settings";

type Waker = Arc<dyn Fn() + Send + Sync>;

/// Package Control's settings file.
const PACKAGE_CONTROL_SETTINGS: &str = "Package Control.sublime-settings";
/// What is adopted from Sublime's own Package Control settings: where packages come from.
const ADOPTED_FROM_SUBLIME: &[&str] = &["channels", "repositories"];

pub struct SublimeResourceGateway {
    paths: PackagePaths,
    system_language: Option<String>,
    waker: Option<Waker>,
    /// Answers once when the thread of `start_unpacking` ends.
    unpacking: RefCell<Option<Receiver<bool>>>,
}

impl SublimeResourceGateway {
    pub fn new(paths: PackagePaths) -> Self {
        let _ = std::fs::create_dir_all(paths.user_dir());
        Self {
            paths,
            system_language: None,
            waker: None,
            unpacking: RefCell::new(None),
        }
    }

    /// Makes `start_unpacking` unpack in a thread, which runs `waker` when it ends so the
    /// window loads the packages at once. Without it the packages are unpacked when loaded.
    pub fn with_background_unpacking(mut self, waker: Waker) -> Self {
        self.waker = Some(waker);
        self
    }

    /// The operating system's language, read by the caller (it is not a file).
    pub fn with_system_language(mut self, language: Option<String>) -> Self {
        self.system_language = language;
        self
    }

    /// `Localization/<language>.po` files of every package, in load order.
    fn translation_files(&self, include_sublime: bool) -> Vec<PathBuf> {
        find_resources(&self.paths, include_sublime, |n| n.ends_with(".po"))
            .into_iter()
            .filter(|p| {
                p.parent()
                    .and_then(|d| d.file_name())
                    .is_some_and(|d| d == "Localization")
            })
            .collect()
    }

    /// Built-in file followed by the matching files of every package (except Sublime's `Default`).
    fn sources(
        &self,
        include_sublime: bool,
        builtin: &str,
        matches: impl Fn(&str) -> bool,
    ) -> Vec<(String, String)> {
        let mut sources = vec![("Default".to_string(), builtin.to_string())];
        for path in find_resources(&self.paths, include_sublime, matches) {
            if is_in_default_package(&path) {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path) {
                sources.push((path.display().to_string(), text));
            }
        }
        sources
    }
}

impl ResourceGateway for SublimeResourceGateway {
    fn paths(&self) -> &PackagePaths {
        &self.paths
    }

    fn load_settings(&self, errors: &mut Vec<String>) -> SettingsLayers {
        let mut layers = SettingsLayers::default();
        let mut add = |origin: &str, text: &str, layers: &mut SettingsLayers, name: &str| {
            match sublime_json::parse(text) {
                Ok(value) => {
                    let platform_prefs =
                        format!("Preferences ({}).sublime-settings", platform_name());
                    if name == "Preferences.sublime-settings" || name == platform_prefs {
                        layers.add_preferences(&value);
                    } else {
                        layers.add_syntax_layer(name.trim_end_matches(".sublime-settings"), value);
                    }
                }
                Err(e) => errors.push(format!("{origin}: {e}")),
            }
        };
        add(
            "Default",
            builtin_resources::PREFERENCES,
            &mut layers,
            "Preferences.sublime-settings",
        );
        if platform_name() == "OSX" {
            add(
                "Default",
                builtin_resources::OSX_PREFERENCES,
                &mut layers,
                "Preferences (OSX).sublime-settings",
            );
        }

        // The user decides whether Sublime Text's own packages are read too.
        let include_sublime = self
            .read_user_settings()
            .get("import_sublime_packages")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        for path in find_resources(&self.paths, include_sublime, |n| {
            n.ends_with(".sublime-settings")
        }) {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            if let Ok(text) = std::fs::read_to_string(&path) {
                add(&path.display().to_string(), &text, &mut layers, &name);
            }
        }
        layers
    }

    fn load_ui_resources(&self, include_sublime: bool, errors: &mut Vec<String>) -> UiResources {
        let platform_keymap = format!("Default ({}).sublime-keymap", platform_name());
        let mut keymap = Keymap::default();
        for (origin, text) in self.sources(include_sublime, builtin_resources::KEYMAP, |n| {
            n == "Default.sublime-keymap" || n == platform_keymap
        }) {
            match sublime_json::parse(&text) {
                Ok(Value::Array(items)) => items
                    .iter()
                    .filter_map(parse_binding)
                    .for_each(|b| keymap.add(b)),
                Ok(_) => {}
                Err(e) => errors.push(format!("{origin}: {e}")),
            }
        }

        let platform_mousemap = format!("Default ({}).sublime-mousemap", platform_name());
        let mut mousemap = Mousemap::default();
        for (origin, text) in self.sources(include_sublime, builtin_resources::MOUSEMAP, |n| {
            n == "Default.sublime-mousemap" || n == platform_mousemap
        }) {
            if let Err(e) = add_mouse_bindings(&mut mousemap, &text) {
                errors.push(format!("{origin}: {e}"));
            }
        }

        let mut menu = |builtin: &str, file: &str| {
            let mut menu = Vec::new();
            for (origin, text) in self.sources(include_sublime, builtin, |n| n == file) {
                match sublime_json::parse(&text) {
                    Ok(Value::Array(items)) => merge_menu(
                        &mut menu,
                        items.iter().filter_map(parse_menu_item).collect(),
                    ),
                    Ok(_) => {}
                    Err(e) => errors.push(format!("{origin}: {e}")),
                }
            }
            menu
        };
        let main_menu = menu(builtin_resources::MAIN_MENU, "Main.sublime-menu");
        let context_menus = ContextMenus {
            text: menu(builtin_resources::CONTEXT_MENU, "Context.sublime-menu"),
            side_bar: menu(builtin_resources::SIDE_BAR_MENU, "Side Bar.sublime-menu"),
            mount_point: menu(
                builtin_resources::MOUNT_POINT_MENU,
                "Side Bar Mount Point.sublime-menu",
            ),
            tab: menu(
                builtin_resources::TAB_CONTEXT_MENU,
                "Tab Context.sublime-menu",
            ),
            widget: menu(
                builtin_resources::WIDGET_CONTEXT_MENU,
                "Widget Context.sublime-menu",
            ),
            tab_side_bar: menu(
                builtin_resources::TAB_SIDEBAR_CONTEXT_MENU,
                "Tab Sidebar Context.sublime-menu",
            ),
            console_input: menu(
                builtin_resources::CONSOLE_INPUT_CONTEXT_MENU,
                "Console Input Widget Context.sublime-menu",
            ),
            image: menu(
                builtin_resources::IMAGE_CONTEXT_MENU,
                "Image Context.sublime-menu",
            ),
            encoding: menu(builtin_resources::ENCODING_MENU, "Encoding.sublime-menu"),
            indentation: menu(
                builtin_resources::INDENTATION_MENU,
                "Indentation.sublime-menu",
            ),
            line_endings: menu(
                builtin_resources::LINE_ENDINGS_MENU,
                "Line Endings.sublime-menu",
            ),
        };

        let mut palette = Vec::new();
        for (origin, text) in
            self.sources(include_sublime, builtin_resources::PALETTE_COMMANDS, |n| {
                n.ends_with(".sublime-commands")
            })
        {
            match sublime_json::parse(&text) {
                Ok(Value::Array(items)) => {
                    palette.extend(items.iter().filter_map(parse_palette_command))
                }
                Ok(_) => {}
                Err(e) => errors.push(format!("{origin}: {e}")),
            }
        }

        UiResources {
            keymap,
            mousemap,
            main_menu,
            context_menus,
            palette,
        }
    }

    fn read_user_settings(&self) -> Map<String, Value> {
        self.read_user_settings_file(PREFERENCES)
    }

    fn write_user_settings(&self, values: &Map<String, Value>) -> Result<(), String> {
        self.write_user_settings_file(PREFERENCES, values)
    }

    fn load_settings_file(
        &self,
        file_name: &str,
        include_sublime: bool,
        errors: &mut Vec<String>,
    ) -> Map<String, Value> {
        let stem = file_name.trim_end_matches(".sublime-settings");
        let platform_file = format!("{stem} ({}).sublime-settings", platform_name());
        let mut values = Map::new();
        // Package Control's own settings say what is installed in a profile (`installed_packages`,
        // which it installs again where missing): Sublime's are about Sublime's `Installed Packages`,
        // not ours, so they are not adopted. Only where packages come from is (`ADOPTED_FROM_SUBLIME`:
        // custom channels and repositories); our `User` file, read later, still wins.
        let sublime_user = self.paths.sublime_packages.as_ref().map(|p| p.join("User"));
        let foreign = |path: &Path| {
            stem.starts_with("Package Control")
                && sublime_user
                    .as_ref()
                    .is_some_and(|user| path.starts_with(user))
        };
        for path in find_resources(&self.paths, include_sublime, |n| {
            n == file_name || n == platform_file
        }) {
            let foreign = foreign(&path);
            if is_in_default_package(&path) || (foreign && file_name != PACKAGE_CONTROL_SETTINGS) {
                continue;
            }
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| sublime_json::parse(&text).map_err(|e| e.to_string()));
            match parsed {
                Ok(Value::Object(map)) if foreign => values.extend(
                    map.into_iter()
                        .filter(|(key, _)| ADOPTED_FROM_SUBLIME.contains(&key.as_str())),
                ),
                Ok(Value::Object(map)) => values.extend(map),
                Ok(_) => {}
                Err(e) => errors.push(format!("{}: {e}", path.display())),
            }
        }
        values
    }

    fn read_user_settings_file(&self, file_name: &str) -> Map<String, Value> {
        std::fs::read_to_string(self.paths.user_dir().join(file_name))
            .ok()
            .and_then(|text| sublime_json::parse(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default()
    }

    fn write_user_settings_file(
        &self,
        file_name: &str,
        values: &Map<String, Value>,
    ) -> Result<(), String> {
        let path = self.paths.user_dir().join(file_name);
        let text = serde_json::to_string_pretty(values).map_err(|e| e.to_string())?;
        std::fs::write(&path, text + "\n").map_err(|e| format!("{}: {e}", path.display()))
    }

    fn default_resource(&self, file_name: &str) -> Option<String> {
        if file_name == "Preferences.sublime-settings" {
            Some(builtin_resources::PREFERENCES.to_string())
        } else if Path::new(file_name)
            .extension()
            .is_some_and(|e| e == "sublime-keymap")
        {
            Some(builtin_resources::KEYMAP.to_string())
        } else if let Some((_, text)) = builtin_resources::MOUSEMAPS
            .iter()
            .find(|(name, _)| *name == file_name)
        {
            Some(text.to_string())
        } else {
            None
        }
    }

    fn languages(&self, include_sublime: bool) -> Vec<Language> {
        let mut languages: Vec<Language> = Vec::new();
        let mut add = |code: String, text: &str| {
            if languages.iter().any(|l| l.code == code) {
                return;
            }
            let name = po_file::parse(text)
                .ok()
                .and_then(|po| po.language_name)
                .unwrap_or_else(|| code.clone());
            languages.push(Language { code, name });
        };
        for (code, text) in builtin_resources::TRANSLATIONS {
            add(code.to_string(), text);
        }
        for path in self.translation_files(include_sublime) {
            let code = path
                .file_stem()
                .map(|s| normalize_language_code(&s.to_string_lossy()))
                .unwrap_or_default();
            if let Ok(text) = std::fs::read_to_string(&path) {
                add(code, &text);
            }
        }
        languages.sort_by_key(|l| l.name.to_lowercase());
        languages
    }

    fn load_translations(
        &self,
        language: &str,
        include_sublime: bool,
        errors: &mut Vec<String>,
    ) -> Catalog {
        let mut sources: Vec<(String, String)> = builtin_resources::TRANSLATIONS
            .iter()
            .filter(|(code, _)| *code == language)
            .map(|(code, text)| (format!("Default/Localization/{code}.po"), text.to_string()))
            .collect();
        for path in self.translation_files(include_sublime) {
            let code = path
                .file_stem()
                .map(|s| normalize_language_code(&s.to_string_lossy()));
            if code.as_deref() == Some(language) {
                match std::fs::read_to_string(&path) {
                    Ok(text) => sources.push((path.display().to_string(), text)),
                    Err(e) => errors.push(format!("{}: {e}", path.display())),
                }
            }
        }
        let mut catalog = Catalog::default();
        for (origin, text) in sources {
            match po_file::parse(&text) {
                Ok(po) => catalog.merge(po.catalog),
                Err(e) => errors.push(format!("{origin}: {e}")),
            }
        }
        catalog
    }

    fn find_resources(&self, pattern: &str, include_sublime: bool) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for path in find_resources(&self.paths, include_sublime, |n| {
            matches_pattern(pattern, n)
        }) {
            match resource_name(&self.paths, include_sublime, &path) {
                Some(name) if !names.contains(&name) => names.push(name),
                _ => {}
            }
        }
        names
    }

    fn load_resource(&self, name: &str, include_sublime: bool) -> Result<Vec<u8>, String> {
        match resource_path(&self.paths, include_sublime, name) {
            Some(path) => std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display())),
            // Our `Default` package is built in; plugins read its defaults (Package Control does).
            None => name
                .strip_prefix("Packages/Default/")
                .and_then(|file| self.default_resource(file))
                .map(String::into_bytes)
                .ok_or_else(|| format!("resource not found: {name}")),
        }
    }

    fn unpack_packages(&self, include_sublime: bool, errors: &mut Vec<String>) {
        package_archives::unpack_all(&self.paths, include_sublime, errors);
    }

    fn start_unpacking(&self, include_sublime: bool) -> bool {
        let Some(waker) = self.waker.clone() else {
            return false;
        };
        let (sender, finished) = channel();
        let paths = self.paths.clone();
        std::thread::spawn(move || {
            let mut errors = Vec::new();
            let changed = package_archives::unpack_all(&paths, include_sublime, &mut errors);
            let _ = sender.send(changed || !errors.is_empty());
            waker();
        });
        *self.unpacking.borrow_mut() = Some(finished);
        true
    }

    fn poll_unpacking(&self) -> Option<bool> {
        let mut unpacking = self.unpacking.borrow_mut();
        let reload = match unpacking.as_ref()?.try_recv() {
            Ok(reload) => reload,
            Err(TryRecvError::Empty) => return None,
            // The thread is gone without an answer: loading unpacks what it left.
            Err(TryRecvError::Disconnected) => true,
        };
        *unpacking = None;
        Some(reload)
    }

    fn load_json_resource(&self, name: &str, include_sublime: bool) -> Result<Value, String> {
        let bytes = self.load_resource(name, include_sublime)?;
        sublime_json::parse(&String::from_utf8_lossy(&bytes)).map_err(|e| e.to_string())
    }

    fn system_language(&self) -> Option<String> {
        self.system_language.clone()
    }

    fn load_meta_preferences(
        &self,
        include_sublime: bool,
        errors: &mut Vec<String>,
    ) -> Vec<MetaPreference> {
        let mut preferences = Vec::new();
        for path in find_resources(&self.paths, include_sublime, |n| {
            n.ends_with(".tmPreferences")
        }) {
            let name = resource_name(&self.paths, include_sublime, &path)
                .unwrap_or_else(|| path.display().to_string());
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| plist::parse(&text));
            match parsed {
                Ok(value) => preferences.extend(MetaPreference::from_plist(&name, &value)),
                Err(e) => errors.push(format!("{}: {e}", path.display())),
            }
        }
        preferences
    }
}

fn command_from(name: Option<&Value>, args: Option<&Value>) -> Option<Command> {
    Some(Command::with_args(
        name?.as_str()?,
        args.cloned().unwrap_or(Value::Null),
    ))
}

/// `{"keys": ["ctrl+k", "ctrl+b"], "command": "...", "args": {...}, "context": [...]}`
fn parse_binding(item: &Value) -> Option<Binding> {
    let keys = item
        .get("keys")?
        .as_array()?
        .iter()
        .map(|k| k.as_str().and_then(KeyCombo::parse))
        .collect::<Option<Vec<_>>>()?;
    Some(Binding {
        keys,
        command: command_from(item.get("command"), item.get("args"))?,
        context: item
            .get("context")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    })
}

/// Adds the bindings of a `.sublime-mousemap` file to `mousemap`, after those it has.
pub fn add_mouse_bindings(mousemap: &mut Mousemap, text: &str) -> Result<(), String> {
    if let Value::Array(items) = sublime_json::parse(text).map_err(|e| e.to_string())? {
        items
            .iter()
            .filter_map(parse_mouse_binding)
            .for_each(|b| mousemap.add(b));
    }
    Ok(())
}

/// `{"button": "button1", "count": 2, "modifiers": ["ctrl"], "press_command": "drag_select",
/// "press_args": {...}, "command": "...", "args": {...}}`. Left out: bindings with a `context`
/// (only the scroll bar's have one) or that hold another button (Sublime's chords).
fn parse_mouse_binding(item: &Value) -> Option<MouseBinding> {
    if item.get("context").is_some() {
        return None;
    }
    let modifiers = match item.get("modifiers") {
        Some(Value::Array(names)) => {
            MouseModifiers::parse(names.iter().map(|n| n.as_str().unwrap_or("?")))?
        }
        _ => MouseModifiers::default(),
    };
    let press_command = command_from(item.get("press_command"), item.get("press_args"));
    let command = command_from(item.get("command"), item.get("args"));
    if press_command.is_none() && command.is_none() {
        return None;
    }
    Some(MouseBinding {
        button: item.get("button")?.as_str()?.to_lowercase(),
        count: item
            .get("count")
            .and_then(Value::as_u64)
            .and_then(|c| u32::try_from(c).ok()),
        modifiers,
        press_command,
        command,
    })
}

/// `{"caption": "&File", "id": "file", "children": [...]}` or `{"command": "...", "args": {...}}`
fn parse_menu_item(item: &Value) -> Option<MenuItem> {
    let item = item.as_object()?;
    let command = command_from(item.get("command"), item.get("args"));
    let caption = item
        .get("caption")
        .and_then(Value::as_str)
        .map(|c| c.replace('&', ""))
        .or_else(|| command.as_ref().map(|c| c.name.clone()))
        .unwrap_or_default();
    Some(MenuItem {
        caption,
        id: item.get("id").and_then(Value::as_str).map(String::from),
        command,
        checkbox: item
            .get("checkbox")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        children: item
            .get("children")
            .and_then(Value::as_array)
            .map(|c| c.iter().filter_map(parse_menu_item).collect())
            .unwrap_or_default(),
    })
}

/// `{"caption": "File: Save", "command": "save", "args": {...}}`
fn parse_palette_command(item: &Value) -> Option<PaletteCommand> {
    Some(PaletteCommand {
        caption: item.get("caption")?.as_str()?.to_string(),
        command: command_from(item.get("command"), item.get("args"))?,
    })
}
