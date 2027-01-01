//! Danh sách họ font mà hệ thống chữ đang thấy, và chọn lại một họ theo tên trong danh sách đó.

use std::collections::HashMap;

use cosmic_text::fontdb;

use super::font::plainness;
use super::{FontId, FontStyle, FontWeight, TextSystem};

/// Experimental: a font family that text can use now, from [`TextSystem::font_families`].
///
/// `#[non_exhaustive]`: outside this crate, build one with [`FontFamilyInfo::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FontFamilyInfo {
    /// The name of the family. [`TextSystem::find_font`] with exactly this name chooses the family, in this run or in a
    /// later one as long as the font is there, so it can be saved as a setting.
    pub name: String,
    /// Whether the face that `find_font` chooses declares itself monospace, like [`TextSystem::is_monospace`]. This is what
    /// the font says, not a measurement: a font can leave it out, and an emoji or symbol font can declare it.
    pub monospace: bool,
    /// The faces of the family: the upright ones first, each group from light to bold, without duplicates. Only faces as
    /// wide as the one that `find_font` chooses are listed (no condensed ones beside a normal one).
    ///
    /// A variable font is listed with its default weight only, because reading its axis would mean opening every file. It
    /// can still be drawn in the other weights of its axis.
    pub faces: Vec<FontFace>,
}

impl FontFamilyInfo {
    /// A family with these values, for example for a test or a list that does not come from the engine.
    pub fn new(name: impl Into<String>, monospace: bool, faces: Vec<FontFace>) -> Self {
        Self {
            name: name.into(),
            monospace,
            faces,
        }
    }
}

/// Experimental: one face of a [`FontFamilyInfo`].
///
/// `#[non_exhaustive]`: outside this crate, build one with [`FontFace::new`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct FontFace {
    /// The weight of the face.
    pub weight: FontWeight,
    /// Upright, italic or oblique.
    pub style: FontStyle,
}

impl FontFace {
    /// A face with this weight and slant.
    pub const fn new(weight: FontWeight, style: FontStyle) -> Self {
        Self { weight, style }
    }
}

impl TextSystem {
    /// Experimental: the font families that text can use now, sorted by name without regard to case: those of the operating
    /// system (only with [`TextSystem::new`]) and those loaded with [`TextSystem::load_font`]. A family that both have is
    /// listed once.
    ///
    /// The list is made from what the system already knows about its fonts, so it opens no file, and a font that is
    /// installed later is not in it. Nothing is prepared for it in advance: an application that does not call this pays
    /// nothing. Each call makes a new list.
    ///
    /// A family with names in several languages is listed under its first name, which is the English one if there is one.
    /// Hidden families, whose name starts with a dot (the interface fonts of Apple), are left out.
    pub fn font_families(&self) -> Vec<FontFamilyInfo> {
        let mut families: HashMap<&str, Vec<&fontdb::FaceInfo>> = HashMap::new();
        for face in self.fonts.db().faces() {
            if let Some((name, _)) = face.families.first()
                && !name.starts_with('.')
            {
                families.entry(name).or_default().push(face);
            }
        }
        let mut list: Vec<_> = families
            .into_iter()
            .filter_map(|(name, faces)| {
                let chosen = self.best_face(faces.iter().copied(), name)?;
                let same_width = faces.iter().filter(|face| face.stretch == chosen.stretch);
                let mut faces: Vec<_> = same_width.map(|face| public_face(face)).collect();
                faces.sort_unstable_by_key(|face| (face.style as u8, face.weight));
                faces.dedup();
                Some(FontFamilyInfo::new(name, chosen.monospaced, faces))
            })
            .collect();
        list.sort_by_cached_key(|family| (family.name.to_lowercase(), family.name.clone()));
        list
    }

    /// Experimental: the font of the family `name`, exactly as [`TextSystem::font_families`] lists it (case sensitive), to
    /// use with [`FontFamily::Font`](super::FontFamily::Font) or [`TextSystem::set_generic`]. It picks the regular face of the
    /// family, or the closest one, among the fonts of the operating system and those loaded with
    /// [`TextSystem::load_font`]; [`TextSystem::system_font`] looks only at the former. If both have an equally close face,
    /// this returns the id of the loaded one, but when weight, slant and width are the same too, the text can be drawn with
    /// the other (see the limit in [`FontFamily`](super::FontFamily)). The name of a family in another language is found
    /// too.
    ///
    /// Calling again with the same name returns the same id, unless a font loaded in between is a better choice. Like `system_font`, it changes no text and no generic family,
    /// and a font that gets its id here counts towards [`MAX_FONTS`](super::MAX_FONTS), not towards the font byte budget.
    ///
    /// `None` if there is no such family, or if `MAX_FONTS` is reached and the face has no id yet.
    pub fn find_font(&mut self, name: &str) -> Option<FontId> {
        let faces = self.fonts.db().faces();
        let named = faces.filter(|face| face.families.iter().any(|(other, _)| other == name));
        let face = self.best_face(named, name)?.id;
        self.id_of_face(face, name)
    }

    /// Face mà tên `name` chọn trong `faces`: họ lấy `name` làm tên chính trước họ chỉ có nó làm tên phụ, rồi face thường
    /// nhất (như `system_font`), rồi font app trước font hệ điều hành. Face thường đứng trước nguồn: độ đậm mặc định là của face
    /// được chọn, nên chọn bản đậm của app thì không vẽ được bản thường của máy.
    fn best_face<'a>(
        &self,
        faces: impl Iterator<Item = &'a fontdb::FaceInfo>,
        name: &str,
    ) -> Option<&'a fontdb::FaceInfo> {
        faces.min_by_key(|face| {
            (
                face.families.first().is_none_or(|(main, _)| main != name),
                plainness(face),
                !self.app_faces.contains(&face.id),
            )
        })
    }
}

fn public_face(face: &fontdb::FaceInfo) -> FontFace {
    let style = match face.style {
        fontdb::Style::Normal => FontStyle::Normal,
        fontdb::Style::Italic => FontStyle::Italic,
        fontdb::Style::Oblique => FontStyle::Oblique,
    };
    FontFace::new(FontWeight::new(face.weight.0), style)
}

#[cfg(test)]
mod tests;
