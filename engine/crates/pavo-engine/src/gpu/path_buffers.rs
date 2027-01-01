//! Buffer GPU riêng của lưới path lớn, giữ qua khung: lưới vẽ lại đúng chỗ cũ thì không ghi và không tải lại.
//!
//! - Lưới chỉ có buffer riêng từ lần vẽ thứ hai với cùng [`MeshPlace`]; lưới đổi chỗ mỗi khung vẫn đi trong buffer chung của
//!   lớp như khi không có kho này, nên không tạo thêm buffer nào.
//! - Byte của kho là phần dư của ngân sách: phép nhận chỗ của khung không biết tới nó, và kho nhường chỗ trước khi khung tải
//!   lên ([`PathBuffers::open`]). Vì vậy kho không làm hình nào bị bỏ hay lùi.
//! - Thả: sau [`KEEP_FRAMES`] khung không dùng, khi thiếu ngân sách, khi bộ nhớ có áp lực, sau khung lỗi GPU.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use super::path::{MeshPlace, frame_bytes};
use super::web::free_buffer;
use crate::graphics::path::Mesh;

/// Trần byte của kho. Cảnh vượt trần giữ các lưới đứng trước, phần còn lại tải mỗi khung.
pub(super) const PATH_BUFFER_BYTES: u64 = 128 << 20;
/// Buffer không dùng ở chừng này khung có tải thì bị thả.
pub(super) const KEEP_FRAMES: u64 = 8;

/// Buffer đỉnh và buffer chỉ số (`base = 0`) của một lưới.
#[derive(Debug, Clone)]
pub(super) struct MeshBuffers {
    pub(super) vertices: wgpu::Buffer,
    pub(super) indices: wgpu::Buffer,
}

/// Lưới và mọi thứ quyết định byte của nó trong buffer, trừ `base`. Địa chỉ của lưới không bị dùng lại khi mục còn sống:
/// [`Entry::mesh`] giữ vùng nhớ của nó.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    mesh: usize,
    stretch: u64,
    offset: [u64; 2],
    target: (u32, u32),
    record: u32,
}

impl Key {
    fn new(mesh: &Arc<Mesh>, place: &MeshPlace) -> Self {
        Self {
            mesh: Arc::as_ptr(mesh).addr(),
            stretch: place.stretch.to_bits(),
            offset: place.offset_px.map(f64::to_bits),
            target: place.target,
            record: place.record,
        }
    }
}

#[derive(Debug)]
struct Entry {
    /// Chỉ giữ địa chỉ, không giữ đỉnh: byte lưới ở CPU vẫn do cache lưới quyết định.
    _mesh: Weak<Mesh>,
    last_used: u64,
    /// `None`: mới thấy một lần.
    buffers: Option<MeshBuffers>,
    bytes: u64,
}

/// Thả mục là trả bộ nhớ của nó, kể cả khi cả bộ vẽ bị thả (web: `Drop` của wgpu không trả gì).
impl Drop for Entry {
    fn drop(&mut self) {
        if let Some(buffers) = &self.buffers {
            free_buffer(&buffers.vertices);
            free_buffer(&buffers.indices);
        }
    }
}

/// Kho buffer lưới path của một bộ vẽ.
#[derive(Debug, Default)]
pub(crate) struct PathBuffers {
    entries: HashMap<Key, Entry>,
    bytes: u64,
    frame: u64,
    /// Byte kho được giữ ở khung đang vẽ.
    room: u64,
}

impl PathBuffers {
    /// Byte GPU đang giữ.
    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Số lưới có buffer.
    pub(super) fn kept(&self) -> u64 {
        self.entries
            .values()
            .filter(|e| e.buffers.is_some())
            .count() as u64
    }

    /// Mở một khung sắp tải, còn `room` byte ngân sách cho kho: thả mục cũ, rồi thả hết nếu vẫn không vừa. Gọi trước khi ghi
    /// lệnh nào của khung.
    pub(super) fn open(&mut self, room: u64) {
        self.frame += 1;
        self.room = room.min(PATH_BUFFER_BYTES);
        let (frame, mut freed) = (self.frame, 0);
        self.entries.retain(|_, entry| {
            // Mục mới thấy một lần chỉ đáng giữ tới khung kế.
            let keep = if entry.buffers.is_some() {
                KEEP_FRAMES
            } else {
                1
            };
            let live = frame - entry.last_used <= keep;
            if !live {
                freed += entry.bytes;
            }
            live
        });
        self.bytes -= freed;
        if self.bytes > self.room {
            self.clear();
        }
    }

    /// Buffer riêng của `mesh` ở `place` nếu khung này nên dùng nó; `make` tạo và ghi buffer. Trả thêm: buffer có sẵn (không
    /// tải gì).
    pub(super) fn get(
        &mut self,
        mesh: &Arc<Mesh>,
        place: &MeshPlace,
        make: impl FnOnce() -> MeshBuffers,
    ) -> Option<(MeshBuffers, bool)> {
        let frame = self.frame;
        let entry = self
            .entries
            .entry(Key::new(mesh, place))
            .or_insert_with(|| Entry {
                _mesh: Arc::downgrade(mesh),
                last_used: frame,
                buffers: None,
                bytes: 0,
            });
        let seen_before = entry.last_used < frame;
        entry.last_used = frame;
        if let Some(buffers) = &entry.buffers {
            return Some((buffers.clone(), true));
        }
        let bytes = mesh_bytes(mesh);
        if !seen_before || self.bytes.saturating_add(bytes) > self.room {
            return None;
        }
        let buffers = make();
        entry.bytes = bytes;
        entry.buffers = Some(buffers.clone());
        self.bytes += bytes;
        Some((buffers, false))
    }

    /// Mọi buffer đang giữ.
    // Chỉ test của `web` dùng, và chúng không dựng cho wasm32 (`web.rs`).
    #[cfg(test)]
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn all(&self) -> Vec<wgpu::Buffer> {
        self.entries
            .values()
            .filter_map(|entry| entry.buffers.clone())
            .flat_map(|buffers| [buffers.vertices, buffers.indices])
            .collect()
    }

    /// Thả mọi buffer. Chỉ gọi khi không lệnh nào chưa gửi còn dùng chúng.
    pub(super) fn clear(&mut self) {
        self.entries = HashMap::new();
        self.bytes = 0;
    }
}

/// Byte buffer riêng của `mesh`.
fn mesh_bytes(mesh: &Mesh) -> u64 {
    frame_bytes(mesh.positions.len() as u64, mesh.indices.len() as u64) - super::path::RECORD_BYTES
}
