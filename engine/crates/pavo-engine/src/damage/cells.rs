//! Bản ghi ô 3D của một khung (ADR 0020 QĐ-8, ADR 0015 QĐ-13 và QĐ-15): vùng pixel, số mẫu đã vẽ và các vật của từng ô.
//!
//! Phép so theo segment thấy mọi thay đổi của danh sách (camera, đèn, vật, chỗ đặt). Ba thứ nằm ngoài danh sách vẫn đổi ảnh
//! của ô:
//! - lưới đổi trạng thái, hiện chỉ là bị huỷ ([`CellRecord::mark`]);
//! - ảnh trên vật đổi nội dung, hỏng hay bị huỷ ([`CellRecord::mark_texture`]);
//! - số mẫu ô thực nhận, gồm 0 khi ô bị bỏ: nó theo ngân sách và luật chờ, không theo danh sách.
//!
//! Bộ vẽ ghi mọi ô nhìn thấy, kể cả ô bị bỏ, ô trong nhánh dùng lại và ô trong viewport (vùng là cả viewport, như ảnh).

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

use super::PixelBox;
use super::quality::changed_boxes;
use crate::graphics::scene3d::{MeshHandle, Object3d, Scene3dPrimitive};
use crate::graphics::texture::TextureHandle;

#[derive(Debug)]
struct Cell {
    area: PixelBox,
    /// Số mẫu đã vẽ; 0: ô bị bỏ.
    samples: u32,
    objects: Arc<[Object3d]>,
    /// Có lưới hay ảnh của ô đổi từ khung của bản ghi.
    changed: bool,
}

/// Một ô trong bản ghi của khung đang ghi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CellId(usize);

/// Các ô 3D của một khung, theo thứ tự vẽ.
#[derive(Debug, Default)]
pub(super) struct CellRecord {
    cells: Vec<Cell>,
    /// Lưới → các ô đã vẽ nó. Chỉ dựng ở lần đánh dấu lưới đầu tiên: khung không có lưới nào đổi thì không đọc vật nào.
    by_mesh: Option<Users<MeshHandle>>,
    /// Ảnh → các ô có vật mang nó. Dựng riêng, ở lần đánh dấu ảnh đầu tiên: ảnh 2D có thể đổi mỗi khung, và khi đó cảnh không
    /// có ảnh chỉ phải đọc lướt các vật, không băm gì.
    by_texture: Option<Users<TextureHandle>>,
}

/// Các ô đã vẽ từng lưới, hay từng ảnh.
type Users<K> = HashMap<K, Vec<usize>>;

/// Bảng của mọi `key` mà các vật của các ô đã vẽ có.
fn users<K: Eq + Hash>(cells: &[Cell], key: impl Fn(&Object3d) -> Option<K>) -> Users<K> {
    let mut index: Users<K> = HashMap::new();
    for (i, cell) in cells.iter().enumerate().filter(|(_, c)| c.samples > 0) {
        for key in cell.objects.iter().filter_map(&key) {
            let users = index.entry(key).or_default();
            if users.last() != Some(&i) {
                users.push(i);
            }
        }
    }
    index
}

impl CellRecord {
    fn marked(&self) -> bool {
        self.by_mesh.is_some() || self.by_texture.is_some()
    }

    /// Thêm một ô, tính là bị bỏ tới khi [`Self::set_samples`].
    pub(super) fn insert(&mut self, scene: &Scene3dPrimitive, area: PixelBox) -> CellId {
        debug_assert!(!self.marked(), "ghi vào bản ghi đã đánh dấu");
        let id = CellId(self.cells.len());
        self.cells.push(Cell {
            area,
            samples: 0,
            objects: Arc::clone(&scene.objects),
            changed: false,
        });
        id
    }

    pub(super) fn set_samples(&mut self, cell: CellId, samples: u32) {
        debug_assert!(!self.marked(), "ghi vào bản ghi đã đánh dấu");
        self.cells[cell.0].samples = samples;
    }

    /// `mesh` đổi trạng thái sau khung này. Lưới không ô nào vẽ: không làm gì.
    pub(super) fn mark(&mut self, mesh: MeshHandle) {
        if self.cells.is_empty() {
            return;
        }
        let cells = &self.cells;
        let by_mesh = self
            .by_mesh
            .get_or_insert_with(|| users(cells, |object| Some(object.mesh)));
        for &i in by_mesh.get(&mesh).into_iter().flatten() {
            self.cells[i].changed = true;
        }
    }

    /// `texture` đổi nội dung, hỏng hoặc bị huỷ sau khung này. Ảnh không vật nào mang: không làm gì.
    pub(super) fn mark_texture(&mut self, texture: TextureHandle) {
        if self.cells.is_empty() {
            return;
        }
        let cells = &self.cells;
        let by_texture = self
            .by_texture
            .get_or_insert_with(|| users(cells, |object| Some(object.texture?.texture)));
        for &i in by_texture.get(&texture).into_iter().flatten() {
            self.cells[i].changed = true;
        }
    }

    /// Vùng của khung này mà ảnh khung `now` có thể khác dù danh sách không đổi: ô có lưới hay ảnh đổi, và ô đổi số mẫu.
    pub(super) fn changed_areas(&self, now: &Self) -> Vec<PixelBox> {
        let marked = self.cells.iter().filter(|cell| cell.changed);
        let mut areas: Vec<PixelBox> = marked.map(|cell| cell.area).collect();
        let quality = |record: &Self| -> Vec<(PixelBox, u32)> {
            let cells = record.cells.iter();
            cells.map(|cell| (cell.area, cell.samples)).collect()
        };
        areas.extend(changed_boxes(quality(self), quality(now)));
        areas.sort_unstable();
        areas.dedup();
        areas
    }

    /// Bỏ mọi ô và mọi dấu, giữ dung lượng.
    pub(super) fn clear(&mut self) {
        self.cells.clear();
        self.by_mesh = None;
        self.by_texture = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Color;
    use crate::geometry::{Point, Rect, Size};
    use crate::graphics::scene3d::tests::handle;
    use crate::graphics::scene3d::{Camera3d, Light3d, ObjectTexture};

    fn record(cells: &[(PixelBox, u32)]) -> CellRecord {
        record_of(cells, &[])
    }

    fn record_of(cells: &[(PixelBox, u32)], objects: &[Object3d]) -> CellRecord {
        let (eye, up) = ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
        let scene = Scene3dPrimitive::new(
            Rect::new(Point::new(0.0, 0.0), Size::new(8.0, 8.0)),
            Camera3d::new(eye, [0.0; 3], up, 0.8, 0.1, 10.0).unwrap(),
            Light3d::new(up, 0.5, 0.5),
            objects,
        );
        let mut record = CellRecord::default();
        for &(area, samples) in cells {
            let cell = record.insert(&scene, area);
            record.set_samples(cell, samples);
        }
        record
    }

    /// Hai ô cùng hộp đổi số mẫu cho nhau: tập (hộp, số mẫu) giữ nguyên mà ảnh đổi, nên phải so theo thứ tự vẽ trong hộp.
    /// Thứ tự giữa các hộp khác nhau thì không phải là đổi.
    #[test]
    fn samples_are_compared_in_draw_order_within_a_box() {
        let a = PixelBox::new(0, 0, 8, 8).unwrap();
        let b = PixelBox::new(20, 0, 28, 8).unwrap();
        for (old, new, want) in [
            (&[(a, 4), (b, 1)][..], &[(a, 4), (b, 1)][..], &[][..]),
            (&[(a, 4), (a, 1)], &[(a, 1), (a, 4)], &[a]),
            (&[(a, 4), (b, 1)], &[(b, 1), (a, 4)], &[]),
            (&[(a, 4), (b, 4)], &[(a, 4), (b, 0)], &[b]),
            (&[(a, 4)], &[(a, 4), (b, 4)], &[b]),
            (&[(a, 4), (b, 4)], &[(b, 1)], &[a, b]),
        ] {
            assert_eq!(record(old).changed_areas(&record(new)), want);
        }
    }

    /// Ảnh 2D đổi mỗi khung cũng đi qua `mark_texture`: cảnh không có vật nào mang ảnh thì không phải lập bảng theo vật. Hai
    /// loại dấu không phụ thuộc nhau, theo thứ tự nào cũng vậy.
    #[test]
    fn a_changed_texture_does_not_index_the_meshes() {
        let a = PixelBox::new(0, 0, 8, 8).unwrap();
        let (mesh, texture) = (handle(0), TextureHandle::fake(0));
        let plain = Object3d::new(mesh, Color::WHITE);
        let painted = plain.with_texture(ObjectTexture::new(texture));

        let mut shown = record_of(&[(a, 4)], &[plain]);
        shown.mark_texture(texture);
        assert!(shown.by_mesh.is_none());
        assert!(shown.by_texture.as_ref().is_some_and(HashMap::is_empty));
        assert_eq!(shown.changed_areas(&record(&[(a, 4)])), []);
        shown.mark(mesh);
        assert_eq!(shown.changed_areas(&record(&[(a, 4)])), [a]);

        let mut shown = record_of(&[(a, 4)], &[plain, painted]);
        shown.mark(handle(1));
        assert_eq!(shown.changed_areas(&record(&[(a, 4)])), []);
        shown.mark_texture(texture);
        assert_eq!(shown.changed_areas(&record(&[(a, 4)])), [a]);
    }
}
