//! Lớp ngăn với `cosmic-text` (ADR 0034): chỉ tệp này và các tệp trong `cosmic/` nêu tên thư viện đó, và chúng chỉ đưa ra
//! kiểu của engine. `tools/check_boundaries.py` kiểm điều này.
//!
//! Đây là bộ dàn chữ cũ. Nó chỉ có trong test, làm mốc để so, và khi bật Cargo feature `legacy-text`. Font vẫn lấy từ kho của
//! engine, và glyph vẫn do bộ tô chung vẽ.

use std::collections::HashMap;
use std::ops::Range;

use cosmic_text::fontdb;
use cosmic_text::{
    Align, Attrs, AttrsList, Buffer, BufferLine, Fallback, FontSystem, LayoutGlyph, LineEnding,
    Metrics, PlatformFallback, Shaping,
};

use super::face::{FaceId, FaceWidth, Family};
use super::glyph::{GlyphFlags, LaidGlyph};
use super::laid::{Laid, Look, RowHeights, Source, align_box_width};
use super::shaping::hard_lines;
use super::store::Store;
use super::style::line_height;
use super::{FontStyle, TextAlign, TextDirection};

#[cfg(test)]
mod store_tests;
mod styled;
#[cfg(test)]
mod tests;

fn inner_width(width: FaceWidth) -> fontdb::Stretch {
    use fontdb::Stretch;
    match width.0 {
        1 => Stretch::UltraCondensed,
        2 => Stretch::ExtraCondensed,
        3 => Stretch::Condensed,
        4 => Stretch::SemiCondensed,
        6 => Stretch::SemiExpanded,
        7 => Stretch::Expanded,
        8 => Stretch::ExtraExpanded,
        9 => Stretch::UltraExpanded,
        _ => Stretch::Normal,
    }
}

fn inner_style(style: FontStyle) -> fontdb::Style {
    match style {
        FontStyle::Normal => fontdb::Style::Normal,
        FontStyle::Italic => fontdb::Style::Italic,
        FontStyle::Oblique => fontdb::Style::Oblique,
    }
}

fn inner_family(family: Family<'_>) -> cosmic_text::Family<'_> {
    match family {
        Family::SansSerif => cosmic_text::Family::SansSerif,
        Family::Serif => cosmic_text::Family::Serif,
        Family::Monospace => cosmic_text::Family::Monospace,
        Family::Name(name) => cosmic_text::Family::Name(name),
    }
}

/// Font dự phòng của app, rồi của hệ điều hành.
struct AppFallback {
    common: Vec<&'static str>,
    platform: PlatformFallback,
}

impl Fallback for AppFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &self.common
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        self.platform.forbidden_fallback()
    }

    fn script_fallback(&self, script: unicode_script::Script, locale: &str) -> &[&'static str] {
        self.platform.script_fallback(script, locale)
    }
}

fn font_system(locale: String, db: fontdb::Database, app: &[&'static str]) -> FontSystem {
    let platform = PlatformFallback;
    let common = app.iter().chain(platform.common_fallback()).copied();
    let common = common.collect();
    FontSystem::new_with_locale_and_db_and_fallback(locale, db, AppFallback { common, platform })
}

/// Danh sách font của `store` cho thư viện, cùng thứ tự, và mã của từng mặt font trong đó.
fn database(store: &Store) -> (fontdb::Database, HashMap<fontdb::ID, FaceId>) {
    let mut db = fontdb::Database::new();
    let mut ids = HashMap::new();
    for face in store.faces() {
        let Some(info) = store.info(face.id) else {
            continue;
        };
        let source = match (store.path(face.id), store.loaded(face.id)) {
            (Some(path), _) => fontdb::Source::File(path.into()),
            (None, Some(data)) => fontdb::Source::Binary(data),
            (None, None) => continue,
        };
        let language = fontdb::Language::English_UnitedStates;
        let families = face.families().map(|name| (name.to_owned(), language));
        let id = db.push_face_info(fontdb::FaceInfo {
            id: fontdb::ID::dummy(),
            source,
            index: face.index,
            families: families.collect(),
            post_script_name: info.post_script_name.clone(),
            style: inner_style(face.style),
            weight: fontdb::Weight(face.weight),
            stretch: inner_width(face.width),
            monospaced: face.monospaced,
        });
        ids.insert(id, face.id);
    }
    db.set_sans_serif_family(store.generic_name(Family::SansSerif));
    db.set_serif_family(store.generic_name(Family::Serif));
    db.set_monospace_family(store.generic_name(Family::Monospace));
    (db, ids)
}

/// Bộ dàn chữ cũ.
pub(super) struct Layouter {
    locale: String,
    app_families: Option<Vec<&'static str>>,
    /// Dựng từ kho của engine khi cần; `None` sau khi font đổi.
    system: Option<(FontSystem, HashMap<fontdb::ID, FaceId>)>,
}

impl Layouter {
    pub(super) fn new(locale: String) -> Self {
        Self {
            locale,
            app_families: None,
            system: None,
        }
    }

    /// Bộ font hay thứ tự chọn font đã đổi.
    pub(super) fn forget(&mut self) {
        self.system = None;
    }

    pub(super) fn set_fallback(&mut self, families: Vec<&'static str>) {
        self.app_families = Some(families);
        self.system = None;
    }

    fn system(&mut self, store: &Store) -> &mut (FontSystem, HashMap<fontdb::ID, FaceId>) {
        let (locale, app) = (&self.locale, &self.app_families);
        self.system.get_or_insert_with(|| {
            let (db, ids) = database(store);
            let system_fonts = store.faces().any(|face| store.is_system(face.id));
            let app_families = app.as_deref().unwrap_or_default();
            // Thư viện ghi danh sách font đơn cách ngay khi dựng. Với hệ thống không có font của máy, trước đây lúc đó kho
            // còn rỗng, trừ khi app đặt danh sách dự phòng.
            let system = if system_fonts || app.is_some() {
                font_system(locale.clone(), db, app_families)
            } else {
                let empty = fontdb::Database::new();
                let mut system = font_system(locale.clone(), empty, app_families);
                *system.db_mut() = db;
                system
            };
            (system, ids)
        })
    }

    /// Dàn `source` bằng font của `store`.
    pub(super) fn lay_out(&mut self, store: &Store, source: &Source<'_>) -> Laid {
        let (system, ids) = self.system(store);
        let mut buffer = new_buffer(source);
        buffer.shape_until_scroll(system, true);
        // Dòng trống không có dấu hướng, nên thư viện luôn coi nó là trái sang phải.
        let is_rtl = |found: bool| match source.direction {
            TextDirection::Auto => found,
            TextDirection::Ltr => false,
            TextDirection::Rtl => true,
        };
        let mark = direction_mark(source.direction).len();
        let mut box_width = source.max_width;
        if box_width.is_none() {
            let runs = buffer.layout_runs();
            let lines: Vec<_> = runs.map(|r| (is_rtl(r.rtl), r.line_w)).collect();
            box_width = align_box_width(lines.into_iter(), source.align);
            if box_width.is_some() {
                // Chỉ dàn lại vị trí: kết quả shaping của từng dòng được giữ.
                buffer.set_size(box_width, None);
                buffer.shape_until_scroll(system, true);
            }
        }
        let mut laid = Laid::new(source, box_width);
        for (line, range) in buffer.lines.iter().zip(hard_lines(source.text)) {
            let rtl = line.shape_opt().is_some_and(|shape| shape.rtl);
            laid.push_hard_line(source, range, is_rtl(rtl));
            let rows = line.layout_opt().map_or(&[][..], Vec::as_slice);
            for row in rows {
                let is_mark = |glyph: &LayoutGlyph| glyph.end <= mark;
                // Khung hẹp hơn ký tự đầu: thư viện để dấu hướng đứng một mình một dòng.
                if rows.len() > 1 && !row.glyphs.is_empty() && row.glyphs.iter().all(is_mark) {
                    continue;
                }
                for glyph in row.glyphs.iter().filter(|glyph| !is_mark(glyph)) {
                    if let Some(face) = ids.get(&glyph.font_id) {
                        laid.push_glyph(laid_glyph(glyph, *face, mark));
                    }
                }
                let heights = RowHeights {
                    ascent: row.max_ascent,
                    descent: row.max_descent,
                    own_height: row.line_height_opt.filter(|height| *height > MARK_HEIGHT),
                };
                laid.push_row(row.w, heights);
            }
        }
        laid.finish()
    }
}

fn attrs<'a>(look: &Look<'a>) -> Attrs<'a> {
    let attrs = Attrs::new()
        .family(inner_family(look.family))
        .weight(fontdb::Weight(look.face.weight))
        .style(inner_style(look.face.style))
        .stretch(inner_width(look.face.width))
        .metadata(look.request);
    match look.size {
        Some(px) => attrs.metrics(Metrics::new(px, line_height(px))),
        None => attrs,
    }
}

/// Thư viện chỉ tự dò hướng theo ký tự mạnh đầu tiên. Để đặt hướng, lớp này thêm LRM hay RLM vào đầu BẢN SAO của từng dòng mà nó đưa
/// cho thư viện, rồi bỏ glyph của dấu và trừ lại độ dài của nó; chuỗi của app và mọi chỉ số bên ngoài không đổi.
const fn direction_mark(direction: TextDirection) -> &'static str {
    match direction {
        TextDirection::Auto => "",
        TextDirection::Ltr => "\u{200e}",
        TextDirection::Rtl => "\u{200f}",
    }
}

/// Chiều cao dòng của dấu hướng: thấp hơn mọi dòng thật, nhưng không được là 0, vì `shape_until_scroll` lặp mãi khi dòng đầu cao 0.
const MARK_HEIGHT: f32 = f32::MIN_POSITIVE;

fn new_buffer(source: &Source<'_>) -> Buffer {
    let mut buffer = Buffer::new_empty(Metrics::new(source.size, line_height(source.size)));
    buffer.set_size(source.max_width, None);
    let base = attrs(&source.base);
    // `set_text` đánh dấu bộ đệm là có chữ mới; chỉ gán `lines` thì `shape_until_scroll` không dàn.
    buffer.set_text("", &base, Shaping::Advanced, None);
    let mark = direction_mark(source.direction);
    let mut before = 0;
    buffer.lines = hard_lines(source.text)
        .into_iter()
        .map(|line| {
            let mut list = AttrsList::new(&base);
            let mut text = String::new();
            if line.is_empty() {
                list = AttrsList::new(&attrs(&source.blank_look(&line, before)));
            } else {
                add_spans(&mut list, &line, mark.len(), &source.pieces);
                add_spans(&mut list, &line, mark.len(), &source.fallbacks);
                if !mark.is_empty() {
                    // Cỡ 0: dấu không được làm dòng cao lên. Họ font riêng: thư viện shape dấu tách khỏi chữ đầu, nếu không thì
                    // font không có dấu cách gộp hai ký tự vào một glyph, và chữ đầu mất theo dấu.
                    let unseen = base
                        .clone()
                        .family(cosmic_text::Family::Name(""))
                        .metrics(Metrics::new(0.0, MARK_HEIGHT));
                    list.add_span(0..mark.len(), &unseen);
                    text.push_str(mark);
                }
            }
            before = line.end;
            text.push_str(&source.text[line]);
            let mut line = BufferLine::new(text, LineEnding::None, list, Shaping::Advanced);
            line.set_align(line_align(source.align));
            line
        })
        .collect();
    buffer
}

/// Đặt vào `list` phần của `spans` nằm trong dòng `line`, mà chữ bắt đầu ở byte `mark` của chuỗi đưa cho thư viện.
fn add_spans(
    list: &mut AttrsList,
    line: &Range<usize>,
    mark: usize,
    spans: &[(Range<usize>, Look<'_>)],
) {
    let first = spans.partition_point(|(r, _)| r.end <= line.start);
    for (range, look) in spans[first..]
        .iter()
        .take_while(|(r, _)| r.start < line.end)
    {
        let from = range.start.max(line.start) - line.start + mark;
        let to = range.end.min(line.end) - line.start + mark;
        list.add_span(from..to, &attrs(look));
    }
}

/// Canh lề của cosmic-text. `Start` là `None`: cosmic-text tự canh theo hướng của dòng.
fn line_align(align: TextAlign) -> Option<Align> {
    match align {
        TextAlign::Start => None,
        TextAlign::Left => Some(Align::Left),
        TextAlign::Center => Some(Align::Center),
        TextAlign::Right => Some(Align::Right),
        TextAlign::End => Some(Align::End),
    }
}

/// `mark`: độ dài của dấu hướng đứng trước chữ của dòng.
fn laid_glyph(glyph: &LayoutGlyph, face: FaceId, mark: usize) -> LaidGlyph {
    LaidGlyph {
        start: glyph.start.saturating_sub(mark),
        end: glyph.end - mark,
        font_id: face,
        font_weight: glyph.font_weight.0,
        glyph_id: glyph.glyph_id,
        flags: GlyphFlags::from_bits(glyph.cache_key_flags.bits()),
        font_size: glyph.font_size,
        x: glyph.x,
        w: glyph.w,
        y: glyph.y,
        x_offset: glyph.x_offset,
        y_offset: glyph.y_offset,
        rtl: glyph.level.is_rtl(),
        request: glyph.metadata,
    }
}

// `laid_glyph` chuyển cờ theo bit.
const _: () = {
    use cosmic_text::CacheKeyFlags;
    assert!(GlyphFlags::FAKE_ITALIC.bits() == CacheKeyFlags::FAKE_ITALIC.bits());
    assert!(GlyphFlags::DISABLE_HINTING.bits() == CacheKeyFlags::DISABLE_HINTING.bits());
    assert!(GlyphFlags::PIXEL_FONT.bits() == CacheKeyFlags::PIXEL_FONT.bits());
};
