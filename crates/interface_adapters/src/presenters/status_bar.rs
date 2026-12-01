use std::time::Duration;

use entities::document::SheetKind;
use entities::encoding::Encoding;
use entities::text::line_col;
use use_cases::Editor;

use crate::view_models::StatusBarViewModel;

/// How long a status message stays visible.
pub const MESSAGE_DURATION: Duration = Duration::from_secs(6);

pub fn present(editor: &Editor) -> StatusBarViewModel {
    let message = editor
        .state()
        .status
        .as_ref()
        .filter(|m| m.shown_at.elapsed() < MESSAGE_DURATION)
        .map(|m| m.text.clone());
    let empty = StatusBarViewModel {
        position: String::new(),
        overwrite: false,
        plugin_statuses: Vec::new(),
        message,
        indentation: None,
        line_ending: None,
        encoding: None,
        syntax: None,
    };

    // An image or HTML sheet has no caret, indentation, line endings, encoding or syntax.
    let Some(doc) = editor
        .active_document()
        .filter(|d| d.sheet == SheetKind::Text)
    else {
        return empty;
    };

    let selection = doc.selection();
    let (line, column) = line_col(&doc.text, selection.head);
    let mut position = editor.tr_args(
        "Line {line}, Column {column}",
        &[("line", &(line + 1)), ("column", &(column + 1))],
    );
    if !selection.is_empty() {
        position.push_str("; ");
        position.push_str(&editor.tr_n(
            "{count} character selected",
            "{count} characters selected",
            selection.len(),
            &[],
        ));
    }

    let settings = editor.view_settings();
    let tab_size = settings.usize("tab_size", 4);
    // Sublime's defaults: the indentation and the syntax shown, line endings and encoding not.
    let shown = |key: &str, default: bool| settings.bool(key, default);
    StatusBarViewModel {
        position,
        overwrite: editor.overwrite_status(doc.id),
        plugin_statuses: editor
            .plugin_statuses(doc.id)
            .into_iter()
            .map(str::to_string)
            .collect(),
        indentation: shown("show_indentation", true).then(|| {
            if settings.bool("translate_tabs_to_spaces", false) {
                editor.tr_args("Spaces: {size}", &[("size", &tab_size)])
            } else {
                editor.tr_args("Tab Size: {size}", &[("size", &tab_size)])
            }
        }),
        line_ending: shown("show_line_endings", false)
            .then(|| doc.line_ending.label().to_string()),
        // A file in no encoding yet (plain ASCII, a new file) shows the one it will be saved in.
        encoding: shown("show_encoding", false).then(|| {
            match doc.encoding {
                Encoding::Undefined => {
                    Encoding::from_default_setting(settings.str("default_encoding"))
                }
                encoding => encoding,
            }
            .label()
            .to_string()
        }),
        syntax: shown("show_syntax", true).then(|| doc.syntax.clone()),
        ..empty
    }
}
