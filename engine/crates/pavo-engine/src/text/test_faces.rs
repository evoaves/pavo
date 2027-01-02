//! Sửa thông tin mặt font trong kho, cho test: họ nhiều tên, họ lớn, mặt font thiếu hay trùng.

use super::FontStyle;
use super::face::{Face, FaceId, FaceWidth};
use super::fonts::Fonts;
use super::store::FaceInfo;

impl FaceWidth {
    pub(super) const CONDENSED: Self = Self(3);
}

/// Bản sao sửa được của một mặt font: thông tin riêng, dữ liệu dùng chung.
#[derive(Clone)]
pub(super) struct FaceRecord {
    info: FaceInfo,
    /// Mặt font cho dữ liệu; `None` thì không có dữ liệu.
    source: Option<FaceId>,
}

impl FaceRecord {
    /// Mặt font không có dữ liệu.
    pub(super) fn new(family: &str, weight: u16, monospaced: bool) -> Self {
        let info = FaceInfo {
            index: 0,
            families: vec![family.into()],
            post_script_name: family.into(),
            weight,
            style: FontStyle::Normal,
            width: FaceWidth::NORMAL.0,
            monospaced,
            colour: false,
        };
        Self { info, source: None }
    }

    pub(super) fn view(&self) -> Face<'_> {
        Face::of(FaceId(u32::MAX), &self.info)
    }

    pub(super) fn set_families(&mut self, names: &[&str]) {
        self.info.families = names.iter().map(|name| (*name).to_owned()).collect();
    }

    pub(super) fn set_post_script_name(&mut self, name: &str) {
        self.info.post_script_name = name.into();
    }

    pub(super) fn set_weight(&mut self, weight: u16) {
        self.info.weight = weight;
    }

    pub(super) fn set_style(&mut self, style: FontStyle) {
        self.info.style = style;
    }

    pub(super) fn set_width(&mut self, width: FaceWidth) {
        self.info.width = width.0;
    }
}

impl Fonts {
    pub(super) fn record(&self, id: FaceId) -> FaceRecord {
        FaceRecord {
            info: self.store.info(id).unwrap().clone(),
            source: Some(id),
        }
    }

    /// Mặt font đầu tiên của kho.
    pub(super) fn first_record(&self) -> FaceRecord {
        self.record(self.faces().next().unwrap().id)
    }

    /// Thêm một mặt font, với mã mới.
    pub(super) fn push(&mut self, record: FaceRecord) -> FaceId {
        let id = self.store.push(record.info, record.source);
        self.changed();
        id
    }

    pub(super) fn remove(&mut self, id: FaceId) {
        self.store.remove(id);
        self.changed();
    }

    /// Cho `id` mang đúng các tên họ của `sibling`; mặt font có mã mới.
    pub(super) fn move_to_family_of(&mut self, id: FaceId, sibling: FaceId) -> FaceId {
        let mut record = self.record(id);
        record.info.families = self.record(sibling).info.families;
        self.remove(id);
        self.push(record)
    }

    /// Dàn chữ bằng `cosmic-text`, làm mốc để so.
    pub(super) fn use_legacy(&mut self, locale: &str) {
        self.legacy = Some(super::cosmic::Layouter::new(locale.into()));
    }
}

/// Dãy số giả ngẫu nhiên, hạt giống cố định.
pub(super) struct Random(pub(super) u64);

impl Random {
    pub(super) fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % limit
    }

    pub(super) fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// Các font của bộ test, theo thứ tự tên.
pub(super) fn test_fonts() -> Vec<Vec<u8>> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fonts");
    let entries = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    let mut paths: Vec<_> = entries
        .filter(|path| path.extension().is_some_and(|e| e == "ttf"))
        .collect();
    paths.sort();
    assert!(paths.len() >= 15, "{}", paths.len());
    paths
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect()
}
