//! Use cases: the installed font families the `font_face` setting names.

use crate::editor::Editor;
use crate::gateways::FontFaces;

impl Editor {
    /// The faces of the font family `family` (`font_face`): None for an empty name (Sublime's
    /// default font) or one no installed font has, which the view draws in its default font as
    /// Sublime 4215 does.
    pub fn font_faces(&mut self, family: &str) -> Option<FontFaces> {
        let family = family.trim();
        if family.is_empty() {
            return None;
        }
        self.gateways.fonts.family(family)
    }
}
