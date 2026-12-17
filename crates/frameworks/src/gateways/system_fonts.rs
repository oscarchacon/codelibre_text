//! Gateway: the system's installed fonts (`font_face`), found by family name with `fontdb`, which
//! reads the system's font folders (and fontconfig's on Linux) the first time a family is asked for.

use fontdb::{Database, FaceInfo, Stretch, Style};
use use_cases::gateways::{FontFaces, FontFile, FontGateway};

#[derive(Default)]
pub struct SystemFonts {
    database: Option<Database>,
}

impl SystemFonts {
    fn database(&mut self) -> &Database {
        self.database.get_or_insert_with(|| {
            let mut database = Database::new();
            database.load_system_fonts();
            database
        })
    }
}

impl FontGateway for SystemFonts {
    fn family(&mut self, family: &str) -> Option<FontFaces> {
        let database = self.database();
        let faces: Vec<&FaceInfo> = database
            .faces()
            .filter(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(family))
            })
            .collect();
        let file = |face: &FaceInfo| {
            database.with_face_data(face.id, |bytes, index| FontFile {
                bytes: bytes.to_vec(),
                index,
            })
        };
        let face = |bold: bool, italic: bool| pick(&faces, bold, italic).and_then(file);
        let Some(regular) = face(false, false).or_else(|| faces.first().and_then(|f| file(f)))
        else {
            tracing::warn!("font_face {family:?}: no installed font has that name");
            return None;
        };
        Some(FontFaces {
            regular,
            bold: face(true, false),
            italic: face(false, true),
            bold_italic: face(true, true),
        })
    }
}

/// The family's face that is bold (weight 600 or more) and italic (or oblique) as asked: the one
/// of normal width nearest to weight 400 (700 when bold).
fn pick<'a>(faces: &[&'a FaceInfo], bold: bool, italic: bool) -> Option<&'a FaceInfo> {
    let weight = if bold { 700 } else { 400 };
    faces
        .iter()
        .filter(|face| (face.weight.0 >= 600) == bold && (face.style != Style::Normal) == italic)
        .min_by_key(|face| {
            (
                face.stretch != Stretch::Normal,
                (i32::from(face.weight.0) - weight).abs(),
            )
        })
        .copied()
}
