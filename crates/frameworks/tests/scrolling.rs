//! Tests for `views::scrolling`: the lines kept around the caret and the wheel's speed.

use codelibre_text::views::scrolling::{reveal_rect, wheel_delta, with_scroll_speed};
use egui::{Context, Event, Modifiers, MouseWheelUnit, Pos2, RawInput, Rect, Vec2};

fn caret() -> Rect {
    Rect::from_min_size(Pos2::new(100.0, 200.0), Vec2::new(0.0, 20.0))
}

#[test]
fn no_context_lines_reveal_the_caret_alone() {
    assert_eq!(reveal_rect(caret(), 0, 20.0, 400.0, 0.0), caret());
}

#[test]
fn context_lines_are_kept_above_and_below_the_caret() {
    let rect = reveal_rect(caret(), 3, 20.0, 400.0, 8.0);
    assert_eq!(rect.top(), 200.0 - 60.0);
    assert_eq!(rect.bottom(), 220.0 + 60.0);
    assert_eq!((rect.left(), rect.right()), (92.0, 108.0));
}

#[test]
fn context_lines_never_hide_the_caret() {
    // 10 rows in sight: at most 4 above and 4 below the caret's.
    let rect = reveal_rect(caret(), 50, 20.0, 200.0, 0.0);
    assert_eq!(rect.height(), 20.0 + 2.0 * 4.0 * 20.0);
    // A viewport of one row: the caret alone.
    assert_eq!(reveal_rect(caret(), 5, 20.0, 25.0, 0.0), caret());
}

#[test]
fn the_wheel_goes_at_scroll_speed() {
    let smooth = Vec2::new(0.0, -12.0);
    let raw = Vec2::new(0.0, -50.0);
    assert_eq!(wheel_delta(smooth, raw, false, 1.0), smooth);
    assert_eq!(wheel_delta(smooth, raw, false, 2.0), Vec2::new(0.0, -24.0));
    assert_eq!(wheel_delta(smooth, raw, false, 0.5), Vec2::new(0.0, -6.0));
}

#[test]
fn a_scroll_speed_of_0_scrolls_at_once() {
    let smooth = Vec2::new(0.0, -12.0);
    let raw = Vec2::new(0.0, -50.0);
    assert_eq!(wheel_delta(smooth, raw, false, 0.0), raw, "the whole step");
    assert_eq!(
        wheel_delta(Vec2::new(0.0, -3.0), Vec2::ZERO, false, 0.0),
        Vec2::ZERO,
        "and nothing of egui's smoothing after it"
    );
    assert_eq!(
        wheel_delta(Vec2::ZERO, raw, true, 0.0),
        Vec2::ZERO,
        "Ctrl + wheel zooms"
    );
}

/// One frame with the pointer at `pointer` and a wheel step; returns the delta a scroll area over
/// (0, 0)–(400, 400) would read, and what is left for the others after it read nothing.
fn frame(ctx: &Context, pointer: Pos2, speed: f32) -> (Vec2, Vec2) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
        events: vec![
            Event::PointerMoved(pointer),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -4.0),
                modifiers: Modifiers::NONE,
            },
        ],
        ..Default::default()
    };
    let mut seen = (Vec2::ZERO, Vec2::ZERO);
    let _ = ctx.run(input, |ctx| {
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 400.0));
        let read = with_scroll_speed(ctx, area, speed, || ctx.input(|i| i.smooth_scroll_delta));
        seen = (read, ctx.input(|i| i.smooth_scroll_delta));
    });
    seen
}

#[test]
fn only_the_text_area_under_the_pointer_scrolls_at_its_speed() {
    // A small trackpad step is not smoothed by egui: it comes whole in one frame.
    let ctx = Context::default();
    let (read, left) = frame(&ctx, Pos2::new(100.0, 100.0), 3.0);
    assert_eq!(read, Vec2::new(0.0, -12.0));
    assert_eq!(left, Vec2::new(0.0, -4.0), "unused: back as it was");

    let ctx = Context::default();
    let (read, _) = frame(&ctx, Pos2::new(600.0, 100.0), 3.0);
    assert_eq!(read, Vec2::new(0.0, -4.0), "elsewhere egui's own");
}
