//! Use cases: create, open, switch between, close and reload documents.

use std::path::Path;
use std::time::Duration;

use entities::document::{
    is_image_path, Document, DocumentError, DocumentId, LineEnding, SheetKind,
};
use entities::encoding::Decoding;
use entities::minihtml;
use entities::selection::Selection;
use entities::view_geometry::ViewGeometry;

use crate::editor::{CloseChoice, Editor, PendingClose};

/// The plain text of a minihtml document: its lines' text, images as their `alt`.
fn minihtml_text(html: &str) -> String {
    minihtml::parse(html)
        .iter()
        .map(|line| {
            line.iter()
                .map(|span| span.text.as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Editor {
    pub fn new_file(&mut self) {
        let id = self.next_document_id();
        let doc = Document::new_untitled(id, self.default_line_ending());
        self.add_document(doc, false);
        self.plugin_event("on_new", id);
        self.activate_document(id);
    }

    /// Puts a document in the focused group (see [`Editor::insertion_index`]); returns its index.
    fn add_document(&mut self, mut doc: Document, after_active: bool) -> usize {
        doc.group = self.state.active_group;
        let index = self.insertion_index(after_active);
        self.state.documents.insert(index, doc);
        if self.state.active != crate::groups::NO_DOCUMENT && self.state.active >= index {
            self.state.active += 1;
        }
        index
    }

    /// Opens a file, or focuses it if it is already open. A path that does not exist becomes an
    /// empty buffer that will be saved there (like `subl new.txt`). Returns false on error.
    pub fn open_file(&mut self, path: &Path) -> bool {
        let path = self.gateways.file_system.canonicalize(path);
        // A project file opens its project instead of a text tab (Sublime does the same).
        if path.extension().and_then(|e| e.to_str()) == Some("sublime-project") {
            return self.open_project(&path);
        }
        if let Some(index) = self
            .state
            .documents
            .iter()
            .position(|d| d.path.as_deref() == Some(path.as_path()))
        {
            self.activate(index);
            return true;
        }

        let id = self.next_document_id();
        let exists = self.gateways.file_system.exists(&path);
        // A picture opens as an image sheet, as in Sublime (its view draws it).
        if exists && is_image_path(&path) {
            let modified = self.gateways.file_system.modified(&path);
            self.state.recent_files.push(path.clone());
            self.insert_document(Document::image(id, &path, modified));
            return true;
        }
        let mut doc = if exists {
            let bytes = match self.gateways.file_system.read(&path) {
                Ok(bytes) => bytes,
                Err(e) => {
                    self.notify(format!("{}: {e}", path.display()));
                    return false;
                }
            };
            let modified = self.gateways.file_system.modified(&path);
            match Document::from_bytes(
                id,
                &path,
                bytes,
                modified,
                Decoding::Detect(self.detection()),
            ) {
                Ok(doc) => doc,
                Err(DocumentError::Binary) => {
                    self.notify(self.tr_args(
                        "{path} looks like a binary file",
                        &[("path", &path.display())],
                    ));
                    return false;
                }
            }
        } else {
            let mut doc = Document::new_untitled(id, self.default_line_ending());
            doc.path = Some(path.clone());
            doc
        };
        doc.syntax = self.gateways.syntaxes.detect(&path, doc.first_line());
        if exists {
            self.state.recent_files.push(path.clone());
        }
        self.insert_document(doc);
        if exists {
            self.detect_indentation_on_load(id);
        }
        self.plugin_event(if exists { "on_load" } else { "on_new" }, id);
        true
    }

    /// Shows the native "Open File" dialog, in `initial_directory` (Sublime's argument, which may
    /// use `${packages}`) or else the active file's folder.
    pub fn prompt_open_files(&mut self, initial_directory: Option<&str>) {
        let start = self.dialog_start(initial_directory);
        for path in self.gateways.dialogs.pick_files(start.as_deref(), &[]) {
            self.open_file(&path);
        }
    }

    /// Opens a buffer that is not a file (e.g. the default settings, read only).
    pub fn open_scratch(&mut self, name: &str, text: &str, syntax: &str, read_only: bool) {
        if let Some(index) = self
            .state
            .documents
            .iter()
            .position(|d| d.scratch_name.as_deref() == Some(name))
        {
            self.activate(index);
            return;
        }
        let id = self.next_document_id();
        let syntax = self.gateways.syntaxes.resolve(syntax);
        self.add_document(Document::scratch(id, name, text, &syntax, read_only), false);
        self.activate_document(id);
    }

    /// `window.new_html_sheet`: a read-only scratch tab with the text of the minihtml `contents`.
    /// An existing sheet with the same name gets the new text.
    pub fn new_html_sheet(
        &mut self,
        name: &str,
        contents: &str,
        group: Option<usize>,
    ) -> DocumentId {
        let text = minihtml_text(contents);
        if let Some(id) = self
            .state
            .documents
            .iter()
            .find(|d| d.scratch_name.as_deref() == Some(name))
            .map(|d| d.id)
        {
            self.set_html_sheet(id, contents);
            if let Some(group) = group {
                self.set_view_index(id, group, usize::MAX);
            }
            self.activate_document(id);
            return id;
        }
        let id = self.next_document_id();
        let syntax = self.gateways.syntaxes.resolve("Plain Text");
        let mut doc = Document::scratch(id, name, &text, &syntax, true);
        doc.sheet = SheetKind::Html(contents.to_string());
        self.add_document(doc, false);
        if let Some(group) = group {
            self.set_view_index(id, group, usize::MAX);
        }
        self.activate_document(id);
        id
    }

    /// `HtmlSheet.set_contents`: new minihtml for an HTML sheet (its view's text becomes the new
    /// text).
    pub fn set_html_sheet(&mut self, id: DocumentId, contents: &str) {
        let Some(doc) = self.any_document_mut(id) else {
            return;
        };
        let read_only = std::mem::replace(&mut doc.read_only, false);
        let end = doc.char_count();
        doc.replace_range(0, end, &minihtml_text(contents));
        doc.read_only = read_only;
        doc.sheet = SheetKind::Html(contents.to_string());
    }

    /// An empty, unmodified untitled tab, alone in its group, is replaced by the opened file, as
    /// in Sublime.
    fn insert_document(&mut self, mut doc: Document) {
        let group = self.state.active_group;
        let replaces_pristine = self.group_indexes(group).len() == 1
            && self
                .active_document()
                .is_some_and(|d| d.path.is_none() && d.scratch_name.is_none() && d.text.is_empty());
        let id = doc.id;
        if replaces_pristine {
            doc.group = group;
            let index = self.state.active;
            let old = std::mem::replace(&mut self.state.documents[index], doc);
            self.gateways.syntaxes.forget(old.id);
            self.state.recently_used.retain(|id| *id != old.id);
        } else {
            self.add_document(doc, true);
        }
        self.activate_document(id);
    }

    /// A preview of a file (Sublime's `TRANSIENT`: a file clicked once in the side bar): it takes
    /// the place of the focused group's preview, if it has one, until it is edited or kept. A file
    /// already open is just shown.
    pub fn preview_file(&mut self, path: &Path) -> bool {
        let canonical = self.gateways.file_system.canonicalize(path);
        if let Some(index) = self
            .state
            .documents
            .iter()
            .position(|d| d.path.as_deref() == Some(canonical.as_path()))
        {
            self.activate(index);
            return true;
        }
        let group = self.state.active_group;
        let previous = self
            .state
            .documents
            .iter()
            .find(|d| d.transient && d.group == group && !d.is_dirty())
            .map(|d| d.id);
        if !self.open_file(path) {
            return false;
        }
        if let Some(doc) = self.active_document_mut() {
            doc.transient = true;
        }
        if let Some(previous) = previous {
            self.close_documents(vec![previous]);
        }
        true
    }

    /// The preview becomes a tab of its own (a double click on it, opening it again for good).
    pub fn keep_document(&mut self, id: DocumentId) {
        if let Some(doc) = self.any_document_mut(id) {
            doc.transient = false;
        }
    }

    /// The preview of `group`, if it has one (`window.transient_view_in_group`).
    pub fn transient_document_in_group(&self, group: usize) -> Option<DocumentId> {
        self.state
            .documents
            .iter()
            .find(|d| d.transient && d.group == group)
            .map(|d| d.id)
    }

    /// Focuses the document at `index`. A tab its group has not selected leaves it alone (its
    /// other selected tabs no longer are); a selected one keeps them, side by side.
    pub fn activate(&mut self, index: usize) {
        if let Some(doc) = self.state.documents.get(index) {
            let (id, group, selected) = (doc.id, doc.group, doc.tab_selected);
            if !selected {
                self.clear_tab_selection(group);
            }
            self.state.active = index;
            self.state.active_group = group;
            self.state.recently_used.retain(|d| *d != id);
            self.state.recently_used.insert(0, id);
            self.plugin_activation_events();
        }
    }

    pub fn activate_document(&mut self, id: DocumentId) {
        if let Some(index) = self.index_of(id) {
            self.activate(index);
        }
    }

    /// Moves a tab to `index` among the tabs of its group (the last place when beyond them); the
    /// active tab stays active.
    pub fn move_document(&mut self, id: DocumentId, index: usize) {
        if let Some((group, _)) = self.view_index(id) {
            self.set_view_index(id, group, index);
        }
    }

    /// Next / previous tab of the focused group, in tab order. With several tabs selected, the
    /// selection first collapses to the selected tab next to the focused one that way (the
    /// focused one at the end), as in Sublime.
    pub fn cycle_documents(&mut self, forward: bool) {
        let group = self.state.active_group;
        let tabs = self.group_indexes(group);
        if let Some(selection) = self
            .tab_selection(group)
            .filter(|selection| selection.is_multiple())
        {
            self.clear_tab_selection(group);
            self.activate(tabs[selection.collapse_towards(forward)]);
            return;
        }
        let count = tabs.len();
        if count > 0 {
            let at = tabs
                .iter()
                .position(|&i| i == self.state.active)
                .unwrap_or(0);
            self.activate(
                tabs[if forward {
                    (at + 1) % count
                } else {
                    (at + count - 1) % count
                }],
            );
        }
    }

    /// Ctrl+Tab: the previously used document (or the least recently used one going backwards).
    pub fn cycle_recent_documents(&mut self, forward: bool) {
        let target = if forward {
            self.state.recently_used.get(1)
        } else {
            self.state.recently_used.last()
        };
        if let Some(id) = target.copied() {
            self.activate_document(id);
        }
    }

    /// Closes documents. Dirty ones are not closed: the user is asked first (see `pending_close`).
    pub fn close_documents(&mut self, ids: Vec<DocumentId>) {
        let mut need_confirmation = Vec::new();
        for id in ids {
            // A clone of it still shows the buffer: nothing to save yet.
            match self.index_of(id) {
                Some(index)
                    if self.state.documents[index].is_dirty() && self.clones_of(id).is_empty() =>
                {
                    need_confirmation.push(id)
                }
                Some(index) => self.remove_document(index),
                None => {}
            }
        }
        if let Some(first) = need_confirmation.first() {
            self.activate_document(*first);
            self.state.pending_close = Some(PendingClose::Documents(need_confirmation));
        }
    }

    pub fn close_active_document(&mut self) {
        if let Some(id) = self.active_document().map(|d| d.id) {
            self.close_documents(vec![id]);
        }
    }

    pub fn close_all_documents(&mut self) {
        let ids = self.state.documents.iter().map(|d| d.id).collect();
        self.close_documents(ids);
    }

    /// The user's answer to "Save changes?". Returns true if the application may now exit.
    pub fn resolve_pending_close(&mut self, choice: CloseChoice) -> bool {
        let Some(pending) = self.state.pending_close.take() else {
            return false;
        };
        match (pending, choice) {
            (_, CloseChoice::Cancel) => false,
            (PendingClose::Exit, _) => true,
            (PendingClose::Documents(mut ids), choice) => {
                let id = ids.remove(0);
                if let Some(index) = self.index_of(id) {
                    self.activate(index);
                    let can_close = choice == CloseChoice::DontSave || self.save_active(false);
                    if can_close {
                        if let Some(index) = self.index_of(id) {
                            self.remove_document(index);
                        }
                    }
                }
                if !ids.is_empty() {
                    self.close_documents(ids);
                }
                false
            }
        }
    }

    fn remove_document(&mut self, index: usize) {
        let id = self.state.documents[index].id;
        self.plugin_event("on_pre_close", id);
        // A listener may have closed or moved documents meanwhile.
        let Some(index) = self.index_of(id) else {
            return;
        };
        let active = self.active_document().map(|d| d.id);
        // The focused tab of several selected: the next selected one takes the focus.
        let next_selected = self.next_selected_after_closing(id);
        let doc = self.state.documents.remove(index);
        self.gateways.syntaxes.forget(doc.id);
        if let Some(path) = doc.path {
            self.state.closed_files.push(path);
        }
        self.state.recently_used.retain(|d| *d != doc.id);
        self.state.plugins.view_settings.remove(&doc.id);
        self.state.plugins.view_statuses.remove(&doc.id);
        self.state.plugins.overwrite_views.remove(&doc.id);
        self.plugin_event("on_close", doc.id);
        if self.state.documents.is_empty() {
            self.state.active = 0;
        } else if let Some(next) = next_selected.filter(|_| active == Some(doc.id)) {
            self.activate_document(next);
        } else if active == Some(doc.id) {
            // Its group keeps the focus, even when left empty.
            self.focus_group(doc.group);
        } else if let Some(active) = active.and_then(|a| self.index_of(a)) {
            self.state.active = active;
        }
    }

    pub fn reopen_closed_file(&mut self) {
        if let Some(path) = self.state.closed_files.pop() {
            self.open_file(&path);
        }
    }

    /// `set_file_type`: accepts a syntax name or a `Packages/…/X.sublime-syntax` path.
    pub fn set_syntax(&mut self, name_or_path: &str) {
        let syntax = self.gateways.syntaxes.resolve(name_or_path);
        if let Some(doc) = self.active_document_mut() {
            doc.syntax = syntax;
        }
    }

    pub fn set_line_ending(&mut self, line_ending: LineEnding) {
        if let Some(doc) = self.active_document_mut() {
            doc.line_ending = line_ending;
        }
    }

    /// Re-reads the active file from disk, discarding changes.
    pub fn revert_active_document(&mut self) {
        if let Some((index, id)) = self.active_document().map(|d| (self.state.active, d.id)) {
            match self.reload_document(index) {
                Ok(()) => self.plugin_event("on_revert", id),
                Err(e) => self.notify(e),
            }
        }
    }

    fn reload_document(&mut self, index: usize) -> Result<(), String> {
        let doc = &self.state.documents[index];
        let Some(path) = doc.path.clone() else {
            return Ok(());
        };
        if doc.sheet == SheetKind::Image {
            // The picture is read again when it shows next.
            let modified = self.gateways.file_system.modified(&path);
            self.state.documents[index].modified_at = modified;
            self.forget_html_image(&image_source(&path));
            return Ok(());
        }
        let bytes = self
            .gateways
            .file_system
            .read(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let modified = self.gateways.file_system.modified(&path);
        let decoding = Decoding::reloading(doc.encoding, self.detection());
        let fresh =
            Document::from_bytes(doc.id, &path, bytes, modified, decoding).map_err(|_| {
                self.tr_args(
                    "{path} looks like a binary file",
                    &[("path", &path.display())],
                )
            })?;
        self.state.documents[index].reload_from(fresh);
        Ok(())
    }

    /// Reloads files changed by other programs (unless they have unsaved changes here).
    /// Cheap to call every frame: it only checks every 1.5 seconds.
    pub fn check_external_changes(&mut self) {
        if self.state.last_disk_check.elapsed() < Duration::from_millis(1500) {
            return;
        }
        self.state.last_disk_check = std::time::Instant::now();
        for index in 0..self.state.documents.len() {
            let doc = &self.state.documents[index];
            let Some(path) = doc.path.clone() else {
                continue;
            };
            let on_disk = self.gateways.file_system.modified(&path);
            if doc.modified_at.is_none() || on_disk.is_none() || on_disk == doc.modified_at {
                continue;
            }
            if doc.is_dirty() {
                let name = self.document_name(doc);
                self.state.documents[index].modified_at = on_disk;
                self.notify(self.tr_args(
                    "{name} changed on disk; you have unsaved changes",
                    &[("name", &name)],
                ));
            } else {
                let id = doc.id;
                match self.reload_document(index) {
                    Ok(()) => self.plugin_event("on_reload", id),
                    Err(e) => self.notify(e),
                }
            }
        }
        self.check_installed_packages();
        self.check_ignored_packages();
    }

    /// The view reports where the user moved the caret.
    pub fn sync_selection_from_view(&mut self, id: DocumentId, selection: Selection) {
        if let Some(index) = self.index_of(id) {
            let before = self.state.documents[index].selections();
            self.state.documents[index].sync_selection_from_view(selection);
            if self.state.documents[index].selections() != before {
                // The widget's caret keys and clicks are commands Sublime records.
                self.end_whole_word_occurrences(id);
            }
            self.unfold_around_carets(id);
        }
    }

    /// The view reports which chars are on screen.
    pub fn sync_visible_range(&mut self, id: DocumentId, start: usize, end: usize) {
        if let Some(index) = self.index_of(id) {
            self.state.documents[index].set_visible_range(start, end);
        }
    }

    /// The view reports how it lays the text out and where it is scrolled (`view.text_to_layout`,
    /// `viewport_position`…). A `set_viewport_position` the view has not applied yet still wins.
    pub fn sync_view_geometry(&mut self, id: DocumentId, mut geometry: ViewGeometry) {
        if let Some(doc) = self.any_document_mut(id) {
            if let Some(position) = doc.viewport_request() {
                geometry.viewport_position = position;
            }
            doc.set_geometry(geometry);
        }
    }

    /// The view scrolled where a plugin's `set_viewport_position` asked.
    pub fn note_viewport_scrolled(&mut self, id: DocumentId) {
        if let Some(doc) = self.any_document_mut(id) {
            doc.viewport_request_applied();
        }
    }

    /// The view reports that the text widget changed the text.
    pub fn note_text_edited(&mut self, id: DocumentId) {
        if let Some(index) = self.index_of(id) {
            self.state.documents[index].note_typed_change();
            self.end_whole_word_occurrences(id);
        }
    }

    /// Where a file or folder dialog opens: the `initial_directory` argument if given.
    pub(crate) fn dialog_start(
        &self,
        initial_directory: Option<&str>,
    ) -> Option<std::path::PathBuf> {
        match initial_directory.filter(|d| !d.is_empty()) {
            Some(dir) => Some(self.gateways.resources.paths().expand(dir)),
            None => self.current_directory(),
        }
    }

    /// Folder of the active file, or the first open folder (start point for file dialogs).
    pub(crate) fn current_directory(&self) -> Option<std::path::PathBuf> {
        self.active_document()
            .and_then(|d| d.path.as_ref())
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .or_else(|| self.state.folders.first().cloned())
    }
}

/// The `src` an image sheet's picture is read from and cached by (see [`Editor::html_image`]).
pub fn image_source(path: &Path) -> String {
    format!("file://{}", path.display())
}
