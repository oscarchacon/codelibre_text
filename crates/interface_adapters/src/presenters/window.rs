use std::path::{Path, PathBuf};

use entities::document::Document;
use use_cases::Editor;

/// Window title as Sublime 4215 writes it: `<file>[ •] [(<project>)] - CodeLibre Text`.
///
/// - The file is its full path (`show_full_path`, default true, false on macOS) or its name; with
///   `show_rel_path` a file inside one of the window's folders is its path from that folder, with
///   `/` between the parts, after the folder's name when the window has several folders
///   (`proj2/deep/b.txt`). A view without a file shows its name.
/// - `•` when it has unsaved changes, and for any view without a file that is not a scratch one
///   (Sublime marks an empty untitled view too).
/// - The project file's name, or else the folders' names (their `name` in the project data, else
///   the folder's own), separated by commas.
pub fn present_title(editor: &Editor) -> String {
    let Some(doc) = editor.active_document() else {
        return "CodeLibre Text".to_string();
    };
    let settings = editor.view_settings();
    let folders = window_folders(editor);
    let name = match &doc.path {
        Some(path) => settings
            .bool("show_rel_path", false)
            .then(|| relative_path(path, &folders))
            .flatten()
            .unwrap_or_else(|| {
                if settings.bool("show_full_path", true) {
                    path.display().to_string()
                } else {
                    doc.name()
                }
            }),
        None => editor.document_name(doc),
    };
    let dirty = if unsaved(doc) { " •" } else { "" };
    let project = match editor.project_file().and_then(Path::file_stem) {
        Some(stem) => format!(" ({})", stem.to_string_lossy()),
        None if folders.is_empty() => String::new(),
        None => {
            let names: Vec<&str> = folders.iter().map(|(_, name)| name.as_str()).collect();
            format!(" ({})", names.join(", "))
        }
    };
    format!("{name}{dirty}{project} - CodeLibre Text")
}

fn unsaved(doc: &Document) -> bool {
    doc.is_dirty() || (doc.path.is_none() && !doc.scratch && !doc.read_only)
}

/// The window's folders, each with the name the title shows for it.
fn window_folders(editor: &Editor) -> Vec<(PathBuf, String)> {
    let named = editor
        .state()
        .project
        .as_ref()
        .map(|project| project.folders())
        .unwrap_or_default();
    editor
        .state()
        .folders
        .iter()
        .map(|folder| {
            let name = named
                .iter()
                .find(|(path, _)| path == folder)
                .and_then(|(_, name)| name.clone())
                .or_else(|| {
                    folder
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| folder.display().to_string());
            (folder.clone(), name)
        })
        .collect()
}

/// `path` from the first folder holding it, parts joined with `/`, after the folder's name when
/// there are several folders; `None` outside them.
fn relative_path(path: &Path, folders: &[(PathBuf, String)]) -> Option<String> {
    folders.iter().find_map(|(folder, name)| {
        let inside = path.strip_prefix(folder).ok()?;
        let mut parts: Vec<String> = inside
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect();
        if parts.is_empty() {
            return None;
        }
        if folders.len() > 1 {
            parts.insert(0, name.clone());
        }
        Some(parts.join("/"))
    })
}
