use std::time::Duration;

use entities::document::{Document, SheetKind};
use entities::encoding::Encoding;
use entities::settings::Settings;
use entities::text::{line_col, line_virtual_col};
use serde_json::Value;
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

    let settings = editor.view_settings();
    let tab_size = settings.usize("tab_size", 4);
    let position = describe_selections(editor, doc, &settings, tab_size);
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
        line_ending: shown("show_line_endings", false).then(|| doc.line_ending.label().to_string()),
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

/// Sublime 4215's selection description: "2 selection regions" for several selections, "3
/// characters selected" (with "2 lines, " before it when it spans lines) for one selection, and
/// for a caret its line and column as `show_line_column` says: `"enabled"` (or `true`, the
/// default) "Line 1, Column 6", `"compact"` "1, 6", anything else nothing. The column is virtual
/// (tabs to the next tab stop) only when `selection_description_column_type` is `"virtual"`.
fn describe_selections(
    editor: &Editor,
    doc: &Document,
    settings: &Settings,
    tab_size: usize,
) -> String {
    let selections = doc.selections();
    if selections.len() > 1 {
        return editor.tr_n(
            "{count} selection region",
            "{count} selection regions",
            selections.len(),
            &[],
        );
    }
    let selection = doc.selection();
    if !selection.is_empty() {
        let (first, _) = line_col(&doc.text, selection.start());
        let (last, _) = line_col(&doc.text, selection.end());
        let count = selection.len();
        return if last > first {
            editor.tr_n(
                "{lines} lines, {count} character selected",
                "{lines} lines, {count} characters selected",
                count,
                &[("lines", &(last - first + 1))],
            )
        } else {
            editor.tr_n(
                "{count} character selected",
                "{count} characters selected",
                count,
                &[],
            )
        };
    }
    let (line, column) = match settings.str("selection_description_column_type") {
        Some("virtual") | None => line_virtual_col(&doc.text, selection.head, tab_size),
        Some(_) => line_col(&doc.text, selection.head),
    };
    let (line, column) = (line + 1, column + 1);
    match settings.get("show_line_column") {
        None | Some(Value::Bool(true)) => editor.tr_args(
            "Line {line}, Column {column}",
            &[("line", &line), ("column", &column)],
        ),
        Some(Value::String(style)) if style == "enabled" => editor.tr_args(
            "Line {line}, Column {column}",
            &[("line", &line), ("column", &column)],
        ),
        Some(Value::String(style)) if style == "compact" => format!("{line}, {column}"),
        Some(_) => String::new(),
    }
}
