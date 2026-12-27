//! Phần thuần của ứng dụng mẫu xem mô hình `.glb`: đọc `.glb`, camera xoay quanh vật, bấm
//! chọn, và luật xin khung. Không GPU, không cửa sổ, không đọc tệp.
//!
//! `main.rs` và `tests/model_viewer.rs` cùng nạp tệp này bằng `#[path]`.
//!
//! Toạ độ như ADR 0020 QĐ-2: thuận tay phải, Y hướng lên, pixel tính từ góc trên-trái, y hướng xuống.

pub mod glb;
pub mod orbit;
pub mod pick;
pub mod redraw;
