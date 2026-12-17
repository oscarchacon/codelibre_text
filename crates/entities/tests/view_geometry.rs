//! Tests for the geometry of a view (`entities::view_geometry`).

use entities::view_geometry::{text_inset, ViewGeometry};

fn geometry() -> ViewGeometry {
    ViewGeometry {
        line_height: 20.0,
        em_width: 10.0,
        ..ViewGeometry::default()
    }
}

#[test]
fn points_and_layout_positions_go_both_ways() {
    let g = geometry();
    let text = "ab\n\tcd\n";
    assert_eq!(g.text_to_layout(text, 0), (0.0, 0.0));
    assert_eq!(g.text_to_layout(text, 2), (20.0, 0.0), "the end of a line");
    // A tab takes four columns.
    assert_eq!(g.text_to_layout(text, 4), (40.0, 20.0));
    assert_eq!(
        g.text_to_layout(text, 7),
        (0.0, 40.0),
        "the empty last line"
    );
    assert_eq!(g.layout_to_text(text, (41.0, 25.0)), 4);
    assert_eq!(
        g.layout_to_text(text, (16.0, 5.0)),
        2,
        "past a char's middle: the next"
    );
    assert_eq!(g.layout_to_text(text, (14.0, 5.0)), 1);
    assert_eq!(
        g.layout_to_text(text, (500.0, 5.0)),
        2,
        "past the end of the row"
    );
    assert_eq!(
        g.layout_to_text(text, (0.0, 900.0)),
        7,
        "below the text: its end"
    );
    assert_eq!(g.layout_extent(text), (60.0, 60.0));
}

#[test]
fn line_padding_puts_layout_positions_at_the_glyphs_top() {
    // Sublime 4215 with `line_padding_top` 12, `line_padding_bottom` 6 and rows of 22 pixels:
    // `line_height()` 40, `text_to_layout` 12 below each row's top.
    let g = ViewGeometry {
        line_height: 40.0,
        line_padding_top: 12.0,
        em_width: 10.0,
        ..ViewGeometry::default()
    };
    let text = "def f(a):\n\treturn [a, (a + 1)]  # x\n\nhello world\n";
    let hello = text.find("hello").unwrap();
    assert_eq!(g.text_to_layout(text, 0), (0.0, 12.0));
    assert_eq!(g.text_to_layout(text, hello), (0.0, 132.0));
    assert_eq!(g.text_to_layout(text, hello + 1), (10.0, 132.0));
    assert_eq!(g.layout_to_text(text, (10.0, 132.0)), hello + 1);
    assert_eq!(
        g.layout_to_text(text, (10.0, 121.0)),
        hello + 1,
        "the top padding is its row's"
    );
    assert_eq!(
        g.layout_to_text(text, (10.0, 119.0)),
        hello - 1,
        "the empty row above"
    );
    assert_eq!(g.layout_extent(text).1, 200.0, "five rows");
}

#[test]
fn window_coordinates_follow_the_gutter_and_the_scroll() {
    let g = ViewGeometry {
        text_origin: (50.0, 0.0),
        viewport_position: (0.0, 100.0),
        ..geometry()
    };
    assert_eq!(g.window_to_layout((60.0, 10.0)), (10.0, 110.0));
    assert_eq!(g.layout_to_window((10.0, 110.0)), (60.0, 10.0));
}

#[test]
fn wrapped_lines_break_after_the_last_space_that_fits() {
    let g = ViewGeometry {
        wrap_columns: Some(6),
        ..geometry()
    };
    let text = "aaa bbb cccccccc";
    // Rows: "aaa " | "bbb " | "cccccc" | "cc".
    assert_eq!(g.text_to_layout(text, 4), (0.0, 20.0));
    assert_eq!(g.text_to_layout(text, 9), (10.0, 40.0));
    assert_eq!(g.text_to_layout(text, 15), (10.0, 60.0));
    assert_eq!(g.layout_to_text(text, (0.0, 65.0)), 14);
    assert_eq!(g.layout_extent(text), (60.0, 80.0));
}

/// Where Sublime 4215's `text_to_layout` puts each point, in (column, row), for its probe texts.
fn assert_layout(g: &ViewGeometry, text: &str, expected: &[(usize, (usize, usize))]) {
    for &(point, (column, row)) in expected {
        assert_eq!(
            g.text_to_layout(text, point),
            (column as f32 * 10.0, row as f32 * 20.0),
            "point {point}"
        );
        assert_eq!(
            g.layout_to_text(text, (column as f32 * 10.0 + 1.0, row as f32 * 20.0 + 1.0)),
            point,
            "back from point {point}"
        );
    }
}

#[test]
fn tabs_go_to_their_stops_as_in_sublime() {
    let text = "abc\tdef\n\tx\nab\t\tz\na\t\n";
    let g = geometry();
    assert_layout(
        &g,
        text,
        &[
            (3, (3, 0)),
            (4, (4, 0)),
            (9, (4, 1)),
            (13, (2, 2)),
            (14, (4, 2)),
            (15, (8, 2)),
            (16, (9, 2)),
            (18, (1, 3)),
            (20, (0, 4)),
        ],
    );
    assert_eq!(
        g.text_to_layout(text, 19),
        (40.0, 60.0),
        "a tab at a line's end"
    );
    let g = ViewGeometry {
        tab_size: 8,
        ..geometry()
    };
    assert_layout(&g, "abc\tdef\n", &[(4, (8, 0)), (5, (9, 0))]);
}

#[test]
fn wrapped_rows_hold_wrap_width_columns_as_in_sublime() {
    let g = ViewGeometry {
        wrap_columns: Some(12),
        ..geometry()
    };
    let text = "aaa bbb ccc ddd eee fff\nabcdefghijklmnopqrstuvwxyz\n";
    assert_eq!(
        g.rows(text),
        vec![(0, 12), (12, 23), (24, 36), (36, 48), (48, 50), (51, 51)],
        "after the space that fits, the space in the row; a word without any, every 12 chars"
    );
    assert_layout(
        &g,
        text,
        &[
            (13, (1, 1)),
            (23, (11, 1)),
            (25, (1, 2)),
            (37, (1, 3)),
            (50, (2, 4)),
            (51, (0, 5)),
        ],
    );
}

#[test]
fn a_wrapped_lines_next_rows_start_at_its_indentation_as_in_sublime() {
    let g = ViewGeometry {
        wrap_columns: Some(12),
        indent_subsequent_lines: true,
        ..geometry()
    };
    let text = "    aaa bbb ccc ddd eee\n\taaa bbb ccc ddd eee\n          aaaa bbbb\n";
    let rows: Vec<(usize, usize, usize)> = g
        .rows_drawn(text)
        .iter()
        .map(|r| (r.start, r.end, r.indent))
        .collect();
    assert_eq!(
        rows,
        vec![
            (0, 12, 0),
            (12, 20, 4),
            (20, 23, 4),
            (24, 33, 0),
            (33, 41, 4),
            (41, 44, 4),
            // 10 columns of indentation leave 2 a row; the indentation is no place to break,
            // nor a space a row starts with.
            (45, 57, 0),
            (57, 59, 10),
            (59, 61, 10),
            (61, 63, 10),
            (63, 64, 10),
            (65, 65, 0),
        ]
    );
    assert_layout(
        &g,
        text,
        &[
            (13, (5, 1)),
            (21, (5, 2)),
            (23, (7, 2)),
            (25, (4, 3)),
            (34, (5, 4)),
            (55, (10, 6)),
            (56, (11, 6)),
            (58, (11, 7)),
            (60, (11, 8)),
            (62, (11, 9)),
            (64, (11, 10)),
            (65, (0, 11)),
        ],
    );
    assert_eq!(
        g.layout_to_text(text, (5.0, 21.0)),
        12,
        "left of an indented row: its first char"
    );
}

#[test]
fn the_text_starts_where_sublime_puts_it() {
    // Sublime 4215's `text_to_window(0).x` (the gutter's width plus this): its em width, its
    // gutter (55; 35 without line numbers, 0 without a gutter) and its `viewport_extent`.
    let em = 8.247_07;
    let wrapped_at = |columns: f32| Some(columns * em + 1.0);
    let cases = [
        // (gutter, extent, margin, the text's width, Sublime's x)
        (55.0, 652.0, 4.0, None, 59.0),
        (55.0, 656.0, 0.0, None, 55.0),
        (55.0, 638.0, 20.0, None, 75.0),
        // `draw_centered` at `wrap_width` 40, 20, 60, and wider than the view.
        (55.0, 652.0, 4.0, wrapped_at(40.0), 160.0),
        (35.0, 670.0, 4.0, wrapped_at(40.0), 169.0),
        (0.0, 702.0, 4.0, wrapped_at(40.0), 185.0),
        (55.0, 656.0, 0.0, wrapped_at(40.0), 162.0),
        (55.0, 638.0, 20.0, wrapped_at(40.0), 153.0),
        (55.0, 620.0, 40.0, wrapped_at(40.0), 144.0),
        (55.0, 652.0, 4.0, wrapped_at(20.0), 243.0),
        (55.0, 652.0, 4.0, wrapped_at(60.0), 78.0),
        (55.0, 652.0, 4.0, wrapped_at(400.0), 59.0),
        // As wide as the text: its longest line (45 columns, 2 with "ab") with word wrap and
        // `wrap_width` 0; a column more without word wrap.
        (55.0, 652.0, 4.0, Some(45.0 * em), 140.0),
        (55.0, 652.0, 4.0, Some(2.0 * em), 317.0),
        (55.0, 652.0, 4.0, Some(46.0 * em), 136.0),
        (55.0, 652.0, 4.0, Some(3.0 * em), 313.0),
    ];
    for (gutter, extent, margin, width, x) in cases {
        assert_eq!(
            gutter + text_inset(margin, gutter, extent, width),
            x,
            "gutter {gutter}, extent {extent}, margin {margin}, width {width:?}"
        );
    }
}
