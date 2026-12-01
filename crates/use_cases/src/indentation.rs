//! Use cases: `detect_indentation` (the setting, on load, and the command, View > Indentation >
//! Guess Settings From Buffer). The rule is `entities::indentation`.

use entities::document::DocumentId;
use entities::indentation;
use serde_json::Value;

use crate::editor::Editor;

impl Editor {
    /// `detect_indentation {"show_message"}`: the active view's `translate_tabs_to_spaces` and
    /// `tab_size` from its text's leading white space. With `show_message` (the menu's and the
    /// palette's, which give no arguments) the status bar says what was set, in Sublime's words.
    pub fn detect_indentation(&mut self, show_message: bool) {
        let Some(id) = self.active_document().map(|d| d.id) else {
            return;
        };
        if !self.guess_indentation(id) || !show_message {
            return;
        }
        let settings = self.settings_of(id);
        let message = if settings.bool("translate_tabs_to_spaces", false) {
            let size = settings.usize("tab_size", 4);
            self.tr_args(
                "Detect Indentation: Setting indentation to {size} spaces",
                &[("size", &size)],
            )
        } else {
            self.tr("Detect Indentation: Setting indentation to tabs")
                .to_string()
        };
        self.notify(message);
    }

    /// A file just read: its indentation is guessed unless `detect_indentation` is false.
    pub(crate) fn detect_indentation_on_load(&mut self, id: DocumentId) {
        if self.settings_of(id).bool("detect_indentation", true) {
            self.guess_indentation(id);
        }
    }

    /// Sets what the text shows as the view's own settings, as Sublime does; a text with no
    /// indented line changes nothing (false).
    fn guess_indentation(&mut self, id: DocumentId) -> bool {
        let Some(found) = self
            .any_document(id)
            .and_then(|doc| indentation::detect(&doc.text))
        else {
            return false;
        };
        let own = self.state.plugins.view_settings.entry(id).or_default();
        own.insert("translate_tabs_to_spaces".into(), Value::Bool(found.spaces));
        if let Some(size) = found.tab_size {
            own.insert("tab_size".into(), Value::from(size));
        }
        true
    }
}
