//! Bảng tên họ font dùng chung của tiến trình, cho danh sách font dự phòng của app.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use crate::error::Error;

/// Số tên họ font tối đa trong bảng tên dùng chung của tiến trình (xem `Interner`).
const MAX_INTERNED_NAMES: usize = 4096;

/// Độ dài tối đa (byte) của một tên họ font được đưa vào danh sách dự phòng.
const MAX_FAMILY_NAME: usize = 256;

/// Danh sách dự phòng giữ tên họ dạng `&'static str` (bộ dàn cũ của feature `legacy-text` cần vậy), nên tên phải sống suốt đời tiến
/// trình. Bảng này có TRẦN cả số tên lẫn độ dài tên: bộ nhớ rò tối đa
/// `MAX_INTERNED_NAMES * MAX_FAMILY_NAME` byte bất kể app nạp bao nhiêu tên font, thay vì tăng vô
/// hạn theo tên do người dùng cấp. Mỗi tên chỉ cấp phát một lần.
struct Interner {
    names: HashSet<&'static str>,
    cap: usize,
}

impl Interner {
    fn new(cap: usize) -> Self {
        Self {
            names: HashSet::new(),
            cap,
        }
    }

    fn intern(&mut self, name: &str) -> Result<&'static str, Error> {
        if let Some(existing) = self.names.get(name) {
            return Ok(existing);
        }
        if name.len() > MAX_FAMILY_NAME {
            return Err(Error::Budget(format!(
                "font family name longer than {MAX_FAMILY_NAME} bytes"
            )));
        }
        if self.names.len() >= self.cap {
            return Err(Error::Budget(format!(
                "more than {} distinct font family names in fallback lists",
                self.cap
            )));
        }
        let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
        self.names.insert(leaked);
        Ok(leaked)
    }
}

pub(super) fn intern(name: &str) -> Result<&'static str, Error> {
    static NAMES: Mutex<Option<Interner>> = Mutex::new(None);
    let mut guard = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    guard
        .get_or_insert_with(|| Interner::new(MAX_INTERNED_NAMES))
        .intern(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interner_is_bounded_when_fed_ten_thousand_distinct_names() {
        let mut interner = Interner::new(64);
        let mut ok = 0;
        for i in 0..10_000 {
            if interner.intern(&format!("family-{i}")).is_ok() {
                ok += 1;
            }
        }
        assert_eq!(ok, 64);
        assert_eq!(interner.names.len(), 64);
        // Tên đã có vẫn tra được; tên quá dài bị từ chối ngay cả khi bảng còn chỗ.
        assert!(interner.intern("family-0").is_ok());
        let mut roomy = Interner::new(64);
        assert!(roomy.intern(&"x".repeat(MAX_FAMILY_NAME + 1)).is_err());
        assert!(roomy.intern(&"x".repeat(MAX_FAMILY_NAME)).is_ok());
    }

    #[test]
    fn interning_the_same_name_twice_allocates_once() {
        let mut interner = Interner::new(8);
        let a = interner.intern("Same").unwrap();
        let b = interner.intern("Same").unwrap();
        assert!(std::ptr::eq(a, b));
        assert_eq!(interner.names.len(), 1);
    }
}
