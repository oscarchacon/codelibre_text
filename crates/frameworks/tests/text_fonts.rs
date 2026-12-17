//! Tests for the fonts a view's text is drawn in (`views::text_fonts`): `font_face`'s families
//! and their bold and italic faces, `font_options` `no_bold` / `no_italic`.

use codelibre_text::views::text_fonts::{add_family, TextFonts};
use egui::{FontDefinitions, FontFamily, FontId};
use interface_adapters::view_models::FontViewModel;
use use_cases::gateways::{FontFaces, FontFile};

fn file(byte: u8) -> FontFile {
    FontFile {
        bytes: vec![byte],
        index: u32::from(byte),
    }
}

/// egui's fonts with a family "Mono" of `faces`, and the families they then have.
fn registered(faces: &FontFaces) -> (FontDefinitions, Vec<FontFamily>) {
    let mut definitions = FontDefinitions::default();
    add_family(&mut definitions, "Mono", faces);
    let families = definitions.families.keys().cloned().collect();
    (definitions, families)
}

fn mono(no_bold: bool, no_italic: bool) -> FontViewModel {
    FontViewModel {
        face: "Mono".into(),
        no_bold,
        no_italic,
    }
}

fn named(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

#[test]
fn a_familys_faces_become_egui_families_that_fall_back_on_the_default_font() {
    let faces = FontFaces {
        regular: file(1),
        bold: Some(file(2)),
        italic: None,
        bold_italic: None,
    };
    let (definitions, families) = registered(&faces);
    assert!(families.contains(&named("font_face:Mono")));
    assert!(families.contains(&named("font_face:Mono:bold")));
    assert!(
        !families.contains(&named("font_face:Mono:italic")),
        "no such face"
    );
    let monospace = &definitions.families[&FontFamily::Monospace];
    let bold = &definitions.families[&named("font_face:Mono:bold")];
    assert_eq!(bold[..2], ["font_face:Mono:bold", "font_face:Mono"]);
    assert_eq!(bold[2..], monospace[..], "chars the family lacks");
    assert_eq!(definitions.font_data["font_face:Mono:bold"].index, 2);
}

#[test]
fn a_family_egui_does_not_have_yet_is_drawn_in_the_default_font() {
    let fonts = TextFonts::of(&mono(false, false), 14.0, &[]);
    assert_eq!(fonts.regular(), &FontId::monospace(14.0));
    let fonts = TextFonts::of(&FontViewModel::default(), 14.0, &[named("font_face:")]);
    assert_eq!(fonts.regular(), &FontId::monospace(14.0), "no font_face");
    // Without faces of its own, bold text is drawn regular and italic text slanted.
    assert_eq!(fonts.styled(true, false), (FontId::monospace(14.0), false));
    assert_eq!(fonts.styled(false, true), (FontId::monospace(14.0), true));
}

#[test]
fn bold_and_italic_text_take_the_familys_faces() {
    let all = FontFaces {
        regular: file(1),
        bold: Some(file(2)),
        italic: Some(file(3)),
        bold_italic: Some(file(4)),
    };
    let (_, families) = registered(&all);
    let font = |name: &str| FontId::new(14.0, named(name));
    let fonts = TextFonts::of(&mono(false, false), 14.0, &families);
    assert_eq!(fonts.regular(), &font("font_face:Mono"));
    assert_eq!(
        fonts.styled(true, false),
        (font("font_face:Mono:bold"), false)
    );
    assert_eq!(
        fonts.styled(false, true),
        (font("font_face:Mono:italic"), false)
    );
    assert_eq!(
        fonts.styled(true, true),
        (font("font_face:Mono:bold_italic"), false)
    );
    // `no_bold` / `no_italic`: drawn regular.
    let fonts = TextFonts::of(&mono(true, true), 14.0, &families);
    assert_eq!(fonts.styled(true, true), (font("font_face:Mono"), false));
    let fonts = TextFonts::of(&mono(false, true), 14.0, &families);
    assert_eq!(
        fonts.styled(true, true),
        (font("font_face:Mono:bold"), false)
    );

    // A family with a bold face only: bold italic text is bold, slanted.
    let bold_only = FontFaces {
        italic: None,
        bold_italic: None,
        ..all
    };
    let (_, families) = registered(&bold_only);
    let fonts = TextFonts::of(&mono(false, false), 14.0, &families);
    assert_eq!(
        fonts.styled(true, true),
        (font("font_face:Mono:bold"), true)
    );
    assert_eq!(fonts.styled(false, true), (font("font_face:Mono"), true));
}
