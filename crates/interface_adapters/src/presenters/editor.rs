use entities::command::Command;
use entities::document::{Document, DocumentId, RegionSet, SheetKind};
use entities::folding::fold_headers;
use entities::indent_guides::{indent_guides, Guide, GuideOptions};
use entities::minihtml;
use entities::settings::Settings;
use entities::text::line_col;
use entities::white_space::{
    drawn_white_space, ControlCharacters, ControlStyle, UnicodeWhiteSpace, WhiteSpaceOptions,
};
use serde_json::{json, Value};
use std::ops::Range;
use use_cases::documents::image_source;
use use_cases::find_replace::FIND_AREA;
use use_cases::plugin_popups::{HIDE_ON_MOUSE_MOVE, HIDE_ON_MOUSE_MOVE_AWAY};
use use_cases::Editor;

use crate::view_models::{
    AnnotationViewModel, AutoCompleteViewModel, CaretBlink, CaretViewModel, CompletionViewModel,
    EditorViewModel, FoldButtonViewModel, FontViewModel, HtmlViewModel, MinimapViewModel,
    PhantomLayout, PhantomViewModel, PopupViewModel, RegionViewModel, RulerStyle, RulerViewModel,
    SheetViewModel, Underline,
};
use crate::view_state::ViewState;

// Sublime's `add_regions` flags (`sublime.DRAW_EMPTY`, …).
const DRAW_EMPTY: u64 = 1;
const HIDE_ON_MINIMAP: u64 = 2;
const DRAW_EMPTY_AS_OVERWRITE: u64 = 4;
const DRAW_NO_FILL: u64 = 32;
const HIDDEN: u64 = 128;
const DRAW_NO_OUTLINE: u64 = 256;
const DRAW_SOLID_UNDERLINE: u64 = 512;
const DRAW_STIPPLED_UNDERLINE: u64 = 1024;
const DRAW_SQUIGGLY_UNDERLINE: u64 = 2048;

/// What the empty window suggests, one line each: the key bound to a command (Ctrl+N, or ⌘ keys
/// on macOS, as the keymap says) and what it does. Commands without a key are left out.
pub fn present_hints(editor: &Editor) -> Vec<String> {
    let hints = [
        (Command::new("new_file"), editor.tr("New File")),
        (Command::new("prompt_open_file"), editor.tr("Open File")),
        (Command::new("prompt_open_folder"), editor.tr("Open Folder")),
        (
            Command::with_args("show_overlay", json!({ "overlay": "command_palette" })),
            editor.tr("Command Palette"),
        ),
    ];
    hints
        .iter()
        .filter_map(|(command, action)| {
            let keys = editor.state().keymap.binding_for(command)?;
            Some(format!("{keys}  {action}"))
        })
        .collect()
}

/// The active document as the text area should show it.
pub fn present(editor: &mut Editor, view: &mut ViewState) -> Option<EditorViewModel> {
    let index = editor.state().active;
    present_document(editor, view, index)
}

/// The document at `index` as the text area of its group should show it.
pub fn present_document(
    editor: &mut Editor,
    view: &mut ViewState,
    index: usize,
) -> Option<EditorViewModel> {
    let active = index == editor.state().active;
    // "Highlight matches" off: the panel still counts them.
    let find_matches = if view.find_panel.visible && active && editor.state().find.highlight_matches
    {
        editor.find_matches()
    } else {
        Vec::new()
    };
    let marks = {
        let id = editor.state().documents.get(index)?.id;
        editor.view_marks(id)
    };
    let color_scheme = editor.color_scheme_name();
    let doc = editor.state().documents.get(index)?;
    let settings = editor.settings_of(doc.id);

    // The text takes the keyboard focus unless a panel or dialog has it.
    let take_focus = active
        && std::mem::take(&mut view.focus_editor)
        && view.quick_panel.is_none()
        && !view.find_panel.focus_requested
        && editor.state().pending_close.is_none();

    let len = doc.char_count();
    let popup = editor
        .plugin_popup()
        .filter(|p| p.view == doc.id)
        .map(|p| PopupViewModel {
            location: p.location.min(len),
            lines: minihtml::parse(&p.content),
            html: present_html(editor, &p.content),
            max_width: p.max_width,
            max_height: p.max_height,
            hide_on_mouse_move_away: p.flags & (HIDE_ON_MOUSE_MOVE | HIDE_ON_MOUSE_MOVE_AWAY) != 0,
        });
    let mut phantoms: Vec<PhantomViewModel> = doc
        .phantoms()
        .iter()
        .map(|p| {
            // Sublime's `LAYOUT_INLINE` (0), `LAYOUT_BELOW` (1), `LAYOUT_BLOCK` (2).
            let layout = match p.layout {
                1 => PhantomLayout::Below,
                2 => PhantomLayout::Block,
                _ => PhantomLayout::Inline,
            };
            let (a, b) = p.region;
            let point = if layout == PhantomLayout::Inline {
                a.min(b)
            } else {
                a.max(b)
            };
            PhantomViewModel {
                id: p.id,
                point,
                lines: minihtml::parse(&p.content),
                html: present_html(editor, &p.content),
                layout,
            }
        })
        .filter(|p| !p.lines.is_empty() || !p.html.images.is_empty())
        .collect();
    phantoms.sort_by_key(|p| (p.point, p.id));
    Some(EditorViewModel {
        document: doc.id,
        group: doc.group,
        active,
        read_only: doc.read_only,
        syntax: doc.syntax.clone(),
        color_scheme,
        selection: doc.selection(),
        extra_selections: doc.extra_selections().to_vec(),
        selection_revision: doc.selection_revision(),
        font_size: settings.f32("font_size", 11.0).clamp(4.0, 72.0),
        font: present_font(&settings),
        tab_size: settings.usize("tab_size", 4).max(1),
        word_wrap: settings.get("word_wrap") == Some(&Value::Bool(true)),
        wrap_width: settings.usize("wrap_width", 0),
        wrap_width_min: settings.str("wrap_width_style") == Some("min"),
        indent_subsequent_lines: settings.bool("indent_subsequent_lines", true),
        line_numbers: settings.bool("line_numbers", true),
        highlight_line: settings.bool("highlight_line", false),
        caret: present_caret(&settings),
        hide_pointer_while_typing: settings.bool("hide_pointer_while_typing", true),
        caret_lines: caret_lines(doc),
        highlight_gutter: settings.bool("highlight_gutter", true),
        highlight_line_number: settings.bool("highlight_line_number", true),
        relative_line_numbers: settings.bool("relative_line_numbers", false)
            && doc.extra_selections().is_empty(),
        scroll_past_end: settings.bool("scroll_past_end", true),
        scroll_context_lines: settings.usize("scroll_context_lines", 0),
        scroll_speed: settings.f32("scroll_speed", 1.0).max(0.0),
        line_padding: (
            settings.f32("line_padding_top", 0.0).max(0.0),
            settings.f32("line_padding_bottom", 0.0).max(0.0),
        ),
        margin: settings.f32("margin", 4.0).max(0.0),
        draw_centered: settings.bool("draw_centered", false),
        rulers: present_rulers(&settings),
        white_space: present_white_space(doc, &settings),
        control_characters: control_characters(&settings),
        indent_guides: present_indent_guides(doc, &settings),
        solid_guides: GuideOptions::parse(
            settings
                .strings("indent_guide_options")
                .iter()
                .map(String::as_str),
        )
        .solid,
        dimmed: !active && settings.bool("inactive_sheet_dimming", true),
        matched_brackets: marks.brackets,
        matched_tags: marks.tags,
        selection_matches: marks.selection_matches,
        auto_indent: settings.bool("auto_indent", true),
        find_matches,
        regions: doc
            .region_sets()
            .iter()
            // Find "In selection"'s area shows while the panel does.
            .filter(|set| set.key != FIND_AREA || view.find_panel.visible)
            .filter_map(|set| present_regions(editor, set, len))
            .collect(),
        show: doc
            .show_request()
            .map(|r| (r.point.min(len), r.center, doc.show_revision())),
        scroll_to: doc
            .viewport_request()
            .map(|position| (position, doc.show_revision())),
        folds: doc
            .folds()
            .iter()
            .map(|&(a, b)| (a.min(len), b.min(len)))
            .filter(|(a, b)| a < b)
            .collect(),
        // `fold_style: "scope_only"`: no folding by indentation, the only kind there is.
        fold_buttons: (settings.bool("fold_buttons", true)
            && settings.str("fold_style") != Some("scope_only"))
        .then(|| present_fold_buttons(doc, settings.usize("tab_size", 4).max(1))),
        fade_fold_buttons: settings.bool("fade_fold_buttons", true),
        sheet: present_sheet(editor, doc),
        take_focus,
        popup,
        phantoms,
        report_hover: editor.plugins_hear_hover(),
        auto_complete: present_auto_complete(editor, doc.id, len),
        minimap: view.show_minimap.then(|| MinimapViewModel {
            always_show_viewport: settings.bool("always_show_minimap_viewport", false),
            draw_border: settings.bool("draw_minimap_border", false),
            horizontal_scrolling: settings.bool("minimap_horizontal_scrolling", false),
        }),
        mousemap: editor.state().mousemap.clone(),
    })
}

/// At most this many rows of the auto-complete list are shown.
const MAX_COMPLETIONS: usize = 200;

fn present_auto_complete(
    editor: &Editor,
    document: DocumentId,
    len: usize,
) -> Option<AutoCompleteViewModel> {
    let list = editor.auto_complete().filter(|l| l.view == document)?;
    let items = list
        .shown
        .iter()
        .take(MAX_COMPLETIONS)
        .map(|shown| {
            let c = &shown.completion;
            CompletionViewModel {
                trigger: c.trigger.clone(),
                matched: shown.matched.clone(),
                annotation: c.annotation.clone(),
                kind_letter: c.kind.letter.chars().take(1).collect(),
                kind_name: c.kind.name.clone(),
                kind_id: c.kind.id,
            }
        })
        .collect();
    let selected = list.selected.min(MAX_COMPLETIONS - 1);
    let details_source = list
        .shown
        .get(selected)
        .map(|s| s.completion.details.clone())
        .unwrap_or_default();
    let details = minihtml::parse(&details_source);
    let details_html = present_html(editor, &details_source);
    Some(AutoCompleteViewModel {
        location: list.start.min(len),
        items,
        selected,
        details,
        details_html,
    })
}

/// minihtml read into boxes, with the bytes of its images (`<img src>`).
/// What an HTML or image sheet shows; `None` for a text sheet.
fn present_sheet(editor: &Editor, doc: &Document) -> Option<SheetViewModel> {
    match &doc.sheet {
        SheetKind::Text => None,
        SheetKind::Html(contents) => Some(SheetViewModel::Html(present_html(editor, contents))),
        SheetKind::Image => {
            let src = image_source(doc.path.as_deref()?);
            let bytes = editor.html_image(&src);
            Some(SheetViewModel::Image { src, bytes })
        }
    }
}

pub fn present_html(editor: &Editor, html: &str) -> HtmlViewModel {
    let block = minihtml::parse_html(html);
    let mut images: Vec<(String, std::rc::Rc<Vec<u8>>)> = Vec::new();
    let mut sources = Vec::new();
    image_sources(&block, &mut sources);
    for src in sources {
        if images.iter().all(|(s, _)| *s != src) {
            if let Some(bytes) = editor.html_image(&src) {
                images.push((src, bytes));
            }
        }
    }
    HtmlViewModel { block, images }
}

fn image_sources(block: &minihtml::Block, sources: &mut Vec<String>) {
    for content in &block.content {
        match content {
            minihtml::Content::Line(line) => sources.extend(
                line.iter()
                    .filter_map(|s| s.image.as_ref().map(|i| i.src.clone())),
            ),
            minihtml::Content::Block(inner) => image_sources(inner, sources),
            minihtml::Content::Table(rows) => rows
                .iter()
                .flatten()
                .for_each(|cell| image_sources(cell, sources)),
            minihtml::Content::Rule => {}
        }
    }
}

/// A region set as drawn: Sublime fills and outlines regions unless the flags say otherwise
/// (plugins combine the underline flags with `DRAW_NO_FILL | DRAW_NO_OUTLINE`).
fn present_regions(editor: &Editor, set: &RegionSet, len: usize) -> Option<RegionViewModel> {
    if set.flags & HIDDEN != 0 {
        return None;
    }
    let has = |flag: u64| set.flags & flag != 0;
    let underline = if has(DRAW_SQUIGGLY_UNDERLINE) {
        Some(Underline::Squiggly)
    } else if has(DRAW_STIPPLED_UNDERLINE) {
        Some(Underline::Stippled)
    } else if has(DRAW_SOLID_UNDERLINE) {
        Some(Underline::Solid)
    } else {
        None
    };
    let mut annotations: Vec<AnnotationViewModel> = set
        .regions
        .iter()
        .zip(&set.annotations)
        .map(|(&(a, b), html)| AnnotationViewModel {
            point: a.min(b).min(len),
            lines: minihtml::parse(html),
            html: present_html(editor, html),
        })
        .filter(|a| !a.lines.is_empty())
        .collect();
    annotations.sort_by_key(|a| a.point);
    let mut ranges: Vec<_> = set
        .regions
        .iter()
        .map(|&(a, b)| a.min(b).min(len)..a.max(b).min(len))
        .collect();
    ranges.sort_by_key(|r| (r.start, r.end));
    Some(RegionViewModel {
        ranges,
        scope: set.scope.clone(),
        icon: set.icon.clone(),
        icon_image: editor.region_icon(&set.icon),
        fill: !has(DRAW_NO_FILL),
        on_minimap: !has(HIDE_ON_MINIMAP),
        outline: !has(DRAW_NO_OUTLINE),
        underline,
        draw_empty: has(DRAW_EMPTY),
        overwrite_empty: has(DRAW_EMPTY_AS_OVERWRITE),
        key: set.key.clone(),
        annotations,
        annotation_color: set.annotation_color.clone(),
    })
}

/// The lines on screen and a screen's worth around them (for the next scroll), 0-based.
fn lines_around_visible(doc: &Document) -> Range<usize> {
    let (start, end) = doc.visible_range();
    let (first, last) = (line_col(&doc.text, start).0, line_col(&doc.text, end).0);
    let margin = last - first + 1;
    first.saturating_sub(margin)..last + margin + 1
}

/// The line of each selection's caret, in order, once each.
fn caret_lines(doc: &Document) -> Vec<usize> {
    let mut lines: Vec<usize> = doc
        .selections()
        .iter()
        .map(|s| line_col(&doc.text, s.head).0)
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines
}

/// `rulers`: each a column or `[column, style, width]`, the rest from `ruler_style` and
/// `ruler_width` (Sublime 4215: "dotted" and 1 by default).
/// `caret_style` (`smooth`, `phase`, `blink`, `solid`, `wide`; anything else is solid) and the
/// caret's extra pixels, as Sublime 4215 draws them (1 + `caret_extra_width` wide, `wide` one more).
fn present_caret(settings: &Settings) -> CaretViewModel {
    let style = settings.str("caret_style").unwrap_or("solid");
    let blink = match style {
        "blink" => CaretBlink::Blink,
        "smooth" => CaretBlink::Smooth,
        "phase" => CaretBlink::Phase,
        _ => CaretBlink::Solid,
    };
    let extra = |key: &str, default: f32| settings.f32(key, default).clamp(0.0, 100.0);
    CaretViewModel {
        blink,
        width: 1.0 + extra("caret_extra_width", 1.0) + f32::from(u8::from(style == "wide")),
        extra_top: extra("caret_extra_top", 4.0),
        extra_bottom: extra("caret_extra_bottom", 4.0),
        block: settings.bool("block_caret", false),
    }
}

/// `font_face` and `font_options` (of which only `no_bold` and `no_italic` change what is drawn:
/// the rest are about antialiasing, ligatures and the system's renderer, which egui has no say in).
pub(crate) fn present_font(settings: &Settings) -> FontViewModel {
    let options = settings.strings("font_options");
    FontViewModel {
        face: settings
            .str("font_face")
            .unwrap_or_default()
            .trim()
            .to_string(),
        no_bold: options.iter().any(|o| o == "no_bold"),
        no_italic: options.iter().any(|o| o == "no_italic"),
    }
}

fn present_rulers(settings: &Settings) -> Vec<RulerViewModel> {
    let style_of = |value: Option<&Value>, default: RulerStyle| match value.and_then(Value::as_str)
    {
        Some("dotted") => RulerStyle::Dotted,
        Some("stippled") => RulerStyle::Stippled,
        Some("solid") => RulerStyle::Solid,
        _ => default,
    };
    let style = style_of(settings.get("ruler_style"), RulerStyle::Dotted);
    let width = settings.f32("ruler_width", 1.0).max(0.5);
    settings
        .get("rulers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|ruler| {
            let (column, parts) = match ruler {
                Value::Array(parts) => (parts.first()?.as_u64()?, parts.as_slice()),
                value => (value.as_u64()?, &[][..]),
            };
            Some(RulerViewModel {
                column: column as usize,
                style: style_of(parts.get(1), style),
                width: parts
                    .get(2)
                    .and_then(Value::as_f64)
                    .map_or(width, |w| (w as f32).max(0.5)),
            })
        })
        .collect()
}

/// A setting that is a list of strings or a single one (`draw_white_space: "all"`).
fn string_list(settings: &Settings, key: &str, default: &[&str]) -> Vec<String> {
    match settings.get(key) {
        Some(Value::String(one)) => vec![one.clone()],
        Some(Value::Array(_)) => settings.strings(key),
        _ => default.iter().map(|s| s.to_string()).collect(),
    }
}

fn present_white_space(doc: &Document, settings: &Settings) -> Vec<usize> {
    if doc.sheet != SheetKind::Text {
        return Vec::new();
    }
    let options = string_list(settings, "draw_white_space", &["selection"]);
    let options = WhiteSpaceOptions::parse(options.iter().map(String::as_str));
    drawn_white_space(
        &doc.text,
        lines_around_visible(doc),
        &doc.selections(),
        &options,
        settings.bool("translate_tabs_to_spaces", false),
    )
}

fn control_characters(settings: &Settings) -> ControlCharacters {
    let style = match settings.str("control_character_style") {
        Some("names") => ControlStyle::Names,
        _ => ControlStyle::Hex,
    };
    let unicode = match settings.str("draw_unicode_white_space") {
        Some("none") => UnicodeWhiteSpace::None,
        Some("all") => UnicodeWhiteSpace::All,
        _ => UnicodeWhiteSpace::Punctuation,
    };
    ControlCharacters {
        style,
        unicode_white_space: unicode,
        bidi: settings.bool("draw_unicode_bidi", true),
    }
}

fn present_indent_guides(doc: &Document, settings: &Settings) -> Vec<Guide> {
    if doc.sheet != SheetKind::Text || !settings.bool("draw_indent_guides", true) {
        return Vec::new();
    }
    let options = string_list(settings, "indent_guide_options", &["draw_normal"]);
    let options = GuideOptions::parse(options.iter().map(String::as_str));
    indent_guides(
        &doc.text,
        settings.usize("tab_size", 4),
        lines_around_visible(doc),
        Some(line_col(&doc.text, doc.selection().head).0),
        options,
    )
}

/// The gutter's fold arrows on the lines on screen (and a screen's worth around them, for the
/// next scroll): an open arrow where a block starts, a closed one where a fold does.
fn present_fold_buttons(doc: &Document, tab_size: usize) -> Vec<FoldButtonViewModel> {
    if doc.sheet != SheetKind::Text {
        return Vec::new();
    }
    let (start, end) = doc.visible_range();
    let (first, last) = (line_col(&doc.text, start).0, line_col(&doc.text, end).0);
    let margin = last - first + 1;
    let folded: Vec<usize> = doc
        .folds()
        .iter()
        .map(|&(a, _)| line_col(&doc.text, a).0)
        .collect();
    let mut buttons: Vec<FoldButtonViewModel> = fold_headers(
        &doc.text,
        first.saturating_sub(margin),
        last + margin,
        tab_size,
    )
    .into_iter()
    .filter(|line| !folded.contains(line))
    .map(|line| FoldButtonViewModel {
        line,
        folded: false,
    })
    .chain(
        folded
            .iter()
            .map(|&line| FoldButtonViewModel { line, folded: true }),
    )
    .collect();
    buttons.sort_by_key(|b| b.line);
    buttons.dedup_by_key(|b| b.line);
    buttons
}
