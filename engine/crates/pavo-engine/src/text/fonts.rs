//! Kho font, font đã mở, bộ tô glyph và bộ dàn chữ của một [`TextSystem`](super::TextSystem).

use std::collections::HashMap;
use std::sync::Arc;

use skrifa::instance::{Location, LocationRef, Size};
use skrifa::metrics::Metrics;
use skrifa::raw::TableProvider;
use skrifa::{GlyphId, MetadataProvider, Tag};

#[cfg(any(test, feature = "legacy-text"))]
use super::cosmic::Layouter;
use super::draw::Drawer;
use super::face::{Face, FaceId, Family};
use super::font::FaceAttrs;
use super::glyph::GlyphKey;
use super::laid::{Laid, Source};
#[cfg(any(test, feature = "legacy-text"))]
use super::old_ink::{self, OldInk};
use super::outline::Command;
use super::parts::Parts;
use super::raster::Raster;
use super::store::{Bytes, Facts, FontBytes, Store};
use super::typeset::Typesetter;
use crate::unicode::{decompose, graphemes};

/// Ngôn ngữ cố định của hệ thống không đọc font của máy.
pub(super) const LOCALE: &str = "en-US";
/// Số font mở sẵn tối đa: một font biến thiên được mở một lần cho mỗi độ đậm.
const MAX_OPEN: usize = 256;
/// Font không có `HVAR`, và có glyph mang nhiều byte biến thiên hơn mức này, được dàn ở độ đậm gốc: đo bề rộng của nó phải tính
/// lại mọi biến thiên của từng glyph, không có trần.
const MAX_GLYPH_DELTAS: u32 = 16 << 10;

/// Một mặt font đã mở, ở một độ đậm.
#[derive(Clone)]
pub(super) struct OpenFace(Arc<Opened>);

struct Opened {
    data: Arc<FontBytes>,
    index: u32,
    parts: Parts,
    /// Chỗ trên các trục biến thiên: độ đậm đã xin, các trục khác ở mặc định.
    location: Location,
    metrics: Metrics,
    shaper: harfrust::ShaperData,
    instance: harfrust::ShaperInstance,
}

impl OpenFace {
    /// Tệp font; các bảng của mặt font này bắt đầu từ thư mục ở [`Self::offset`]. Nét và ảnh của một glyph trong tệp lớn chỉ có
    /// sau [`Fonts::open_glyph`]; phần chưa đọc là số 0.
    pub(super) fn data(&self) -> Bytes<'_> {
        self.0.data.bytes()
    }

    /// Lần đọc tệp mà mặt font này dùng. Tệp bị đổi trên đĩa thì cùng một [`FaceId`] có lần đọc khác, và những gì đã tính từ
    /// lần trước không còn đúng.
    pub(super) fn file(&self) -> &Arc<FontBytes> {
        &self.0.data
    }

    pub(super) fn offset(&self) -> usize {
        self.0.parts.offset()
    }

    /// Đọc thêm những gì cần để dàn `text`: font không có bảng `GPOS` thì `harfrust` đặt dấu kết hợp theo hộp của glyph, nên cần
    /// nét của chúng.
    fn load_for_marks(&self, text: &str) {
        let Opened {
            data, parts, index, ..
        } = &*self.0;
        if data.is_whole() || !may_have_marks(text) {
            return;
        }
        let places_marks = {
            let data = data.bytes();
            skrifa::FontRef::from_index(&data, *index).is_ok_and(|font| font.gpos().is_ok())
        };
        if !places_marks {
            parts.load_outlines(data);
        }
    }

    /// Số thứ tự của mặt font trong tệp.
    pub(super) fn index(&self) -> u32 {
        self.0.index
    }

    pub(super) fn location(&self) -> LocationRef<'_> {
        (&self.0.location).into()
    }

    /// Mã glyph của ký tự `c`; 0 khi font không có.
    pub(super) fn glyph_of(&self, c: char) -> u32 {
        let data = self.data();
        let font = skrifa::FontRef::from_index(&data, self.0.index);
        let glyph = font.ok().and_then(|font| font.charmap().map(c));
        glyph.map_or(0, GlyphId::to_u32)
    }

    pub(super) fn metrics(&self) -> &Metrics {
        &self.0.metrics
    }

    /// Gọi `shape` với bộ dàn của `harfrust` cho mặt font này, để dàn `text`.
    pub(super) fn with_shaper<T>(
        &self,
        text: &str,
        shape: impl FnOnce(&harfrust::Shaper<'_>, &harfrust::ShaperInstance) -> T,
    ) -> Option<T> {
        self.load_for_marks(text);
        let Opened {
            data,
            index,
            shaper,
            instance,
            ..
        } = &*self.0;
        let data = data.bytes();
        let font = skrifa::FontRef::from_index(&data, *index).ok()?;
        let shaper = shaper.shaper(&font).instance(Some(instance)).build();
        Some(shape(&shaper, instance))
    }
}

/// `text` có thể thành glyph có dấu kết hợp: có ký tự nối vào ký tự trước nó, hay ký tự mà bộ dàn tách ra được khi font không
/// có nó.
fn may_have_marks(text: &str) -> bool {
    let joined = format!("a{text}");
    let hangul = '\u{AC00}'..='\u{D7A3}';
    !text.is_ascii()
        && (graphemes(&joined).count() < joined.chars().count()
            || (text.chars()).any(|c| !hangul.contains(&c) && decompose(c).len() > 1))
}

impl Opened {
    fn new(data: Arc<FontBytes>, index: u32, weight: u16) -> Option<Self> {
        let parts = Parts::of(&data, index)?;
        let bytes = data.bytes();
        let font = skrifa::FontRef::from_index(&bytes, index).ok()?;
        let axes = font.axes();
        let location = axes.location([(Tag::new(b"wght"), f32::from(weight))]);
        let metrics = font.metrics(Size::unscaled(), &location);
        let coords = if has_endless_deltas(&font) {
            LocationRef::default().coords()
        } else {
            location.coords()
        };
        let instance = harfrust::ShaperInstance::from_coords(&font, coords.iter().copied());
        let shaper = harfrust::ShaperData::new(&font);
        drop(bytes);
        Some(Self {
            index,
            parts,
            location,
            metrics,
            shaper,
            instance,
            data,
        })
    }
}

/// Đo bề rộng glyph của font này có thể tốn công không giới hạn (xem [`MAX_GLYPH_DELTAS`]).
fn has_endless_deltas(font: &skrifa::FontRef<'_>) -> bool {
    if font.hvar().is_ok() {
        return false;
    }
    let Ok(gvar) = font.gvar() else {
        return false;
    };
    (0..u32::from(gvar.glyph_count())).any(|glyph| {
        let data = gvar.data_for_gid(GlyphId::new(glyph));
        data.is_ok_and(|data| data.is_some_and(|d| d.len() > MAX_GLYPH_DELTAS as usize))
    })
}

/// Kho font, cùng bộ dàn chữ và bộ tô glyph đọc font từ kho đó.
pub(super) struct Fonts {
    pub(super) store: Store,
    opened: HashMap<(FaceId, u16), OpenFace>,
    drawer: Drawer,
    #[cfg(any(test, feature = "legacy-text"))]
    old_ink: OldInk,
    /// `None` chỉ trong lúc đang dàn.
    typesetter: Option<Typesetter>,
    #[cfg(any(test, feature = "legacy-text"))]
    pub(super) legacy: Option<Layouter>,
}

impl Fonts {
    fn new(store: Store, locale: String) -> Self {
        Self {
            store,
            opened: HashMap::new(),
            drawer: Drawer::default(),
            #[cfg(any(test, feature = "legacy-text"))]
            old_ink: OldInk::default(),
            #[cfg(any(test, feature = "legacy-text"))]
            legacy: cfg!(not(test)).then(|| Layouter::new(locale.clone())),
            typesetter: Some(Typesetter::new(locale)),
        }
    }

    /// Font của hệ điều hành, và ngôn ngữ của người dùng.
    pub(super) fn of_system() -> Self {
        let locale = sys_locale::get_locale().unwrap_or_else(|| LOCALE.into());
        Self::new(Store::of_system(), locale)
    }

    /// Không có font nào, ngôn ngữ cố định, không có danh sách dự phòng của app.
    pub(super) fn empty() -> Self {
        Self::new(Store::empty(), LOCALE.into())
    }

    /// Bộ font hay thứ tự chọn font đã đổi.
    pub(super) fn changed(&mut self) {
        if let Some(typesetter) = &mut self.typesetter {
            typesetter.forget();
        }
        #[cfg(any(test, feature = "legacy-text"))]
        if let Some(legacy) = &mut self.legacy {
            legacy.forget();
        }
    }

    /// Thêm mọi mặt font của một tệp; dữ liệu hỏng thì không thêm gì.
    pub(super) fn load_data(&mut self, data: Vec<u8>) {
        self.store.load_data(data);
        self.changed();
    }

    pub(super) fn faces(&self) -> impl Iterator<Item = Face<'_>> {
        self.store.faces()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.faces().next().is_none()
    }

    pub(super) fn face(&self, id: FaceId) -> Option<Face<'_>> {
        self.store.face(id)
    }

    /// Mặt font của `family` gần nhất với độ đậm, kiểu nghiêng và độ giãn của `like`.
    pub(super) fn query(&self, family: Family<'_>, like: &FaceAttrs) -> Option<FaceId> {
        self.store.query(family, like)
    }

    /// Các ký tự và trục độ đậm của mặt font `id`.
    pub(super) fn facts(&self, id: FaceId) -> Option<&Facts> {
        self.store.facts(id)
    }

    /// Như [`Self::open`], và mọi phần của tệp cần để vẽ glyph `key` đã được đọc.
    pub(super) fn open_glyph(&mut self, key: &GlyphKey) -> Option<OpenFace> {
        // Lần thứ hai: tệp vừa bị đổi trên đĩa, mở lại từ đầu.
        (0..2).find_map(|_| {
            let open = self.open(key.font_id, key.font_weight)?;
            (open.0.parts.load_glyph(&open.0.data, key)).then_some(open)
        })
    }

    /// Mở mặt font `id` ở độ đậm `weight`, đủ để dàn chữ; lần sau lấy lại bản đã mở.
    pub(super) fn open(&mut self, id: FaceId, weight: u16) -> Option<OpenFace> {
        // Cả khi đã mở: kho biết tệp nào đang được dùng nhờ lời gọi này.
        let data = self.store.data(id);
        #[cfg(any(test, feature = "legacy-text"))]
        if old_ink::active()
            && let Some(data) = &data
        {
            data.load_all();
        }
        if self.store.take_dropped() {
            let store = &self.store;
            self.opened.retain(|(id, _), _| store.keeps(*id));
        }
        let data = data?;
        if let Some(open) = self.opened.get(&(id, weight))
            && Arc::ptr_eq(&open.0.data, &data)
        {
            return Some(open.clone());
        }
        let index = self.store.info(id)?.index;
        // Mặt font đã mở từ một tệp nay đã đổi, ở mọi độ đậm: không ai dùng lại, mà mỗi cái giữ cả tệp cũ.
        self.opened.retain(|_, open| !open.0.data.is_stale());
        let opened = Opened::new(data, index, weight)?;
        if self.opened.len() >= MAX_OPEN {
            self.opened.clear();
        }
        let open = OpenFace(Arc::new(opened));
        self.opened.insert((id, weight), open.clone());
        Some(open)
    }

    /// Đặt họ tên `name` cho một họ generic.
    pub(super) fn set_generic(&mut self, generic: Family<'_>, name: String) {
        self.store.set_generic(generic, name);
        self.changed();
    }

    /// Đặt danh sách họ dự phòng của app; danh sách của hệ điều hành đứng sau.
    pub(super) fn set_fallback(&mut self, families: Vec<&'static str>) {
        #[cfg(any(test, feature = "legacy-text"))]
        if let Some(legacy) = &mut self.legacy {
            legacy.set_fallback(families.clone());
        }
        if let Some(typesetter) = &mut self.typesetter {
            typesetter.set_fallback(families);
        }
        self.changed();
    }

    /// Dàn `source`. Gọi khi kho có ít nhất một mặt font.
    pub(super) fn lay_out(&mut self, source: &Source<'_>) -> Laid {
        #[cfg(any(test, feature = "legacy-text"))]
        if let Some(legacy) = &mut self.legacy {
            return legacy.lay_out(&self.store, source);
        }
        let Some(mut typesetter) = self.typesetter.take() else {
            return Laid::new(source, source.max_width);
        };
        let laid = typesetter.lay_out(self, source);
        self.typesetter = Some(typesetter);
        laid
    }

    /// Ảnh của glyph `key`, trừ paint COLR v1 và tài liệu SVG. Rỗng khi không đọc được font hay glyph không có nét.
    pub(super) fn image(&mut self, key: GlyphKey) -> Raster {
        let Some(open) = self.open_glyph(&key) else {
            return Raster::Empty;
        };
        #[cfg(any(test, feature = "legacy-text"))]
        if old_ink::active() {
            return self.old_ink.image(&open, &key);
        }
        let apple = self
            .store
            .face(key.font_id)
            .is_some_and(|face| face.families().any(|family| family == "Apple Color Emoji"));
        self.drawer.image(&open, &key, apple)
    }

    /// Nét của glyph `key`, chưa dời theo phần lẻ của vị trí bút.
    pub(super) fn outline(&mut self, key: GlyphKey) -> Option<Vec<Command>> {
        let open = self.open_glyph(&key)?;
        #[cfg(any(test, feature = "legacy-text"))]
        if old_ink::active() {
            return self.old_ink.outline(&open, &key);
        }
        self.drawer.outline(&open, &key)
    }
}
