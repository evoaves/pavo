//! Text measuring and layout with cosmic-text. The types of cosmic-text do not leak outside this module and `render`.

use std::collections::HashSet;
use std::sync::atomic::Ordering;

use cosmic_text::fontdb;
use cosmic_text::{FontSystem, PlatformFallback, SwashCache};

use crate::error::Error;
use crate::memory::{CacheError, MemoryLedger};

mod cache;
mod caret;
mod color;
mod colr;
mod fallback;
mod families;
mod font;
mod footprint;
mod hidden;
mod layout;
mod nesting;
mod raster;
mod report;
mod shaping;
mod style;
mod svg;
mod zoom;
use cache::ScanResistantCache;
pub use caret::{Affinity, CaretPosition};
use fallback::AppFallback;
pub use families::{FontFace, FontFamilyInfo};
use font::{
    ANDROID_DEFAULT_GENERICS, IOS_DEFAULT_GENERICS, LoadedFont, NEXT_OWNER,
    WINDOWS_DEFAULT_GENERICS, system_font_bytes,
};
pub use font::{
    DEFAULT_MAX_FONT_BYTES, FontConfig, FontFamily, FontId, FontMode, MAX_FONTS, TextContrast,
};
pub(crate) use hidden::ImageBox;
#[cfg(test)]
pub(crate) use hidden::hooks as hidden_hooks;
#[cfg(test)]
pub(crate) use layout::take_longest_shaped;
pub use layout::{Span, TextLayout, TextLayoutError};
pub(crate) use layout::{spans_for_draw, validate_spans};
pub(crate) use raster::{GlyphBitmap, PlacedGlyph, Raster};
pub use report::{GlyphReport, TextStats};
pub use style::{FontStyle, FontWeight, MAX_FONT_DP, TextAlign, TextStyle};
pub(crate) use zoom::{ExactGlyph, Stretch, any_size};

/// The text system: the available fonts and the glyph rasterizer.
///
/// Bitmap colour glyphs (CBDT, sbix), COLR glyphs (v0, v1) and SVG glyphs are drawn through an RGBA atlas. An SVG glyph
/// that uses a feature the engine does not draw (text, images, filters, masks, patterns, style sheets, dashes) is left
/// blank and counted in `Diagnostics::glyphs_unsupported`, and so is a glyph built from so many nested components that reading it would not finish in a bounded time; no ordinary font has one. Normal text and
/// monochrome emoji draw as usual.
pub struct TextSystem {
    fonts: FontSystem,
    swash: SwashCache,
    nesting: nesting::Nesting,
    /// Số đo của face và hộp ảnh glyph, để bỏ chữ không thấy trước khi dàn hay rasterize.
    measured: hidden::Measured,
    loaded: Vec<LoadedFont>,
    /// Face do app nạp bằng `load_font` (không phải font hệ điều hành); `system_font` bỏ qua chúng.
    app_faces: HashSet<fontdb::ID>,
    /// Mã của hệ thống này, ghi vào mọi [`FontId`] nó cấp.
    owner: u64,
    config: FontConfig,
    /// Họ generic đã gán rõ (sans, serif, mono).
    generics: [Option<FontId>; 3],
    stats: TextStats,
    cache: ScanResistantCache,
    font_bytes: u64,
    max_font_bytes: u64,
    /// `true` khi hệ thống đọc font của hệ điều hành ([`TextSystem::new`]).
    has_system_fonts: bool,
    /// Số lần bố cục lấy từ bộ nhớ đệm (cộng dồn; profiler đọc hiệu hai thời điểm). Không nằm trong
    /// `TextStats`: số liệu cache chữ đi qua `MemoryStats` (ADR 0017).
    layout_cache_hits: u64,
    /// Thế hệ chữ: tăng đơn điệu mỗi khi bộ font/generic/dự phòng đổi (xem `bump_generation`).
    generation: u64,
    /// Số lần gọi `rasterize` (chỉ test: kiểm glyph không bị rasterize lại).
    #[cfg(test)]
    pub(crate) rasterized: u64,
    /// Số lần gọi `colr::render` (chỉ test).
    #[cfg(test)]
    pub(crate) colr_rendered: u64,
}

#[cfg(test)]
thread_local! {
    /// Chỉ test: bật thì `bump_generation` vẫn xoá cache nhưng KHÔNG tăng thế hệ, để chứng minh
    /// bằng đột biến rằng test thế hệ bắt được một điểm đổi font quên tăng (xem `generation_tests`).
    pub(super) static SUPPRESS_BUMP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

const LOCALE: &str = "en-US";

impl TextSystem {
    fn from_fonts(fonts: FontSystem) -> Self {
        Self {
            fonts,
            swash: SwashCache::new(),
            nesting: nesting::Nesting::default(),
            measured: hidden::Measured::default(),
            loaded: Vec::new(),
            app_faces: HashSet::new(),
            owner: NEXT_OWNER.fetch_add(1, Ordering::Relaxed),
            config: FontConfig::default(),
            generics: [None; 3],
            stats: TextStats::default(),
            cache: ScanResistantCache::default(),
            font_bytes: 0,
            max_font_bytes: DEFAULT_MAX_FONT_BYTES,
            has_system_fonts: false,
            layout_cache_hits: 0,
            generation: 0,
            #[cfg(test)]
            rasterized: 0,
            #[cfg(test)]
            colr_rendered: 0,
        }
    }

    /// Loads the system fonts. It is an error if the system has no font. On Windows, the generic families are set to
    /// fonts that exist: `SansSerif` = Segoe UI, `Serif` = Times New Roman, `Monospace` = Cascadia Mono
    /// (Consolas if it is missing); a family with no font keeps the default of cosmic-text. On Android,
    /// the fonts come from `/system/fonts`: `SansSerif` = Roboto, `Serif` = Noto Serif, `Monospace` = Droid
    /// Sans Mono, and a missing one is replaced by the closest font on the device. On iOS (NOT YET RUN on an iOS
    /// device), the fonts come from `/System/Library/Fonts`: `SansSerif` = Helvetica Neue, `Serif` = Times New Roman,
    /// `Monospace` = Menlo, and a missing one is chosen as on Android. Other platforms keep the defaults of
    /// cosmic-text. The layout result depends on the machine; use [`TextSystem::deterministic`] for
    /// golden and headless tests.
    pub fn new() -> Result<Self, Error> {
        let mut fonts = FontSystem::new();
        if cfg!(target_os = "android") {
            // `fontdb` không có đường dẫn font cho Android.
            fonts.db_mut().load_fonts_dir("/system/fonts");
        }
        if cfg!(target_os = "ios") {
            // `fontdb` coi iOS như Linux (fontconfig, `/usr/share/fonts`). Quét đệ quy nên gồm cả
            // các thư mục con (`Core`, `CoreAddition`, ...).
            fonts.db_mut().load_fonts_dir("/System/Library/Fonts");
        }
        if fonts.db().faces().next().is_none() {
            return Err(Error::Font("no system fonts found".into()));
        }
        let mut system = Self::from_fonts(fonts);
        system.has_system_fonts = true;
        system.stats.system_font_bytes = system_font_bytes(system.fonts.db());
        if cfg!(windows) {
            system.apply_default_generics(WINDOWS_DEFAULT_GENERICS);
        } else if cfg!(target_os = "android") {
            system.apply_generics_with_fallback(ANDROID_DEFAULT_GENERICS);
        } else if cfg!(target_os = "ios") {
            system.apply_generics_with_fallback(IOS_DEFAULT_GENERICS);
        }
        Ok(system)
    }

    /// A text system with NO font that does not read the system fonts: it uses only the fonts the application loads
    /// with [`TextSystem::load_font`], and a fixed locale, so the result does not depend on the machine (golden and
    /// headless tests). At least one font must be loaded before text is laid out.
    pub fn deterministic() -> Self {
        let fallback = AppFallback {
            common: Vec::new(),
            platform: PlatformFallback,
        };
        let db = fontdb::Database::new();
        Self::from_fonts(FontSystem::new_with_locale_and_db_and_fallback(
            LOCALE.into(),
            db,
            fallback,
        ))
    }

    /// Uses only the font in `font_data` (TTF/OTF/TTC) and ignores the system fonts: layout and
    /// rasterization no longer depend on the machine, for golden tests. All of `SansSerif`, `Serif` and
    /// `Monospace` point to this font. It is an error if the data contains no face.
    pub fn with_font_data(font_data: Vec<u8>) -> Result<Self, Error> {
        let mut system = Self::deterministic();
        system.load_font(font_data)?;
        Ok(system)
    }

    /// Thế hệ chữ hiện tại: giá trị KHÔNG TRONG SUỐT chỉ để so bằng/khác, không bao giờ giảm, O(1),
    /// không cấp phát. KHÔNG hứa giá trị đầu bằng 0: dựng hệ thống chữ có thể đã tăng nó (Windows:
    /// `new` gán generic mặc định; `with_font_data`: font đầu tiên gán generic). Đổi khi kết quả
    /// đo/dàn/vẽ chữ CÓ THỂ đổi (bộ font, họ generic, cấu hình dự phòng); không đổi khi chỉ đo/vẽ hay
    /// khi cache bị đuổi theo ngân sách (kết quả không đổi). Xem `Context::text_generation`.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Mã của hệ thống này, không hệ nào khác trong tiến trình có: id font (`fontdb::ID`) chỉ có nghĩa kèm
    /// mã này. Trong một hệ, id font không được dùng lại, nên không cần thế hệ chữ.
    pub(crate) fn owner(&self) -> u64 {
        self.owner
    }

    /// `(mã hệ thống, thế hệ chữ)`: cùng cặp thì cùng `TextPrimitive` dàn và vẽ ra cùng kết quả. Damage
    /// (ADR 0017 QĐ-8) coi cặp khác khung trước là đổi toàn khung; mã hệ thống phân biệt hai `TextSystem`
    /// khác nhau có cùng thế hệ.
    pub(crate) fn identity(&self) -> (u64, u64) {
        (self.owner, self.generation)
    }

    /// ĐIỂM DUY NHẤT làm bộ nhớ đệm bố cục vô hiệu vì font đổi: xoá cache và tăng thế hệ chữ. Hai việc
    /// luôn đi cùng nhau để một chỗ đổi font không thể xoá cache mà quên báo cho người giữ cache bên
    /// ngoài (`pavo-ui`); không chỗ nào khác gọi `cache.clear()` (test `generation_tests` canh điều
    /// này). Gọi SAU khi đã đổi trạng thái font, và chỉ khi việc đổi đã thành công.
    pub(super) fn bump_generation(&mut self) {
        self.cache.clear();
        self.measured.forget_faces();
        #[cfg(test)]
        if SUPPRESS_BUMP.with(std::cell::Cell::get) {
            return;
        }
        // Bão hoà thay vì quay vòng: không bao giờ trả lại giá trị cũ. Tại `u64::MAX` (cần 2^64 lần đổi,
        // không đạt được trong thực tế) một lần đổi không còn làm giá trị khác đi: ngoại lệ đã ghi trong
        // hợp đồng của `Context::text_generation`.
        self.generation = self.generation.saturating_add(1);
    }

    /// Gắn bộ nhớ đệm bố cục vào sổ cái `ledger` (cache `"pavo.text_layout"`, loại `TextLayout`):
    /// từ đây mọi mục được đặt trước trong sổ trước khi lưu (ADR 0017 QĐ-12.3, QĐ-13). Runner của
    /// engine gọi lúc khởi tạo; `TextSystem` dùng độc lập thì không gắn và chỉ theo giới hạn riêng.
    pub(crate) fn attach_memory(&mut self, ledger: &MemoryLedger) -> Result<(), CacheError> {
        self.cache.attach(ledger)
    }

    /// Đuổi bố cục cũ nhất cho tới khi vừa hạn mức hiện tại trong sổ (gọi ngay sau khi hạn mức giảm).
    pub(crate) fn fit_memory(&mut self) {
        self.cache.fit();
    }

    /// Đối chiếu bộ nhớ của cache với sổ (mỗi khung): tính phần dựng lười, báo số thật, tự đuổi nếu vượt.
    pub(crate) fn reconcile_memory(&mut self) {
        self.cache.reconcile();
    }

    /// Chụp trước lần dựng đầu của một lớp cần target ở bộ vẽ (bảng phân loại ở
    /// `gpu/context/replay.rs`). Destructure đầy đủ (cả [`TextStats`]): thêm trường mà không xếp loại (khôi phục, không
    /// cộng hay giữ) là lỗi biên dịch.
    pub(crate) fn replay_mark(&self) -> TextReplayMark {
        let Self {
            stats:
                TextStats {
                    // Khôi phục: glyph thiếu, dự phòng của chữ đã dàn để vẽ (lần phát lại dàn lại đúng nội dung cuối).
                    glyphs_missing,
                    glyphs_fallback,
                    // Giữ: lần shaping thật (công thật; lần phát lại thường trúng cache nên không shape) và byte font.
                    shapes: _,
                    font_bytes: _,
                    system_font_bytes: _,
                },
            // Không cộng: lượt trúng cache bố cục của lần dựng đầu đứng; lần phát lại tra lại mà không đếm.
            layout_cache_hits,
            // Giữ: font, cache bố cục (bố cục của lần dựng đầu được dùng lại), cấu hình, thế hệ chữ.
            fonts: _,
            swash: _,
            nesting: _,
            measured: _,
            loaded: _,
            app_faces: _,
            owner: _,
            config: _,
            generics: _,
            cache: _,
            font_bytes: _,
            max_font_bytes: _,
            has_system_fonts: _,
            generation: _,
            // Giữ: việc rasterize thật.
            #[cfg(test)]
                rasterized: _,
            #[cfg(test)]
                colr_rendered: _,
        } = self;
        TextReplayMark {
            glyphs_missing: *glyphs_missing,
            glyphs_fallback: *glyphs_fallback,
            layout_cache_hits: *layout_cache_hits,
        }
    }

    /// Trước một lần phát lại: phần khôi phục về `mark`; trả giá trị "không cộng" ngay trước lần phát lại cho
    /// [`Self::end_replay`].
    pub(crate) fn begin_replay(&mut self, mark: &TextReplayMark) -> TextReplayMark {
        let before = TextReplayMark {
            layout_cache_hits: self.layout_cache_hits,
            ..*mark
        };
        let TextReplayMark {
            glyphs_missing,
            glyphs_fallback,
            layout_cache_hits: _,
        } = *mark;
        self.stats.glyphs_missing = glyphs_missing;
        self.stats.glyphs_fallback = glyphs_fallback;
        before
    }

    /// Sau lần phát lại: phần "không cộng" về `before` (của [`Self::begin_replay`]).
    pub(crate) fn end_replay(&mut self, before: &TextReplayMark) {
        let TextReplayMark {
            layout_cache_hits,
            glyphs_missing: _,
            glyphs_fallback: _,
        } = *before;
        self.layout_cache_hits = layout_cache_hits;
    }
}

/// Phần của `TextSystem` mà lần phát lại nội dung lớp ở bộ vẽ trả về mốc trước lần dựng đầu (`glyphs_missing`,
/// `glyphs_fallback`) hoặc về giá trị ngay trước lần phát lại (`layout_cache_hits`: không cộng).
#[derive(Debug, Clone, Copy)]
pub(crate) struct TextReplayMark {
    glyphs_missing: u64,
    glyphs_fallback: u64,
    layout_cache_hits: u64,
}

#[cfg(test)]
mod bench_draw;
#[cfg(test)]
mod bench_first_use;
#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod colr_tests;
#[cfg(test)]
mod generation_tests;
#[cfg(test)]
mod sharpness_probe;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod weight_tests;
