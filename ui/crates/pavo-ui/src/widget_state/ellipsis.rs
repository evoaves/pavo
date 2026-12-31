//! Bộ nhớ đệm của chữ đã cắt bằng "…" ([`Cuts`]): khung vẽ lại mà chữ, kiểu chữ và chỗ không đổi thì không đo lại. Cách cắt ở
//! `widgets::label::ellipsis`; `runtime` chỉ giữ bảng.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::components::TextOverflow;
use crate::engine::text::TextStyle;

/// Đầu vào của một lần cắt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cut<'a> {
    pub(crate) text: &'a str,
    pub(crate) style: &'a TextStyle,
    /// Chỗ cho chữ, dp.
    pub(crate) avail: f32,
    pub(crate) overflow: TextOverflow,
}

#[derive(Debug, Clone)]
struct Entry {
    text: String,
    style: TextStyle,
    avail: f32,
    overflow: TextOverflow,
    /// `None`: chữ vừa chỗ, vẽ nguyên.
    shown: Option<String>,
    /// Lượt vẽ gần nhất đã dùng mục này.
    pass: u64,
}

impl Entry {
    fn answers(&self, cut: &Cut<'_>) -> bool {
        let own = Cut {
            text: &self.text,
            style: &self.style,
            avail: self.avail,
            overflow: self.overflow,
        };
        own == *cut
    }
}

#[derive(Debug, Clone, Default)]
struct Table {
    /// Thế hệ chữ và loại bản đo (danh nghĩa hay của host) của mọi mục.
    source: (u64, bool),
    pass: u64,
    entries: HashMap<u64, Entry>,
}

/// Các chữ đã cắt của lượt vẽ này và lượt trước. Nằm dưới `Mutex` vì `paint` chỉ nhận `&UiRuntime`; khoá không bao giờ được giữ
/// khi đo. Không có phần tử nào bật "…" thì bảng rỗng và không cấp phát.
#[derive(Debug, Default)]
pub(crate) struct Cuts(Mutex<Table>);

impl Clone for Cuts {
    fn clone(&self) -> Self {
        Self(Mutex::new(self.table().clone()))
    }
}

impl Cuts {
    fn table(&self) -> MutexGuard<'_, Table> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Đầu một lượt vẽ: bỏ mọi mục khi nguồn đo đổi, không thì bỏ các mục mà lượt trước không dùng.
    pub(crate) fn begin(&self, source: (u64, bool)) {
        let mut table = self.table();
        if table.source != source {
            table.source = source;
            table.entries.clear();
        }
        let last = table.pass;
        table.entries.retain(|_, entry| entry.pass == last);
        table.pass = last.wrapping_add(1);
    }

    /// Kết quả của `cut`: đã nhớ, hoặc từ `make` (rồi nhớ). Hai chữ trùng mã băm chỉ thay chỗ nhau.
    pub(crate) fn get(
        &self,
        cut: Cut<'_>,
        make: impl FnOnce() -> Option<String>,
    ) -> Option<String> {
        let mut hasher = DefaultHasher::new();
        cut.text.hash(&mut hasher);
        (cut.avail.to_bits(), cut.style.size.to_bits(), cut.overflow).hash(&mut hasher);
        let key = hasher.finish();
        {
            let mut table = self.table();
            let pass = table.pass;
            if let Some(entry) = table.entries.get_mut(&key).filter(|e| e.answers(&cut)) {
                entry.pass = pass;
                return entry.shown.clone();
            }
        }
        let shown = make();
        let mut table = self.table();
        let entry = Entry {
            text: cut.text.to_owned(),
            style: *cut.style,
            avail: cut.avail,
            overflow: cut.overflow,
            shown: shown.clone(),
            pass: table.pass,
        };
        table.entries.insert(key, entry);
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: TextStyle = TextStyle::new(14.0);

    fn ask(cuts: &Cuts, text: &str, answer: &str) -> Option<String> {
        let cut = Cut {
            text,
            style: &STYLE,
            avail: 10.0,
            overflow: TextOverflow::Ellipsis,
        };
        cuts.get(cut, || Some(answer.to_owned()))
    }

    #[test]
    fn an_answer_lasts_until_the_source_changes_or_a_frame_does_not_ask() {
        let cuts = Cuts::default();
        cuts.begin((1, false));
        assert_eq!(ask(&cuts, "a", "1").as_deref(), Some("1"));
        cuts.begin((1, false));
        assert_eq!(ask(&cuts, "a", "2").as_deref(), Some("1"), "nhớ");
        cuts.begin((2, false));
        assert_eq!(ask(&cuts, "a", "3").as_deref(), Some("3"), "font đổi");
        cuts.begin((2, true));
        assert_eq!(ask(&cuts, "a", "4").as_deref(), Some("4"), "bản đo khác");
        cuts.begin((2, true));
        cuts.begin((2, true));
        assert_eq!(cuts.table().entries.len(), 0, "một khung không hỏi");
    }
}
