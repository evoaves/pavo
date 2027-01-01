//! Nạp font, họ generic, cấu hình font và ngân sách byte font.

use std::collections::HashSet;
use std::sync::atomic::AtomicU64;

use cosmic_text::fontdb;
use cosmic_text::{Fallback, Family, FontSystem, PlatformFallback, SwashCache};

use super::fallback::{AppFallback, intern};
use super::{FontStyle, FontWeight, LOCALE, TextSystem};
use crate::error::Error;

/// Default budget (bytes) for the fonts the application loads with `load_font`: 256 MiB.
pub const DEFAULT_MAX_FONT_BYTES: u64 = 256 * 1024 * 1024;

/// The maximum number of fonts loaded into one [`TextSystem`]; beyond it, `load_font` returns `Error::Budget`.
pub const MAX_FONTS: usize = 1024;

/// Identifies a font loaded into one [`TextSystem`] (`Copy`, small). It carries the system that issued it:
/// an id from another system counts as "no such font" (see [`FontMode`]) and is never mistaken for the font
/// with the same index in this system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontId {
    pub(super) owner: u64,
    pub(super) index: u32,
}

/// Mã hệ thống chữ kế tiếp (không bao giờ tái sử dụng trong một tiến trình).
pub(super) static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

/// Font family: a generic family, or one specific font loaded with [`TextSystem::load_font`] or looked up by
/// name with [`TextSystem::system_font`].
///
/// Only a font with a [`FontId`] can be chosen by name (a fallback font can mix symbol glyphs into
/// normal text, for example Wingdings, so `TextStyle` does not take arbitrary names): to use a specific system
/// font, get its id with `system_font`, or load a font from memory with `load_font`.
///
/// `Font(id)` chooses the font by the identity of the face of `id` when weight, style or stretch tells that face
/// apart from the other faces of the same family. LIMIT: cosmic-text chooses a face by family and those
/// attributes, not by id; the engine cannot tell apart two faces with the same family and all three attributes,
/// and the font database decides which of the two lays out the text. [`TextSystem::validate`] and the fallback
/// glyph counter follow the face actually used for layout, so glyphs drawn with the other face are not
/// miscounted as fallback.
///
/// More families may be added, so a `match` outside the crate needs a `_` arm:
///
/// ```compile_fail,E0004
/// use pavo_engine::text::FontFamily;
///
/// fn is_generic(family: FontFamily) -> bool {
///     match family {
///         FontFamily::SansSerif | FontFamily::Serif | FontFamily::Monospace => true,
///         FontFamily::Font(_) => false,
///     }
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum FontFamily {
    /// Sans-serif (the default; the system one, or the font assigned with [`TextSystem::set_generic`]).
    #[default]
    SansSerif,
    /// Serif text.
    Serif,
    /// Monospace text.
    Monospace,
    /// A font that was loaded or given an id (see [`FontFamily`] for the limit on face choice).
    Font(FontId),
}

/// What to do when the requested font is missing or lacks glyphs (used by [`TextSystem::validate`]).
///
/// Contract ([`TextSystem::validate`]; `measure` and drawing have no error channel, so they always follow the
/// `Fallback` column):
///
/// | Case | `Fallback` | `Strict` |
/// |---|---|---|
/// | Every glyph is in the requested font | `Ok`, `missing = 0`, `fallback = 0` | `Ok`, as on the left |
/// | A glyph is only in a fallback font (the application's, then other loaded fonts, then the system) | `Ok`, `fallback += 1` | `Err(Font)` |
/// | A glyph is in no font | `Ok`, `missing += 1`, draws `.notdef` of the requested font | `Err(Font)` |
/// | Unknown `FontId` (from another system) | `Ok`: uses the sans-serif family | `Err(Font)` |
/// | A generic family is not assigned and there are no system fonts | `Ok`, reported as fallback or missing glyphs | `Err(Font)` |
/// | The system has no font at all (`deterministic()` with nothing loaded) | `Err(Font)` | `Err(Font)` |
/// | Invalid font size, and none of the errors above for a font that is not available | `Ok(GlyphReport::default())` | `Ok(GlyphReport::default())` |
///
/// The fonts are checked before the size: with an invalid size, a system with no font is still `Err(Font)` in both
/// modes, and a requested font that is not available is still `Err(Font)` in `Strict`.
///
/// On a system with no font, or with an invalid font size, `measure` returns size 0 and drawing draws nothing; neither
/// panics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontMode {
    /// Uses the fallback chain (the requested font, then the application's list, then the system if present) and
    /// COUNTS every glyph that does not come from the requested font or is missing. A glyph that no font has is drawn
    /// with `.notdef` of the requested font (the box or placeholder of the font), not replaced by U+FFFD.
    #[default]
    Fallback,
    /// No fallback is accepted: a missing glyph, or one taken from another font, is an error where there is an error
    /// channel.
    Strict,
}

/// Experimental: how strongly the edges of glyphs are drawn. Set with [`FontConfig::with_contrast`].
///
/// The engine blends in linear light. There a half-covered pixel of black text on white is much lighter than half grey,
/// so small dark text looks thin; light text on a dark background does not have this problem. Colour glyphs (emoji) and
/// the layout of the text are the same with every value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TextContrast {
    /// Dark text gets more coverage at its edges, so that it looks about as dark as text drawn by DirectWrite in greyscale.
    /// The darker the text colour, the more. Text of about medium brightness and lighter is drawn as with
    /// [`TextContrast::Linear`].
    #[default]
    Enhanced,
    /// The coverage of the glyph is used as it is, for every text colour.
    Linear,
}

/// Font configuration. Order of priority: the requested font, then `fallback` in order, then the system fonts
/// (only when the system was created with [`TextSystem::new`]), then the placeholder (`.notdef`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct FontConfig {
    /// Fallback fonts of the application, in order of priority.
    pub fallback: Vec<FontId>,
    /// What to do when a font or glyph is missing.
    pub mode: FontMode,
    /// Experimental: contrast of the glyph edges.
    pub contrast: TextContrast,
}

impl FontConfig {
    /// Sets the fallback list.
    #[must_use]
    pub fn with_fallback(mut self, fallback: Vec<FontId>) -> Self {
        self.fallback = fallback;
        self
    }

    /// Sets the mode.
    #[must_use]
    pub fn with_mode(mut self, mode: FontMode) -> Self {
        self.mode = mode;
        self
    }

    /// Experimental: sets the contrast of the glyph edges.
    #[must_use]
    pub fn with_contrast(mut self, contrast: TextContrast) -> Self {
        self.contrast = contrast;
        self
    }
}

/// Họ generic mặc định trên Windows (QĐ-5, ADR 0016): mỗi generic lấy họ đầu tiên có thật.
pub(super) const WINDOWS_DEFAULT_GENERICS: &[(FontFamily, &[&str])] = &[
    (FontFamily::SansSerif, &["Segoe UI"]),
    (FontFamily::Serif, &["Times New Roman"]),
    (FontFamily::Monospace, &["Cascadia Mono", "Consolas"]),
];

/// Họ generic mặc định trên Android: mỗi generic lấy họ đầu tiên có thật. Hãng máy đổi
/// được bộ font, nên thiếu hết ứng viên thì [`fallback_face`] chọn.
pub(super) const ANDROID_DEFAULT_GENERICS: &[(FontFamily, &[&str])] = &[
    (
        FontFamily::SansSerif,
        &["Roboto", "Roboto Flex", "Noto Sans", "Droid Sans"],
    ),
    (FontFamily::Serif, &["Noto Serif", "Droid Serif"]),
    (
        FontFamily::Monospace,
        &["Droid Sans Mono", "Roboto Mono", "Noto Sans Mono"],
    ),
];

/// Họ generic mặc định trên iOS: mỗi generic lấy họ đầu tiên có thật. Không nêu San Francisco: tên
/// họ của phông này ẩn (bắt đầu bằng dấu chấm), Apple không cho gọi theo tên. CHƯA CHẠY trên máy
/// iOS: tên họ lấy theo hiểu biết về bộ phông iOS, chưa đọc từ máy thật.
pub(super) const IOS_DEFAULT_GENERICS: &[(FontFamily, &[&str])] = &[
    (
        FontFamily::SansSerif,
        &["Helvetica Neue", "Helvetica", "Arial"],
    ),
    (FontFamily::Serif, &["Times New Roman", "Georgia"]),
    (FontFamily::Monospace, &["Menlo", "Courier New", "Courier"]),
];

/// Face hợp lý nhất cho `generic` khi không có họ ứng viên nào: `Monospace` chỉ nhận face đơn cách,
/// `Serif` chỉ nhận họ có "Serif" trong tên, `SansSerif` ưu tiên họ có "Sans" trong tên; rồi tới kiểu
/// thường, độ giãn thường, weight gần 400 và tên họ (kết quả không theo thứ tự đọc thư mục). Bỏ qua họ ẩn (tên bắt đầu
/// bằng dấu chấm, kiểu của Apple: San Francisco, LastResort).
/// `covers(face, chữ)` cho biết face có đủ glyph không; chỉ được gọi tới face đầu tiên đạt.
pub(super) fn fallback_face<'a>(
    faces: impl Iterator<Item = &'a fontdb::FaceInfo>,
    generic: FontFamily,
    covers: impl Fn(&fontdb::FaceInfo, &str) -> bool,
) -> Option<&'a fontdb::FaceInfo> {
    let mono = generic == FontFamily::Monospace;
    let named = |face: &fontdb::FaceInfo, part: &str| {
        let name = face.families.first();
        name.is_some_and(|(name, _)| name.contains(part))
    };
    let mut faces: Vec<_> = faces
        .filter(|face| face.monospaced == mono)
        .filter(|face| !face.families.iter().any(|(name, _)| name.starts_with('.')))
        .filter(|face| generic != FontFamily::Serif || named(face, "Serif"))
        .collect();
    faces.sort_by_cached_key(|face| {
        (
            generic == FontFamily::SansSerif && !named(face, "Sans"),
            face.style != fontdb::Style::Normal,
            face.stretch != fontdb::Stretch::Normal,
            face.weight.0.abs_diff(400),
            face.families.first().map(|(name, _)| name.clone()),
        )
    });
    // Font đơn cách thiếu dấu tiếng Việt vẫn hơn font không đơn cách: glyph thiếu lấy từ dự phòng.
    let text = if mono { "Aa0" } else { "Aa0ế" };
    faces.into_iter().find(|face| covers(face, text))
}

/// Thuộc tính truyền cho cosmic-text để nó chọn đúng một face có thật của một họ.
#[derive(Debug, Clone, Copy)]
pub(super) struct FaceAttrs {
    pub(super) weight: fontdb::Weight,
    pub(super) style: fontdb::Style,
    pub(super) stretch: fontdb::Stretch,
    /// Face được chọn; `None` nếu họ không có face nào.
    pub(super) face: Option<fontdb::ID>,
}

impl FaceAttrs {
    /// Thuộc tính của chính `info` (thường, thẳng nếu không có), với `face` là face được chọn.
    pub(super) fn of(info: Option<&fontdb::FaceInfo>, face: Option<fontdb::ID>) -> Self {
        let default = fontdb::Query::default();
        Self {
            weight: info.map_or(default.weight, |f| f.weight),
            style: info.map_or(default.style, |f| f.style),
            stretch: info.map_or(default.stretch, |f| f.stretch),
            face,
        }
    }
}

pub(super) struct LoadedFont {
    pub(super) id: fontdb::ID,
    /// Tên họ dùng để dàn chữ và đặt họ generic (tên đầu tiên được ghi nhận).
    pub(super) family: String,
    /// Các tên họ khác của cùng face mà `system_font` đã tra thành công; `font_by_name` cũng khớp.
    pub(super) aliases: Vec<String>,
}

/// Khoá để lấy face thường nhất của một họ (nhỏ nhất thắng): thẳng, độ giãn thường, weight gần 400.
pub(super) fn plainness(face: &fontdb::FaceInfo) -> (bool, bool, u16) {
    (
        face.style != fontdb::Style::Normal,
        face.stretch != fontdb::Stretch::Normal,
        face.weight.0.abs_diff(400),
    )
}

/// Face `id` có glyph cho mọi ký tự của `text`.
fn has_glyphs(db: &fontdb::Database, id: fontdb::ID, text: &str) -> bool {
    db.with_face_data(id, |data, index| {
        swash::FontRef::from_index(data, index as usize).is_some_and(|font| {
            let charmap = font.charmap();
            text.chars().all(|c| charmap.map(c) != 0)
        })
    })
    .unwrap_or(false)
}

/// Ước lượng tổng byte font của `db`: kích thước tệp (mỗi đường dẫn một lần) hoặc dữ liệu nhị phân.
pub(super) fn system_font_bytes(db: &fontdb::Database) -> u64 {
    let mut paths = HashSet::new();
    let mut total = 0u64;
    for face in db.faces() {
        match &face.source {
            fontdb::Source::Binary(data) => total += data.as_ref().as_ref().len() as u64,
            fontdb::Source::File(path) => {
                if paths.insert(path.clone()) {
                    total += std::fs::metadata(path).map_or(0, |m| m.len());
                }
            }
            fontdb::Source::SharedFile(path, data) => {
                if paths.insert(path.clone()) {
                    total += data.as_ref().as_ref().len() as u64;
                }
            }
        }
    }
    total
}

impl TextSystem {
    /// Loads a font from memory (TTF/OTF/TTC); for a TTC only the first face gets a [`FontId`].
    ///
    /// The first font of a system WITHOUT system fonts ([`TextSystem::deterministic`],
    /// [`TextSystem::with_font_data`]) becomes the default sans, serif and mono font; reassign them with
    /// [`TextSystem::set_generic`]. On a system with system fonts ([`TextSystem::new`]), loading a font
    /// does NOT change any generic family: to use the new font as sans, serif or mono, call `set_generic`.
    ///
    /// Errors, in which case the system does not change:
    ///
    /// - `Error::Budget`: [`MAX_FONTS`] fonts already have an id, or the data would exceed the font byte budget
    ///   ([`TextSystem::font_byte_budget`]). This is checked first, before the data is read;
    /// - `Error::Font`: the data contains no usable face (a junk font).
    pub fn load_font(&mut self, font_data: Vec<u8>) -> Result<FontId, Error> {
        if self.loaded.len() >= MAX_FONTS {
            return Err(Error::Budget(format!("more than {MAX_FONTS} loaded fonts")));
        }
        let size = font_data.len() as u64;
        if self.font_bytes.saturating_add(size) > self.max_font_bytes {
            return Err(Error::Budget(format!(
                "loading {size} bytes of font data would exceed the font budget \
                 ({} of {} bytes used)",
                self.font_bytes, self.max_font_bytes
            )));
        }
        let before: HashSet<fontdb::ID> = self.fonts.db().faces().map(|f| f.id).collect();
        self.fonts.db_mut().load_font_data(font_data);
        // Mọi face vừa thêm (kể cả các face sau của TTC) là của app, không phải của hệ điều hành:
        // `system_font` phải bỏ qua chúng dù trùng tên họ.
        let added: Vec<&fontdb::FaceInfo> = self
            .fonts
            .db()
            .faces()
            .filter(|face| !before.contains(&face.id))
            .collect();
        let new = added.first().and_then(|face| {
            face.families
                .first()
                .map(|(name, _)| (face.id, name.clone()))
        });
        let added_ids: Vec<fontdb::ID> = added.iter().map(|face| face.id).collect();
        let Some((id, family)) = new else {
            return Err(Error::Font("font data contains no usable face".into()));
        };
        self.app_faces.extend(added_ids);
        self.font_bytes += size;
        let font_id = self.mint(self.loaded.len());
        self.loaded.push(LoadedFont {
            id,
            family,
            aliases: Vec::new(),
        });
        if !self.has_system_fonts && self.loaded.len() == 1 {
            for generic in [
                FontFamily::SansSerif,
                FontFamily::Serif,
                FontFamily::Monospace,
            ] {
                self.assign_generic(generic, font_id);
            }
        }
        // Bộ font đổi: bố cục cũ có thể sai (face mới có thể được chọn làm dự phòng hay thắng tên).
        self.bump_generation();
        Ok(font_id)
    }

    /// Finds, among the fonts of the operating system, a face whose family name is `family_name` (exact match, case
    /// sensitive, for example `"Consolas"`) and gives it a [`FontId`], to use with [`FontFamily::Font`] or
    /// [`TextSystem::set_generic`]. It picks the regular face (weight 400, normal style) of that family.
    ///
    /// Only fonts of the operating system are considered: fonts the application loaded with
    /// [`TextSystem::load_font`] are ignored even if they have the same family name (a family that only the
    /// application's fonts have gives `None`).
    ///
    /// These fonts are owned by the operating system, so they do not count towards the font byte budget (see
    /// [`TextSystem::set_font_byte_budget`]); they still count towards [`MAX_FONTS`]. Calling again with the same name
    /// returns the same `FontId`. This method NEVER changes a generic family: to use the font as `Monospace`, also
    /// call `set_generic(FontFamily::Monospace, id)`.
    ///
    /// `None` if no font has that name, if `MAX_FONTS` is reached and the face has no id yet, or if the system
    /// has no system fonts (created with [`TextSystem::deterministic`] or [`TextSystem::with_font_data`]).
    /// When `MAX_FONTS` is reached, a face that already has an id is still found, even through another family name of
    /// that face.
    pub fn system_font(&mut self, family_name: &str) -> Option<FontId> {
        if !self.has_system_fonts {
            return None;
        }
        let face = self.system_face(family_name)?;
        self.id_of_face(face, family_name)
    }

    /// `FontId` của `face`, cấp mới nếu chưa có; `None` nếu phải cấp mới mà đã đủ [`MAX_FONTS`]. `family_name` là một
    /// tên họ của face đó.
    pub(super) fn id_of_face(&mut self, face: fontdb::ID, family_name: &str) -> Option<FontId> {
        if let Some(index) = self.loaded.iter().position(|f| f.id == face) {
            // Một face có thể mang nhiều tên họ: nhớ cả tên vừa tra để `font_by_name` khớp.
            let font = &mut self.loaded[index];
            if font.family != family_name && !font.aliases.iter().any(|a| a == family_name) {
                font.aliases.push(family_name.to_owned());
            }
            return Some(self.mint(index));
        }
        if self.loaded.len() >= MAX_FONTS {
            return None;
        }
        self.loaded.push(LoadedFont {
            id: face,
            family: family_name.to_owned(),
            aliases: Vec::new(),
        });
        Some(self.mint(self.loaded.len() - 1))
    }

    /// Face HỆ ĐIỀU HÀNH thường nhất (weight 400, kiểu và độ giãn thường; gần nhất nếu họ không có
    /// face đó) của họ `family_name`. Không dùng `fontdb::Database::query`: nó lọc theo tên họ trên
    /// mọi face, kể cả font app nạp bằng `load_font` cùng tên, nên có thể trả nhầm font của app.
    fn system_face(&self, family_name: &str) -> Option<fontdb::ID> {
        self.fonts
            .db()
            .faces()
            .filter(|face| !self.app_faces.contains(&face.id))
            .filter(|face| face.families.iter().any(|(name, _)| name == family_name))
            .min_by_key(|face| plainness(face))
            .map(|face| face.id)
    }

    /// Đặt họ generic mặc định theo bảng `defaults` (generic, danh sách họ ứng viên theo thứ tự ưu
    /// tiên): mỗi generic lấy họ hệ điều hành đầu tiên có trong cơ sở font, không có ứng viên nào thì
    /// để nguyên mặc định của cosmic-text. Chỉ dùng ở [`TextSystem::new`] (QĐ-5 của ADR 0016).
    pub(super) fn apply_default_generics(&mut self, defaults: &[(FontFamily, &[&str])]) {
        for (generic, candidates) in defaults {
            if let Some(id) = candidates.iter().find_map(|name| self.system_font(name)) {
                self.assign_generic(*generic, id);
            }
        }
    }

    /// Đặt họ generic trên Android và iOS theo bảng `defaults` ([`ANDROID_DEFAULT_GENERICS`],
    /// [`IOS_DEFAULT_GENERICS`]); thiếu hết ứng viên thì theo [`fallback_face`], rồi tới font đã
    /// chọn cho `SansSerif`. Không tìm được gì thì để nguyên mặc định của cosmic-text, không lỗi.
    pub(super) fn apply_generics_with_fallback(&mut self, defaults: &[(FontFamily, &[&str])]) {
        self.apply_default_generics(defaults);
        let generics = [
            FontFamily::SansSerif,
            FontFamily::Serif,
            FontFamily::Monospace,
        ];
        for (slot, generic) in generics.into_iter().enumerate() {
            if self.generics[slot].is_some() {
                continue;
            }
            let db = self.fonts.db();
            let name = fallback_face(db.faces(), generic, |face, text| {
                has_glyphs(db, face.id, text)
            })
            .and_then(|face| face.families.first())
            .map(|(name, _)| name.clone());
            let font = name.and_then(|name| self.system_font(&name));
            if let Some(font) = font.or(self.generics[0]) {
                self.assign_generic(generic, font);
            }
        }
    }

    /// `Some(true)` if the face of `id` declares itself monospace (the `post` table of the font); `Some(false)`
    /// if it does not; `None` if `id` is unknown (from another system). A broken font can declare it wrongly: this is
    /// information supplied by the font, not a check of glyph widths.
    pub fn is_monospace(&self, id: FontId) -> Option<bool> {
        let face = self.font(id)?.id;
        self.fonts.db().face(face).map(|info| info.monospaced)
    }

    /// The `FontId` of a loaded font (or one obtained with [`TextSystem::system_font`]) whose family name is `name`
    /// (exact match; for a system font, every family name already looked up successfully with `system_font` matches).
    /// It does not search the system fonts that have no id yet: use `system_font`.
    ///
    /// When both sources have the name, the font the APPLICATION loaded with [`TextSystem::load_font`] wins, whether
    /// it was loaded before or after the system font was obtained; `system_font(name)` still returns the separate
    /// system id. Within one source, the font that got its id first wins.
    pub fn font_by_name(&self, name: &str) -> Option<FontId> {
        let find = |from_app: bool| {
            self.loaded.iter().position(|f| {
                (f.family == name || f.aliases.iter().any(|a| a == name))
                    && self.app_faces.contains(&f.id) == from_app
            })
        };
        find(true).or_else(|| find(false)).map(|i| self.mint(i))
    }

    /// `FontId` của font thứ `index` của hệ thống này (`index < MAX_FONTS` nên vừa `u32`).
    pub(super) fn mint(&self, index: usize) -> FontId {
        FontId {
            owner: self.owner,
            index: index as u32,
        }
    }

    /// Font đã nạp ứng với `id`; `None` nếu id do hệ thống khác cấp hoặc không còn.
    pub(super) fn font(&self, id: FontId) -> Option<&LoadedFont> {
        if id.owner != self.owner {
            return None;
        }
        self.loaded.get(id.index as usize)
    }

    /// Assigns a generic family (`SansSerif`, `Serif`, `Monospace`) to a loaded font. It is an error if `family` is not
    /// generic or `font` is unknown.
    ///
    /// Text is laid out with exactly the face of `font` when weight, style or stretch tells that face apart from the
    /// other faces of the same family (for example an application font of the same family as a system font, but
    /// bolder). The engine cannot tell apart two faces with the same family and all three of those attributes
    /// (cosmic-text chooses a face by family and attributes, not by id): the font database decides which of the two
    /// is used. This limit also applies to [`FontFamily::Font`].
    pub fn set_generic(&mut self, family: FontFamily, font: FontId) -> Result<(), Error> {
        if self.font(font).is_none() {
            return Err(Error::Font("unknown font id".into()));
        }
        if matches!(family, FontFamily::Font(_)) {
            return Err(Error::Font("only generic families can be assigned".into()));
        }
        self.assign_generic(family, font);
        Ok(())
    }

    pub(super) fn assign_generic(&mut self, family: FontFamily, font: FontId) {
        let Some(name) = self.font(font).map(|f| f.family.clone()) else {
            return;
        };
        let slot = match family {
            FontFamily::SansSerif => {
                self.fonts.db_mut().set_sans_serif_family(name);
                0
            }
            FontFamily::Serif => {
                self.fonts.db_mut().set_serif_family(name);
                1
            }
            FontFamily::Monospace => {
                self.fonts.db_mut().set_monospace_family(name);
                2
            }
            FontFamily::Font(_) => return,
        };
        self.generics[slot] = Some(font);
        self.bump_generation();
    }

    /// Sets the font configuration (fallback list and mode). It is an error if there is an unknown `FontId` (the old
    /// configuration is kept). It rebuilds the internal layout engine, so the layout and glyph caches are cleared.
    pub fn set_font_config(&mut self, config: FontConfig) -> Result<(), Error> {
        let mut common = Vec::new();
        for id in &config.fallback {
            let font = self
                .font(*id)
                .ok_or_else(|| Error::Font("unknown font id in fallback list".into()))?;
            common.push(intern(&font.family)?);
        }
        // Danh sách của hệ điều hành đứng sau danh sách của app.
        common.extend_from_slice(PlatformFallback.common_fallback());
        let placeholder = FontSystem::new_with_locale_and_db_and_fallback(
            LOCALE.into(),
            fontdb::Database::new(),
            AppFallback {
                common: Vec::new(),
                platform: PlatformFallback,
            },
        );
        let (locale, db) = std::mem::replace(&mut self.fonts, placeholder).into_locale_and_db();
        self.fonts = FontSystem::new_with_locale_and_db_and_fallback(
            locale,
            db,
            AppFallback {
                common,
                platform: PlatformFallback,
            },
        );
        self.swash = SwashCache::new();
        self.config = config;
        self.bump_generation();
        Ok(())
    }

    /// The current font configuration.
    pub fn font_config(&self) -> &FontConfig {
        &self.config
    }

    /// Sets the byte budget for fonts loaded with `load_font` (default [`DEFAULT_MAX_FONT_BYTES`]).
    /// `Error::Budget` if the fonts already loaded exceed the new limit (the budget is kept).
    pub fn set_font_byte_budget(&mut self, max_bytes: u64) -> Result<(), Error> {
        if self.font_bytes > max_bytes {
            return Err(Error::Budget(format!(
                "{} bytes of fonts already loaded exceed the new budget of {max_bytes}",
                self.font_bytes
            )));
        }
        self.max_font_bytes = max_bytes;
        Ok(())
    }

    /// The current font byte budget.
    pub fn font_byte_budget(&self) -> u64 {
        self.max_font_bytes
    }

    /// Face mà `family` ghim: font cụ thể, hoặc font đã gán cho họ generic bằng `set_generic`
    /// (`None` nếu generic chưa gán). Dùng để dàn chữ và báo cáo theo đúng face đó, không chỉ theo
    /// tên họ.
    pub(super) fn pinned_face(&self, family: FontFamily) -> Option<&fontdb::FaceInfo> {
        let id = match family {
            FontFamily::Font(id) => Some(id),
            FontFamily::SansSerif => self.generics[0],
            FontFamily::Serif => self.generics[1],
            FontFamily::Monospace => self.generics[2],
        }?;
        self.fonts.db().face(self.font(id)?.id)
    }

    /// Họ của cosmic-text ứng với `family`. Id lạ: sans-serif (chế độ `Strict` báo lỗi ở `validate`).
    pub(super) fn family_of(&self, family: FontFamily) -> Family<'_> {
        match family {
            FontFamily::SansSerif => Family::SansSerif,
            FontFamily::Serif => Family::Serif,
            FontFamily::Monospace => Family::Monospace,
            FontFamily::Font(id) => self
                .font(id)
                .map_or(Family::SansSerif, |f| Family::Name(&f.family)),
        }
    }

    /// Thuộc tính để dàn chữ của `family` theo độ đậm và kiểu nghiêng đã xin. Cả hai mặc định thì là
    /// thuộc tính của face đã gán/đã xin (không có thì thường, thẳng), không tìm face gần nhất.
    pub(super) fn requested_face(
        &self,
        family: FontFamily,
        weight: FontWeight,
        style: FontStyle,
    ) -> FaceAttrs {
        // Ghim đúng face đã gán/đã xin: cosmic-text chọn face theo họ và weight/kiểu/độ giãn nên
        // truyền thuộc tính của chính face đó để hai face cùng họ không bị lẫn.
        let own = FaceAttrs::of(self.pinned_face(family), self.primary_font(family));
        self.nearest_face(self.family_of(family), own, weight, style)
    }

    /// Face của họ `family` gần nhất với độ đậm và kiểu nghiêng đã xin; giá trị mặc định lấy theo `own`.
    ///
    /// Phải tự tìm face có thật: khi không face nào có đúng độ đậm được truyền vào, cosmic-text bỏ qua
    /// cả họ và lấy một họ khác có độ đậm đó.
    pub(super) fn nearest_face(
        &self,
        family: Family<'_>,
        own: FaceAttrs,
        weight: FontWeight,
        style: FontStyle,
    ) -> FaceAttrs {
        if weight == FontWeight::NORMAL && style == FontStyle::Normal {
            return own;
        }
        let mut wanted = own;
        if weight != FontWeight::NORMAL {
            wanted.weight = fontdb::Weight(weight.value());
        }
        match style {
            FontStyle::Normal => {}
            FontStyle::Italic => wanted.style = fontdb::Style::Italic,
            FontStyle::Oblique => wanted.style = fontdb::Style::Oblique,
        }
        let query = fontdb::Query {
            families: &[family],
            weight: wanted.weight,
            stretch: wanted.stretch,
            style: wanted.style,
        };
        let db = self.fonts.db();
        if let Some(face) = db.query(&query).and_then(|id| db.face(id)) {
            wanted.face = Some(face.id);
            if face.weight != wanted.weight {
                wanted.weight = self
                    .on_weight_axis(face.id, wanted.weight)
                    .unwrap_or(face.weight);
            }
        }
        wanted
    }

    /// `weight` kẹp vào trục `wght` của face `id`; `None` nếu face không có trục đó.
    fn on_weight_axis(&self, id: fontdb::ID, weight: fontdb::Weight) -> Option<fontdb::Weight> {
        self.fonts
            .db()
            .with_face_data(id, |data, index| {
                let axis = swash::FontRef::from_index(data, index as usize)?
                    .variations()
                    .find_by_tag(swash::tag_from_bytes(b"wght"))?;
                let value = f32::from(weight.0).max(axis.min_value());
                Some(fontdb::Weight(value.min(axis.max_value()) as u16))
            })
            .flatten()
    }

    /// Face font mà `family` yêu cầu ở độ đậm và kiểu nghiêng mặc định; `None` nếu không có (id lạ,
    /// hoặc generic chưa gán và không có font hệ thống phù hợp).
    ///
    /// Với `FontFamily::Font(id)` đây là face mà `shape_spans` thực sự chọn (cùng truy vấn: họ của
    /// font cộng weight/kiểu/độ giãn của face), không phải `id` một cách máy móc: cosmic-text không
    /// chọn face theo id, nên với hai face trùng cả họ lẫn ba thuộc tính đó thì báo cáo phải theo
    /// face được dùng để dàn, nếu không glyph vẽ bằng face kia bị đếm nhầm là dự phòng.
    pub(super) fn primary_font(&self, family: FontFamily) -> Option<fontdb::ID> {
        let query = |f: Family<'_>| {
            // Cùng truy vấn với lúc dàn chữ (xem `shape_spans`): họ cộng thuộc tính của face đã
            // gán/đã xin, nên hai face cùng họ khác weight/kiểu/độ giãn được phân biệt.
            let mut query = fontdb::Query {
                families: &[f],
                ..fontdb::Query::default()
            };
            if let Some(face) = self.pinned_face(family) {
                query.weight = face.weight;
                query.style = face.style;
                query.stretch = face.stretch;
            }
            self.fonts.db().query(&query)
        };
        match family {
            FontFamily::Font(id) => {
                let font = self.font(id)?;
                query(Family::Name(&font.family)).or(Some(font.id))
            }
            generic => query(self.family_of(generic)),
        }
    }
}
