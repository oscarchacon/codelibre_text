//! Use cases: `detect_indentation` (the setting, on load, and the command, View > Indentation >
//! Guess Settings From Buffer). The rule is `entities::indentation`.

use entities::document::DocumentId;
use entities::indentation;
use serde_json::Value;

use crate::editor::Editor;

impl Editor {
    /// `detect_indentation`: the active view's `translate_tabs_to_spaces` and `tab_size` from
    /// its text's leading white space.
    pub fn detect_indentation(&mut self) {
        if let Some(id) = self.active_document().map(|d| d.id) {
            self.guess_indentation(id);
        }
    }

    /// A file just read: its indentation is guessed unless `detect_indentation` is false.
    pub(crate) fn detect_indentation_on_load(&mut self, id: DocumentId) {
        if self.settings_of(id).bool("detect_indentation", true) {
            self.guess_indentation(id);
        }
    }

    /// Sets what the text shows as the view's own settings, as Sublime does; a text with no
    /// indented line changes nothing.
    fn guess_indentation(&mut self, id: DocumentId) {
        let Some(found) = self
            .any_document(id)
            .and_then(|doc| indentation::detect(&doc.text))
        else {
            return;
        };
        let own = self.state.plugins.view_settings.entry(id).or_default();
        own.insert("translate_tabs_to_spaces".into(), Value::Bool(found.spaces));
        if let Some(size) = found.tab_size {
            own.insert("tab_size".into(), Value::from(size));
        }
    }
}
