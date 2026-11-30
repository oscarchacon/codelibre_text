//! Use cases: save, save as, save all.

use entities::encoding::Encoding;
use entities::text_commands::{self, TrimOptions};

use crate::editor::Editor;

/// Saving one of these reloads the packages, so the change applies right away (as in Sublime).
const PACKAGE_RESOURCE_EXTENSIONS: &[&str] = &[
    ".sublime-keymap",
    ".sublime-menu",
    ".sublime-commands",
    ".sublime-syntax",
    ".sublime-color-scheme",
    ".tmTheme",
];

impl Editor {
    /// Saves the active document, asking for a path if it has none (or for `save_as`).
    /// Returns false if it was not saved.
    ///
    /// A plugin may save or close views while its listeners hear `on_pre_save` / `on_post_save`
    /// (the commands run at once): saving this same view again does nothing, as the save in
    /// progress writes it, and a view closed meanwhile is not written.
    pub fn save_active(&mut self, save_as: bool) -> bool {
        let Some(id) = self.active_document().map(|d| d.id) else {
            return false;
        };
        if self.state.saving.contains(&id) {
            return false;
        }
        self.state.saving.push(id);
        let saved = self.save_active_now(save_as);
        self.state.saving.retain(|saving| *saving != id);
        saved
    }

    fn save_active_now(&mut self, save_as: bool) -> bool {
        let settings = self.view_settings();
        // A view's `default_dir` setting is where its first save starts (plugins set it on the
        // files they create: Package Control's new repository, PackageDev's new resources).
        let default_dir = settings
            .get("default_dir")
            .and_then(|v| v.as_str())
            .filter(|d| !d.is_empty())
            .map(std::path::PathBuf::from);
        let start_dir = self.current_directory();
        let Some(doc) = self.active_document() else {
            return false;
        };
        if doc.read_only {
            self.notify(self.tr("This view is read only").to_string());
            return false;
        }
        let path = match (&doc.path, save_as) {
            (Some(path), false) => path.clone(),
            _ => {
                let start_dir = default_dir.filter(|_| doc.path.is_none()).or(start_dir);
                match self.gateways.dialogs.pick_save_path(
                    start_dir.as_deref(),
                    &self.document_name(doc),
                    &[],
                ) {
                    Some(path) => path,
                    None => return false,
                }
            }
        };

        // Listeners may change the text before it is written (formatters on save).
        let id = doc.id;
        self.plugin_event("on_pre_save", id);
        let Some(index) = self.index_of(id) else {
            return false;
        };
        let doc = &mut self.state.documents[index];
        // `trim_trailing_white_space_on_save`: "none" / false, "all" / true, or "not_on_caret".
        let trim_on_caret = match settings.get("trim_trailing_white_space_on_save") {
            Some(v) if v.as_bool() == Some(true) || v.as_str() == Some("all") => Some(true),
            Some(v) if v.as_str() == Some("not_on_caret") => Some(false),
            _ => None,
        };
        if let Some(trim_on_caret) = trim_on_caret {
            let saved = doc.saved_text().to_string();
            let options = TrimOptions {
                only_modified_since: settings
                    .bool("trim_only_modified_white_space", true)
                    .then_some(saved.as_str()),
                trim_on_caret,
            };
            doc.edit(|text, sel| {
                Some(text_commands::trim_trailing_whitespace_with(
                    text, sel, &options,
                ))
            });
        }
        if settings.bool("ensure_newline_at_eof_on_save", false) {
            let length = doc.text.len();
            text_commands::ensure_trailing_newline(&mut doc.text);
            if doc.text.len() != length {
                doc.note_text_changed();
            }
        }
        let was_untitled = doc.path.is_none();
        let default_encoding = Encoding::from_default_setting(settings.str("default_encoding"));
        let encoded = match doc.to_bytes(default_encoding) {
            Ok(encoded) => encoded,
            Err(_) => {
                let name = self.document_name(&self.state.documents[index]);
                self.notify(self.tr_args(
                    "{name} is not valid hexadecimal: it was not saved",
                    &[("name", &name)],
                ));
                return false;
            }
        };
        if let Err(e) = self.gateways.file_system.write(&path, &encoded.bytes) {
            self.notify(format!("{}: {e}", path.display()));
            return false;
        }
        let modified = self.gateways.file_system.modified(&path);
        let doc = &mut self.state.documents[index];
        doc.mark_saved(&path, modified);
        if was_untitled || save_as {
            doc.syntax = self.gateways.syntaxes.detect(&path, doc.first_line());
        }

        self.plugin_event("on_post_save", id);
        self.after_save(&path);
        self.notify(self.tr_args("Saved {path}", &[("path", &path.display())]));
        if let Some(encoding) = encoded.fell_back_from {
            self.notify(self.tr_args(
                "Not every character can be written in {encoding}: saved as UTF-8",
                &[("encoding", &encoding.label())],
            ));
        }
        true
    }

    /// Saves every changed file. By id, not by position: the listeners of each save may close or
    /// open views meanwhile.
    pub fn save_all(&mut self) {
        let active = self.active_document().map(|d| d.id);
        let ids: Vec<_> = self
            .state
            .documents
            .iter()
            .filter(|d| d.is_dirty() && d.path.is_some())
            .map(|d| d.id)
            .collect();
        for id in ids {
            // A clone saved before it, or a listener, may have saved it already.
            let Some(index) = self
                .index_of(id)
                .filter(|&i| self.state.documents[i].is_dirty())
            else {
                continue;
            };
            self.state.active = index;
            self.save_active(false);
        }
        if let Some(index) = active.and_then(|id| self.index_of(id)) {
            self.state.active = index;
        }
    }

    /// Saving package resources reloads them; saving a plugin reloads the plugins, as in Sublime.
    fn after_save(&mut self, path: &std::path::Path) {
        if !path.starts_with(&self.gateways.resources.paths().packages) {
            return;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.ends_with(".sublime-settings") {
            self.reload_settings();
        } else if PACKAGE_RESOURCE_EXTENSIONS
            .iter()
            .any(|ext| name.ends_with(ext))
        {
            self.load_packages();
        } else if name.ends_with(".py") {
            self.reload_plugins();
        }
    }
}
