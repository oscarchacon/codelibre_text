//! The text area: gutter with line numbers, current line highlight, rulers, find matches, plugins'
//! regions and icons, and the text itself (an egui `TextEdit` colored by the syntect engine).
//!
//! **The one place a view writes to the model.** egui's `TextEdit` needs `&mut String` and owns
//! typing, caret movement, IME and undo. Copying the whole buffer every frame would be too slow, so
//! the text widget edits `Document::text` in place (via `Editor::text_for_editing`) and reports the
//! caret back with `UiEvent::SelectionChanged`. Selections set by commands flow the other way:
//! when the document's `selection_revision` changes, the view moves the widget's caret.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{
    Align2, Color32, Event, FontId, Id, Key, Modifiers, Rect, RichText, Shape, Stroke, TextEdit,
    Vec2,
};
use entities::document::DocumentId;
use entities::menu::ContextMenuTarget;
use entities::selection::Selection;
use entities::text::{byte_to_char, char_to_byte, line_col};
use entities::text_commands::CaretMotion;
use entities::view_geometry::{self, ViewGeometry};
use entities::white_space;
use interface_adapters::controllers::ui_controller::UiEvent;
use interface_adapters::view_models::{
    AutoCompleteViewModel, CaretBlink, CompletionViewModel, ContextMenuViewModel, EditorViewModel,
    PhantomLayout, PhantomViewModel, PopupViewModel, RegionViewModel, RulerStyle, RulerViewModel,
    SheetViewModel, Underline,
};
use use_cases::plugin_popups::HoverZone;

use crate::input;
use crate::syntax_engine::{to_color32, BlockCaretGlobals, SharedSyntaxEngine};
use crate::views::minihtml_view::{self, show_html, HtmlColors};
use crate::views::row_padding::RowPadding;
use crate::views::text_fonts::TextFonts;
use crate::views::text_layout::{self, isolate};
use crate::views::{context_menu, drag_select, minimap, scrolling};

/// Sublime font sizes are points; egui sizes are pixels at 96 dpi.
const POINTS_TO_PIXELS: f32 = 4.0 / 3.0;

pub enum EditorText<'a> {
    Editable(&'a mut String),
    ReadOnly(&'a str),
}

/// Which command-made selection each document's widget has already applied.
#[derive(Default)]
pub struct SelectionSync {
    applied_revision: HashMap<DocumentId, u64>,
    /// The same for plugins' `view.show` requests.
    applied_show: HashMap<DocumentId, u64>,
}

pub fn widget_id(document: DocumentId) -> Id {
    Id::new(("editor", document))
}

pub fn show(
    ui: &mut egui::Ui,
    model: &EditorViewModel,
    text: EditorText,
    engine: &SharedSyntaxEngine,
    sync: &mut SelectionSync,
    menu: Option<&ContextMenuViewModel>,
    events: &mut Vec<UiEvent>,
) {
    let id = widget_id(model.document);
    let ctx = ui.ctx().clone();
    let mut engine = engine.borrow_mut();
    let mut colors = Colors::from_scheme(&engine.scheme(&model.color_scheme).settings);
    if model.dimmed {
        colors = colors.dimmed();
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, colors.background);
    }
    let block_caret = BlockCaretColors::new(engine.block_caret(&model.color_scheme), &colors);
    let region_colors: Vec<Color32> = model
        .regions
        .iter()
        .map(|r| {
            engine
                .scope_color(&model.color_scheme, &r.scope)
                .unwrap_or(colors.foreground)
        })
        .collect();

    // Like Sublime, the text of the focused group has the keyboard focus unless a panel, overlay
    // or dialog took it.
    if model.active && (model.take_focus || ctx.memory(|m| m.focused().is_none())) {
        ctx.memory_mut(|m| m.request_focus(id));
    }

    // Follow selections made by commands (find, go to line, text commands…).
    let mut reveal = false;
    if sync.applied_revision.get(&model.document) != Some(&model.selection_revision) {
        set_widget_selection(&ctx, id, model.selection);
        sync.applied_revision
            .insert(model.document, model.selection_revision);
        reveal = true;
    }
    // And `view.show` from plugins.
    let show = model
        .show
        .filter(|&(_, _, revision)| sync.applied_show.get(&model.document) != Some(&revision));
    if let Some((_, _, revision)) = show {
        sync.applied_show.insert(model.document, revision);
    }
    // And `view.set_viewport_position`.
    let scroll_to = model
        .scroll_to
        .filter(|&(_, revision)| sync.applied_show.get(&model.document) != Some(&revision));
    if let Some((_, revision)) = scroll_to {
        sync.applied_show.insert(model.document, revision);
    }

    // Tab, Shift+Tab and Enter follow Sublime's indentation settings, so the use cases handle them.
    // With several selections (Ctrl+D) the widget only knows the primary one, so typing, deleting
    // and moving the carets go to the use cases too.
    let has_focus = ctx.memory(|m| m.has_focus(id));
    let typing = has_focus && matches!(text, EditorText::Editable(_)) && ui.input(is_typing);
    let hide_pointer = hide_pointer_while_typing(&ctx, model, typing);
    let mut key_events = Vec::new();
    // What the widget is about to type (it may open the auto-complete list).
    let mut typed = String::new();
    if has_focus && matches!(text, EditorText::Editable(_)) {
        ui.input_mut(|i| {
            if !model.extra_selections.is_empty() {
                key_events.extend(take_multi_selection_keys(i));
            }
            for event in &i.events {
                if let Event::Text(text) = event {
                    typed.push_str(text);
                }
            }
            if i.consume_key(Modifiers::NONE, Key::Tab) {
                key_events.push(UiEvent::TabPressed);
            } else if i.consume_key(Modifiers::SHIFT, Key::Tab) {
                key_events.push(UiEvent::ShiftTabPressed);
            } else if model.auto_indent && i.consume_key(Modifiers::NONE, Key::Enter) {
                key_events.push(UiEvent::EnterPressed);
            }
        });
    }

    // `font_face` (once `app.rs` registered it) and its bold and italic faces.
    let fonts = TextFonts::of(
        &model.font,
        model.font_size * POINTS_TO_PIXELS,
        &ui.fonts(|f| f.families()),
    );
    let font = fonts.regular().clone();
    // `line_padding_*`: rows taller than the font's, the glyphs between the paddings.
    let padding = RowPadding {
        glyphs: ui.fonts(|f| f.row_height(&font)),
        top: model.line_padding.0,
        bottom: model.line_padding.1,
    };
    let row_height = padding.row_height();
    // A char's width as laid out: egui rounds where each glyph starts to a pixel.
    let pixels_per_point = ui.ctx().pixels_per_point();
    let char_width =
        (ui.fonts(|f| f.glyph_width(&font, '0')) * pixels_per_point).round() / pixels_per_point;
    // How wide egui lays a tab out (4 spaces), which 	ext_layout::size_tabs corrects.
    let tab_advance = ui.fonts(|f| f.glyph_width(&font, '\t'));
    {
        let visuals = ui.visuals_mut();
        visuals.selection.bg_fill = colors.selection;
        visuals.selection.stroke = Stroke::new(1.0_f32, colors.foreground);
        // The carets are ours (`paint_carets`): the widget's is not drawn.
        visuals.text_cursor.stroke = Stroke::new(0.0_f32, Color32::TRANSPARENT);
        visuals.text_cursor.blink = false;
        visuals.extreme_bg_color = colors.background;
    }

    let (mut read_only_text, editable) = match text {
        EditorText::Editable(text) => ("", Some(text)),
        EditorText::ReadOnly(text) => (text, None),
    };
    let line_count = editable
        .as_ref()
        .map_or(read_only_text, |t| t.as_str())
        .matches('\n')
        .count()
        + 1;
    let gutter_width = if model.line_numbers {
        (line_count.to_string().len().max(3) as f32 + 2.5) * char_width
    } else {
        char_width
    } + fold_column(model, char_width);
    // A column for the regions' icons, left of the line numbers, while some region set has one.
    let gutter_width = gutter_width
        + if has_icons(model) {
            icon_size(padding.glyphs)
        } else {
            0.0
        };

    // As in Sublime the minimap sits between the text and the vertical scroll bar: the scroll area
    // takes the whole width (so its bar stays at the window's edge, where it is seen, and the wheel
    // scrolls over the minimap too) and the text keeps out of the minimap's strip.
    let minimap_width = if model.minimap.is_some() {
        minimap::width(ui.available_width())
    } else {
        0.0
    };
    let bar_lane = if minimap_width > 0.0 {
        minimap::bar_lane(&ui.spacing().scroll)
    } else {
        0.0
    };
    let reserved = minimap_width + bar_lane;
    // How far right of the gutter the text starts (`margin`, `draw_centered`): the layouter
    // shifts the text's rows by it, so whatever is drawn from the galley follows.
    let inset = std::cell::Cell::new(model.margin);
    let scroll_area = ui.available_rect_before_wrap();
    let scroll = scrolling::with_scroll_speed(&ctx, scroll_area, model.scroll_speed, || {
        egui::ScrollArea::both()
            .id_salt(("editor_scroll", model.document))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let shown = ui.clip_rect();
                let viewport = shown.with_max_x(shown.right() - reserved);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.add_space(gutter_width);
                    // Placeholder painted under the text once the layout is known.
                    let background = ui.painter().add(Shape::Noop);

                    let wrap = wrap_columns(
                        model,
                        viewport.width(),
                        gutter_width + model.margin,
                        char_width,
                    )
                    .map(|columns| text_layout::Wrap {
                        width: columns as f32 * char_width,
                        indent_subsequent_lines: model.indent_subsequent_lines,
                        char_width,
                    });
                    let wrap_width = wrap.map_or(f32::INFINITY, |w| w.width);
                    // Phantoms take room in the text: their sizes from the last frame.
                    let phantom_sizes: Vec<Vec2> = model
                        .phantoms
                        .iter()
                        .map(|p| {
                            ctx.memory(|m| m.area_rect(phantom_id(model.document, p.id)))
                                .map_or(Vec2::ZERO, |r| r.size())
                        })
                        .collect();
                    // Matched brackets and tags the color scheme marks by coloring them.
                    let marks = caret_marks(model, &colors);
                    let colored_marks: Vec<(Range<usize>, Mark)> = marks
                        .iter()
                        .filter(|(_, mark)| mark.underline.is_none())
                        .cloned()
                        .collect();
                    let mut layouter = |ui: &egui::Ui, text: &str, _wrap_width: f32| {
                        let mut job = engine.layout_job(
                            model.document,
                            text,
                            &model.syntax,
                            &model.color_scheme,
                            &fonts,
                        );
                        padding.apply(&mut job);
                        color_marks(&mut job, text, &colored_marks);
                        make_room_for_phantoms(
                            &mut job,
                            text,
                            model,
                            &phantom_sizes,
                            row_height,
                            char_width,
                        );
                        make_room_for_labels(&mut job, text, model, char_width);
                        text_layout::size_tabs(
                            &mut job,
                            text,
                            model.tab_size,
                            char_width,
                            tab_advance,
                        );
                        hide_folds(&mut job, text, &model.folds, char_width);
                        // Laid out again only when the text, its look or the wrap change.
                        let key = egui::epaint::util::hash((
                            &job,
                            wrap.map(|w| (w.width.to_bits(), w.indent_subsequent_lines)),
                            model.tab_size,
                            padding.top.to_bits(),
                        ));
                        let cache = id.with("layout");
                        let galley = match ui
                            .ctx()
                            .data(|d| d.get_temp::<(u64, Arc<egui::Galley>)>(cache))
                        {
                            Some((cached, galley)) if cached == key => galley,
                            _ => {
                                let mut galley = ui.fonts(|f| text_layout::lay_out(f, job, wrap));
                                text_layout::fit_tabs(&mut galley, model.tab_size, char_width);
                                let galley = padding.lower_glyphs(Arc::new(galley));
                                ui.ctx()
                                    .data_mut(|d| d.insert_temp(cache, (key, galley.clone())));
                                galley
                            }
                        };
                        // Centered: `wrap_width` columns (and a pixel) wide when the view wraps
                        // at it, else as wide as the text (and the caret's column past it without
                        // word wrap), as Sublime 4215 does.
                        let centered_width = model.draw_centered.then(|| match wrap {
                            Some(wrap) if model.wrap_width > 0 => wrap.width + 1.0,
                            Some(_) => galley.rect.width(),
                            None => galley.rect.width() + char_width,
                        });
                        let placed = view_geometry::text_inset(
                            model.margin,
                            gutter_width,
                            viewport.width() - gutter_width - model.margin,
                            centered_width,
                        )
                        .round();
                        inset.set(placed);
                        if placed == 0.0 {
                            return galley;
                        }
                        let shifted = id.with("placed");
                        match ui
                            .ctx()
                            .data(|d| d.get_temp::<(u64, u32, Arc<egui::Galley>)>(shifted))
                        {
                            Some((cached, at, galley))
                                if cached == key && at == placed.to_bits() =>
                            {
                                galley
                            }
                            _ => {
                                let galley = Arc::new(text_layout::shift(&galley, placed));
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(shifted, (key, placed.to_bits(), galley.clone()))
                                });
                                galley
                            }
                        }
                    };
                    let min_height = if model.scroll_past_end {
                        viewport.height() * 2.0 - row_height * 3.0
                    } else {
                        viewport.height()
                    };
                    let buffer: &mut dyn egui::TextBuffer = match editable {
                        Some(text) => text,
                        None => &mut read_only_text,
                    };
                    let before_right_press = context_menu::state_before_right_press(&ctx, id);
                    let before_drag = drag_select::state_before(&ctx, id);
                    let output = TextEdit::multiline(buffer)
                        .id(id)
                        .font(font.clone())
                        .code_editor()
                        .frame(false)
                        // The text's own rows start `inset` right of it.
                        .margin(egui::Margin {
                            left: 0,
                            right: 4,
                            top: 0,
                            bottom: 0,
                        })
                        .desired_width(if wrap.is_some() {
                            wrap_width + 8.0
                        } else {
                            f32::INFINITY
                        })
                        .min_size(Vec2::new(viewport.width() - gutter_width, min_height))
                        .layouter(&mut layouter)
                        .show(ui);

                    // A click in another view's text (beside it, or in another group) gives it the focus.
                    if !model.active
                        && (output.response.clicked() || output.response.gained_focus())
                    {
                        events.push(UiEvent::FocusView(model.document));
                    }
                    let text = output.galley.text();
                    // A right click keeps the selection (its menu's Copy is about it), as in Sublime.
                    let kept = context_menu::keep_selection(
                        &ctx,
                        id,
                        &output.response,
                        before_right_press,
                    );
                    // Ctrl + click, Alt + click, column drags…: several selections, the use cases'.
                    let layer = ui.layer_id();
                    let text_area = output.response.rect.intersect(viewport);
                    let in_text = |pos: egui::Pos2| {
                        text_area.contains(pos)
                            && pos.x >= viewport.left() + gutter_width
                            && ctx.layer_id_at(pos) == Some(layer)
                    };
                    let dragged = drag_select::follow(
                        &ctx,
                        &drag_select::Text {
                            id,
                            document: model.document,
                            galley: &output.galley,
                            origin: output.galley_pos,
                            char_width,
                            mousemap: &model.mousemap,
                        },
                        before_drag,
                        in_text,
                        events,
                    );
                    if dragged.selection.is_some() && !model.active {
                        events.push(UiEvent::FocusView(model.document));
                    }
                    let kept = kept.or(dragged.selection);
                    let selection = kept
                        .or(output.cursor_range.map(|r| r.as_ccursor_range()))
                        .map(|r| Selection::new(r.secondary.index, r.primary.index))
                        .unwrap_or(model.selection);
                    if output.response.clicked()
                        || output
                            .response
                            .drag_started_by(egui::PointerButton::Primary)
                    {
                        events.push(UiEvent::TextClicked(model.document));
                    }
                    if output.response.changed() {
                        events.push(UiEvent::TextEdited(model.document));
                    }
                    if selection != model.selection || output.response.changed() {
                        events.push(UiEvent::SelectionChanged(model.document, selection));
                    }
                    if output.response.double_clicked() {
                        if let Some(pointer) = output.response.interact_pointer_pos() {
                            let at = output.galley.cursor_from_pos(pointer - output.galley_pos);
                            events
                                .push(UiEvent::TextDoubleClicked(model.document, at.ccursor.index));
                        }
                    }
                    // A mouse binding's command on release, about the selection the click made.
                    if let Some(command) = dragged.release {
                        events.push(UiEvent::RunCommand(command));
                    }
                    if output.response.changed() && !typed.is_empty() {
                        events.push(UiEvent::TextTyped(
                            model.document,
                            std::mem::take(&mut typed),
                        ));
                    }

                    let galley = &output.galley;
                    let origin = output.galley_pos;
                    // A right click: the menu of the char clicked (its view takes the focus first).
                    let menu_point = Id::new(("context_menu_point", model.document));
                    // The gutter opens the same menu, at the first char of the row clicked (the fold
                    // buttons, interacted later, stay on top of it).
                    let gutter = ui.interact(
                        Rect::from_min_max(
                            viewport.left_top(),
                            egui::pos2(viewport.left() + gutter_width, viewport.bottom()),
                        ),
                        widget_id(model.document).with("gutter"),
                        egui::Sense::CLICK,
                    );
                    for (response, in_gutter) in [(&output.response, false), (&gutter, true)] {
                        if !response.secondary_clicked() {
                            continue;
                        }
                        if !model.active {
                            events.push(UiEvent::FocusView(model.document));
                        }
                        if let Some(pointer) = response.interact_pointer_pos() {
                            let at = if in_gutter {
                                egui::vec2(0.0, pointer.y - origin.y)
                            } else {
                                pointer - origin
                            };
                            let point = galley.cursor_from_pos(at).ccursor.index;
                            let keys = input::modifier_names(ctx.input(|i| i.modifiers));
                            ctx.data_mut(|d| d.insert_temp(menu_point, (point, keys)));
                        }
                    }
                    let (point, modifier_keys) = ctx
                        .data(|d| d.get_temp::<(usize, Vec<String>)>(menu_point))
                        .unwrap_or((selection.head, Vec::new()));
                    let target = ContextMenuTarget::Text {
                        document: model.document,
                        point,
                        modifier_keys,
                    };
                    context_menu::attach(&output.response, target.clone(), menu, events);
                    context_menu::attach(&gutter, target, menu, events);
                    let caret = galley
                        .pos_from_ccursor(CCursor::new(selection.head))
                        .translate(origin.to_vec2());

                    let mut shapes = Vec::new();
                    // Only the view with the focus shows its carets and their lines, as in Sublime 4215
                    // (not one in another group, nor with the focus in a panel).
                    let focused = ctx.memory(|m| m.has_focus(id));
                    if model.highlight_line && focused {
                        // The row of every caret (the primary one as the widget has it now).
                        let carets = std::iter::once(selection)
                            .chain(model.extra_selections.iter().copied())
                            .filter(Selection::is_empty);
                        for caret in carets {
                            let at = galley
                                .pos_from_ccursor(CCursor::new(caret.head))
                                .translate(origin.to_vec2());
                            shapes.push(Shape::rect_filled(
                                Rect::from_min_max(
                                    egui::pos2(viewport.left(), at.top()),
                                    egui::pos2(viewport.right(), at.top() + row_height),
                                ),
                                0.0,
                                colors.line_highlight,
                            ));
                        }
                    }
                    for ruler in &model.rulers {
                        let x = origin.x + inset.get() + ruler.column as f32 * char_width;
                        shapes.extend(ruler_shapes(ruler, x, viewport, colors.guide));
                    }
                    shapes.extend(find_match_shapes(
                        model,
                        text,
                        galley,
                        origin,
                        viewport,
                        char_width,
                        colors.find_highlight,
                    ));
                    for &(start, _) in &model.folds {
                        let at = galley
                            .pos_from_ccursor(CCursor::new(start))
                            .translate(origin.to_vec2());
                        let glyphs = padding.glyphs_in(at);
                        let marker = Rect::from_min_size(
                            egui::pos2(at.left() + char_width * 0.5, glyphs.top() + 1.0),
                            Vec2::new(char_width * FOLD_MARKER_COLUMNS, padding.glyphs - 2.0),
                        );
                        if !viewport.intersects(marker) {
                            continue;
                        }
                        let response =
                            ui.interact(marker, id.with(("fold", start)), egui::Sense::CLICK);
                        shapes.push(Shape::rect_filled(
                            marker,
                            3.0,
                            if response.hovered() {
                                colors.selection
                            } else {
                                colors.line_highlight
                            },
                        ));
                        shapes.push(Shape::rect_stroke(
                            marker,
                            3.0,
                            Stroke::new(1.0_f32, colors.guide),
                            egui::StrokeKind::Inside,
                        ));
                        shapes.push(ctx.fonts(|f| {
                            Shape::text(
                                f,
                                marker.center(),
                                Align2::CENTER_CENTER,
                                "...",
                                font.clone(),
                                colors.foreground,
                            )
                        }));
                        if response.clicked() {
                            events.push(UiEvent::Unfold(model.document, start));
                        }
                    }
                    let visible = visible_chars(galley, origin, viewport);
                    events.push(UiEvent::VisibleRange(
                        model.document,
                        visible.start,
                        visible.end,
                    ));
                    for (regions, &color) in model.regions.iter().zip(&region_colors) {
                        shapes.extend(region_shapes(
                            regions,
                            color,
                            galley,
                            origin,
                            visible.clone(),
                            char_width,
                            padding,
                        ));
                    }
                    for extra in &model.extra_selections {
                        for rect in range_rects(galley, extra.start(), extra.end()) {
                            shapes.push(Shape::rect_filled(
                                rect.translate(origin.to_vec2()),
                                0.0,
                                colors.selection,
                            ));
                        }
                    }
                    shapes.extend(selection_match_shapes(
                        model,
                        galley,
                        origin,
                        visible.clone(),
                        colors.highlight,
                    ));
                    let caret_alpha = if focused {
                        carets_alpha(ui, id, model, selection)
                    } else {
                        0.0
                    };
                    if model.caret.block && caret_alpha > 0.0 {
                        shapes.extend(block_caret_shapes(
                            model,
                            galley,
                            origin,
                            selection,
                            char_width,
                            &block_caret,
                            caret_alpha,
                        ));
                    }
                    ui.painter().set(background, Shape::Vec(shapes));
                    ui.painter()
                        .extend(mark_underlines(&marks, galley, origin, text, padding));
                    // Guides, white space and labels go over the selection, as in Sublime (they keep out
                    // of the glyphs).
                    let mut over = indent_guide_shapes(
                        model, text, galley, origin, viewport, char_width, row_height, &colors,
                    );
                    over.extend(white_space_shapes(
                        model,
                        text,
                        galley,
                        origin,
                        viewport,
                        char_width,
                        padding,
                        colors.white_space(),
                    ));
                    over.extend(label_shapes(
                        &ctx, model, text, galley, origin, viewport, &font, padding, char_width,
                        &colors,
                    ));
                    ui.painter().extend(over);
                    if caret_alpha > 0.0 {
                        ui.painter().extend(if model.caret.block {
                            block_caret_underlines(
                                model,
                                galley,
                                origin,
                                selection,
                                char_width,
                                block_caret.underline.gamma_multiply(caret_alpha),
                            )
                        } else {
                            caret_shapes(
                                model,
                                galley,
                                origin,
                                selection,
                                padding,
                                colors.caret.gamma_multiply(caret_alpha),
                            )
                        });
                    }

                    paint_gutter(
                        ui,
                        model,
                        text,
                        galley,
                        origin,
                        viewport,
                        gutter_width,
                        char_width,
                        padding,
                        &font,
                        &colors,
                        selection,
                        focused,
                        events,
                    );
                    paint_region_icons(
                        ui,
                        model,
                        &region_colors,
                        galley,
                        origin,
                        viewport,
                        gutter_width,
                        char_width,
                        padding,
                    );

                    let html_colors = HtmlColors {
                        foreground: colors.foreground,
                        background: colors.background,
                        link: colors.caret,
                    };
                    let html_size = font.size * 0.9;
                    show_phantoms(
                        ui,
                        model,
                        text,
                        galley,
                        origin,
                        viewport,
                        &phantom_sizes,
                        (char_width, row_height),
                        html_size,
                        &html_colors,
                        &colors,
                        events,
                    );
                    show_annotations(
                        ui,
                        model,
                        &region_colors,
                        galley,
                        origin,
                        viewport,
                        char_width,
                        html_size,
                        &html_colors,
                        &colors,
                        events,
                    );
                    if let Some(popup) = &model.popup {
                        show_popup(
                            ui,
                            model.document,
                            popup,
                            galley,
                            origin,
                            viewport,
                            html_size,
                            &html_colors,
                            &colors,
                            events,
                        );
                    }
                    if let Some(list) = &model.auto_complete {
                        show_auto_complete(
                            ui,
                            model.document,
                            list,
                            galley,
                            origin,
                            viewport,
                            &font,
                            padding.glyphs,
                            &html_colors,
                            &colors,
                            events,
                        );
                    }
                    if model.report_hover {
                        report_hover(
                            ui,
                            model,
                            &model.phantoms,
                            galley,
                            origin,
                            viewport,
                            gutter_width,
                            events,
                        );
                    }

                    // `scroll_context_lines` around the caret: after a command's selection, and after
                    // the widget moved its caret (it scrolled to the caret alone already).
                    let moved = selection.head != model.selection.head;
                    if reveal || (moved && model.scroll_context_lines > 0) {
                        let horizontal = if reveal { char_width * 4.0 } else { 0.0 };
                        ui.scroll_to_rect(
                            scrolling::reveal_rect(
                                caret,
                                model.scroll_context_lines,
                                row_height,
                                viewport.height(),
                                horizontal,
                            ),
                            None,
                        );
                    }
                    if let Some((point, center, _)) = show {
                        let at = galley
                            .pos_from_ccursor(CCursor::new(point))
                            .translate(origin.to_vec2());
                        let align = center.then_some(egui::Align::Center);
                        ui.scroll_to_rect(
                            at.expand2(egui::vec2(char_width * 4.0, row_height * 2.0)),
                            align,
                        );
                    }
                    // Long lines must not show in the minimap's strip and the bar's lane (the bar is
                    // painted after the content, so over this).
                    if reserved > 0.0 {
                        ui.painter().rect_filled(
                            Rect::from_min_max(
                                egui::pos2(viewport.right(), shown.top()),
                                shown.max,
                            ),
                            0.0,
                            colors.background,
                        );
                    }
                    (galley.clone(), selection)
                })
                .inner
            })
    });

    if let Some(settings) = model.minimap.as_ref().filter(|_| minimap_width > 0.0) {
        let inner = scroll.inner_rect;
        let area = Rect::from_min_max(
            egui::pos2(inner.right() - reserved, inner.top()),
            egui::pos2(inner.right() - bar_lane, inner.bottom()),
        );
        let (galley, selection) = &scroll.inner;
        let geometry = minimap::Geometry {
            text_height: galley.rect.height(),
            content_height: scroll.content_size.y,
            viewport_height: scroll.inner_rect.height(),
            offset: scroll.state.offset.y,
            height: area.height(),
        };
        let text = minimap::Text {
            galley,
            row_height,
            selection: selection.start()..selection.end(),
            regions: &model.regions,
            region_colors: &region_colors,
            scroll_x: if settings.horizontal_scrolling {
                scroll.state.offset.x
            } else {
                0.0
            },
        };
        let minimap_colors = minimap::Colors {
            background: colors.background,
            foreground: colors.foreground,
            selection: colors.selection,
            border: colors.minimap_border,
        };
        if let Some(offset) = minimap::show(
            ui,
            id.with("minimap"),
            area,
            settings,
            &text,
            geometry,
            &minimap_colors,
        ) {
            let mut state = scroll.state;
            state.offset.y = offset;
            state.store(&ctx, scroll.id);
            ctx.request_repaint();
        }
    }
    // After the text widget and the minimap, which set their own pointers.
    if hide_pointer {
        ctx.set_cursor_icon(egui::CursorIcon::None);
    }

    // The geometry plugins read (`view.text_to_layout`, `viewport_position`…), and where they
    // asked to scroll to.
    let mut offset = scroll.state.offset;
    if let Some(((x, y), _)) = scroll_to {
        let mut state = scroll.state;
        state.offset = Vec2::new(x, y);
        state.store(&ctx, scroll.id);
        offset = state.offset;
        ctx.request_repaint();
        events.push(UiEvent::ViewportScrolled(model.document));
    }
    let text_width = (scroll.inner_rect.width() - reserved - gutter_width - model.margin).max(0.0);
    events.push(UiEvent::ViewGeometry(
        model.document,
        ViewGeometry {
            line_height: row_height,
            line_padding_top: padding.top,
            em_width: char_width,
            viewport_position: (offset.x, offset.y),
            viewport_extent: (text_width, scroll.inner_rect.height()),
            text_origin: (gutter_width + inset.get(), 0.0),
            tab_size: model.tab_size,
            wrap_columns: wrap_columns(
                model,
                scroll.inner_rect.width() - reserved,
                gutter_width + model.margin,
                char_width,
            ),
            indent_subsequent_lines: model.indent_subsequent_lines,
        },
    ));

    // After SelectionChanged, so the command sees the caret it was pressed at.
    events.extend(key_events);
}

/// Takes the typing, deleting and caret keys out of the input when there are several selections.
fn take_multi_selection_keys(input: &mut egui::InputState) -> Vec<UiEvent> {
    let mut taken = Vec::new();
    input.events.retain(|event| {
        let ui_event = match event {
            Event::Text(text) | Event::Paste(text) => {
                Some(UiEvent::TypedAtSelections(text.clone()))
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if modifiers.is_none() => match key {
                Key::Backspace => Some(UiEvent::DeleteAtSelections { forward: false }),
                Key::Delete => Some(UiEvent::DeleteAtSelections { forward: true }),
                Key::Enter => Some(UiEvent::TypedAtSelections("\n".into())),
                Key::Tab => Some(UiEvent::TypedAtSelections("\t".into())),
                Key::ArrowLeft => Some(UiEvent::MoveCarets(CaretMotion::Left)),
                Key::ArrowRight => Some(UiEvent::MoveCarets(CaretMotion::Right)),
                Key::Home => Some(UiEvent::MoveCarets(CaretMotion::LineStart)),
                Key::End => Some(UiEvent::MoveCarets(CaretMotion::LineEnd)),
                _ => None,
            },
            _ => None,
        };
        let keep = ui_event.is_none();
        taken.extend(ui_event);
        keep
    });
    taken
}

/// Rectangles covering the chars `start..end`, one per row of the galley.
fn range_rects(galley: &egui::Galley, start: usize, end: usize) -> Vec<Rect> {
    if start == end {
        return Vec::new();
    }
    let a = galley.pos_from_ccursor(CCursor::new(start));
    let b = galley.pos_from_ccursor(CCursor::new(end));
    galley
        .rows
        .iter()
        .filter(|row| row.rect.bottom() > a.top() + 0.5 && row.rect.top() < b.bottom() - 0.5)
        .map(|row| {
            let left = if (row.rect.top() - a.top()).abs() < 0.5 {
                a.left()
            } else {
                row.rect.left()
            };
            let right = if (row.rect.top() - b.top()).abs() < 0.5 {
                b.left()
            } else {
                row.rect.right()
            };
            Rect::from_min_max(
                egui::pos2(left, row.rect.top()),
                egui::pos2(right, row.rect.bottom()),
            )
        })
        .collect()
}

fn set_widget_selection(ctx: &egui::Context, id: Id, selection: Selection) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(selection.anchor),
        CCursor::new(selection.head),
    )));
    state.store(ctx, id);
}

/// Background boxes for the find matches that are on screen.
fn find_match_shapes(
    model: &EditorViewModel,
    text: &str,
    galley: &egui::Galley,
    origin: egui::Pos2,
    viewport: Rect,
    char_width: f32,
    color: Color32,
) -> Vec<Shape> {
    if model.find_matches.is_empty() {
        return Vec::new();
    }
    let visible = visible_chars(galley, origin, viewport);
    let (first_byte, last_byte) = (
        char_to_byte(text, visible.start),
        char_to_byte(text, visible.end),
    );

    let start = model.find_matches.partition_point(|m| m.end < first_byte);
    let mut shapes = Vec::new();
    for m in model.find_matches[start..]
        .iter()
        .take_while(|m| m.start <= last_byte)
    {
        if m.end > text.len() {
            break;
        }
        let begin = byte_to_char(text, m.start);
        let length = text[m.clone()].chars().count();
        let a = galley.pos_from_ccursor(CCursor::new(begin));
        let b = galley.pos_from_ccursor(CCursor::new(begin + length));
        let rect = if (a.top() - b.top()).abs() < 1.0 {
            Rect::from_min_max(a.min, egui::pos2(b.max.x, a.max.y))
        } else {
            Rect::from_min_size(a.min, egui::vec2(char_width, a.height()))
        };
        shapes.push(Shape::rect_filled(
            rect.translate(origin.to_vec2()).expand(1.0),
            2.0,
            color,
        ));
    }
    shapes
}

/// The chars on screen: from the first visible row's start to the last one's end.
fn visible_chars(galley: &egui::Galley, origin: egui::Pos2, viewport: Rect) -> Range<usize> {
    let first = galley
        .cursor_from_pos(egui::vec2(0.0, viewport.top() - origin.y))
        .ccursor
        .index;
    let last = galley
        .cursor_from_pos(egui::vec2(f32::MAX, viewport.bottom() - origin.y))
        .ccursor
        .index;
    first..last
}

/// A plugin's regions that are on screen: a fill, an outline, an underline, or a bar for empty ones.
fn region_shapes(
    regions: &RegionViewModel,
    color: Color32,
    galley: &egui::Galley,
    origin: egui::Pos2,
    visible: Range<usize>,
    char_width: f32,
    padding: RowPadding,
) -> Vec<Shape> {
    let mut shapes = Vec::new();
    let stroke = Stroke::new(1.0_f32, color);
    for range in regions
        .ranges
        .iter()
        .filter(|r| r.end >= visible.start && r.start <= visible.end)
    {
        if range.is_empty() {
            if regions.overwrite_empty {
                // `DRAW_EMPTY_AS_OVERWRITE`: a block where the next char would go.
                let at = galley
                    .pos_from_ccursor(CCursor::new(range.start))
                    .translate(origin.to_vec2());
                let block = Rect::from_min_max(
                    at.left_top(),
                    at.left_bottom() + egui::vec2(char_width, 0.0),
                );
                shapes.push(Shape::rect_filled(block, 0.0, color.gamma_multiply(0.5)));
            } else if regions.draw_empty {
                let at = galley
                    .pos_from_ccursor(CCursor::new(range.start))
                    .translate(origin.to_vec2());
                shapes.push(Shape::line_segment(
                    [at.left_top(), at.left_bottom()],
                    stroke,
                ));
            }
            continue;
        }
        for rect in range_rects(galley, range.start, range.end) {
            let rect = rect.translate(origin.to_vec2());
            if regions.fill {
                shapes.push(Shape::rect_filled(rect, 2.0, color.gamma_multiply(0.25)));
            }
            if regions.outline {
                shapes.push(Shape::rect_stroke(
                    rect,
                    2.0,
                    stroke,
                    egui::StrokeKind::Inside,
                ));
            }
            if let Some(underline) = regions.underline {
                shapes.extend(underline_shapes(underline, padding.glyphs_in(rect), stroke));
            }
        }
    }
    shapes
}

/// What `match_brackets` and `match_tags` mark (chars: each bracket, each tag's name), and how
/// the color scheme marks it: brackets next to the caret as `brackets_*`, those around it as
/// `bracket_contents_*`, tags as `tags_*`.
fn caret_marks(model: &EditorViewModel, colors: &Colors) -> Vec<(Range<usize>, Mark)> {
    let mut marks = Vec::new();
    if let Some(pair) = model.matched_brackets {
        let mark = if pair.content {
            colors.bracket_contents
        } else {
            colors.brackets
        };
        marks.push((pair.open..pair.open + 1, mark));
        marks.push((pair.close..pair.close + 1, mark));
    }
    if let Some(tags) = &model.matched_tags {
        marks.push((tags.open.clone(), colors.tags));
        marks.push((tags.close.clone(), colors.tags));
    }
    marks
}

/// The underlines of the marks whose color scheme underlines them.
fn mark_underlines(
    marks: &[(Range<usize>, Mark)],
    galley: &egui::Galley,
    origin: egui::Pos2,
    text: &str,
    padding: RowPadding,
) -> Vec<Shape> {
    let len = text.chars().count();
    let mut shapes = Vec::new();
    for (range, mark) in marks {
        let Some(underline) = mark.underline.filter(|_| range.end <= len) else {
            continue;
        };
        for rect in range_rects(galley, range.start, range.end) {
            shapes.extend(underline_shapes(
                underline,
                padding.glyphs_in(rect.translate(origin.to_vec2())),
                Stroke::new(1.0_f32, mark.color),
            ));
        }
    }
    shapes
}

/// The text of marks whose color scheme does not underline them (`foreground`, `bold`, `glow`…)
/// in its color.
fn color_marks(job: &mut egui::text::LayoutJob, text: &str, marks: &[(Range<usize>, Mark)]) {
    let len = text.chars().count();
    for (range, mark) in marks.iter().filter(|(r, _)| r.end <= len) {
        let (start, end) = (
            char_to_byte(text, range.start),
            char_to_byte(text, range.end),
        );
        isolate(job, start, false);
        isolate(job, end, false);
        for section in job
            .sections
            .iter_mut()
            .filter(|s| s.byte_range.start >= start && s.byte_range.end <= end)
        {
            section.format.color = mark.color;
        }
    }
}

/// `match_selection`: the other occurrences of the selected word on screen, outlined.
fn selection_match_shapes(
    model: &EditorViewModel,
    galley: &egui::Galley,
    origin: egui::Pos2,
    visible: Range<usize>,
    color: Color32,
) -> Vec<Shape> {
    model
        .selection_matches
        .iter()
        .filter(|r| r.end >= visible.start && r.start <= visible.end)
        .flat_map(|r| range_rects(galley, r.start, r.end))
        .map(|rect| {
            Shape::rect_stroke(
                rect.translate(origin.to_vec2()),
                3.0,
                Stroke::new(1.0_f32, color),
                egui::StrokeKind::Inside,
            )
        })
        .collect()
}

/// An underline under `rect` (a row of text, without its `line_padding_*`: Sublime 4215 draws
/// it right under the glyphs, not at the padded row's bottom): a pixel line on the row's last
/// pixels, under the glyphs' descent (Sublime draws it 2 pixels under it, which its rows have
/// room for: 3 above their bottom); stippled is one pixel in two, as there. Drawn as
/// rectangles, which egui does not anti-alias (a dot of one pixel stays one).
fn underline_shapes(underline: Underline, rect: Rect, stroke: Stroke) -> Vec<Shape> {
    let y = (rect.bottom() - stroke.width.round().max(1.0)).floor();
    let (left, right) = (rect.left().round(), rect.right().round());
    let width = stroke.width.round().max(1.0);
    let mut mesh = egui::epaint::Mesh::default();
    let mut dot = |from: f32, to: f32| {
        mesh.add_colored_rect(
            Rect::from_min_max(egui::pos2(from, y), egui::pos2(to, y + width)),
            stroke.color,
        )
    };
    match underline {
        Underline::Solid => dot(left, right),
        Underline::Stippled => {
            // On even pixels, so the dots of two underlines one after the other line up.
            let mut x = (left / 2.0).ceil() * 2.0;
            while x < right {
                dot(x, (x + 1.0).min(right));
                x += 2.0;
            }
        }
        Underline::Squiggly => {
            let mut points = Vec::new();
            let mut x = left;
            let mut up = true;
            while x <= right {
                points.push(egui::pos2(x, if up { y - 1.5 } else { y + 0.5 }));
                x += 2.0;
                up = !up;
            }
            return vec![Shape::line(points, stroke)];
        }
    }
    vec![Shape::mesh(mesh)]
}

fn has_icons(model: &EditorViewModel) -> bool {
    model
        .regions
        .iter()
        .any(|r| !r.icon.is_empty() && !r.scope.is_empty() && !r.ranges.is_empty())
}

/// The side of a gutter icon: a bit less than a line, as Sublime's 16 px icons in 19 px lines.
fn icon_size(row_height: f32) -> f32 {
    (row_height * 0.8).round().max(8.0)
}

/// Gutter icons of plugins' regions (`dot`, `circle`, `bookmark`, pictures of resources; other icons are drawn as dots),
/// on the line where each region starts.
#[allow(clippy::too_many_arguments)]
fn paint_region_icons(
    ui: &egui::Ui,
    model: &EditorViewModel,
    region_colors: &[Color32],
    galley: &egui::Galley,
    origin: egui::Pos2,
    viewport: Rect,
    gutter_width: f32,
    char_width: f32,
    padding: RowPadding,
) {
    let gutter = Rect::from_min_max(
        viewport.left_top(),
        egui::pos2(viewport.left() + gutter_width, viewport.bottom()),
    );
    let painter = ui.painter().with_clip_rect(gutter);
    let visible = visible_chars(galley, origin, viewport);
    let size = icon_size(padding.glyphs);
    let x = gutter.left() + char_width * 0.3 + size / 2.0;
    let radius = (padding.glyphs * 0.22).max(2.0);
    for (regions, &color) in model.regions.iter().zip(region_colors) {
        // Sublime 4215 draws no icon for a region set without a scope (checked by running it).
        if regions.icon.is_empty() || regions.scope.is_empty() {
            continue;
        }
        // A picture is tinted with its scope's foreground (the scheme's when the scope has no
        // rule; `invalid` takes its foreground, not its background), as Sublime does.
        let texture = regions
            .icon_image
            .as_ref()
            .and_then(|bytes| minihtml_view::texture(ui.ctx(), &regions.icon, bytes));
        for range in regions
            .ranges
            .iter()
            .filter(|r| r.end >= visible.start && r.start <= visible.end)
        {
            let y = padding
                .glyphs_in(
                    galley
                        .pos_from_ccursor(CCursor::new(range.start))
                        .translate(origin.to_vec2()),
                )
                .center()
                .y;
            let center = egui::pos2(x, y);
            if let Some(texture) = &texture {
                let rect = Rect::from_center_size(center, Vec2::splat(size));
                let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(texture.id(), rect, uv, color.to_opaque());
                continue;
            }
            match regions.icon.as_str() {
                "circle" => {
                    painter.circle_stroke(center, radius, Stroke::new(1.5_f32, color));
                }
                "bookmark" => {
                    let rect =
                        Rect::from_center_size(center, egui::vec2(radius * 1.4, radius * 2.2));
                    painter.rect_filled(rect, 1.0, color);
                }
                _ => {
                    painter.circle_filled(center, radius, color);
                }
            }
        }
    }
}

/// Line numbers, painted over the text so horizontally scrolled text slides under them.
/// Half of Sublime 4215's blink period on Windows (the system's caret blink time).
const BLINK_MS: f64 = 530.0;
/// How long `smooth` takes to fade in or out.
const FADE_MS: f64 = 150.0;

/// How visible the carets are `ms` after they last moved, for `caret_style`, and when that
/// changes next (ms from now).
fn caret_alpha(blink: CaretBlink, ms: f64) -> (f32, Option<f64>) {
    let period = 2.0 * BLINK_MS;
    let at = ms % period;
    let (on, into) = (at < BLINK_MS, at % BLINK_MS);
    let ease = |x: f64| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
    match blink {
        CaretBlink::Solid => (1.0, None),
        CaretBlink::Blink => (if on { 1.0 } else { 0.0 }, Some(BLINK_MS - into)),
        CaretBlink::Smooth => {
            // Fading at each change (Sublime's measured: most of it in 150 ms).
            let faded = ease(into / FADE_MS);
            let alpha = if on { faded } else { 1.0 - faded };
            let next = if into < FADE_MS {
                16.0
            } else {
                BLINK_MS - into
            };
            (alpha as f32, Some(next))
        }
        CaretBlink::Phase => {
            let alpha = 0.5 + 0.5 * (std::f64::consts::TAU * at / period).cos();
            (alpha as f32, Some(33.0))
        }
    }
}

/// Whether this frame's input types in the text: chars, or Enter, Tab, Backspace or Delete.
fn is_typing(input: &egui::InputState) -> bool {
    input.events.iter().any(|event| match event {
        Event::Text(text) => !text.is_empty(),
        Event::Key {
            key, pressed: true, ..
        } => matches!(key, Key::Enter | Key::Tab | Key::Backspace | Key::Delete),
        _ => false,
    })
}

/// `hide_pointer_while_typing` (Sublime's default true; none on macOS, as in Sublime): whether
/// the pointer is hidden this frame. Typing hides it, and it shows again when it moves or a
/// button is pressed. One flag for the window: whichever view was typed in.
fn hide_pointer_while_typing(ctx: &egui::Context, model: &EditorViewModel, typing: bool) -> bool {
    let key = Id::new("pointer_hidden_while_typing");
    let touched = ctx.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed());
    let mut hidden = ctx.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) && !touched;
    if typing && model.hide_pointer_while_typing && cfg!(not(target_os = "macos")) {
        hidden = true;
    }
    ctx.data_mut(|d| d.insert_temp(key, hidden));
    hidden && model.hide_pointer_while_typing
}

/// How visible the carets are now, as `caret_style` makes them blink. Blinking restarts when
/// they move.
fn carets_alpha(ui: &egui::Ui, id: Id, model: &EditorViewModel, selection: Selection) -> f32 {
    let now = ui.input(|i| i.time);
    let key = id.with("caret_moved");
    let heads: Vec<usize> = std::iter::once(selection.head)
        .chain(model.extra_selections.iter().map(|s| s.head))
        .collect();
    let moved = ui.ctx().data_mut(|d| {
        let entry = d.get_temp_mut_or_insert_with(key, || (heads.clone(), now));
        if entry.0 != heads {
            *entry = (heads.clone(), now);
        }
        entry.1
    });
    let (alpha, next) = caret_alpha(model.caret.blink, (now - moved) * 1000.0);
    if let Some(next) = next {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(next.max(1.0) / 1000.0));
    }
    alpha
}

/// Every caret, as `caret_style` and `caret_extra_*` say: 1 + `caret_extra_width` pixels wide
/// from the caret's left edge, from `caret_extra_top` above its row's glyphs to
/// `caret_extra_bottom` below them (`line_padding_*` do not count).
fn caret_shapes(
    model: &EditorViewModel,
    galley: &egui::Galley,
    origin: egui::Pos2,
    selection: Selection,
    padding: RowPadding,
    color: Color32,
) -> Vec<Shape> {
    let style = model.caret;
    std::iter::once(selection.head)
        .chain(model.extra_selections.iter().map(|s| s.head))
        .map(|head| {
            // `caret_extra_*` count from the glyphs, not from the padded row (Sublime 4215).
            let at = padding.glyphs_in(
                galley
                    .pos_from_ccursor(CCursor::new(head))
                    .translate(origin.to_vec2()),
            );
            let rect = Rect::from_min_max(
                egui::pos2(at.left().round(), at.top() - style.extra_top),
                egui::pos2(
                    at.left().round() + style.width,
                    at.bottom() + style.extra_bottom,
                ),
            );
            Shape::rect_filled(rect, 0.0, color)
        })
        .collect()
}

/// The rectangle of the char at `index` on its row, one char wide at a line's end (Sublime
/// 4215's block caret there) or where the next char is on another row.
fn char_rect(galley: &egui::Galley, origin: egui::Pos2, index: usize, char_width: f32) -> Rect {
    let at = galley
        .pos_from_ccursor(CCursor::new(index))
        .translate(origin.to_vec2());
    let next = galley
        .pos_from_ccursor(CCursor::new(index + 1))
        .translate(origin.to_vec2());
    let same_row = (next.top() - at.top()).abs() < 0.5;
    let width = if same_row && next.left() > at.left() {
        next.left() - at.left()
    } else {
        char_width
    };
    Rect::from_min_max(
        egui::pos2(at.left().round(), at.top()),
        egui::pos2((at.left() + width).round(), at.bottom()),
    )
}

/// `block_caret` on carets: a box over the next char, the row's height (`line_padding_*`
/// included, `caret_extra_*` not), filled and bordered with the scheme's colors. Painted under
/// the text.
fn block_caret_shapes(
    model: &EditorViewModel,
    galley: &egui::Galley,
    origin: egui::Pos2,
    selection: Selection,
    char_width: f32,
    colors: &BlockCaretColors,
    alpha: f32,
) -> Vec<Shape> {
    std::iter::once(selection)
        .chain(model.extra_selections.iter().copied())
        .filter(Selection::is_empty)
        .flat_map(|caret| {
            let rect = char_rect(galley, origin, caret.head, char_width);
            [
                Shape::rect_filled(rect, colors.rounding, colors.fill.gamma_multiply(alpha)),
                Shape::rect_stroke(
                    rect,
                    colors.rounding,
                    Stroke::new(1.0_f32, colors.border.gamma_multiply(alpha)),
                    egui::StrokeKind::Inside,
                ),
            ]
        })
        .collect()
}

/// `block_caret` on selections: a 2-pixel line in `block_caret_underline` under the selected char
/// next to the head (`hello|` under `o`; reversed, under `h`), on the row's last pixels
/// (`line_padding_bottom` included, as Sublime 4215 draws it). Painted over the selection.
fn block_caret_underlines(
    model: &EditorViewModel,
    galley: &egui::Galley,
    origin: egui::Pos2,
    selection: Selection,
    char_width: f32,
    color: Color32,
) -> Vec<Shape> {
    std::iter::once(selection)
        .chain(model.extra_selections.iter().copied())
        .filter(|s| !s.is_empty())
        .map(|s| {
            let char = if s.head > s.anchor {
                s.head - 1
            } else {
                s.head
            };
            let rect = char_rect(galley, origin, char, char_width);
            Shape::rect_filled(
                Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 2.0), rect.max),
                0.0,
                color,
            )
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn paint_gutter(
    ui: &egui::Ui,
    model: &EditorViewModel,
    text: &str,
    galley: &egui::Galley,
    origin: egui::Pos2,
    viewport: Rect,
    gutter_width: f32,
    char_width: f32,
    padding: RowPadding,
    font: &FontId,
    colors: &Colors,
    selection: Selection,
    focused: bool,
    events: &mut Vec<UiEvent>,
) {
    let row_height = padding.row_height();
    let gutter = Rect::from_min_max(
        viewport.left_top(),
        egui::pos2(viewport.left() + gutter_width, viewport.bottom()),
    );
    let painter = ui.painter().with_clip_rect(gutter);
    painter.rect_filled(gutter, 0.0, colors.gutter);
    let fold_column = fold_column(model, char_width);
    let buttons = model.fold_buttons.as_deref().unwrap_or_default();
    let gutter_hovered = ui.rect_contains_pointer(gutter);
    let caret_line = line_col(text, selection.head).0;
    // The model's caret lines, with the primary caret's as the widget has it now.
    let mut caret_lines = model.caret_lines.clone();
    if model.extra_selections.is_empty() {
        caret_lines = vec![caret_line];
    }
    let mut line = 0;
    let mut starts_line = true;
    for row in &galley.rows {
        let y = origin.y + row.rect.top();
        if y > viewport.bottom() {
            break;
        }
        // Numbers and fold arrows go by the row's glyphs (`line_padding_*` around them).
        let glyphs_top = y + padding.top;
        // A folded line's rows have no height (`hide_folds`): no number.
        let shown = row.rect.height() > row_height * 0.5;
        if starts_line && shown && y + row_height >= viewport.top() {
            if let Ok(index) = buttons.binary_search_by_key(&line, |b| b.line) {
                let button = buttons[index];
                if button.folded || gutter_hovered || !model.fade_fold_buttons {
                    let center = egui::pos2(
                        gutter.right() - fold_column / 2.0 - char_width * 0.5,
                        glyphs_top + padding.glyphs / 2.0,
                    );
                    let hit = Rect::from_center_size(center, Vec2::new(fold_column, row_height));
                    let response = ui.interact(
                        hit,
                        widget_id(model.document).with(("fold_button", line)),
                        egui::Sense::CLICK,
                    );
                    let color = if response.hovered() {
                        colors.foreground
                    } else {
                        colors.gutter_foreground
                    };
                    painter.add(fold_arrow(center, char_width * 0.4, button.folded, color));
                    if response.clicked() {
                        events.push(UiEvent::ToggleFold(model.document, line));
                    }
                }
            }
        }
        let on_caret_line = focused && caret_lines.binary_search(&line).is_ok();
        // `highlight_gutter`: every row of a caret line, as Sublime 4215 draws it.
        if model.highlight_gutter && on_caret_line && shown && y + row_height >= viewport.top() {
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(gutter.left(), y),
                    Vec2::new(gutter.width(), row.rect.height()),
                ),
                0.0,
                colors.line_highlight,
            );
        }
        if model.line_numbers && starts_line && shown && y + row_height >= viewport.top() {
            // Relative numbers count from the caret's line, which shows its own.
            let number = if model.relative_line_numbers && line != caret_line {
                line.abs_diff(caret_line)
            } else {
                line + 1
            };
            painter.text(
                egui::pos2(gutter.right() - char_width * 1.5 - fold_column, glyphs_top),
                Align2::RIGHT_TOP,
                number.to_string(),
                font.clone(),
                if model.highlight_line_number && on_caret_line {
                    colors.foreground
                } else {
                    colors.gutter_foreground
                },
            );
        }
        starts_line = row.ends_with_newline;
        if starts_line {
            line += 1;
        }
    }
}

/// The columns a row may take: none without `word_wrap`; `wrap_width`, or with `wrap_width_style`
/// `"min"` the view's width when it is narrower; with `wrap_width` 0 the view's width (`width`,
/// the gutter with the margin, `left`, and two chars' room on the right taken away).
fn wrap_columns(model: &EditorViewModel, width: f32, left: f32, char_width: f32) -> Option<usize> {
    if !model.word_wrap {
        return None;
    }
    let view = ((width - left - char_width * 2.0) / char_width)
        .floor()
        .max(10.0) as usize;
    Some(match model.wrap_width {
        0 => view,
        columns if model.wrap_width_min => columns.min(view),
        columns => columns,
    })
}

/// The gutter's column for fold arrows, right of the line numbers (none without `fold_buttons`).
fn fold_column(model: &EditorViewModel, char_width: f32) -> f32 {
    if model.fold_buttons.is_some() {
        char_width * 1.5
    } else {
        0.0
    }
}

/// A fold arrow: pointing down (a block that can fold) or right (a folded one). The default
/// fonts lack ▸ ▾, so it is a triangle.
fn fold_arrow(center: egui::Pos2, size: f32, folded: bool, color: Color32) -> Shape {
    let points = if folded {
        vec![
            center + Vec2::new(-size * 0.6, -size),
            center + Vec2::new(size * 0.9, 0.0),
            center + Vec2::new(-size * 0.6, size),
        ]
    } else {
        vec![
            center + Vec2::new(-size, -size * 0.6),
            center + Vec2::new(size, -size * 0.6),
            center + Vec2::new(0.0, size * 0.9),
        ]
    };
    Shape::convex_polygon(points, color, Stroke::NONE)
}

/// How long the mouse rests before `on_hover`, in seconds (Sublime's is about this).
const HOVER_DELAY: f32 = 0.5;

fn phantom_id(document: DocumentId, phantom: u64) -> Id {
    Id::new(("plugin_phantom", document, phantom))
}

/// The room phantoms take, as Sublime gives it: an inline one (`LAYOUT_INLINE`) pushes the text
/// after its point aside (`leading_space` before that char); those below a line (`LAYOUT_BELOW`,
/// `LAYOUT_BLOCK`) make the line's last row taller (a char of it gets a taller `line_height`, and
/// the text keeps to the top of rows), the phantoms drawn in the room left under the text.
fn make_room_for_phantoms(
    job: &mut egui::text::LayoutJob,
    text: &str,
    model: &EditorViewModel,
    sizes: &[Vec2],
    row_height: f32,
    char_width: f32,
) {
    let mut below: Vec<(usize, f32)> = Vec::new();
    let mut inline: Vec<(usize, f32)> = Vec::new();
    for (phantom, size) in model.phantoms.iter().zip(sizes) {
        let byte = char_to_byte(text, phantom.point);
        if *size == Vec2::ZERO {
            continue;
        }
        match phantom.layout {
            PhantomLayout::Inline if byte < text.len() && !text[byte..].starts_with('\n') => {
                inline.push((byte, size.x + char_width))
            }
            PhantomLayout::Inline => {}
            PhantomLayout::Below | PhantomLayout::Block => {
                let line_end = text[byte..].find('\n').map_or(text.len(), |at| byte + at);
                match below.iter_mut().find(|(end, _)| *end == line_end) {
                    Some((_, height)) => *height += size.y + 2.0,
                    None => below.push((line_end, size.y + 2.0)),
                }
            }
        }
    }
    if inline.is_empty() && below.is_empty() {
        return;
    }
    for (byte, width) in inline {
        if let Some(section) = isolate(job, byte, false) {
            job.sections[section].leading_space += width;
        }
    }
    if !below.is_empty() {
        for section in &mut job.sections {
            section.format.valign = egui::Align::TOP;
        }
    }
    for (line_end, height) in below {
        let line_start = text[..line_end].rfind('\n').map_or(0, |at| at + 1);
        // The line's last char, or for an empty line the `\n` before it (the height of an empty
        // row is that of the line break that starts it).
        let target = if line_end > line_start {
            text[..line_end]
                .char_indices()
                .next_back()
                .map(|(at, _)| at)
        } else {
            line_start
                .checked_sub(1)
                .or((!text.is_empty()).then_some(0))
        };
        if let Some(section) = target.and_then(|at| isolate(job, at, true)) {
            job.sections[section].format.line_height = Some(row_height + height);
        }
    }
}

/// The labels control characters, Unicode white space and bidi controls are drawn as (`<0x07>`,
/// `<NBSP>`, `<RLO>`), as Sublime draws them: the char itself takes no room and the label takes its
/// place. A hidden char (a bidi control with `draw_unicode_bidi` false) has no label.
fn labels(text: &str, model: &EditorViewModel) -> Vec<(usize, Option<String>)> {
    white_space::control_labels(text, model.control_characters)
        .into_iter()
        .map(|(point, drawn)| match drawn {
            white_space::Drawn::Label(label) => (point, Some(label)),
            white_space::Drawn::Hidden => (point, None),
        })
        .collect()
}

/// The width of a label box.
fn label_width(label: &str, char_width: f32) -> f32 {
    label.chars().count() as f32 * char_width * LABEL_SCALE + char_width * 0.6
}

/// Labels are drawn in a smaller font.
const LABEL_SCALE: f32 = 0.85;

/// Room for the labels: each labelled char gets a tiny transparent font and the char after it
/// moves aside by the label's width (a label at the very end of the text gets no room); a hidden
/// char gets only the tiny transparent font.
fn make_room_for_labels(
    job: &mut egui::text::LayoutJob,
    text: &str,
    model: &EditorViewModel,
    char_width: f32,
) {
    for (point, label) in labels(text, model) {
        let byte = char_to_byte(text, point);
        let Some(section) = isolate(job, byte, true) else {
            continue;
        };
        let format = &mut job.sections[section].format;
        format.font_id.size = 1.0;
        format.color = Color32::TRANSPARENT;
        let Some(label) = label else {
            continue;
        };
        let next = byte + text[byte..].chars().next().map_or(0, char::len_utf8);
        if next < text.len() {
            if let Some(after) = isolate(job, next, false) {
                job.sections[after].leading_space += label_width(&label, char_width);
            }
        }
    }
}

/// The labels' boxes and texts, in the room `make_room_for_labels` made.
#[allow(clippy::too_many_arguments)]
fn label_shapes(
    ctx: &egui::Context,
    model: &EditorViewModel,
    text: &str,
    galley: &egui::Galley,
    origin: egui::Pos2,
    viewport: Rect,
    font: &FontId,
    padding: RowPadding,
    char_width: f32,
    colors: &Colors,
) -> Vec<Shape> {
    let visible = visible_chars(galley, origin, viewport);
    let small = FontId::new(font.size * LABEL_SCALE, font.family.clone());
    let mut shapes = Vec::new();
    let from = char_to_byte(text, visible.start);
    let to = char_to_byte(text, visible.end + 1);
    for (offset, label) in labels(&text[from..to], model) {
        let Some(label) = label else {
            continue;
        };
        let point = visible.start + offset;
        let at = padding.glyphs_in(
            galley
                .pos_from_ccursor(CCursor::new(point))
                .translate(origin.to_vec2()),
        );
        let width = label_width(&label, char_width);
        let rect = Rect::from_min_max(
            egui::pos2(at.left() + 1.0, at.top() + 2.0),
            egui::pos2(at.left() + width - 1.0, at.bottom() - 2.0),
        );
        shapes.push(Shape::rect_stroke(
            rect,
            3.0,
            Stroke::new(1.0_f32, colors.guide),
            egui::StrokeKind::Inside,
        ));
        shapes.push(ctx.fonts(|f| {
            Shape::text(
                f,
                rect.center(),
                Align2::CENTER_CENTER,
                &label,
                small.clone(),
                colors.gutter_foreground,
            )
        }));
    }
    shapes
}

/// The marks of the spaces (a dot) and tabs (a line to the tab's end) `draw_white_space` draws,
/// across the middle of the glyphs.
#[allow(clippy::too_many_arguments)]
fn white_space_shapes(
    model: &EditorViewModel,
    text: &str,
    galley: &egui::Galley,
    origin: egui::Pos2,
    viewport: Rect,
    char_width: f32,
    padding: RowPadding,
    color: Color32,
) -> Vec<Shape> {
    let visible = visible_chars(galley, origin, viewport);
    let mut shapes = Vec::new();
    let mut chars = text.char_indices().enumerate().peekable();
    for &point in &model.white_space {
        if !visible.contains(&point) {
            continue;
        }
        let Some((_, (_, c))) = chars.find(|&(i, _)| i == point) else {
            break;
        };
        let at = galley
            .pos_from_ccursor(CCursor::new(point))
            .translate(origin.to_vec2());
        let end = galley
            .pos_from_ccursor(CCursor::new(point + 1))
            .translate(origin.to_vec2());
        // The char's end, unless the row wraps right after it.
        let right = if (end.top() - at.top()).abs() < 1.0 {
            end.left()
        } else {
            at.left() + char_width
        };
        let y = padding.glyphs_in(at).center().y;
        match c {
            '\t' => shapes.push(Shape::line_segment(
                [
                    egui::pos2(at.left() + char_width * 0.25, y),
                    egui::pos2(right - char_width * 0.15, y),
                ],
                Stroke::new(1.0_f32, color),
            )),
            ' ' => shapes.push(Shape::circle_filled(
                egui::pos2((at.left() + right) / 2.0, y),
                1.2,
                color,
            )),
            _ => {}
        }
    }
    shapes
}

/// The indentation guides: at their column on their line, from its top to its bottom (all its
/// rows when it wraps), stippled unless `solid`, the active ones in `active_guide`'s color.
#[allow(clippy::too_many_arguments)]
fn indent_guide_shapes(
    model: &EditorViewModel,
    text: &str,
    galley: &egui::Galley,
    origin: egui::Pos2,
    viewport: Rect,
    char_width: f32,
    row_height: f32,
    colors: &Colors,
) -> Vec<Shape> {
    let Some(last_line) = model.indent_guides.last().map(|g| g.line) else {
        return Vec::new();
    };
    // Each line's first char and its length, up to the last line with a guide.
    let mut lines = Vec::new();
    let mut start = 0;
    for line in text.split('\n').take(last_line + 1) {
        let len = line.chars().count();
        lines.push((start, line));
        start += len + 1;
    }
    let mut shapes = Vec::new();
    for guide in &model.indent_guides {
        let Some(&(start, line)) = lines.get(guide.line) else {
            continue;
        };
        let top = galley
            .pos_from_ccursor(CCursor::new(start))
            .translate(origin.to_vec2());
        let line_len = line.chars().count();
        let bottom = galley
            .pos_from_ccursor(CCursor::new(start + line_len))
            .translate(origin.to_vec2());
        // A folded line has no height.
        if top.height() < row_height * 0.5 || bottom.bottom() < viewport.top() {
            continue;
        }
        if top.top() > viewport.bottom() {
            break;
        }
        // The char where the line's leading white space reaches the guide's column.
        let mut column = 0;
        let mut x = None;
        for (i, c) in line.chars().enumerate() {
            if column >= guide.column {
                x = Some(
                    galley
                        .pos_from_ccursor(CCursor::new(start + i))
                        .translate(origin.to_vec2())
                        .left(),
                );
                break;
            }
            match c {
                ' ' => column += 1,
                '\t' => column = (column / model.tab_size + 1) * model.tab_size,
                _ => break,
            }
        }
        let x =
            x.unwrap_or_else(|| top.left() + guide.column as f32 * char_width) + char_width * 0.2;
        let color = if guide.active {
            colors.active_guide
        } else {
            colors.guide
        };
        let dash = if model.solid_guides {
            None
        } else {
            Some((1.0, 1.0))
        };
        shapes.extend(vertical_line(
            ui_pixels(x),
            top.top(),
            bottom.bottom(),
            1.0,
            dash,
            color,
        ));
    }
    shapes
}

/// `x` on a pixel's edge, so a line one pixel wide is not spread over two.
fn ui_pixels(x: f32) -> f32 {
    x.round()
}

/// A vertical line from `top` to `bottom`, solid or in dashes (`on`, `off` pixels) drawn as
/// rectangles: egui's `dashed_line` fades dashes of a pixel or two away.
fn vertical_line(
    x: f32,
    top: f32,
    bottom: f32,
    width: f32,
    dash: Option<(f32, f32)>,
    color: Color32,
) -> Vec<Shape> {
    // A mesh: its rectangles are not anti-aliased, so a dot of one pixel stays one.
    let mut mesh = egui::epaint::Mesh::default();
    let mut rect = |from: f32, to: f32| {
        mesh.add_colored_rect(
            Rect::from_min_max(egui::pos2(x, from), egui::pos2(x + width, to)),
            color,
        )
    };
    match dash {
        None => rect(top, bottom),
        Some((on, off)) => {
            // Dashes start on multiples of their period, so those of lines one under the other
            // line up.
            let mut y = (top / (on + off)).floor() * (on + off);
            while y < bottom {
                let (from, to) = (y.max(top), (y + on).min(bottom));
                if to > from {
                    rect(from, to);
                }
                y += on + off;
            }
        }
    }
    vec![Shape::mesh(mesh)]
}

/// A ruler, as `ruler_style` and `ruler_width` say: dots, dashes or a solid line.
fn ruler_shapes(ruler: &RulerViewModel, x: f32, viewport: Rect, color: Color32) -> Vec<Shape> {
    let width = ruler.width.round().max(1.0);
    let dash = match ruler.style {
        RulerStyle::Solid => None,
        RulerStyle::Dotted => Some((width, width)),
        RulerStyle::Stippled => Some((width * 3.0, width * 2.0)),
    };
    vertical_line(
        ui_pixels(x),
        viewport.top(),
        viewport.bottom(),
        width,
        dash,
        color,
    )
}

/// Columns the "…" marker of a fold takes.
const FOLD_MARKER_COLUMNS: f32 = 3.0;

/// Folded text takes no room: its chars get no height (so its rows are 0 high: a line break does
/// not count in its row's height, and an empty row takes the height of the section of the break
/// that starts it) and a tiny transparent font. Room is left after a fold for its "…" marker.
fn hide_folds(
    job: &mut egui::text::LayoutJob,
    text: &str,
    folds: &[(usize, usize)],
    char_width: f32,
) {
    for &(start, end) in folds {
        let (from, to) = (char_to_byte(text, start), char_to_byte(text, end));
        if from >= to || to > text.len() {
            continue;
        }
        let Some(first) = isolate(job, from, false) else {
            continue;
        };
        // The section after the fold (if any) makes room for the marker.
        let after = isolate(job, to, false);
        let last = after.unwrap_or(job.sections.len());
        for section in &mut job.sections[first..last] {
            section.format.line_height = Some(0.0);
            section.format.font_id.size = 1.0;
            section.format.color = Color32::TRANSPARENT;
            section.format.background = Color32::TRANSPARENT;
            section.format.underline = Stroke::NONE;
            section.leading_space = 0.0;
        }
        if let Some(after) = after {
            job.sections[after].leading_space += char_width * (FOLD_MARKER_COLUMNS + 1.0);
        }
    }
}

/// Plugins' phantoms on screen, in the room `make_room_for_phantoms` made: inline ones before
/// the char of their point (or after the line's end), the others under their line, one below
/// the other (`LAYOUT_BELOW` from their point's column, `LAYOUT_BLOCK` from the left edge). Their
/// sizes this frame make the room of the next one.
#[allow(clippy::too_many_arguments)]
fn show_phantoms(
    ui: &egui::Ui,
    model: &EditorViewModel,
    text: &str,
    galley: &egui::Galley,
    origin: egui::Pos2,
    viewport: Rect,
    sizes: &[Vec2],
    (char_width, row_height): (f32, f32),
    font_size: f32,
    html_colors: &HtmlColors,
    colors: &Colors,
    events: &mut Vec<UiEvent>,
) {
    let visible = visible_chars(galley, origin, viewport);
    // How far down the room under each line is used, by the line's end.
    let mut used_below: HashMap<usize, f32> = HashMap::new();
    let mut next_x_inline: HashMap<usize, f32> = HashMap::new();
    for (phantom, size) in model.phantoms.iter().zip(sizes) {
        if phantom.point < visible.start.saturating_sub(1) || phantom.point > visible.end {
            continue;
        }
        let at = galley
            .pos_from_ccursor(CCursor::new(phantom.point))
            .translate(origin.to_vec2());
        let byte = char_to_byte(text, phantom.point);
        let position = match phantom.layout {
            PhantomLayout::Inline if byte < text.len() && !text[byte..].starts_with('\n') => {
                let x = next_x_inline
                    .entry(phantom.point)
                    .or_insert(at.left() - size.x - char_width * 0.5);
                let position = egui::pos2(*x, at.top());
                *x += size.x + char_width;
                position
            }
            PhantomLayout::Inline => egui::pos2(at.left() + char_width, at.top()),
            PhantomLayout::Below | PhantomLayout::Block => {
                let line_end = text[byte..]
                    .find('\n')
                    .map_or(text.len(), |offset| byte + offset);
                let end = galley
                    .pos_from_ccursor(CCursor::new(byte_to_char(text, line_end)))
                    .translate(origin.to_vec2());
                let used = used_below.entry(line_end).or_insert(0.0);
                let x = if phantom.layout == PhantomLayout::Below {
                    at.left()
                } else {
                    // The text's left (its first row starts at `margin` or where it is centered).
                    origin.x + galley.rows.first().map_or(0.0, |r| r.rect.left())
                };
                let position = egui::pos2(x, end.top() + row_height + *used);
                *used += size.y + 2.0;
                position
            }
        };
        let response = egui::Area::new(phantom_id(model.document, phantom.id))
            .order(egui::Order::Middle)
            .fixed_pos(position)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                ui.set_clip_rect(viewport);
                egui::Frame::new()
                    .fill(blend(colors.background, colors.foreground, 0.08))
                    .corner_radius(3.0)
                    .inner_margin(egui::Margin::symmetric(4, 0))
                    .show(ui, |ui| {
                        ui.set_max_width(
                            (viewport.right() - position.x - 8.0).max(char_width * 20.0),
                        );
                        show_html(ui, &phantom.html, html_colors, font_size)
                    })
                    .inner
            });
        if let Some(href) = response.inner {
            events.push(UiEvent::PhantomLinkClicked {
                phantom: phantom.id,
                href,
            });
        }
        // Its room in the text follows its size from the next frame on.
        if (response.response.rect.size() - *size).length() > 0.5 {
            ui.ctx().request_repaint();
        }
    }
}

/// The annotations of plugins' regions, at the right edge of the view on the row of their region
/// (several on one row stacked leftwards), with a bar of the region's color (or the plugin's
/// `annotation_color`) on their left, as Sublime draws them. Over the text when the line is long.
#[allow(clippy::too_many_arguments)]
fn show_annotations(
    ui: &egui::Ui,
    model: &EditorViewModel,
    region_colors: &[Color32],
    galley: &egui::Galley,
    origin: egui::Pos2,
    viewport: Rect,
    char_width: f32,
    font_size: f32,
    html_colors: &HtmlColors,
    colors: &Colors,
    events: &mut Vec<UiEvent>,
) {
    let visible = visible_chars(galley, origin, viewport);
    let mut next_right: HashMap<usize, f32> = HashMap::new();
    for (set, &scope_color) in model.regions.iter().zip(region_colors) {
        let color =
            minihtml_view::parse_color(&set.annotation_color, html_colors).unwrap_or(scope_color);
        for (index, annotation) in set
            .annotations
            .iter()
            .enumerate()
            .filter(|(_, a)| visible.contains(&a.point) || a.point == visible.end)
        {
            let at = galley.pos_from_ccursor(CCursor::new(annotation.point));
            let Some((row_index, row)) = galley
                .rows
                .iter()
                .enumerate()
                .find(|(_, r)| (r.rect.top() - at.top()).abs() < 0.5)
            else {
                continue;
            };
            let right = *next_right
                .entry(row_index)
                .or_insert(viewport.right() - char_width);
            let id = Id::new(("plugin_annotation", model.document, &set.key, index));
            // Its width is known after the first frame: right-aligned from then on.
            let width = ui
                .ctx()
                .memory(|m| m.area_rect(id))
                .map_or(char_width * 20.0, |r| r.width());
            let left = (right - width)
                .max(origin.x + row.rect.right() + char_width * 2.0)
                .min(right - char_width * 4.0);
            let response = egui::Area::new(id)
                .order(egui::Order::Middle)
                .fixed_pos(egui::pos2(left, origin.y + row.rect.top()))
                .constrain(false)
                .show(ui.ctx(), |ui| {
                    ui.set_clip_rect(viewport);
                    egui::Frame::new()
                        .fill(blend(colors.background, color, 0.15))
                        .stroke(Stroke::new(1.0_f32, blend(colors.background, color, 0.6)))
                        .corner_radius(3.0)
                        .inner_margin(egui::Margin::symmetric(4, 0))
                        .show(ui, |ui| {
                            ui.set_max_width((right - left).max(char_width * 4.0));
                            show_html(ui, &annotation.html, html_colors, font_size)
                        })
                        .inner
                });
            if let Some(href) = response.inner {
                events.push(UiEvent::AnnotationLinkClicked {
                    document: model.document,
                    key: set.key.clone(),
                    href,
                });
            }
            next_right.insert(row_index, left - char_width);
        }
    }
}

/// A plugin's popup, below the char it points at (above it when there is no room).
#[allow(clippy::too_many_arguments)]
fn show_popup(
    ui: &egui::Ui,
    document: DocumentId,
    popup: &PopupViewModel,
    galley: &egui::Galley,
    origin: egui::Pos2,
    viewport: Rect,
    font_size: f32,
    html_colors: &HtmlColors,
    colors: &Colors,
    events: &mut Vec<UiEvent>,
) {
    let at = galley
        .pos_from_ccursor(CCursor::new(popup.location))
        .translate(origin.to_vec2());
    if !viewport.intersects(at) {
        return;
    }
    let ctx = ui.ctx();
    let id = Id::new(("plugin_popup", document));
    // Its size last frame decides whether it fits below.
    let last_height = ctx.memory(|m| m.area_rect(id)).map_or(0.0, |r| r.height());
    let below = at.bottom() + 2.0 + last_height <= viewport.bottom()
        || at.top() - last_height - 2.0 < viewport.top();
    let (position, pivot) = if below {
        (egui::pos2(at.left(), at.bottom() + 2.0), Align2::LEFT_TOP)
    } else {
        (egui::pos2(at.left(), at.top() - 2.0), Align2::LEFT_BOTTOM)
    };
    let response = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .pivot(pivot)
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(blend(colors.background, colors.foreground, 0.06))
                .stroke(Stroke::new(1.0_f32, colors.guide))
                .show(ui, |ui| {
                    ui.set_max_width(popup.max_width);
                    egui::ScrollArea::vertical()
                        .max_height(popup.max_height)
                        .auto_shrink([true, true])
                        .show(ui, |ui| show_html(ui, &popup.html, html_colors, font_size))
                        .inner
                })
                .inner
        });
    if let Some(href) = response.inner {
        events.push(UiEvent::PopupLinkClicked(href));
    }
    if popup.hide_on_mouse_move_away {
        let keep = response.response.rect.union(at).expand(24.0);
        if ctx.pointer_hover_pos().is_some_and(|p| !keep.contains(p)) {
            events.push(UiEvent::PopupDismissed);
        }
    }
}

/// Rows of the auto-complete list shown at once (it scrolls past them).
const AUTO_COMPLETE_ROWS: usize = 12;

/// The auto-complete list, below the typed word (above it when there is no room): a kind badge,
/// the trigger with the typed chars highlighted, the annotation at the right; the selected
/// completion's details under it. A click commits a row.
#[allow(clippy::too_many_arguments)]
fn show_auto_complete(
    ui: &egui::Ui,
    document: DocumentId,
    list: &AutoCompleteViewModel,
    galley: &egui::Galley,
    origin: egui::Pos2,
    viewport: Rect,
    font: &FontId,
    row_height: f32,
    html_colors: &HtmlColors,
    colors: &Colors,
    events: &mut Vec<UiEvent>,
) {
    let at = galley
        .pos_from_ccursor(CCursor::new(list.location))
        .translate(origin.to_vec2());
    if !viewport.intersects(at) {
        return;
    }
    let ctx = ui.ctx();
    let id = Id::new(("auto_complete", document));
    let char_width = ui.fonts(|f| f.glyph_width(font, '0'));
    let longest = list
        .items
        .iter()
        .map(|i| i.trigger.chars().count() + i.annotation.chars().count() + 6)
        .max()
        .unwrap_or(10);
    let width = (longest as f32 * char_width).clamp(char_width * 24.0, char_width * 70.0);
    let row = row_height + 2.0;
    let list_height = row * list.items.len().min(AUTO_COMPLETE_ROWS) as f32;
    let last_height = ctx
        .memory(|m| m.area_rect(id))
        .map_or(list_height, |r| r.height());
    let below = at.bottom() + 2.0 + last_height <= viewport.bottom()
        || at.top() - last_height - 2.0 < viewport.top();
    let (position, pivot) = if below {
        (egui::pos2(at.left(), at.bottom() + 2.0), Align2::LEFT_TOP)
    } else {
        (egui::pos2(at.left(), at.top() - 2.0), Align2::LEFT_BOTTOM)
    };
    let background = blend(colors.background, colors.foreground, 0.06);
    let accent = if colors.background.r() as u16
        + colors.background.g() as u16
        + colors.background.b() as u16
        > 384
    {
        Color32::from_rgb(0, 102, 204)
    } else {
        Color32::from_rgb(102, 217, 239)
    };
    // Scroll to the selected row only when it changes, so the wheel still scrolls the list.
    let scrolled_key = Id::new(("auto_complete_scrolled", document));
    let scroll_to_selected = ctx.data(|d| d.get_temp::<usize>(scrolled_key)) != Some(list.selected);
    ctx.data_mut(|d| d.insert_temp(scrolled_key, list.selected));

    let mut clicked = None;
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .pivot(pivot)
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(background)
                .stroke(Stroke::new(1.0_f32, colors.guide))
                .inner_margin(egui::Margin::same(2))
                .show(ui, |ui| {
                    ui.set_width(width);
                    // Without a minimum, an area's scroll area keeps to egui's 64 px.
                    let scroll = egui::ScrollArea::vertical()
                        .max_height(list_height)
                        .min_scrolled_height(list_height);
                    scroll.auto_shrink([false, true]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        for (index, item) in list.items.iter().enumerate() {
                            let (rect, response) =
                                ui.allocate_exact_size(egui::vec2(width, row), egui::Sense::CLICK);
                            if index == list.selected {
                                ui.painter().rect_filled(rect, 2.0, colors.selection);
                                if scroll_to_selected {
                                    ui.scroll_to_rect(rect, None);
                                }
                            } else if response.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    2.0,
                                    blend(background, colors.foreground, 0.06),
                                );
                            }
                            if response.clicked() {
                                clicked = Some(index);
                            }
                            paint_completion_row(ui, rect, item, font, char_width, colors, accent);
                        }
                    });
                    if !list.details.is_empty() {
                        ui.separator();
                        show_html(ui, &list.details_html, html_colors, font.size * 0.9);
                    }
                });
        });
    if let Some(index) = clicked {
        events.push(UiEvent::CompletionClicked(index));
    }
}

fn paint_completion_row(
    ui: &egui::Ui,
    rect: Rect,
    item: &CompletionViewModel,
    font: &FontId,
    char_width: f32,
    colors: &Colors,
    accent: Color32,
) {
    let painter = ui.painter().with_clip_rect(rect);
    let badge = Rect::from_min_size(
        rect.left_top() + egui::vec2(3.0, 2.0),
        egui::vec2(char_width * 1.6, rect.height() - 4.0),
    );
    if !item.kind_letter.is_empty() {
        painter.rect_filled(badge, 3.0, kind_color(item.kind_id).gamma_multiply(0.85));
        painter.text(
            badge.center(),
            Align2::CENTER_CENTER,
            &item.kind_letter,
            font.clone(),
            Color32::BLACK,
        );
    }
    let mut job = egui::text::LayoutJob::default();
    for (index, c) in item.trigger.chars().enumerate() {
        let matched = item.matched.contains(&index);
        let format = egui::TextFormat {
            font_id: font.clone(),
            color: if matched { accent } else { colors.foreground },
            underline: if matched {
                Stroke::new(1.0_f32, accent)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        };
        job.append(c.encode_utf8(&mut [0; 4]), 0.0, format);
    }
    let trigger = ui.fonts(|f| f.layout_job(job));
    let text_left = badge.right() + char_width * 0.8;
    painter.galley(
        egui::pos2(text_left, rect.center().y - trigger.size().y / 2.0),
        trigger.clone(),
        colors.foreground,
    );
    if !item.annotation.is_empty() {
        let left = text_left + trigger.size().x + char_width * 2.0;
        let annotation = ui.fonts(|f| {
            f.layout_no_wrap(
                item.annotation.clone(),
                font.clone(),
                colors.gutter_foreground,
            )
        });
        let x = (rect.right() - annotation.size().x - char_width).max(left);
        painter.galley(
            egui::pos2(x, rect.center().y - annotation.size().y / 2.0),
            annotation,
            colors.gutter_foreground,
        );
    }
}

/// The badge color of Sublime's `KindId`s (and its `KIND_ID_COLOR_*`).
fn kind_color(kind: u8) -> Color32 {
    match kind {
        1 | 16 => Color32::from_rgb(249, 38, 114), // keyword: pinkish
        2 | 15 => Color32::from_rgb(174, 129, 255), // type: purplish
        3 | 10 => Color32::from_rgb(253, 151, 31), // function: orangish
        4 | 14 => Color32::from_rgb(102, 153, 255), // namespace: bluish
        5 | 11 => Color32::from_rgb(230, 219, 116), // navigation: yellowish
        6 | 9 => Color32::from_rgb(240, 90, 80),   // markup: redish
        7 | 13 => Color32::from_rgb(102, 217, 239), // variable: cyanish
        8 | 12 => Color32::from_rgb(166, 226, 46), // snippet: greenish
        _ => Color32::from_gray(170),
    }
}

/// When the mouse has rested over the text, the gutter or after a line for [`HOVER_DELAY`], says
/// where once (`on_hover`); nothing over a popup or panel on top.
#[allow(clippy::too_many_arguments)]
fn report_hover(
    ui: &egui::Ui,
    model: &EditorViewModel,
    phantoms: &[PhantomViewModel],
    galley: &egui::Galley,
    origin: egui::Pos2,
    viewport: Rect,
    gutter_width: f32,
    events: &mut Vec<UiEvent>,
) {
    let document = model.document;
    let ctx = ui.ctx();
    let key = Id::new(("hover_reported", document));
    let Some(pointer) = ctx.pointer_hover_pos().filter(|p| viewport.contains(*p)) else {
        ctx.data_mut(|d| d.remove::<(usize, u8)>(key));
        return;
    };
    // Over a phantom, the point is the phantom's (as over the text there).
    let phantom_point = phantoms
        .iter()
        .find(|p| {
            ctx.memory(|m| m.area_rect(phantom_id(document, p.id)))
                .is_some_and(|r| r.contains(pointer))
        })
        .map(|p| p.point);
    // Over an annotation, the point is its region's.
    let annotation_point = model
        .regions
        .iter()
        .flat_map(|set| {
            set.annotations
                .iter()
                .enumerate()
                .map(move |(i, a)| (set, i, a))
        })
        .find_map(|(set, index, annotation)| {
            let id = Id::new(("plugin_annotation", document, &set.key, index));
            ctx.memory(|m| m.area_rect(id))
                .is_some_and(|r| r.contains(pointer))
                .then_some(annotation.point)
        });
    if phantom_point.is_none()
        && annotation_point.is_none()
        && ctx.layer_id_at(pointer) != Some(ui.layer_id())
    {
        return;
    }
    let still = ctx.input(|i| i.pointer.time_since_last_movement());
    if still < HOVER_DELAY {
        ctx.data_mut(|d| d.remove::<(usize, u8)>(key));
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(
            HOVER_DELAY - still + 0.02,
        ));
        return;
    }
    let point = phantom_point
        .or(annotation_point)
        .unwrap_or_else(|| galley.cursor_from_pos(pointer - origin).ccursor.index);
    let row = galley
        .rows
        .iter()
        .find(|r| pointer.y >= origin.y + r.rect.top() && pointer.y < origin.y + r.rect.bottom());
    let zone = if phantom_point.is_some() {
        HoverZone::Text
    } else if annotation_point.is_some() {
        HoverZone::Margin
    } else if pointer.x < viewport.left() + gutter_width {
        HoverZone::Gutter
    } else if row.is_some_and(|r| pointer.x > origin.x + r.rect.right()) {
        HoverZone::Margin
    } else {
        HoverZone::Text
    };
    let reported = (point, zone as u8);
    if ctx.data(|d| d.get_temp::<(usize, u8)>(key)) != Some(reported) {
        ctx.data_mut(|d| d.insert_temp(key, reported));
        events.push(UiEvent::Hover {
            document,
            point,
            zone,
        });
    }
}

/// `a` moved towards `b` by `amount` (0 to 1).
fn blend(a: Color32, b: Color32, amount: f32) -> Color32 {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * amount).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// Editor colors from the color scheme's globals, with sensible fallbacks.
struct Colors {
    background: Color32,
    foreground: Color32,
    caret: Color32,
    selection: Color32,
    line_highlight: Color32,
    gutter: Color32,
    gutter_foreground: Color32,
    guide: Color32,
    active_guide: Color32,
    find_highlight: Color32,
    minimap_border: Option<Color32>,
    /// `match_brackets`, next to them: `brackets_foreground` and `brackets_options`.
    brackets: Mark,
    /// Inside them: `bracket_contents_foreground` and `bracket_contents_options`.
    bracket_contents: Mark,
    /// `match_tags`: `tags_foreground` and `tags_options`.
    tags: Mark,
    /// The outline of `match_selection`'s occurrences: `highlight` (Sublime 4215 used it with
    /// Celeste's magenta), else the foreground at half (as with Monokai, which has none).
    highlight: Color32,
}

/// `block_caret`'s colors: the scheme's `block_caret` (unset: `selection`), `block_caret_border`
/// (unset: `caret` at half over the fill) and `block_caret_underline` (unset: `caret`); corners
/// rounded about 2 pixels unless `block_caret_corner_style` is `square`.
struct BlockCaretColors {
    fill: Color32,
    border: Color32,
    underline: Color32,
    rounding: f32,
}

impl BlockCaretColors {
    fn new(globals: BlockCaretGlobals, colors: &Colors) -> Self {
        Self {
            fill: globals.fill.unwrap_or(colors.selection),
            border: globals
                .border
                .unwrap_or_else(|| colors.caret.gamma_multiply(0.5)),
            underline: globals.underline.unwrap_or(colors.caret),
            rounding: if globals.corner_style.as_deref() == Some("square") {
                0.0
            } else {
                2.0
            },
        }
    }
}

/// How a color scheme marks matched brackets or tags: a color and an underline, or (`None`:
/// `foreground`, `bold`, `glow`…) the text in that color.
#[derive(Clone, Copy)]
struct Mark {
    color: Color32,
    underline: Option<Underline>,
}

impl Mark {
    /// Unset options underline (`default`); Sublime's own schemes all set them.
    fn from_scheme(
        color: Option<syntect::highlighting::Color>,
        option: &Option<syntect::highlighting::UnderlineOption>,
        default: Underline,
        foreground: Color32,
    ) -> Self {
        use syntect::highlighting::UnderlineOption;
        let underline = match option {
            None => Some(default),
            Some(UnderlineOption::Underline) => Some(Underline::Solid),
            Some(UnderlineOption::StippledUnderline) => Some(Underline::Stippled),
            Some(UnderlineOption::SquigglyUnderline) => Some(Underline::Squiggly),
            Some(UnderlineOption::None) => None,
        };
        Self {
            color: color.map(to_color32).unwrap_or(foreground),
            underline,
        }
    }
}

impl Colors {
    fn from_scheme(s: &syntect::highlighting::ThemeSettings) -> Self {
        let background = s
            .background
            .map(to_color32)
            .unwrap_or(Color32::from_rgb(39, 40, 34));
        let foreground = s.foreground.map(to_color32).unwrap_or(Color32::LIGHT_GRAY);
        Self {
            background,
            foreground,
            caret: s.caret.map(to_color32).unwrap_or(foreground),
            selection: s
                .selection
                .map(to_color32)
                .unwrap_or_else(|| foreground.gamma_multiply(0.25)),
            line_highlight: s
                .line_highlight
                .map(to_color32)
                .unwrap_or_else(|| foreground.gamma_multiply(0.06)),
            gutter: s.gutter.map(to_color32).unwrap_or(background),
            gutter_foreground: s
                .gutter_foreground
                .map(to_color32)
                .unwrap_or_else(|| foreground.gamma_multiply(0.5)),
            guide: s
                .guide
                .map(to_color32)
                .unwrap_or_else(|| foreground.gamma_multiply(0.15)),
            active_guide: s
                .active_guide
                .map(to_color32)
                .unwrap_or_else(|| foreground.gamma_multiply(0.4)),
            find_highlight: s
                .find_highlight
                .map(to_color32)
                .unwrap_or(Color32::from_rgb(255, 231, 146))
                .gamma_multiply(0.45),
            minimap_border: s.minimap_border.map(to_color32),
            brackets: Mark::from_scheme(
                s.brackets_foreground,
                &s.brackets_options,
                Underline::Solid,
                foreground,
            ),
            bracket_contents: Mark::from_scheme(
                s.bracket_contents_foreground,
                &s.bracket_contents_options,
                Underline::Solid,
                foreground,
            ),
            tags: Mark::from_scheme(
                s.tags_foreground,
                &s.tags_options,
                Underline::Stippled,
                foreground,
            ),
            highlight: s
                .highlight
                .map(to_color32)
                .unwrap_or_else(|| blend(background, foreground, 0.5)),
        }
    }

    /// `inactive_sheet_dimming`: Sublime 4215's default theme moves the background of a view
    /// without the focus towards its tab bar's color; with Mariana that is 5% towards white
    /// (#303841 becomes #3a424a). Here a dark background lightens 5% and a light one darkens.
    fn dimmed(mut self) -> Self {
        let light = |c: Color32| 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
        let towards = if light(self.background) < 128.0 {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let dim = |color: Color32| blend(color, towards, 0.05);
        self.background = dim(self.background);
        self.gutter = dim(self.gutter);
        self
    }

    /// Spaces and tabs `draw_white_space` draws: as faint as the guides, a little stronger.
    fn white_space(&self) -> Color32 {
        blend(self.background, self.foreground, 0.3)
    }
}

/// An HTML sheet (the plugin's minihtml) or an image sheet (the picture, at its size, smaller to
/// fit the tab), in the color scheme's colors, where a text sheet shows its text. An image sheet
/// has its menu (`Image Context.sublime-menu`).
pub fn show_sheet(
    ui: &mut egui::Ui,
    model: &EditorViewModel,
    sheet: &SheetViewModel,
    engine: &SharedSyntaxEngine,
    menu: Option<&ContextMenuViewModel>,
    events: &mut Vec<UiEvent>,
) {
    let colors = Colors::from_scheme(&engine.borrow_mut().scheme(&model.color_scheme).settings);
    ui.painter()
        .rect_filled(ui.available_rect_before_wrap(), 0.0, colors.background);
    let whole = ui.available_rect_before_wrap();
    egui::ScrollArea::both()
        .id_salt(("sheet_scroll", model.document))
        .auto_shrink([false, false])
        .show(ui, |ui| match sheet {
            SheetViewModel::Html(html) => {
                egui::Frame::new()
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        let html_colors = HtmlColors {
                            foreground: colors.foreground,
                            background: colors.background,
                            link: colors.caret,
                        };
                        show_html(ui, html, &html_colors, model.font_size * POINTS_TO_PIXELS);
                    });
            }
            SheetViewModel::Image { src, bytes } => {
                let texture = bytes
                    .as_ref()
                    .and_then(|bytes| super::minihtml_view::texture(ui.ctx(), src, bytes));
                ui.centered_and_justified(|ui| match texture {
                    Some(texture) => {
                        let natural = texture.size_vec2();
                        let room = ui.available_size();
                        let scale = (room.x / natural.x).min(room.y / natural.y).min(1.0);
                        ui.add(egui::Image::new(&texture).fit_to_exact_size(natural * scale));
                    }
                    None => {
                        ui.label(RichText::new("?").color(colors.foreground).size(32.0));
                    }
                });
            }
        });
    // Over the picture, after it, so its right click reaches the menu.
    if let SheetViewModel::Image { .. } = sheet {
        let area = ui.interact(
            whole,
            ui.id().with(("image_sheet", model.document)),
            egui::Sense::CLICK,
        );
        let target = ContextMenuTarget::Image {
            document: model.document,
        };
        context_menu::attach(&area, target, menu, events);
    }
}
