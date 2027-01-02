//! Kho font của engine (ADR 0034): tìm font của máy, đọc thông tin từng mặt font, chọn mặt font theo họ và kiểu, và đọc dữ
//! liệu font khi cần.
//!
//! - Quét chỉ đọc thư mục bảng và vài bảng nhỏ của mỗi tệp (`sfnt.rs`).
//! - Hỏi một mặt font có ký tự nào thì chỉ đọc bảng `cmap` và vài bảng nhỏ nữa (`facts.rs`).
//! - Dữ liệu của một tệp được đọc vào bộ nhớ khi có người dùng, tệp lớn thì chỉ phần được dùng (`bytes.rs`), không ánh xạ
//!   tệp: tệp bị cắt ngắn hay bị sửa trong lúc chạy không làm sập tiến trình.

use std::collections::{HashSet, VecDeque};
use std::fs::{self, File, ReadDir};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, Weak};

use super::FontStyle;
use super::face::{Face, FaceId, Family};
use super::font::FaceAttrs;

mod bytes;
mod facts;
mod fontconfig;
mod places;
mod sfnt;
#[cfg(test)]
pub(super) mod tests;
pub(super) use bytes::{Bytes, FontBytes};
pub(super) use facts::Facts;
pub(super) use places::Os;
pub(super) use sfnt::FaceInfo;

/// Trần mặc định của dữ liệu font mà kho giữ sẵn. Tệp dùng gần nhất luôn được giữ, dù lớn hơn.
const KEEP_BYTES: usize = 64 << 20;
/// Trần của tổng cỡ các tệp đó, kể cả phần chưa đọc: có hệ điều hành tính cả vùng nhớ chưa chạm tới.
const KEEP_SPACE: usize = 256 << 20;

/// Một mặt font trong kho. Không có tên họ nào: mặt font đã bị bỏ (chỉ trong test), mã của nó không được dùng lại.
struct Stored {
    file: usize,
    info: FaceInfo,
    /// Đọc khi có người hỏi lần đầu.
    facts: OnceLock<Facts>,
}

enum Source {
    File(PathBuf),
    Memory(Arc<FontBytes>),
}

struct FontFile {
    source: Source,
    /// Dữ liệu đã đọc mà kho hay người khác còn giữ: hai người dùng cùng lúc không đọc tệp hai lần.
    live: Weak<FontBytes>,
}

pub(super) struct Store {
    files: Vec<FontFile>,
    faces: Vec<Stored>,
    /// Số mặt font của hệ điều hành; chúng đứng đầu `faces`.
    system_faces: usize,
    /// Dữ liệu giữ sẵn, mới dùng trước.
    kept: VecDeque<(usize, Arc<FontBytes>)>,
    keep_bytes: usize,
    /// Tệp nhỏ cũng chỉ được đọc từng phần.
    #[cfg(test)]
    in_parts: bool,
    /// Có tệp vừa ra khỏi `kept` (xem [`Self::take_dropped`]).
    dropped: bool,
    sans_serif: String,
    serif: String,
    monospace: String,
}

impl Store {
    /// Không có font nào.
    pub(super) fn empty() -> Self {
        Self {
            files: Vec::new(),
            faces: Vec::new(),
            system_faces: 0,
            kept: VecDeque::new(),
            keep_bytes: KEEP_BYTES,
            #[cfg(test)]
            in_parts: false,
            dropped: false,
            sans_serif: "Arial".into(),
            serif: "Times New Roman".into(),
            monospace: "Courier New".into(),
        }
    }

    /// Font của hệ điều hành.
    pub(super) fn of_system() -> Self {
        let mut store = Self {
            sans_serif: "Open Sans".into(),
            serif: "DejaVu Serif".into(),
            monospace: "Noto Sans Mono".into(),
            ..Self::empty()
        };
        let var = |name: &str| std::env::var_os(name);
        store.load_dirs(places::font_dirs(places::Os::current(), &var));
        store.system_faces = store.faces.len();
        store
    }

    /// Thêm mọi font trong các thư mục `dirs` và thư mục con. Mỗi tệp chỉ được nạp một lần trong một lần gọi, dù có nhiều
    /// đường dẫn tới nó.
    pub(super) fn load_dirs(&mut self, dirs: impl IntoIterator<Item = PathBuf>) {
        let mut seen = HashSet::new();
        for dir in dirs {
            walk(&dir, &mut seen, &mut |path| {
                if let Ok(file) = File::open(&path) {
                    self.add(Source::File(path), sfnt::read_faces(file));
                }
            });
        }
    }

    /// Thêm mọi mặt font của một tệp đã ở trong bộ nhớ; dữ liệu hỏng thì không thêm gì.
    pub(super) fn load_data(&mut self, data: Vec<u8>) {
        let faces = sfnt::read_faces(Cursor::new(&data));
        self.add(Source::Memory(Arc::new(FontBytes::whole(data))), faces);
    }

    fn add(&mut self, source: Source, faces: Vec<FaceInfo>) {
        if faces.is_empty() {
            return;
        }
        let file = self.files.len();
        self.files.push(FontFile {
            source,
            live: Weak::new(),
        });
        self.faces.extend(faces.into_iter().map(|info| Stored {
            file,
            info,
            facts: OnceLock::new(),
        }));
    }

    /// Thêm một mặt font lấy dữ liệu từ mặt font `source`, hay không có dữ liệu.
    #[cfg(test)]
    pub(super) fn push(&mut self, info: FaceInfo, source: Option<FaceId>) -> FaceId {
        match source {
            Some(id) => self.faces.push(Stored {
                file: self.faces[id.0 as usize].file,
                info,
                facts: OnceLock::new(),
            }),
            None => {
                let nothing = Arc::new(FontBytes::whole(Vec::new()));
                self.add(Source::Memory(nothing), vec![info]);
            }
        }
        FaceId(self.faces.len() as u32 - 1)
    }

    #[cfg(test)]
    pub(super) fn remove(&mut self, id: FaceId) {
        self.faces[id.0 as usize].info.families.clear();
    }

    pub(super) fn faces(&self) -> impl Iterator<Item = Face<'_>> {
        let faces = (0..).zip(&self.faces);
        faces
            .filter(|(_, face)| !face.info.families.is_empty())
            .map(|(id, face)| Face::of(FaceId(id), &face.info))
    }

    pub(super) fn face(&self, id: FaceId) -> Option<Face<'_>> {
        let info = self.info(id)?;
        (!info.families.is_empty()).then(|| Face::of(id, info))
    }

    fn stored(&self, id: FaceId) -> Option<&Stored> {
        self.faces.get(id.0 as usize)
    }

    pub(super) fn info(&self, id: FaceId) -> Option<&FaceInfo> {
        Some(&self.stored(id)?.info)
    }

    /// Mặt font `id` là của hệ điều hành, không phải do app nạp.
    pub(super) fn is_system(&self, id: FaceId) -> bool {
        (id.0 as usize) < self.system_faces
    }

    /// Đường dẫn của tệp chứa mặt font `id`; `None` nếu font được nạp từ bộ nhớ.
    #[cfg(any(test, feature = "legacy-text"))]
    pub(super) fn path(&self, id: FaceId) -> Option<&Path> {
        match &self.files[self.stored(id)?.file].source {
            Source::File(path) => Some(path),
            Source::Memory(_) => None,
        }
    }

    /// Dữ liệu mà mặt font `id` được nạp từ đó, khi nó không nằm trong tệp.
    #[cfg(any(test, feature = "legacy-text"))]
    pub(super) fn loaded(&self, id: FaceId) -> Option<Arc<Vec<u8>>> {
        match &self.files[self.stored(id)?.file].source {
            Source::File(_) => None,
            Source::Memory(data) => Some(Arc::new(data.bytes().to_vec())),
        }
    }

    /// Các ký tự và trục độ đậm của mặt font `id`. Chưa có trong bộ nhớ thì chỉ đọc vài bảng của tệp, không đọc cả tệp.
    pub(super) fn facts(&self, id: FaceId) -> Option<&Facts> {
        let face = self.stored(id)?;
        Some(face.facts.get_or_init(|| {
            let file = &self.files[face.file];
            let held = match &file.source {
                Source::Memory(data) => Some(data.clone()),
                // Tệp lớn mới đọc một phần: phần cần ở đây có thể chưa có.
                Source::File(_) => file.live.upgrade().filter(|data| data.is_whole()),
            };
            let facts = match (held, &file.source) {
                (Some(data), _) => Facts::read(&data.bytes(), face.info.index),
                (None, Source::File(path)) => File::open(path)
                    .ok()
                    .and_then(|file| sfnt::extract(file, face.info.index, &facts::TABLES))
                    .and_then(|font| Facts::read(&font, 0)),
                (None, Source::Memory(_)) => None,
            };
            facts.unwrap_or_default()
        }))
    }

    /// Tổng byte của các tệp font: cỡ tệp, hoặc dữ liệu nạp từ bộ nhớ.
    pub(super) fn source_bytes(&self) -> u64 {
        let size = |file: &FontFile| match &file.source {
            Source::File(path) => fs::metadata(path).map_or(0, |m| m.len()),
            Source::Memory(data) => data.len() as u64,
        };
        self.files.iter().map(size).sum()
    }

    /// Tệp chứa mặt font `id`, mở từ đĩa nếu chưa có trong bộ nhớ hay đã đổi trên đĩa. `None` khi không đọc được.
    pub(super) fn data(&mut self, id: FaceId) -> Option<Arc<FontBytes>> {
        let index = self.stored(id)?.file;
        if let Some((front, data)) = self.kept.front()
            && *front == index
            && !data.is_stale()
        {
            return Some(data.clone());
        }
        let file = &mut self.files[index];
        let path = match &file.source {
            Source::Memory(data) => return Some(data.clone()),
            Source::File(path) => path,
        };
        let data = match file.live.upgrade().filter(|data| !data.is_stale()) {
            Some(data) => data,
            #[cfg(test)]
            None if self.in_parts => Arc::new(FontBytes::open_with(path, 0)?),
            None => Arc::new(FontBytes::open(path)?),
        };
        file.live = Arc::downgrade(&data);
        self.kept.retain(|(kept, _)| *kept != index);
        self.kept.push_front((index, data.clone()));
        let (mut left, mut space) = (self.keep_bytes, KEEP_SPACE);
        let fits = self.kept.iter().map_while(|(_, data)| {
            left = left.checked_sub(data.loaded())?;
            space = space.checked_sub(data.len())?;
            Some(())
        });
        let keep = fits.count().max(1);
        self.dropped |= keep < self.kept.len();
        self.kept.truncate(keep);
        Some(data)
    }

    #[cfg(test)]
    pub(super) fn read_in_parts(&mut self) {
        self.in_parts = true;
    }

    /// Từ lần hỏi trước, có tệp nào ra khỏi phần giữ sẵn không: ai còn giữ dữ liệu của nó thì nên buông ra.
    pub(super) fn take_dropped(&mut self) -> bool {
        std::mem::take(&mut self.dropped)
    }

    /// Dữ liệu của mặt font `id` đang được giữ sẵn, hay vốn ở trong bộ nhớ.
    pub(super) fn keeps(&self, id: FaceId) -> bool {
        self.stored(id).is_some_and(|face| {
            matches!(self.files[face.file].source, Source::Memory(_))
                || self.kept.iter().any(|(file, _)| *file == face.file)
        })
    }

    /// Byte của các tệp đã đọc còn trong bộ nhớ, do kho hay người khác giữ. Không kể font nạp từ bộ nhớ.
    #[cfg(test)]
    pub(super) fn held_bytes(&self) -> usize {
        let live = self.files.iter().filter_map(|file| file.live.upgrade());
        live.map(|data| data.loaded()).sum()
    }

    /// Đặt họ tên `name` cho một họ generic.
    pub(super) fn set_generic(&mut self, generic: Family<'_>, name: String) {
        match generic {
            Family::SansSerif => self.sans_serif = name,
            Family::Serif => self.serif = name,
            Family::Monospace => self.monospace = name,
            Family::Name(_) => {}
        }
    }

    /// Tên họ thật mà `family` chỉ tới.
    pub(super) fn generic_name<'a>(&'a self, family: Family<'a>) -> &'a str {
        match family {
            Family::SansSerif => &self.sans_serif,
            Family::Serif => &self.serif,
            Family::Monospace => &self.monospace,
            Family::Name(name) => name,
        }
    }

    /// Mặt font của `family` gần `wanted` nhất, theo thứ tự của CSS: độ giãn, rồi kiểu nghiêng, rồi độ đậm. Bằng nhau thì
    /// lấy mặt font nạp trước.
    pub(super) fn query(&self, family: Family<'_>, wanted: &FaceAttrs) -> Option<FaceId> {
        let name = self.generic_name(family);
        let named = self
            .faces()
            .filter(|face| face.families().any(|family| family == name));
        Some(named.min_by_key(|face| distance(face, wanted))?.id)
    }
}

/// Khoảng cách từ `face` tới `wanted`, nhỏ hơn là gần hơn: độ giãn, rồi kiểu nghiêng, rồi độ đậm.
fn distance(face: &Face<'_>, wanted: &FaceAttrs) -> [(u8, u16); 3] {
    let (face_width, wanted_width) = (face.width.0, wanted.width.0);
    let width = match wanted_width {
        // Độ giãn thường hay hẹp: xem bản hẹp hơn trước, không thì bản rộng hơn trước.
        ..=5 => face_width > wanted_width,
        _ => face_width < wanted_width,
    };
    let style = match (wanted.style, face.style) {
        (wanted, style) if wanted == style => 0,
        (FontStyle::Normal, FontStyle::Oblique) => 1,
        (FontStyle::Italic, FontStyle::Oblique) | (FontStyle::Oblique, FontStyle::Italic) => 1,
        _ => 2,
    };
    let weight = match (wanted.weight, face.weight) {
        (wanted, weight) if wanted == weight => 0,
        // Giữa thường và vừa thì hai độ đậm này thay nhau trước.
        (400..450, 500) | (450..=500, 400) => 1,
        // Từ 500 trở xuống xem bản mảnh hơn trước, trên 500 xem bản đậm hơn trước.
        (..=500, weight) if weight <= wanted.weight => 2,
        (501.., weight) if weight >= wanted.weight => 2,
        _ => 3,
    };
    [
        (width.into(), face_width.abs_diff(wanted_width)),
        (style, 0),
        (weight, face.weight.abs_diff(wanted.weight)),
    ]
}

fn is_font(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    matches!(
        extension,
        Some("ttf" | "ttc" | "TTF" | "TTC" | "otf" | "otc" | "OTF" | "OTC")
    )
}

/// Gọi `found` với đường dẫn thật của mỗi tệp font trong `dir` và các thư mục con chưa có trong `seen`.
fn walk(dir: &Path, seen: &mut HashSet<PathBuf>, found: &mut impl FnMut(PathBuf)) {
    let Ok(root) = fs::canonicalize(dir) else {
        return;
    };
    if !seen.insert(root.clone()) {
        return;
    }
    // Các thư mục đang đọc dở, trong cùng sau.
    let mut open: Vec<ReadDir> = fs::read_dir(root).into_iter().collect();
    while let Some(entries) = open.last_mut() {
        let Some(entry) = entries.next() else {
            open.pop();
            continue;
        };
        let Ok((mut path, mut kind)) = entry.and_then(|e| Ok((e.path(), e.file_type()?))) else {
            continue;
        };
        if kind.is_symlink() {
            let target = fs::canonicalize(&path).and_then(|t| Ok((fs::metadata(&t)?, t)));
            let Ok((metadata, target)) = target else {
                continue;
            };
            (path, kind) = (target, metadata.file_type());
        }
        let wanted = kind.is_dir() || (kind.is_file() && is_font(&path));
        if !wanted || !seen.insert(path.clone()) {
            continue;
        }
        if kind.is_dir() {
            open.extend(fs::read_dir(path));
        } else {
            found(path);
        }
    }
}
