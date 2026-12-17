//! Tests for the installed font families `font_face` names (`use_cases::fonts`).

use test_support::World;
use use_cases::gateways::{FontFaces, FontFile};

fn file(byte: u8) -> FontFile {
    FontFile {
        bytes: vec![byte],
        index: 0,
    }
}

fn consolas() -> FontFaces {
    FontFaces {
        regular: file(1),
        bold: Some(file(2)),
        italic: None,
        bold_italic: None,
    }
}

#[test]
fn a_named_family_comes_from_the_system() {
    let world = World::new().with_font("Consolas", consolas());
    let mut editor = world.editor();
    assert_eq!(editor.font_faces(" consolas "), Some(consolas()));
    assert_eq!(world.fonts.asked.borrow().as_slice(), ["consolas"]);
}

#[test]
fn no_name_or_an_unknown_one_is_the_default_font() {
    let world = World::new().with_font("Consolas", consolas());
    let mut editor = world.editor();
    assert_eq!(editor.font_faces(""), None);
    assert_eq!(editor.font_faces("  "), None);
    assert!(world.fonts.asked.borrow().is_empty(), "nothing to look up");
    assert_eq!(editor.font_faces("No Such Font"), None);
}
