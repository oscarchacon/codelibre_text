//! Tests for the system's fonts gateway (`gateways::system_fonts`), on the fonts installed where
//! the tests run.

use codelibre_text::gateways::system_fonts::SystemFonts;
use use_cases::gateways::FontGateway;

/// A family installed here, and whether it has a bold face; None on a system without fonts.
fn an_installed_family() -> Option<(String, bool)> {
    let mut database = fontdb::Database::new();
    database.load_system_fonts();
    let family = database.faces().next()?.families.first()?.0.clone();
    let bold = database.faces().any(|face| {
        face.weight.0 >= 600
            && face.style == fontdb::Style::Normal
            && face.families.iter().any(|(name, _)| *name == family)
    });
    Some((family, bold))
}

#[test]
fn an_installed_family_is_found_by_its_name_in_any_case() {
    let Some((family, has_bold)) = an_installed_family() else {
        eprintln!("no fonts installed: skipped");
        return;
    };
    let mut fonts = SystemFonts::default();
    let faces = fonts
        .family(&family.to_uppercase())
        .unwrap_or_else(|| panic!("{family} not found"));
    assert!(!faces.regular.bytes.is_empty());
    assert_eq!(faces.bold.is_some(), has_bold, "{family}'s bold face");
    if let Some(bold) = &faces.bold {
        assert_ne!(
            (&bold.bytes, bold.index),
            (&faces.regular.bytes, faces.regular.index),
            "a face of its own"
        );
    }
}

#[test]
fn a_name_no_font_has_is_none() {
    let mut fonts = SystemFonts::default();
    assert_eq!(fonts.family("No Such Font Family 1234"), None);
}
