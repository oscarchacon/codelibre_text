//! The fonts a view's text is drawn in: egui's own monospace font, or the installed family
//! `font_face` names, which `app.rs` registers as egui families of its own ([`add_family`]) with
//! its bold and italic faces for the color scheme's bold and italic text (`font_options`
//! `no_bold` / `no_italic` draw those regular).
//!
//! A family is registered between frames, so a view asks egui which families it has
//! ([`TextFonts::of`]) and draws in the default font until its own is there.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, FontId};
use interface_adapters::view_models::FontViewModel;
use use_cases::gateways::{FontFaces, FontFile};

/// A face of a family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

impl Face {
    fn suffix(self) -> &'static str {
        match self {
            Face::Regular => "",
            Face::Bold => ":bold",
            Face::Italic => ":italic",
            Face::BoldItalic => ":bold_italic",
        }
    }
}

/// The egui family of `font_face`'s `face`.
fn family(font_face: &str, face: Face) -> FontFamily {
    FontFamily::Name(format!("font_face:{}{}", font_face, face.suffix()).into())
}

/// Registers the faces of `font_face` as egui families: each one's chars come from its face, then
/// from the regular one, then from egui's monospace fonts (chars the family lacks). A face the
/// family does not have gets no family.
pub fn add_family(definitions: &mut FontDefinitions, font_face: &str, faces: &FontFaces) {
    let fallback = definitions
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let mut add = |face: Face, file: &FontFile| {
        let name = format!("font_face:{}{}", font_face, face.suffix());
        let mut data = FontData::from_owned(file.bytes.clone());
        data.index = file.index;
        definitions.font_data.insert(name.clone(), Arc::new(data));
        name
    };
    let regular = add(Face::Regular, &faces.regular);
    let mut list = vec![regular.clone()];
    list.extend(fallback.iter().cloned());
    definitions
        .families
        .insert(family(font_face, Face::Regular), list);
    for (face, file) in [
        (Face::Bold, &faces.bold),
        (Face::Italic, &faces.italic),
        (Face::BoldItalic, &faces.bold_italic),
    ] {
        let Some(file) = file else { continue };
        let name = add(face, file);
        let mut list = vec![name, regular.clone()];
        list.extend(fallback.iter().cloned());
        definitions.families.insert(family(font_face, face), list);
    }
}

/// The fonts of a view's text, at its size.
#[derive(Debug, Clone, PartialEq)]
pub struct TextFonts {
    regular: FontId,
    bold: Option<FontId>,
    italic: Option<FontId>,
    bold_italic: Option<FontId>,
    no_bold: bool,
    no_italic: bool,
}

impl TextFonts {
    /// Everything in `font` (bold text drawn regular, italic slanted by egui).
    pub fn plain(font: FontId) -> Self {
        Self {
            regular: font,
            bold: None,
            italic: None,
            bold_italic: None,
            no_bold: false,
            no_italic: false,
        }
    }

    /// The view's fonts at `size` (pixels): its `font_face`'s faces that are among the
    /// `registered` families, egui's monospace font for the rest.
    pub fn of(model: &FontViewModel, size: f32, registered: &[FontFamily]) -> Self {
        let font = |face: Face| {
            let family = family(&model.face, face);
            (!model.face.is_empty() && registered.contains(&family))
                .then(|| FontId::new(size, family))
        };
        Self {
            regular: font(Face::Regular).unwrap_or_else(|| FontId::monospace(size)),
            bold: font(Face::Bold),
            italic: font(Face::Italic),
            bold_italic: font(Face::BoldItalic),
            no_bold: model.no_bold,
            no_italic: model.no_italic,
        }
    }

    /// The font of text that is neither bold nor italic.
    pub fn regular(&self) -> &FontId {
        &self.regular
    }

    /// The font of text the color scheme makes `bold` and / or `italic`, and whether egui must
    /// slant it (italic text and no italic face): a face the family lacks falls back on the
    /// nearest one it has; the default font has neither, so its bold text is drawn regular.
    pub fn styled(&self, bold: bool, italic: bool) -> (FontId, bool) {
        let bold = bold && !self.no_bold;
        let italic = italic && !self.no_italic;
        let regular = || self.regular.clone();
        match (bold, italic) {
            (false, false) => (regular(), false),
            (true, false) => (self.bold.clone().unwrap_or_else(regular), false),
            (false, true) => match &self.italic {
                Some(font) => (font.clone(), false),
                None => (regular(), true),
            },
            (true, true) => match (&self.bold_italic, &self.bold, &self.italic) {
                (Some(font), _, _) => (font.clone(), false),
                (None, Some(font), _) => (font.clone(), true),
                (None, None, Some(font)) => (font.clone(), false),
                (None, None, None) => (regular(), true),
            },
        }
    }
}
