//! Use cases: the commands that choose a file's encoding (File > Save with Encoding, File >
//! Reopen with Encoding, `set_encoding`). Reading and writing in each one is
//! `entities::encoding`; detection on open is `Editor::detection`.

use entities::document::{Document, SheetKind};
use entities::encoding::{Decoding, Encoding};

use crate::editor::Editor;

impl Editor {
    /// `set_encoding {"encoding"}`: the active view is saved in `name` from now on; its text
    /// stays as it is (a hexadecimal view keeps its digits, written as text then) and it is
    /// dirty until saved, as in Sublime.
    pub fn set_encoding(&mut self, name: &str) {
        let Some(encoding) = self.encoding_named(name) else {
            return;
        };
        if let Some(doc) = self.active_document_mut() {
            doc.encoding = encoding;
        }
    }

    /// `save {"encoding"}` (File > Save with Encoding): the active view takes that encoding and
    /// is saved. Without `encoding`, a plain save. Returns false if it was not saved.
    pub fn save_with_encoding(&mut self, name: &str) -> bool {
        if !name.is_empty() {
            let Some(encoding) = self.encoding_named(name) else {
                return false;
            };
            match self.active_document_mut() {
                Some(doc) if !doc.read_only => doc.encoding = encoding,
                _ => {}
            }
        }
        self.save_active(false)
    }

    /// `reopen {"encoding"}` (File > Reopen with Encoding): the active file is read again in
    /// that encoding, discarding its changes (undoable, as a revert). A view without a file, or
    /// a picture, has nothing to read.
    pub fn reopen_with_encoding(&mut self, name: &str) {
        let Some(encoding) = self.encoding_named(name) else {
            return;
        };
        let index = self.state.active;
        let Some(doc) = self.active_document() else {
            return;
        };
        let (Some(path), true) = (doc.path.clone(), doc.sheet == SheetKind::Text) else {
            return;
        };
        let id = doc.id;
        let bytes = match self.gateways.file_system.read(&path) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.notify(format!("{}: {e}", path.display()));
                return;
            }
        };
        let modified = self.gateways.file_system.modified(&path);
        // `Undefined` reads it as opening it would (with the user's `fallback_encoding` and
        // `enable_hexadecimal_encoding`); decoding in a chosen encoding never fails (bytes it
        // lacks become U+FFFD).
        let decoding = match encoding {
            Encoding::Undefined => Decoding::Detect(self.detection()),
            chosen => Decoding::As(chosen),
        };
        let fresh = match Document::from_bytes(id, &path, bytes, modified, decoding) {
            Ok(fresh) => fresh,
            Err(_) => {
                self.notify(self.tr_args(
                    "{path} looks like a binary file",
                    &[("path", &path.display())],
                ));
                return;
            }
        };
        self.state.documents[index].reload_from(fresh);
        self.plugin_event("on_reload", id);
    }

    /// The encoding Sublime calls `name`; an unknown name says so on the status bar.
    fn encoding_named(&mut self, name: &str) -> Option<Encoding> {
        let encoding = Encoding::from_name(name);
        if encoding.is_none() {
            self.notify(self.tr_args("Unknown encoding: {encoding}", &[("encoding", &name)]));
        }
        encoding
    }
}
