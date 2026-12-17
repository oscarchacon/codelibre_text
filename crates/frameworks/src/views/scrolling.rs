//! How the text area scrolls: the lines kept in sight around the caret (`scroll_context_lines`)
//! and the mouse wheel's speed (`scroll_speed`).

use egui::{Rect, Vec2};

/// The rectangle to scroll into sight for a caret drawn at `caret`, with `context_lines` lines
/// above and below it and `horizontal` pixels at its sides. Never more lines than leave the
/// caret's own row in sight in a viewport `viewport_height` tall (Sublime keeps the caret in
/// sight with any `scroll_context_lines`).
pub fn reveal_rect(
    caret: Rect,
    context_lines: usize,
    row_height: f32,
    viewport_height: f32,
    horizontal: f32,
) -> Rect {
    let rows = (viewport_height / row_height).floor().max(1.0);
    let most = ((rows - 1.0) / 2.0).floor().max(0.0);
    let lines = (context_lines as f32).min(most);
    caret.expand2(Vec2::new(horizontal, row_height * lines))
}

/// How far the wheel scrolls this frame at `scroll_speed` `speed`: egui's smoothed delta times
/// it, or with 0 the wheel's own delta at once (no smoothing). A zoom (Ctrl + wheel) is not
/// scrolling: egui keeps it out of the smoothed delta, but not out of the raw one.
pub fn wheel_delta(smooth: Vec2, raw: Vec2, zooming: bool, speed: f32) -> Vec2 {
    if speed > 0.0 {
        smooth * speed
    } else if zooming {
        Vec2::ZERO
    } else {
        raw
    }
}

/// Runs `show` (the text area's scroll area, in `area`) with the wheel at `speed`: while the
/// pointer is over it, the delta it reads is [`wheel_delta`]'s; what it leaves unused (at the
/// start or the end of the text) goes back as it was, for the scroll areas around it.
pub fn with_scroll_speed<R>(
    ctx: &egui::Context,
    area: Rect,
    speed: f32,
    show: impl FnOnce() -> R,
) -> R {
    let hovered = ctx
        .pointer_hover_pos()
        .is_some_and(|pos| area.contains(pos));
    if !hovered || speed == 1.0 {
        return show();
    }
    let original = ctx.input_mut(|i| {
        let original = i.smooth_scroll_delta;
        let zooming = i.modifiers.ctrl || i.modifiers.command;
        i.smooth_scroll_delta = wheel_delta(original, i.raw_scroll_delta, zooming, speed);
        original
    });
    let shown = show();
    ctx.input_mut(|i| {
        for d in 0..2 {
            if i.smooth_scroll_delta[d] != 0.0 {
                i.smooth_scroll_delta[d] = original[d];
            }
        }
    });
    shown
}
