//! Kiểu của engine cho mặt font: mã, họ, độ giãn và thông tin đọc từ chính font.

use super::FontStyle;
use super::store::FaceInfo;

/// Mã của một mặt font trong một kho, theo thứ tự nạp. Không được dùng lại khi mặt font bị bỏ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct FaceId(pub(super) u32);

/// Độ giãn của mặt font theo bảng OS/2, từ 1 (hẹp nhất) tới 9.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct FaceWidth(pub(super) u16);

impl FaceWidth {
    pub(super) const NORMAL: Self = Self(5);
}

/// Họ font để tìm mặt font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Family<'a> {
    SansSerif,
    Serif,
    Monospace,
    Name(&'a str),
}

/// Thông tin của một mặt font trong kho, đọc từ chính font.
#[derive(Clone, Copy)]
pub(super) struct Face<'a> {
    pub(super) id: FaceId,
    /// Số thứ tự trong tệp nhiều font.
    pub(super) index: u32,
    pub(super) weight: u16,
    pub(super) style: FontStyle,
    pub(super) width: FaceWidth,
    pub(super) monospaced: bool,
    names: &'a [String],
}

impl<'a> Face<'a> {
    pub(super) fn of(id: FaceId, info: &'a FaceInfo) -> Self {
        Self {
            id,
            index: info.index,
            weight: info.weight,
            style: info.style,
            width: FaceWidth(info.width),
            monospaced: info.monospaced,
            names: &info.families,
        }
    }

    /// Mọi tên họ của mặt font, tên tiếng Anh trước nếu có.
    pub(super) fn families(&self) -> impl Iterator<Item = &'a str> + use<'a> {
        self.names.iter().map(String::as_str)
    }

    /// Tên họ chính.
    pub(super) fn family(&self) -> Option<&'a str> {
        self.families().next()
    }
}
