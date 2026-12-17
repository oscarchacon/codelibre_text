//! The whole window, drawn off screen (egui_kittest with wgpu) and saved as pictures, to look at
//! what the views draw without a person at the keyboard. Run by hand (it needs a GPU, or a
//! software Vulkan such as lavapipe):
//! `cargo test -p codelibre_text --test app -- --ignored --nocapture`; the pictures land in
//! `target/tmp/gui-checks`. The tests take turns (`TURN`): each points `CODELIBRE_TEXT_DATA`, which
//! the whole process shares, at its own profile.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use codelibre_text::app::App;
use codelibre_text::compose;
use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;

const SOURCE: &str = "def outer():\n    if True:\n        a = 1\n        b = 2\n    return 3\n\nclass Thing:\n    def method(self):\n        pass\n\nprint('end')\n";

const PLUGIN: &str = r##"import sublime
import sublime_plugin


def plugin_loaded():
    print("gui check plugin loaded")


class GuiCheckMenuCommand(sublime_plugin.TextCommand):
    def run(self, edit):
        def chosen(index):
            self.view.window().status_message("popup chose %d" % index)
        self.view.show_popup_menu(["First choice", "Second choice", "Third choice"], chosen)


class GuiCheckHtmlCommand(sublime_plugin.WindowCommand):
    def run(self):
        self.window.new_html_sheet("Html sheet", "<h1>Heading</h1><p>Some <b>bold</b> text and <a href='x'>a link</a>.</p>")


class GuiCheckAnnotateCommand(sublime_plugin.TextCommand):
    def run(self, edit):
        def navigate(href):
            self.view.window().status_message("annotation link %s" % href)
        line = self.view.line(self.view.text_point(4, 0))
        far = self.view.line(self.view.text_point(150, 0))
        self.view.add_regions(
            "gui_check", [line, far], "invalid", "dot",
            annotations=["<a href='first'>Go to first</a>", "far away"],
            annotation_color="#e05050", on_navigate=navigate)
"##;

const KEYMAP: &str = r#"[
    { "keys": ["f9"], "command": "gui_check_menu" },
    { "keys": ["f8"], "command": "gui_check_html" },
    { "keys": ["f7"], "command": "gui_check_annotate" },
    { "keys": ["f6"], "command": "toggle_minimap" },
    { "keys": ["f5"], "command": "show_panel", "args": { "panel": "find_in_files", "where": "<open files>" } },
]"#;

/// Held by a test's window from its start to its end, so the tests run one at a time.
static TURN: Mutex<()> = Mutex::new(());

struct Checks {
    harness: Harness<'static, App>,
    out: PathBuf,
    _turn: MutexGuard<'static, ()>,
}

impl Checks {
    fn shot(&mut self, name: &str) {
        self.settle(5);
        let image = self.harness.render().expect("the window could be drawn");
        let path = self.out.join(format!("{name}.png"));
        image.save(&path).expect("the picture was saved");
        println!("saved {}", path.display());
    }

    /// A frame, with the input the app adds before eframe runs it (`raw_input_hook`: the widget
    /// edits it replays), which the harness does not call.
    fn step(&mut self) {
        let ctx = self.harness.ctx.clone();
        let mut input = std::mem::take(self.harness.input_mut());
        eframe::App::raw_input_hook(self.harness.state_mut(), &ctx, &mut input);
        *self.harness.input_mut() = input;
        self.harness.step();
    }

    fn settle(&mut self, frames: usize) {
        for _ in 0..frames {
            self.step();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    fn key(&mut self, modifiers: Modifiers, key: Key) {
        self.harness.press_key_modifiers(modifiers, key);
        self.settle(3);
    }

    /// A key as a keyboard sends it: the character it typed (`{` for Shift+[) and the physical key.
    fn typed_key(&mut self, modifiers: Modifiers, key: Key, physical: Key) {
        for pressed in [true, false] {
            self.harness.input_mut().modifiers = if pressed { modifiers } else { Modifiers::NONE };
            self.harness.input_mut().events.push(Event::Key {
                key,
                physical_key: Some(physical),
                pressed,
                repeat: false,
                modifiers,
            });
            self.step();
        }
        self.settle(3);
    }

    /// Text typed into the widget that has the focus.
    fn type_text(&mut self, text: &str) {
        self.harness
            .input_mut()
            .events
            .push(Event::Text(text.to_string()));
        self.settle(3);
    }

    fn click(&mut self, x: f32, y: f32) {
        self.click_with(Modifiers::NONE, PointerButton::Primary, x, y);
    }

    /// A click with these keys held.
    fn click_with(&mut self, modifiers: Modifiers, button: PointerButton, x: f32, y: f32) {
        let pos = Pos2::new(x, y);
        let input = self.harness.input_mut();
        input.events.push(Event::PointerMoved(pos));
        self.step();
        self.harness.input_mut().modifiers = modifiers;
        for pressed in [true, false] {
            self.harness.input_mut().events.push(Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            });
            self.step();
        }
        self.harness.input_mut().modifiers = Modifiers::NONE;
        self.settle(3);
    }

    fn right_click(&mut self, x: f32, y: f32) {
        let pos = Pos2::new(x, y);
        self.harness
            .input_mut()
            .events
            .push(Event::PointerMoved(pos));
        self.step();
        for pressed in [true, false] {
            self.harness.input_mut().events.push(Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            self.step();
        }
        self.settle(3);
    }

    /// Each click in one frame: the harness moves time on 0.25 s a frame, and egui takes two
    /// clicks 0.3 s apart at most as a double click.
    fn double_click(&mut self, x: f32, y: f32) {
        let pos = Pos2::new(x, y);
        self.harness
            .input_mut()
            .events
            .push(Event::PointerMoved(pos));
        self.step();
        for _ in 0..2 {
            for pressed in [true, false] {
                self.harness.input_mut().events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            self.step();
        }
        self.settle(3);
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.drag_with(Modifiers::NONE, PointerButton::Primary, from, to);
    }

    /// A drag with these keys held.
    fn drag_with(
        &mut self,
        modifiers: Modifiers,
        button: PointerButton,
        from: (f32, f32),
        to: (f32, f32),
    ) {
        let (from, to) = (Pos2::new(from.0, from.1), Pos2::new(to.0, to.1));
        self.harness
            .input_mut()
            .events
            .push(Event::PointerMoved(from));
        self.step();
        self.harness.input_mut().modifiers = modifiers;
        let event = |pos, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers,
        };
        self.harness.input_mut().events.push(event(from, true));
        self.step();
        for step in 1..=8 {
            let pos = from + (to - from) * (step as f32 / 8.0);
            self.harness
                .input_mut()
                .events
                .push(Event::PointerMoved(pos));
            self.step();
        }
        self.harness.input_mut().events.push(event(to, false));
        self.step();
        self.harness.input_mut().modifiers = Modifiers::NONE;
        self.settle(3);
    }

    fn hover(&mut self, x: f32, y: f32) {
        self.harness
            .input_mut()
            .events
            .push(Event::PointerMoved(Pos2::new(x, y)));
        self.settle(5);
    }
}

fn start(data: &Path, files: Vec<PathBuf>) -> Checks {
    // A test that failed holding it leaves it poisoned; the next one still runs.
    let turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    std::env::set_var("CODELIBRE_TEXT_DATA", data);
    let harness = Harness::builder()
        .with_size(egui::Vec2::new(1300.0, 860.0))
        .wgpu()
        .build_eframe(move |cc| {
            let (editor, view, engine) = compose(files, cc.egui_ctx.clone());
            App::new(cc, editor, view, engine)
        });
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("gui-checks");
    std::fs::create_dir_all(&out).unwrap();
    let mut checks = Checks {
        harness,
        out,
        _turn: turn,
    };
    // The plugins load in the background.
    for _ in 0..40 {
        checks.settle(5);
    }
    checks
}

fn write_profile(data: &Path) {
    let user = data.join("Packages/User");
    std::fs::create_dir_all(&user).unwrap();
    std::fs::write(user.join("gui_check.py"), PLUGIN).unwrap();
    std::fs::write(user.join("Default.sublime-keymap"), KEYMAP).unwrap();
}

fn write_png(path: &Path) {
    let image = image::RgbaImage::from_fn(160, 100, |x, y| {
        image::Rgba([(x * 255 / 160) as u8, (y * 255 / 100) as u8, 180, 255])
    });
    image.save(path).unwrap();
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn todays_features_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let code = files.path().join("code.py");
    std::fs::write(&code, SOURCE).unwrap();
    let picture = files.path().join("picture.png");
    write_png(&picture);

    let long = files.path().join("long.rs");
    std::fs::write(&long, include_str!("../src/views/minimap.rs")).unwrap();
    let mut checks = start(data.path(), vec![long, code.clone(), picture.clone()]);
    checks.shot("01_image_sheet");
    // A longer file: the minimap's glyphs.
    checks.click(165.0, 63.0);
    checks.shot("01_minimap");

    // The code file's tab, a caret on line 2 (`if True:`) and the fold of its block.
    checks.click(165.0, 85.0);
    checks.shot("02_code");
    checks.click(400.0, 87.0);
    checks.typed_key(
        Modifiers::COMMAND | Modifiers::SHIFT,
        Key::OpenCurlyBracket,
        Key::OpenBracket,
    );
    checks.shot("03_folded");
    // Its "..." marker opens it.
    checks.click(407.0, 87.0);
    checks.shot("04_marker_clicked");
    // Every block at level 1 (Ctrl+K Ctrl+1), then everything open again (Ctrl+K Ctrl+J).
    checks.key(Modifiers::COMMAND, Key::K);
    checks.key(Modifiers::COMMAND, Key::Num1);
    checks.shot("05_fold_level_1");
    checks.key(Modifiers::COMMAND, Key::K);
    checks.key(Modifiers::COMMAND, Key::J);
    checks.shot("06_unfolded_all");
    // The gutter's fold arrows: shown while the mouse is over the gutter.
    checks.hover(245.0, 300.0);
    checks.shot("06b_gutter_arrows");
    // Line 7's arrow folds `class Thing:`.
    checks.click(281.0, 171.0);
    checks.shot("06c_gutter_arrow_clicked");

    // A plugin's popup menu at the mouse; its second item.
    checks.hover(500.0, 200.0);
    checks.key(Modifiers::NONE, Key::F9);
    checks.shot("07_popup_menu");
    checks.click(546.0, 236.0);
    checks.shot("08_popup_chosen");

    // A plugin's HTML sheet.
    checks.key(Modifiers::NONE, Key::F8);
    checks.shot("09_html_sheet");

    // File > Open Recent.
    checks.click(28.0, 11.0);
    checks.hover(60.0, 164.0);
    checks.hover(120.0, 164.0);
    checks.shot("10_open_recent");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn jump_history_and_context_menus_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let code = files.path().join("code.py");
    std::fs::write(&code, SOURCE).unwrap();
    let other = files.path().join("other.txt");
    std::fs::write(&other, "first line\nsecond line\nthird line\n").unwrap();
    let mut checks = start(data.path(), vec![other, code]);
    checks.shot("j01_start");
    // Two places in code.py, one in other.txt; then back twice and forward once.
    checks.click(400.0, 87.0);
    checks.settle(60);
    checks.click(400.0, 171.0);
    checks.settle(60);
    checks.key(Modifiers::COMMAND, Key::PageUp);
    checks.click(330.0, 104.0);
    checks.settle(60);
    checks.shot("j02_other_file");
    checks.typed_key(Modifiers::ALT, Key::Minus, Key::Minus);
    checks.shot("j03_jumped_back_to_code_line_7");
    checks.typed_key(Modifiers::ALT, Key::Minus, Key::Minus);
    checks.shot("j04_jumped_back_to_code_line_2");
    checks.typed_key(Modifiers::ALT | Modifiers::SHIFT, Key::Minus, Key::Minus);
    checks.shot("j05_jumped_forward_to_code_line_7");

    // Line 7 selected (Shift+End), then a right click on it: the selection stays for Copy.
    checks.click(298.0, 171.0);
    checks.key(Modifiers::SHIFT, Key::End);
    checks.right_click(340.0, 171.0);
    checks.shot("j05b_right_click_keeps_the_selection");
    checks.key(Modifiers::NONE, Key::Escape);

    // The text's menu on the gutter, at line 5.
    checks.right_click(250.0, 137.0);
    checks.shot("j06_gutter_menu");
    checks.key(Modifiers::NONE, Key::Escape);

    // The console (an output panel): its menu, Select All in it.
    checks.key(Modifiers::COMMAND, Key::Backtick);
    checks.shot("j07_console");
    // Its field (focused when it shows) runs Python in the plugin host, one namespace.
    checks.type_text("x = 6 * 7");
    checks.key(Modifiers::NONE, Key::Enter);
    checks.type_text("x");
    checks.key(Modifiers::NONE, Key::Enter);
    checks.shot("j07b_console_python");
    checks.right_click(60.0, 688.0);
    checks.shot("j08_console_menu");
    checks.click(110.0, 775.0);
    checks.shot("j08b_console_all_selected");
    checks.key(Modifiers::NONE, Key::Escape);

    // The find field's menu (Widget Context): Select All, then Cut empties the field.
    checks.key(Modifiers::NONE, Key::Escape);
    checks.key(Modifiers::COMMAND, Key::F);
    checks
        .harness
        .input_mut()
        .events
        .push(Event::Text("needle".into()));
    checks.settle(3);
    checks.right_click(600.0, 814.0);
    checks.shot("j09_find_field_menu");
    checks.click(655.0, 843.0);
    checks.shot("j10_find_field_all_selected");
    checks.right_click(600.0, 814.0);
    checks.click(627.0, 771.0);
    checks.shot("j11_find_field_cut");

    // The replace panel shows "Preserve case"; Alt+A, Alt+C and Alt+R light it, "Case sensitive"
    // and "Regular expression", the focus staying in the panel.
    checks.key(Modifiers::NONE, Key::Escape);
    checks.key(Modifiers::COMMAND, Key::H);
    checks.settle(2);
    checks.key(Modifiers::ALT, Key::A);
    checks.key(Modifiers::ALT, Key::C);
    checks.key(Modifiers::ALT, Key::R);
    checks.shot("j12_replace_panel_toggles");
    for key in [Key::A, Key::C, Key::R] {
        checks.key(Modifiers::ALT, key);
    }
    checks.key(Modifiers::NONE, Key::Escape);

    // "In selection" over lines 2–5: the area is outlined and only its two "=" are highlighted.
    checks.click(297.0, 87.0);
    checks.click_with(Modifiers::SHIFT, PointerButton::Primary, 420.0, 138.0);
    checks.key(Modifiers::COMMAND, Key::H);
    checks.key(Modifiers::COMMAND, Key::A);
    checks.type_text("=");
    checks.click(168.0, 793.0);
    // The caret out of it: the area stays.
    checks.click(420.0, 206.0);
    checks.shot("j13_in_selection");
    checks.click(168.0, 793.0);
    checks.key(Modifiers::NONE, Key::Escape);
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn annotations_minimap_and_find_results_tab_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let code = files.path().join("code.py");
    std::fs::write(&code, SOURCE).unwrap();
    let long = files.path().join("long.rs");
    std::fs::write(&long, include_str!("../src/views/minimap.rs")).unwrap();
    let mut checks = start(data.path(), vec![code, long]);
    checks.shot("k01_long_file");
    // A plugin's annotations (line 5 and line 151), their regions on the minimap too.
    checks.key(Modifiers::NONE, Key::F7);
    checks.shot("k02_annotations");
    checks.hover(1180.0, 400.0);
    checks.shot("k03_minimap_hovered");
    // The annotation's link: the plugin's on_navigate says which in the status bar.
    checks.click(1118.0, 139.0);
    checks.shot("k04_annotation_link_clicked");
    // A click low on the minimap scrolls the text there; a drag back up scrolls it back.
    checks.click(1200.0, 780.0);
    checks.shot("k05_minimap_clicked");
    checks.drag((1200.0, 780.0), (1200.0, 300.0));
    checks.shot("k06_minimap_dragged");
    // toggle_minimap hides it.
    checks.key(Modifiers::NONE, Key::F6);
    checks.shot("k07_minimap_hidden");
    checks.key(Modifiers::NONE, Key::F6);

    // Find in Files with "Use Buffer": the results in a tab, the matches outlined.
    checks.key(Modifiers::NONE, Key::F5);
    checks
        .harness
        .input_mut()
        .events
        .push(Event::Text("Geometry".into()));
    checks.settle(3);
    checks.shot("k08_find_in_files_panel");
    checks.click(131.0, 773.0);
    checks.shot("k09_use_buffer_on");
    checks.click(600.0, 773.0);
    checks.key(Modifiers::NONE, Key::Enter);
    checks.settle(20);
    checks.shot("k10_find_results_tab");
    // A double click on `54: impl Geometry` opens long.rs there; F4 goes on to the next match.
    checks.double_click(380.0, 332.0);
    checks.shot("k11_result_double_clicked");
    checks.key(Modifiers::NONE, Key::F4);
    checks.shot("k12_next_result");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn undo_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let code = files.path().join("code.py");
    std::fs::write(&code, SOURCE).unwrap();
    let mut checks = start(data.path(), vec![code]);
    // Typing at the end of line 1, then a new line and more typing: two steps (a line break
    // starts one).
    checks.click(500.0, 70.0);
    checks.key(Modifiers::NONE, Key::End);
    for text in [" # one", "\n", "two"] {
        if text == "\n" {
            checks.key(Modifiers::NONE, Key::Enter);
        } else {
            // One char a frame, as a keyboard types.
            for c in text.chars() {
                checks
                    .harness
                    .input_mut()
                    .events
                    .push(Event::Text(c.to_string()));
                checks.settle(1);
            }
        }
    }
    checks.shot("u01_typed");
    checks.key(Modifiers::COMMAND, Key::Z);
    checks.shot("u02_undo_once");
    checks.key(Modifiers::COMMAND, Key::Z);
    checks.shot("u03_undo_twice");
    checks.key(Modifiers::COMMAND, Key::Y);
    checks.shot("u04_redo");
    // A command (Ctrl+Shift+K deletes the line) is a step of its own.
    checks.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::K);
    checks.shot("u05_line_deleted");
    checks.key(Modifiers::COMMAND, Key::Z);
    checks.shot("u06_line_back");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn multiple_cursors_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let code = files.path().join("code.py");
    std::fs::write(&code, SOURCE).unwrap();
    let mut checks = start(data.path(), vec![code]);
    // Ctrl + click (Cmd on macOS) adds carets: at the ends of lines 3, 4 and 5.
    checks.click(500.0, 104.0);
    checks.key(Modifiers::NONE, Key::End);
    checks.click_with(Modifiers::COMMAND, PointerButton::Primary, 500.0, 121.0);
    checks.click_with(Modifiers::COMMAND, PointerButton::Primary, 500.0, 138.0);
    checks.shot("m01_carets_added");
    checks.type_text(" # x");
    checks.shot("m02_typed_at_every_caret");
    // Alt + click (Shift + Cmd on macOS) takes the one on line 4 away.
    let subtract = if cfg!(target_os = "macos") {
        Modifiers::COMMAND | Modifiers::SHIFT
    } else {
        Modifiers::ALT
    };
    checks.click_with(subtract, PointerButton::Primary, 500.0, 121.0);
    checks.shot("m03_caret_taken_away");
    checks.key(Modifiers::NONE, Key::Escape);
    // A column drag (Shift + Alt, Alt on macOS) over lines 7 to 9, then typing in it.
    let column = if cfg!(target_os = "macos") {
        Modifiers::ALT
    } else {
        Modifiers::ALT | Modifiers::SHIFT
    };
    checks.drag_with(
        column,
        PointerButton::Primary,
        (315.0, 172.0),
        (330.0, 206.0),
    );
    checks.shot("m04_column_selected");
    checks.type_text("Z");
    checks.shot("m05_typed_in_the_column");
    // Ctrl + double click adds a word.
    checks.key(Modifiers::NONE, Key::Escape);
    checks.click(320.0, 240.0);
    let pos = Pos2::new(340.0, 70.0);
    checks
        .harness
        .input_mut()
        .events
        .push(Event::PointerMoved(pos));
    checks.step();
    checks.harness.input_mut().modifiers = Modifiers::COMMAND;
    for _ in 0..2 {
        for pressed in [true, false] {
            checks
                .harness
                .input_mut()
                .events
                .push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::COMMAND,
                });
        }
        checks.step();
    }
    checks.harness.input_mut().modifiers = Modifiers::NONE;
    checks.shot("m06_word_added");
    // Down and Shift + Down move every caret (multiple cursors, phase 3).
    checks.key(Modifiers::NONE, Key::Escape);
    checks.click(330.0, 104.0);
    checks.click_with(Modifiers::COMMAND, PointerButton::Primary, 330.0, 138.0);
    checks.key(Modifiers::NONE, Key::ArrowDown);
    checks.shot("m07_carets_moved_down");
    checks.key(Modifiers::SHIFT, Key::ArrowDown);
    checks.shot("m08_selections_extended_down");
    checks.type_text("Y");
    checks.shot("m09_typed_after_moving");
    // Copy a column of two selections (lines 6 and 7) and paste it at two carets: a line each
    // (multiple cursors, phase 4). This goes through the system's clipboard.
    checks.key(Modifiers::NONE, Key::Escape);
    checks.drag_with(
        column,
        PointerButton::Primary,
        (314.0, 155.0),
        (350.0, 172.0),
    );
    checks.harness.input_mut().events.push(Event::Copy);
    checks.step();
    checks.shot("m10_column_copied");
    checks.click(500.0, 70.0);
    checks.click_with(Modifiers::COMMAND, PointerButton::Primary, 500.0, 87.0);
    checks
        .harness
        .input_mut()
        .events
        .push(Event::Paste(String::new()));
    checks.step();
    checks.shot("m11_pasted_a_line_at_each_caret");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn multiple_cursors_over_wrapped_lines_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    std::fs::write(
        data.path()
            .join("Packages/User/Preferences.sublime-settings"),
        r#"{ "word_wrap": true }"#,
    )
    .unwrap();
    // A line that wraps into several rows, then a short one.
    let words: Vec<String> = (0..60).map(|i| format!("word{i:02}")).collect();
    let wrapped = files.path().join("wrapped.txt");
    std::fs::write(&wrapped, format!("{}\nshort\nlast line\n", words.join(" "))).unwrap();
    let mut checks = start(data.path(), vec![wrapped]);
    // Two carets on the first row, then Down: each goes to the row below at its column (not to
    // the next line), and on down the rows of the wrapped line, then to the short line.
    checks.click(330.0, 70.0);
    checks.click_with(Modifiers::COMMAND, PointerButton::Primary, 420.0, 70.0);
    checks.shot("w01_two_carets_on_the_first_row");
    checks.key(Modifiers::NONE, Key::ArrowDown);
    checks.shot("w02_down_to_the_second_row");
    checks.key(Modifiers::NONE, Key::ArrowDown);
    checks.key(Modifiers::NONE, Key::ArrowDown);
    checks.shot("w03_down_two_more_rows");
    checks.key(Modifiers::NONE, Key::ArrowDown);
    checks.key(Modifiers::NONE, Key::ArrowDown);
    checks.shot("w03b_down_to_the_short_line");
    // A column drag over the first rows: a selection on each row, the columns of the drag.
    checks.key(Modifiers::NONE, Key::Escape);
    let column = if cfg!(target_os = "macos") {
        Modifiers::ALT
    } else {
        Modifiers::ALT | Modifiers::SHIFT
    };
    checks.drag_with(
        column,
        PointerButton::Primary,
        (340.0, 70.0),
        (380.0, 104.0),
    );
    checks.shot("w04_column_over_rows");
    // Past the end of the rows: up to each row's end.
    checks.key(Modifiers::NONE, Key::Escape);
    checks.drag_with(
        column,
        PointerButton::Primary,
        (340.0, 70.0),
        (1250.0, 104.0),
    );
    checks.shot("w05_column_past_the_rows_ends");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn quick_add_and_skip_next_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let code = files.path().join("skip.py");
    std::fs::write(&code, "x = x + x + x\n").unwrap();
    let mut checks = start(data.path(), vec![code]);
    // Ctrl+D (Cmd+D) twice: the first x, then the second one.
    checks.click(299.0, 70.0);
    checks.key(Modifiers::COMMAND, Key::D);
    checks.key(Modifiers::COMMAND, Key::D);
    checks.shot("k01_two_added");
    // Ctrl+K Ctrl+D: the last one (the second x) gives way to the third.
    checks.key(Modifiers::COMMAND, Key::K);
    checks.key(Modifiers::COMMAND, Key::D);
    checks.shot("k02_second_skipped_for_the_third");
    // Again: the third gives way to the fourth.
    checks.key(Modifiers::COMMAND, Key::K);
    checks.key(Modifiers::COMMAND, Key::D);
    checks.shot("k03_third_skipped_for_the_fourth");
    // Typing goes to the first and the fourth x.
    checks.type_text("Z");
    checks.shot("k04_typed_at_first_and_fourth");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn multi_selected_tabs_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let paths: Vec<PathBuf> = ["one.txt", "two.txt", "three.txt", "four.txt"]
        .iter()
        .map(|name| {
            let path = files.path().join(name);
            std::fs::write(&path, format!("This is {name}\nsecond line\n")).unwrap();
            path
        })
        .collect();
    let mut checks = start(data.path(), paths);
    checks.shot("t01_four_tabs");
    // Ctrl+J, Ctrl+Shift+Left (select_to_left): three.txt joins, side by side, with the focus.
    checks.key(Modifiers::COMMAND, Key::J);
    checks.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowLeft);
    checks.shot("t02_select_to_left");
    checks.type_text("typed in three ");
    checks.shot("t03_typed_in_the_focused_one");
    // A click in the other one's text gives it the focus; both stay selected.
    checks.click(1000.0, 300.0);
    checks.type_text("typed in four ");
    checks.shot("t04_clicked_the_other");
    // Ctrl + click on the first tab adds it (the side bar lists the open files at the left).
    checks.click_with(Modifiers::COMMAND, PointerButton::Primary, 267.0, 43.0);
    checks.shot("t05_ctrl_click_first_tab");
    // Ctrl+J, Ctrl+Up (unselect_others): the focused one alone.
    checks.key(Modifiers::COMMAND, Key::J);
    checks.key(Modifiers::COMMAND, Key::ArrowUp);
    checks.shot("t06_unselect_others");
    // Shift + click on the last tab: every tab from the focused one to it.
    checks.click_with(Modifiers::SHIFT, PointerButton::Primary, 555.0, 43.0);
    checks.shot("t07_shift_click_last_tab");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn indentation_and_line_endings_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    // Two spaces: guessed on load, the status bar's indentation says "Spaces: 2".
    let yaml = files.path().join("config.yaml");
    std::fs::write(&yaml, "name: app\n  port: 8080\n    debug: true\n").unwrap();
    // Tabs: the tab size stays the default (4), the status bar says "Tab Size: 4".
    let c = files.path().join("main.c");
    std::fs::write(&c, "int main() {\n\treturn 0;\n}\n").unwrap();
    // Classic Mac line endings: the status bar's line ending says "CR".
    let old = files.path().join("old.txt");
    std::fs::write(&old, "one\rtwo\rthree\r").unwrap();
    // Sublime hides the line endings and the encoding by default.
    std::fs::write(
        data.path()
            .join("Packages/User/Preferences.sublime-settings"),
        r#"{ "show_line_endings": true, "show_encoding": true }"#,
    )
    .unwrap();

    let mut checks = start(data.path(), vec![yaml, c, old]);
    // The first file (config.yaml) is active and was guessed as two spaces.
    checks.shot("i01_two_spaces_guessed");
    // main.c is indented with tabs: the tab size stays the default.
    checks.click(165.0, 85.0);
    checks.shot("i02_tabs_keep_the_tab_size");
    // old.txt uses classic Mac line endings.
    checks.click(165.0, 107.0);
    checks.shot("i03_cr_line_endings");

    // View > Indentation: "Indent Using Spaces" and "Tab Width: 2" are checked for config.yaml
    // (the menu bar's View is the fifth entry; the coordinates are approximate).
    checks.click(165.0, 63.0);
    checks.click(223.0, 11.0);
    checks.shot("i04_view_menu");
    // The Indentation submenu, and then the Line Endings submenu (Unix checked).
    checks.hover(300.0, 140.0);
    checks.shot("i05_indentation_submenu");
    checks.hover(300.0, 164.0);
    checks.shot("i06_line_endings_submenu");
    checks.key(Modifiers::NONE, Key::Escape);
    checks.key(Modifiers::NONE, Key::Escape);
    checks.shot("i07_status_bar_with_every_part");

    // A click on the status bar's line endings, indentation or encoding opens its menu, as in
    // Sublime (here config.yaml: Unix, two spaces, UTF-8; the coordinates are approximate).
    checks.click(1177.0, 848.0);
    checks.shot("i08_line_endings_menu");
    checks.key(Modifiers::NONE, Key::Escape);
    checks.click(1113.0, 848.0);
    checks.shot("i09_indentation_menu");
    checks.key(Modifiers::NONE, Key::Escape);
    checks.click(1225.0, 848.0);
    checks.shot("i10_encoding_menu");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn selection_description_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let text = files.path().join("tabs.txt");
    std::fs::write(&text, "\tab\tcd\nline two\nthree\n").unwrap();
    let mut checks = start(data.path(), vec![text]);
    // A caret after the tab and "a": virtual column 6 (the tab reaches column 5), Sublime's
    // "Line 1, Column 6".
    checks.click(500.0, 70.0);
    checks.key(Modifiers::COMMAND, Key::Home);
    checks.key(Modifiers::NONE, Key::ArrowRight);
    checks.key(Modifiers::NONE, Key::ArrowRight);
    checks.shot("s01_line_and_virtual_column");
    // One selection: only its size, "3 characters selected".
    for _ in 0..3 {
        checks.key(Modifiers::SHIFT, Key::ArrowRight);
    }
    checks.shot("s02_characters_selected");
    // Over two lines: "2 lines, 10 characters selected".
    checks.key(Modifiers::SHIFT, Key::ArrowDown);
    checks.shot("s03_lines_and_characters_selected");
    // Split into lines (Ctrl+Shift+L, Cmd+Shift+L): "2 selection regions".
    checks.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::L);
    checks.shot("s04_selection_regions");
}

/// The text Sublime 4215 was checked with (its screenshots: `docs/roadmap.md`, point 4 phase 2).
const DISPLAY_TEXT: &str = "def f(x):\n\tif x:\n\t\treturn 1  \n    else:\n\t\treturn 2\na\tb  c\n\
    nbsp:[\u{a0}] zwsp:[\u{200b}] bell:[\u{7}] ideo:[\u{3000}] esc:[\u{1b}] del:[\u{7f}]\n\n  \nend\n";

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn display_settings_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let code = files.path().join("ws.py");
    std::fs::write(&code, DISPLAY_TEXT).unwrap();
    let other = files.path().join("other.txt");
    std::fs::write(&other, "other file\n\tindented\n").unwrap();
    let mut checks = start(data.path(), vec![other, code]);
    // Sublime's defaults: the guides stippled, the caret's line highlighted in the gutter, white
    // space only under the selection, control characters and NBSP / ZWSP as <0x…> labels.
    checks.click(500.0, 104.0);
    checks.shot("d01_defaults");
    checks.key(Modifiers::SHIFT, Key::ArrowDown);
    checks.key(Modifiers::SHIFT, Key::ArrowDown);
    checks.shot("d02_white_space_under_the_selection");
    checks.key(Modifiers::NONE, Key::ArrowRight);

    // Two groups: the one without the focus is dimmed (`inactive_sheet_dimming`).
    let ctrl = if cfg!(target_os = "macos") {
        Modifiers::MAC_CMD | Modifiers::ALT
    } else {
        Modifiers::ALT | Modifiers::SHIFT
    };
    checks.key(ctrl, Key::Num2);
    checks.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Num2);
    checks.shot("d03_inactive_group_dimmed");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn display_settings_changed_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let code = files.path().join("ws.py");
    std::fs::write(&code, DISPLAY_TEXT).unwrap();
    std::fs::write(
        data.path()
            .join("Packages/User/Preferences.sublime-settings"),
        r#"{
            "draw_white_space": ["all"],
            "rulers": [[10, "solid", 2], 20, [30, "stippled"]],
            "indent_guide_options": ["draw_normal", "draw_active"],
            "relative_line_numbers": true,
            "control_character_style": "names",
            "draw_unicode_white_space": "all",
            "highlight_line": false,
        }"#,
    )
    .unwrap();
    let mut checks = start(data.path(), vec![code]);
    // The caret on `return 1`: the guides around it in the active color, numbers counted from it.
    checks.click(500.0, 104.0);
    checks.shot("d04_all_white_space_rulers_active_guides_relative_numbers_names");
}

/// What Sublime 4215 marked around the caret (`docs/roadmap.md` 4, phase 3; the probe's files).
const BRACKETS_TEXT: &str =
    "def f(a, b):\n    x = [1, (2 + 3), {\"k\": \"(v\"}]  # ) comment\n    return g(x)[0]\n";
const TAGS_TEXT: &str =
    "<div class=\"a\">\n  <p>hello <b>bold</b></p>\n  <br/>\n  <span>x</span>\n</div>\n";
const WORDS_TEXT: &str = "foo bar foo foobar Foo foo_bar\nbar foo (foo) x.foo\nfoo bar\n";

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn matching_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let paths: Vec<PathBuf> = [
        ("m.txt", WORDS_TEXT),
        ("t.html", TAGS_TEXT),
        ("br.py", BRACKETS_TEXT),
    ]
    .iter()
    .map(|(name, text)| {
        let path = files.path().join(name);
        std::fs::write(&path, text).unwrap();
        path
    })
    .collect();
    let mut checks = start(data.path(), paths);
    let to = |checks: &mut Checks, line: usize, column: usize| {
        checks.key(Modifiers::COMMAND, Key::Home);
        for _ in 0..line {
            checks.key(Modifiers::NONE, Key::ArrowDown);
        }
        for _ in 0..column {
            checks.key(Modifiers::NONE, Key::ArrowRight);
        }
    };
    let previous_view = |checks: &mut Checks| {
        if cfg!(target_os = "macos") {
            checks.key(Modifiers::MAC_CMD | Modifiers::ALT, Key::ArrowLeft);
        } else {
            checks.key(Modifiers::COMMAND, Key::PageUp);
        }
    };
    // Next to `(`: both parentheses underlined in `brackets_foreground` (Mariana's orange).
    to(&mut checks, 0, 6);
    checks.shot("m01_brackets_next_to_the_caret");
    // Inside them: in `bracket_contents_foreground` (Mariana's teal).
    to(&mut checks, 0, 8);
    checks.shot("m02_brackets_around_the_caret");
    // Before the `(` of a string: not a bracket, the braces around it instead.
    to(&mut checks, 1, 28);
    checks.shot("m03_bracket_in_a_string_skipped");
    // Tags: the caret in `div`, both names stippled in `tags_foreground`.
    previous_view(&mut checks);
    to(&mut checks, 0, 2);
    checks.shot("m04_tags_of_the_caret");
    // In `<br/>`: the element around it.
    to(&mut checks, 2, 4);
    checks.shot("m05_tags_around_an_empty_tag");
    // A selected word: its other whole-word occurrences outlined in `highlight`.
    previous_view(&mut checks);
    to(&mut checks, 0, 0);
    checks.key(Modifiers::COMMAND, Key::D);
    checks.shot("m06_selection_matches");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn caret_as_drawn() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let path = files.path().join("c.txt");
    std::fs::write(&path, "hello world\nabc\tdef\nW\n").unwrap();
    std::fs::write(
        data.path()
            .join("Packages/User/Preferences.sublime-settings"),
        r#"{ "caret_extra_width": 5, "caret_extra_top": 0, "caret_extra_bottom": 10 }"#,
    )
    .unwrap();
    let mut checks = start(data.path(), vec![path]);
    // On `abc`: 6 pixels wide (1 + 5), from the row's top to 10 pixels below it, over `def`.
    checks.key(Modifiers::NONE, Key::ArrowDown);
    checks.key(Modifiers::NONE, Key::ArrowRight);
    checks.shot("c01_caret_extra_width_and_bottom");
}

/// `block_caret` (`docs/roadmap.md` 4, phase 4b), with the scheme's colors when `colors` has some.
fn block_caret_checks(colors: Option<&str>) -> ([tempfile::TempDir; 2], Checks) {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let user = data.path().join("Packages/User");
    let path = files.path().join("b.txt");
    std::fs::write(&path, "hello world\nabc\tdef\nW\n").unwrap();
    std::fs::write(
        user.join("Preferences.sublime-settings"),
        r#"{ "block_caret": true, "caret_extra_top": 0, "caret_extra_bottom": 10 }"#,
    )
    .unwrap();
    if let Some(colors) = colors {
        std::fs::write(user.join("Monokai.sublime-color-scheme"), colors).unwrap();
    }
    let checks = start(data.path(), vec![path]);
    ([data, files], checks)
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn block_caret_as_drawn() {
    let (_dirs, mut checks) = block_caret_checks(None);
    // A box over `h` the row's height (`caret_extra_*` ignored), in `selection` with the caret's
    // color at half as its border, corners rounded.
    checks.shot("c02_block_caret");
    // Before the tab: as wide as the tab is drawn.
    checks.key(Modifiers::NONE, Key::ArrowDown);
    checks.key(Modifiers::NONE, Key::End);
    for _ in 0..4 {
        checks.key(Modifiers::NONE, Key::ArrowLeft);
    }
    checks.shot("c03_block_caret_before_a_tab");
    // At the line's end: one char wide.
    checks.key(Modifiers::NONE, Key::End);
    checks.shot("c04_block_caret_at_the_line_end");
    // A selection: no box, a line in the caret's color under the char next to the head.
    checks.key(Modifiers::SHIFT, Key::ArrowLeft);
    checks.key(Modifiers::SHIFT, Key::ArrowLeft);
    checks.shot("c05_block_caret_reversed_selection_under_e");
    checks.key(Modifiers::NONE, Key::Home);
    checks.key(Modifiers::SHIFT, Key::ArrowRight);
    checks.key(Modifiers::SHIFT, Key::ArrowRight);
    checks.shot("c06_block_caret_selection_under_b");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn block_caret_in_the_schemes_colors_as_drawn() {
    let (_dirs, mut checks) = block_caret_checks(Some(
        r##"{ "globals": { "block_caret": "#ff8000", "block_caret_border": "#00ff00",
             "block_caret_underline": "#ff00ff", "block_caret_corner_style": "square" } }"##,
    ));
    // An orange box with a green border, square.
    checks.shot("c07_block_caret_scheme_colors_square");
    // A magenta line under `e`.
    checks.key(Modifiers::SHIFT, Key::ArrowRight);
    checks.key(Modifiers::SHIFT, Key::ArrowRight);
    checks.shot("c08_block_caret_scheme_underline");
}

/// `hide_pointer_while_typing` (`docs/roadmap.md` 4, phase 4c). Pictures do not show the pointer:
/// the window's last pointer icon is checked instead.
#[test]
#[ignore = "draws the window with a GPU; run by hand"]
fn typing_hides_the_pointer() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    let path = files.path().join("p.txt");
    std::fs::write(&path, "hello\n").unwrap();
    let mut checks = start(data.path(), vec![path]);
    let icon = |checks: &Checks| checks.harness.output().platform_output.cursor_icon;
    checks.hover(500.0, 300.0);
    assert_eq!(icon(&checks), egui::CursorIcon::Text, "over the text");
    checks.type_text("x");
    let hidden = if cfg!(target_os = "macos") {
        egui::CursorIcon::Text
    } else {
        egui::CursorIcon::None
    };
    assert_eq!(icon(&checks), hidden, "typing hides it (not on macOS)");
    checks.key(Modifiers::NONE, Key::ArrowLeft);
    assert_eq!(icon(&checks), hidden, "until the pointer moves");
    checks.hover(510.0, 300.0);
    assert_eq!(icon(&checks), egui::CursorIcon::Text, "moving shows it");
    checks.key(Modifiers::NONE, Key::Backspace);
    assert_eq!(icon(&checks), hidden, "deleting is typing too");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand"]
fn the_pointer_stays_when_told_to() {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    std::fs::write(
        data.path()
            .join("Packages/User/Preferences.sublime-settings"),
        r#"{ "hide_pointer_while_typing": false }"#,
    )
    .unwrap();
    let path = files.path().join("p.txt");
    std::fs::write(&path, "hello\n").unwrap();
    let mut checks = start(data.path(), vec![path]);
    checks.hover(500.0, 300.0);
    checks.type_text("x");
    assert_eq!(
        checks.harness.output().platform_output.cursor_icon,
        egui::CursorIcon::Text
    );
}

/// `scroll_context_lines`, `scroll_speed` and `minimap_horizontal_scrolling` (`docs/roadmap.md` 4,
/// phase 5a).
fn scrolling_checks(preferences: &str, text: &str) -> ([tempfile::TempDir; 2], Checks) {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    std::fs::write(
        data.path()
            .join("Packages/User/Preferences.sublime-settings"),
        preferences,
    )
    .unwrap();
    let path = files.path().join("s.txt");
    std::fs::write(&path, text).unwrap();
    let checks = start(data.path(), vec![path]);
    ([data, files], checks)
}

/// [`scrolling_checks`] on a Markdown file: Monokai's bold and italic text.
fn font_checks(preferences: &str) -> ([tempfile::TempDir; 2], Checks) {
    let data = tempfile::tempdir().unwrap();
    let files = tempfile::tempdir().unwrap();
    write_profile(data.path());
    std::fs::write(
        data.path()
            .join("Packages/User/Preferences.sublime-settings"),
        preferences,
    )
    .unwrap();
    let path = files.path().join("fonts.md");
    std::fs::write(
        &path,
        "# A heading\n\nplain, **bold**, *italic* and ***both***\n0O 1lI {}[]() => != ->\n",
    )
    .unwrap();
    let checks = start(data.path(), vec![path]);
    ([data, files], checks)
}

/// A monospace family installed where the GUI script runs.
fn installed_monospace_family() -> &'static str {
    if cfg!(target_os = "windows") {
        "Consolas"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    }
}

fn numbered_lines(count: usize, width: usize) -> String {
    (1..=count)
        .map(|n| format!("line {n} {}\n", "-".repeat(width)))
        .collect()
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn scrolling_as_drawn() {
    let (_dirs, mut checks) =
        scrolling_checks(r#"{ "scroll_context_lines": 5 }"#, &numbered_lines(300, 0));
    // Arrow Down past the bottom: 5 lines stay in sight under the caret's.
    for _ in 0..60 {
        checks.key(Modifiers::NONE, Key::ArrowDown);
    }
    checks.shot("sc01_scroll_context_lines_5_below");
    // And back up past the top: 5 above it.
    for _ in 0..50 {
        checks.key(Modifiers::NONE, Key::ArrowUp);
    }
    checks.shot("sc02_scroll_context_lines_5_above");
    // A command's selection (Go to Line 250): line 250 in sight, with its context.
    checks.key(Modifiers::CTRL, Key::G);
    checks.type_text("250");
    checks.key(Modifiers::NONE, Key::Enter);
    checks.shot("sc03_scroll_context_lines_5_after_a_command");
}

/// A wheel step of `lines` lines over the text.
fn wheel(checks: &mut Checks, lines: f32) {
    checks.hover(500.0, 400.0);
    checks.harness.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::Vec2::new(0.0, -lines),
        modifiers: Modifiers::NONE,
    });
    checks.step();
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn the_wheel_as_drawn() {
    let text = numbered_lines(300, 0);
    // `scroll_speed: 0`: the whole step in the frame of the wheel (the same 7 lines as sc07,
    // with no smoothing after it).
    let (_dirs, mut checks) = scrolling_checks(r#"{ "scroll_speed": 0 }"#, &text);
    wheel(&mut checks, 3.0);
    checks.shot("sc05_scroll_speed_0");
    drop(checks);
    // `scroll_speed: 3`: three times as far as the default (compare with sc07).
    let (_dirs, mut checks) = scrolling_checks(r#"{ "scroll_speed": 3 }"#, &text);
    wheel(&mut checks, 3.0);
    checks.shot("sc06_scroll_speed_3");
    drop(checks);
    let (_dirs, mut checks) = scrolling_checks("{}", &text);
    wheel(&mut checks, 3.0);
    checks.shot("sc07_scroll_speed_1");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn minimap_horizontal_scrolling_as_drawn() {
    let text = numbered_lines(200, 600);
    let (_dirs, mut checks) =
        scrolling_checks(r#"{ "minimap_horizontal_scrolling": true }"#, &text);
    // The caret at the end of a long line: the text and the minimap scrolled to the right.
    checks.key(Modifiers::NONE, Key::End);
    checks.shot("sc08_minimap_horizontal_scrolling");
    drop(checks);
    let (_dirs, mut checks) = scrolling_checks("{}", &text);
    checks.key(Modifiers::NONE, Key::End);
    checks.shot("sc09_minimap_does_not_scroll_sideways");
}

/// Sublime 4215's probe for `line_padding_*` (`docs/roadmap.md` 4, phase 5b).
const PADDING_TEXT: &str =
    "def f(a):\n\treturn [a, (a + 1)]  # x\n\nhello world\nselected words here\n";

/// The caret in the brackets of the second line, then `selected` selected on the fifth.
fn padding_pictures(checks: &mut Checks, prefix: &str) {
    checks.key(Modifiers::NONE, Key::ArrowDown);
    for _ in 0.."\treturn [a, (a".len() {
        checks.key(Modifiers::NONE, Key::ArrowRight);
    }
    checks.shot(&format!("{prefix}_caret_in_brackets"));
    for _ in 0..3 {
        checks.key(Modifiers::NONE, Key::ArrowDown);
    }
    checks.key(Modifiers::NONE, Key::Home);
    for _ in 0.."selected".len() {
        checks.key(Modifiers::SHIFT, Key::ArrowRight);
    }
    checks.shot(&format!("{prefix}_selection"));
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn line_padding_as_drawn() {
    // As in Sublime 4215: rows 18 pixels taller, the glyphs 12 below each row's top. The line
    // highlight, the selection and `block_caret`'s box cover the padded row; the caret
    // (`caret_extra_*`), the brackets' underline, the gutter's numbers and the white space
    // marks keep to the glyphs; `block_caret`'s line under a selection is on the row's last
    // pixels.
    let settings = r#"{ "line_padding_top": 12, "line_padding_bottom": 6,
        "draw_white_space": ["all"], "caret_style": "solid" }"#;
    let (_dirs, mut checks) = scrolling_checks(settings, PADDING_TEXT);
    padding_pictures(&mut checks, "lp01");
    drop(checks);
    let block = r#"{ "line_padding_top": 12, "line_padding_bottom": 6,
        "draw_white_space": ["all"], "caret_style": "solid", "block_caret": true }"#;
    let (_dirs, mut checks) = scrolling_checks(block, PADDING_TEXT);
    padding_pictures(&mut checks, "lp02_block");
    drop(checks);
    // No padding: as before phase 5b.
    let (_dirs, mut checks) = scrolling_checks(r#"{ "draw_white_space": ["all"] }"#, PADDING_TEXT);
    padding_pictures(&mut checks, "lp03_no_padding");
}

/// Sublime 4215's probes for tabs, `wrap_width`, `wrap_width_style` and
/// `indent_subsequent_lines` (`docs/roadmap.md` 4, phase 5c).
const TABS_TEXT: &str = "abc\tdef\n\tx\nab\t\tz\na\t\n";
const INDENTED_TEXT: &str =
    "aaa bbb ccc ddd eee fff\nabcdefghijklmnopqrstuvwxyz\n    aaa bbb ccc ddd eee\n\taaa bbb ccc ddd eee\n          aaaa bbbb\n";

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn wrapping_and_tabs_as_drawn() {
    // Tabs to their stops: `def` at column 4 (8 with `tab_size` 8), `z` at 8, the tab at the end
    // of `a\t` up to column 4.
    let (_dirs, mut checks) = scrolling_checks(r#"{ "draw_white_space": ["all"] }"#, TABS_TEXT);
    checks.shot("wt01_tabs_to_their_stops");
    drop(checks);
    let (_dirs, mut checks) = scrolling_checks(
        r#"{ "draw_white_space": ["all"], "tab_size": 8 }"#,
        TABS_TEXT,
    );
    checks.shot("wt02_tab_size_8");
    drop(checks);
    // Rows of 12 columns, broken after the last space that fits; the next rows at the line's
    // indentation (with 10 spaces of it, 2 chars a row).
    let (_dirs, mut checks) = scrolling_checks(
        r#"{ "word_wrap": true, "wrap_width": 12, "draw_white_space": ["all"] }"#,
        INDENTED_TEXT,
    );
    // The caret on the third line's second row (Down from its first char goes by rows).
    for _ in 0..5 {
        checks.key(Modifiers::NONE, Key::ArrowDown);
    }
    checks.shot("wt03_wrap_width_12_indented");
    drop(checks);
    let (_dirs, mut checks) = scrolling_checks(
        r#"{ "word_wrap": true, "wrap_width": 12, "indent_subsequent_lines": false }"#,
        INDENTED_TEXT,
    );
    checks.shot("wt04_wrap_width_12_not_indented");
    drop(checks);
    // A `wrap_width` wider than the view: `constant` wraps there (the text scrolls sideways),
    // `min` at the view's width.
    let long = "word ".repeat(80) + "\n";
    let (_dirs, mut checks) =
        scrolling_checks(r#"{ "word_wrap": true, "wrap_width": 300 }"#, &long);
    checks.shot("wt05_wrap_width_constant");
    drop(checks);
    let (_dirs, mut checks) = scrolling_checks(
        r#"{ "word_wrap": true, "wrap_width": 300, "wrap_width_style": "min" }"#,
        &long,
    );
    checks.shot("wt06_wrap_width_min");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn fonts_as_drawn() {
    // The built-in font: bold text drawn regular, italic slanted.
    let (_dirs, mut checks) = font_checks("{}");
    checks.shot("ff01_the_built_in_font");
    drop(checks);
    // An installed family, with its own bold and italic faces.
    let face = installed_monospace_family();
    let (_dirs, mut checks) = font_checks(&format!(r#"{{ "font_face": "{face}" }}"#));
    checks.shot("ff02_font_face_with_its_bold_and_italic");
    drop(checks);
    let (_dirs, mut checks) = font_checks(&format!(
        r#"{{ "font_face": "{face}", "font_options": ["no_bold", "no_italic"] }}"#
    ));
    checks.shot("ff03_no_bold_no_italic");
    drop(checks);
    // A name no installed font has: the built-in font.
    let (_dirs, mut checks) = font_checks(r#"{ "font_face": "No Such Font 1234" }"#);
    checks.shot("ff04_an_unknown_font_face");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn margin_and_centering_as_drawn() {
    let text = "hello world\n\tline two is longer than the others by far\nthree\n";
    // `margin`: the text that far from the gutter (Sublime's default 4).
    let (_dirs, mut checks) = scrolling_checks(r#"{ "margin": 0 }"#, text);
    checks.shot("mc01_margin_0");
    drop(checks);
    let (_dirs, mut checks) = scrolling_checks(r#"{ "margin": 40, "rulers": [10] }"#, text);
    checks.shot("mc02_margin_40_with_a_ruler");
    drop(checks);
    // `draw_centered`: `wrap_width` columns wide with word wrap, the ruler at the text's column;
    // a click left of the text puts the caret at its row's start.
    let (_dirs, mut checks) = scrolling_checks(
        r#"{ "draw_centered": true, "word_wrap": true, "wrap_width": 40, "rulers": [40] }"#,
        text,
    );
    checks.click(330.0, 87.0);
    checks.shot("mc03_centered_at_wrap_width_clicked_left_of_line_2");
    drop(checks);
    // Without word wrap: as wide as the longest line.
    let (_dirs, mut checks) = scrolling_checks(r#"{ "draw_centered": true }"#, text);
    checks.shot("mc04_centered_as_wide_as_the_text");
}

#[test]
#[ignore = "draws the window with a GPU; run by hand and look at target/tmp/gui-checks"]
fn bidi_as_drawn() {
    // The text Sublime 4215 was checked on: the twelve bidi controls, a Hebrew word (drawn in the
    // text's order, never reordered) and other labels.
    let text = "a\u{202e}b\u{202c}c|\nx\u{2066}y\u{2069}z|\nl\u{200e}m\u{200f}n\u{61c}o|\n\
                \u{202a}1\u{202b}2\u{202d}3\u{2067}4\u{2068}5|\nabc \u{5d0}\u{5d1}\u{5d2} def|\n\
                \u{202e}abc def|\np\u{a0}q\u{200b}r\u{7}s|\n";
    // `draw_unicode_bidi` (default true): each a label, `<0x202e>`.
    let (_dirs, mut checks) = scrolling_checks("{}", text);
    checks.shot("bd01_bidi_controls_as_labels");
    drop(checks);
    let (_dirs, mut checks) = scrolling_checks(r#"{ "control_character_style": "names" }"#, text);
    checks.shot("bd02_bidi_controls_by_name");
    drop(checks);
    // Off: hidden and taking no room (`abc` after `<0x202e>` not reversed); the other labels stay.
    let (_dirs, mut checks) = scrolling_checks(r#"{ "draw_unicode_bidi": false }"#, text);
    checks.shot("bd03_bidi_controls_hidden");
}
