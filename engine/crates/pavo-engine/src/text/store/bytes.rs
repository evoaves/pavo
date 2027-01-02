//! Dữ liệu của một tệp font, đọc dần. Vùng nhớ dài bằng tệp và toàn số 0; phần nào được xin thì mới đọc vào đúng chỗ của nó,
//! nên các bộ đọc font thấy tệp như đã đọc trọn. Ai cần byte nào phải xin trước ([`FontBytes::load`]).

use std::fs::{File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::ops::{Deref, Range};
use std::path::Path;
use std::sync::{PoisonError, RwLock, RwLockReadGuard};
use std::time::SystemTime;

/// Tệp font lớn hơn cỡ này không được đọc.
const MAX_FILE: u64 = 512 << 20;
/// Tệp không lớn hơn cỡ này được đọc trọn: đọc nhiều lần không đáng.
const WHOLE: usize = 2 << 20;
/// Mỗi lần đọc lấy trọn các khối cỡ này.
const BLOCK: usize = 4 << 10;

pub(in crate::text) struct FontBytes(Held);

enum Held {
    /// Cả tệp: không ai sửa nữa nên đọc không cần khoá.
    Whole(Vec<u8>),
    Parts(RwLock<Parts>),
}

pub(in crate::text) struct Parts {
    data: Vec<u8>,
    rest: Rest,
}

/// Phần của tệp chưa đọc.
struct Rest {
    file: File,
    stamp: Stamp,
    /// Khối nào đã đọc.
    read: Vec<bool>,
    loaded: usize,
    /// Tệp đã bị sửa hay không đọc được nữa: dữ liệu này không dùng tiếp được.
    stale: bool,
}

/// Cỡ và lúc sửa của tệp khi mở.
#[derive(PartialEq)]
struct Stamp(u64, Option<SystemTime>);

impl Stamp {
    fn of(metadata: &Metadata) -> Self {
        Self(metadata.len(), metadata.modified().ok())
    }
}

/// Quyền đọc dữ liệu. Không xin thêm phần nào ([`FontBytes::load`]) khi còn giữ nó.
pub(in crate::text) enum Bytes<'a> {
    Whole(&'a [u8]),
    Parts(RwLockReadGuard<'a, Parts>),
}

impl Deref for Bytes<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Whole(data) => data,
            Self::Parts(parts) => &parts.data,
        }
    }
}

impl FontBytes {
    pub(super) fn whole(data: Vec<u8>) -> Self {
        Self(Held::Whole(data))
    }

    /// Tệp `path`: đọc trọn khi nhỏ, không thì chưa đọc gì. `None` khi không đọc được hay tệp quá lớn.
    pub(super) fn open(path: &Path) -> Option<Self> {
        Self::open_with(path, WHOLE)
    }

    pub(in crate::text) fn open_with(path: &Path, whole: usize) -> Option<Self> {
        let file = File::open(path).ok()?;
        let stamp = Stamp::of(&file.metadata().ok()?);
        if stamp.0 > MAX_FILE {
            return None;
        }
        let len = usize::try_from(stamp.0).ok()?;
        if len <= whole {
            let mut data = Vec::with_capacity(len);
            // `take`: tệp có thể đang dài ra.
            file.take(stamp.0).read_to_end(&mut data).ok()?;
            return Some(Self::whole(data));
        }
        let rest = Rest {
            file,
            stamp,
            read: vec![false; len.div_ceil(BLOCK)],
            loaded: 0,
            stale: false,
        };
        let data = vec![0; len];
        Some(Self(Held::Parts(RwLock::new(Parts { data, rest }))))
    }

    fn parts(&self) -> Option<RwLockReadGuard<'_, Parts>> {
        match &self.0 {
            Held::Whole(_) => None,
            Held::Parts(parts) => Some(parts.read().unwrap_or_else(PoisonError::into_inner)),
        }
    }

    pub(in crate::text) fn bytes(&self) -> Bytes<'_> {
        match &self.0 {
            Held::Whole(data) => Bytes::Whole(data),
            Held::Parts(parts) => {
                Bytes::Parts(parts.read().unwrap_or_else(PoisonError::into_inner))
            }
        }
    }

    /// Cả tệp được đọc ngay khi mở: không phải xin phần nào.
    pub(in crate::text) fn is_whole(&self) -> bool {
        matches!(self.0, Held::Whole(_))
    }

    /// Dữ liệu này không dùng tiếp được: tệp đã đổi trên đĩa.
    pub(in crate::text) fn is_stale(&self) -> bool {
        self.parts().is_some_and(|parts| parts.rest.stale)
    }

    /// Số byte đã đọc.
    pub(super) fn loaded(&self) -> usize {
        match self.parts() {
            Some(parts) => parts.rest.loaded,
            None => self.len(),
        }
    }

    /// Cỡ của tệp, tức là của vùng địa chỉ.
    pub(super) fn len(&self) -> usize {
        self.bytes().len()
    }

    /// Đọc các khoảng `ranges` nếu chưa có; phần nằm ngoài tệp bị bỏ qua. `false` khi tệp đã đổi hay không đọc được, và từ đó
    /// trở đi.
    pub(in crate::text) fn load(&self, ranges: impl IntoIterator<Item = Range<usize>>) -> bool {
        let Held::Parts(parts) = &self.0 else {
            return true;
        };
        // Xếp theo chỗ bắt đầu để mỗi khối chỉ được xem một lần: một font hỏng có thể xin hàng chục nghìn khoảng dài chồng nhau.
        let mut ranges: Vec<_> = ranges.into_iter().collect();
        ranges.sort_unstable_by_key(|range| range.start);
        let mut done = 0;
        for range in &mut ranges {
            range.start = range.start.max(done);
            done = done.max(range.end);
        }
        // Chỉ đợi được khi luồng khác giữ quyền đọc; chính luồng này mà còn giữ thì sẽ đợi mãi, nên không đợi.
        let Ok(mut parts) = parts.try_write() else {
            debug_assert!(false, "còn người đang đọc");
            return false;
        };
        let Parts { data, rest } = &mut *parts;
        let fine = !rest.stale && ranges.into_iter().all(|range| rest.fill(data, range));
        rest.stale = !fine;
        fine
    }

    /// Đọc phần còn lại của tệp.
    #[cfg(any(test, feature = "legacy-text"))]
    pub(in crate::text) fn load_all(&self) -> bool {
        let len = self.len();
        self.load(std::iter::once(0..len))
    }
}

impl Rest {
    fn fill(&mut self, data: &mut [u8], range: Range<usize>) -> bool {
        let end = range.end.min(data.len());
        if range.start >= end {
            return true;
        }
        let blocks = range.start / BLOCK..end.div_ceil(BLOCK);
        let mut at = blocks.start;
        while at < blocks.end {
            if self.read[at] {
                at += 1;
                continue;
            }
            let missing = self.read[at..blocks.end].iter().take_while(|read| !**read);
            let next = at + missing.count();
            let bytes = at * BLOCK..(next * BLOCK).min(data.len());
            if !self.read_at(bytes.start, &mut data[bytes.clone()]) {
                return false;
            }
            self.loaded += bytes.len();
            self.read[at..next].fill(true);
            at = next;
        }
        true
    }

    /// Đọc đầy `out` từ vị trí `at`. `false` khi tệp không còn là tệp lúc mở.
    fn read_at(&mut self, at: usize, out: &mut [u8]) -> bool {
        let file = &mut self.file;
        let read = file.seek(SeekFrom::Start(at as u64)).is_ok() && file.read_exact(out).is_ok();
        // Hỏi sau khi đọc: sửa trong lúc đọc cũng bị thấy.
        read && (file.metadata()).is_ok_and(|metadata| Stamp::of(&metadata) == self.stamp)
    }
}

#[cfg(test)]
mod tests;
