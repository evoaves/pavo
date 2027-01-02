//! Kiểu của engine phải cho đúng số của `cosmic-text`: cách gom vị trí bút, bit của cờ, danh sách font.

use cosmic_text::{CacheKey, CacheKeyFlags};
use unicode_script::UnicodeScript;

use super::*;
use crate::text::glyph::{GlyphKey, SubpixelBin};
use crate::text::typeset::listed_families;
use crate::unicode::Script;

/// Mọi phần tám pixel (các mốc gom), số ngay cạnh mốc, và số rất lớn.
fn positions() -> impl Iterator<Item = f32> {
    let marks = (-40..=40).map(|i| i as f32 / 8.0);
    marks.flat_map(|v| [v.next_down(), v, v.next_up()]).chain([
        -0.0,
        1.0e9,
        -1.0e9,
        16_777_217.0,
        0.1,
        -0.1,
    ])
}

#[test]
fn pen_positions_are_binned_as_in_cosmic_text() {
    let flags = GlyphFlags::FAKE_ITALIC.with(GlyphFlags::PIXEL_FONT);
    let key = GlyphKey {
        font_id: FaceId(0),
        glyph_id: 7,
        font_size_bits: 0,
        x_bin: SubpixelBin::Zero,
        y_bin: SubpixelBin::Zero,
        font_weight: 450,
        flags,
    };
    for x in positions() {
        for y in [x, -x, 0.5] {
            let (ours, left, top) = key.at(13.3, (x, y));
            let (theirs, their_left, their_top) = CacheKey::new(
                fontdb::ID::dummy(),
                7,
                13.3,
                (x, y),
                fontdb::Weight(450),
                CacheKeyFlags::from_bits_retain(flags.bits()),
            );
            assert_eq!((left, top), (their_left, their_top), "{x} {y}");
            assert_eq!(ours.x_bin.as_float(), theirs.x_bin.as_float(), "{x}");
            assert_eq!(ours.y_bin.as_float(), theirs.y_bin.as_float(), "{y}");
            assert_eq!(ours.font_size_bits, theirs.font_size_bits);
        }
    }
}

#[test]
fn every_width_keeps_its_number() {
    for number in 1..=9 {
        assert_eq!(inner_width(FaceWidth(number)).to_number(), number);
    }
}

/// Danh sách font của hệ điều hành đang chạy test, cho mọi hệ chữ. Engine được thêm họ thay thế ở cuối.
#[test]
fn font_lists_are_those_of_cosmic_text() {
    let scripts = (0..=char::MAX as u32).filter_map(char::from_u32);
    let scripts: std::collections::HashSet<_> =
        scripts.map(|c| (Script::of(c), c.script())).collect();
    assert!(scripts.len() > 100);
    for locale in ["en-US", "ja", "ko", "zh-HK", "zh-TW", "zh-CN", "vi-VN"] {
        for &(script, theirs) in &scripts {
            let (listed, common) = listed_families(script, locale);
            let theirs = PlatformFallback.script_fallback(theirs, locale);
            assert!(listed.starts_with(theirs), "{script:?} {locale}");
            assert!(!theirs.is_empty() || listed.is_empty(), "{script:?}");
            assert!(cfg!(any(windows, target_os = "macos")) || listed == theirs);
            assert_eq!(common, PlatformFallback.common_fallback());
        }
    }
}
