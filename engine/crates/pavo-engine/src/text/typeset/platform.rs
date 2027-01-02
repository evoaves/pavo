//! Họ font mà mỗi hệ điều hành thường có cho từng hệ chữ. Các danh sách lấy từ cosmic-text 0.19 (MIT hoặc Apache-2.0), thêm
//! vài họ thay thế ở cuối danh sách của Windows và macOS.

use crate::text::store::Os;
use crate::unicode::Script;

/// Họ font cho mọi hệ chữ, dùng sau họ của hệ chữ đó.
pub(super) fn common_families(os: Os) -> &'static [&'static str] {
    match os {
        Os::Windows => &[
            "Segoe UI",
            "Segoe UI Emoji",
            "Segoe UI Symbol",
            "Segoe UI Historic",
        ],
        Os::Mac => &[
            ".SF NS",
            "Menlo",
            "Apple Color Emoji",
            "Geneva",
            "Arial Unicode MS",
        ],
        Os::Unix | Os::Ios => &[
            "Noto Sans",
            "DejaVu Sans",
            "FreeSans",
            "Noto Sans Mono",
            "DejaVu Sans Mono",
            "FreeMono",
            "Noto Sans Symbols",
            "Noto Sans Symbols2",
            "Noto Color Emoji",
        ],
        Os::Android | Os::Web => &[],
    }
}

/// Họ font không bao giờ dùng: font chỉ có hình thay cho ký tự thiếu.
pub(super) fn is_placeholder(os: Os, family: &str) -> bool {
    os == Os::Mac && family == ".LastResort"
}

/// Kiểu chữ Hán theo ngôn ngữ của người dùng.
#[derive(Clone, Copy)]
enum Han {
    Japan,
    Korea,
    HongKong,
    Taiwan,
    China,
}

impl Han {
    /// `locale` như `ja-JP`, `zh_TW.UTF-8` hay `zh-Hant-HK`.
    fn of(locale: &str) -> Self {
        let mut parts = locale.split(['-', '_', '.', '@']);
        let language = parts.next().unwrap_or_default().to_ascii_lowercase();
        let has = |name: &str| parts.clone().any(|part| part.eq_ignore_ascii_case(name));
        match &*language {
            "ja" => Self::Japan,
            "ko" => Self::Korea,
            "zh" if has("HK") || has("MO") => Self::HongKong,
            "zh" if has("TW") || has("Hant") => Self::Taiwan,
            _ => Self::China,
        }
    }

    fn families(self, os: Os) -> &'static [&'static str] {
        match (os, self) {
            // Họ đầu có thể không có: trên Windows vài font là phần cài thêm, và macOS chỉ tải PingFang khi có người cần.
            (Os::Windows, Self::Japan) => &["Yu Gothic", "Yu Gothic UI", "Meiryo", "MS Gothic"],
            (Os::Windows, Self::Korea) => &["Malgun Gothic"],
            (Os::Windows, Self::HongKong) => &["MingLiU_HKSCS", "Microsoft JhengHei UI"],
            (Os::Windows, Self::Taiwan) => &["Microsoft JhengHei UI", "PMingLiU"],
            (Os::Windows, Self::China) => &["Microsoft YaHei UI", "SimSun"],
            (Os::Mac, Self::Japan) => &["Hiragino Sans", "Hiragino Kaku Gothic ProN"],
            (Os::Mac, Self::Korea) => &["Apple SD Gothic Neo"],
            (Os::Mac, Self::HongKong) => &["PingFang HK", "Heiti TC"],
            (Os::Mac, Self::Taiwan) => &["PingFang TC", "Heiti TC"],
            (Os::Mac, Self::China) => &["PingFang SC", "Hiragino Sans GB", "Heiti SC"],
            (_, Self::Japan) => &["Noto Sans CJK JP"],
            (_, Self::Korea) => &["Noto Sans CJK KR"],
            (_, Self::HongKong) => &["Noto Sans CJK HK"],
            (_, Self::Taiwan) => &["Noto Sans CJK TC"],
            (_, Self::China) => &["Noto Sans CJK SC"],
        }
    }
}

/// Họ font cho `script`; rỗng khi không có gợi ý riêng.
pub(super) fn script_families(os: Os, script: Script, locale: &str) -> &'static [&'static str] {
    let table = match os {
        Os::Windows => WINDOWS,
        Os::Mac => MAC,
        Os::Unix | Os::Ios => UNIX,
        Os::Android | Os::Web => return &[],
    };
    match script {
        Script::Han => return Han::of(locale).families(os),
        Script::Bopomofo if matches!(os, Os::Unix | Os::Ios) => {
            return Han::of(locale).families(os);
        }
        Script::Hangul => return Han::Korea.families(os),
        Script::Hiragana | Script::Katakana => return Han::Japan.families(os),
        _ => {}
    }
    let found = table.iter().find(|(listed, _)| *listed == script);
    found.map_or(&[], |(_, families)| families)
}

type Table = &'static [(Script, &'static [&'static str])];

const WINDOWS: Table = &[
    (Script::Adlam, &["Ebrima"]),
    (Script::Bengali, &["Nirmala UI"]),
    (Script::Canadian_Aboriginal, &["Gadugi"]),
    (Script::Chakma, &["Nirmala UI"]),
    (Script::Cherokee, &["Gadugi"]),
    (Script::Devanagari, &["Nirmala UI"]),
    (Script::Ethiopic, &["Ebrima"]),
    (Script::Gujarati, &["Nirmala UI"]),
    (Script::Gurmukhi, &["Nirmala UI"]),
    (Script::Javanese, &["Javanese Text"]),
    (Script::Kannada, &["Nirmala UI"]),
    (Script::Khmer, &["Leelawadee UI"]),
    (Script::Lao, &["Leelawadee UI"]),
    (Script::Malayalam, &["Nirmala UI"]),
    (Script::Mongolian, &["Mongolian Baiti"]),
    (Script::Myanmar, &["Myanmar Text"]),
    (Script::Oriya, &["Nirmala UI"]),
    (Script::Sinhala, &["Nirmala UI"]),
    (Script::Tamil, &["Nirmala UI"]),
    (Script::Telugu, &["Nirmala UI"]),
    (Script::Thaana, &["MV Boli"]),
    (Script::Thai, &["Leelawadee UI"]),
    (Script::Tibetan, &["Microsoft Himalaya"]),
    (Script::Tifinagh, &["Ebrima"]),
    (Script::Vai, &["Ebrima"]),
    (Script::Yi, &["Microsoft Yi Baiti"]),
];

const MAC: Table = &[
    (Script::Adlam, &["Noto Sans Adlam"]),
    (Script::Arabic, &["Geeza Pro"]),
    (Script::Armenian, &["Noto Sans Armenian"]),
    (Script::Bengali, &["Bangla Sangam MN"]),
    (Script::Buhid, &["Noto Sans Buhid"]),
    (Script::Canadian_Aboriginal, &["Euphemia UCAS"]),
    (Script::Chakma, &["Noto Sans Chakma"]),
    (Script::Devanagari, &["Devanagari Sangam MN"]),
    (Script::Ethiopic, &["Kefa"]),
    (Script::Gothic, &["Noto Sans Gothic"]),
    (Script::Grantha, &["Grantha Sangam MN"]),
    (Script::Gujarati, &["Gujarati Sangam MN"]),
    (Script::Gurmukhi, &["Gurmukhi Sangam MN"]),
    (Script::Hanunoo, &["Noto Sans Hanunoo"]),
    (Script::Hebrew, &["Arial", "Arial Hebrew"]),
    (Script::Javanese, &["Noto Sans Javanese"]),
    (Script::Kannada, &["Noto Sans Kannada"]),
    (Script::Khmer, &["Khmer Sangam MN"]),
    (Script::Lao, &["Lao Sangam MN"]),
    (Script::Malayalam, &["Malayalam Sangam MN"]),
    (Script::Mongolian, &["Noto Sans Mongolian"]),
    (Script::Myanmar, &["Noto Sans Myanmar"]),
    (Script::Oriya, &["Noto Sans Oriya"]),
    (Script::Sinhala, &["Sinhala Sangam MN"]),
    (Script::Syriac, &["Noto Sans Syriac"]),
    (Script::Tagalog, &["Noto Sans Tagalog"]),
    (Script::Tagbanwa, &["Noto Sans Tagbanwa"]),
    (Script::Tai_Le, &["Noto Sans Tai Le"]),
    (Script::Tai_Tham, &["Noto Sans Tai Tham"]),
    (Script::Tai_Viet, &["Noto Sans Tai Viet"]),
    (Script::Tamil, &["InaiMathi"]),
    (Script::Telugu, &["Telugu Sangam MN"]),
    (Script::Thaana, &["Noto Sans Thaana"]),
    (Script::Thai, &["Ayuthaya"]),
    (Script::Tibetan, &["Kailasa"]),
    (Script::Tifinagh, &["Noto Sans Tifinagh"]),
    (Script::Vai, &["Noto Sans Vai"]),
    (Script::Yi, &["Noto Sans Yi", "PingFang SC"]),
];

const UNIX: Table = &[
    (
        Script::Adlam,
        &["Noto Sans Adlam", "Noto Sans Adlam Unjoined"],
    ),
    (Script::Arabic, &["Noto Sans Arabic"]),
    (Script::Armenian, &["Noto Sans Armenian"]),
    (Script::Bengali, &["Noto Sans Bengali"]),
    (Script::Braille, &["FreeMono"]),
    (Script::Buhid, &["Noto Sans Buhid"]),
    (Script::Chakma, &["Noto Sans Chakma"]),
    (Script::Cherokee, &["Noto Sans Cherokee"]),
    (Script::Deseret, &["Noto Sans Deseret"]),
    (Script::Devanagari, &["Noto Sans Devanagari"]),
    (Script::Ethiopic, &["Noto Sans Ethiopic"]),
    (Script::Georgian, &["Noto Sans Georgian"]),
    (Script::Gothic, &["Noto Sans Gothic"]),
    (Script::Grantha, &["Noto Sans Grantha"]),
    (Script::Gujarati, &["Noto Sans Gujarati"]),
    (Script::Gurmukhi, &["Noto Sans Gurmukhi"]),
    (Script::Hanunoo, &["Noto Sans Hanunoo"]),
    (Script::Hebrew, &["Noto Sans Hebrew"]),
    (Script::Javanese, &["Noto Sans Javanese"]),
    (Script::Kannada, &["Noto Sans Kannada"]),
    (Script::Khmer, &["Noto Sans Khmer"]),
    (Script::Lao, &["Noto Sans Lao"]),
    (Script::Malayalam, &["Noto Sans Malayalam"]),
    (Script::Mongolian, &["Noto Sans Mongolian"]),
    (Script::Myanmar, &["Noto Sans Myanmar"]),
    (Script::Oriya, &["Noto Sans Oriya"]),
    (Script::Runic, &["Noto Sans Runic"]),
    (Script::Sinhala, &["Noto Sans Sinhala"]),
    (Script::Syriac, &["Noto Sans Syriac"]),
    (Script::Tagalog, &["Noto Sans Tagalog"]),
    (Script::Tagbanwa, &["Noto Sans Tagbanwa"]),
    (Script::Tai_Le, &["Noto Sans Tai Le"]),
    (Script::Tai_Tham, &["Noto Sans Tai Tham"]),
    (Script::Tai_Viet, &["Noto Sans Tai Viet"]),
    (Script::Tamil, &["Noto Sans Tamil"]),
    (Script::Telugu, &["Noto Sans Telugu"]),
    (Script::Thaana, &["Noto Sans Thaana"]),
    (Script::Thai, &["Noto Sans Thai"]),
    (Script::Tibetan, &["Noto Serif Tibetan"]),
    (Script::Tifinagh, &["Noto Sans Tifinagh"]),
    (Script::Vai, &["Noto Sans Vai"]),
    (Script::Yi, &["Noto Sans Yi", "Noto Sans CJK SC"]),
];
