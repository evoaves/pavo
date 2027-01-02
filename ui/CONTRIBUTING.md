# Làm việc trong `ui/`

Hướng dẫn cho người đóng góp vào workspace `ui/` (crate `pavo-ui`).

## Ngôn ngữ

- Tiếng Anh: rustdoc (`///`, `//!`) của mục CÔNG KHAI, gồm `//!` của module công khai, và chuỗi `Display` của lỗi công khai.
- Tiếng Việt: comment thường (`//`) và rustdoc của mục không công khai (gồm module riêng tư, trừ mục được `pub use` ra ngoài).

## Công cụ

- `tools/rust_scan.py`, `tools/test_rust_scan.py`, `tools/test_use_model.py` chép từ `pavo-engine`. Đồng bộ thủ công: đổi ở một bên phải đưa sang bên kia.
- `tools/check_boundaries.py` dùng cùng đồ thị module (`rust_scan.py`, chế độ bảo thủ) và thất bại khi có vòng giữa module cấp cao hoặc khi một cạnh không đi xuống tầng thấp hơn hẳn. Bảng tầng có một nguồn: `MODULE_LAYERS` trong tệp đó; module mới phải được xếp tầng. Không có danh sách ngoại lệ. Phần kiểm vòng chép từ `pavo-engine`, đồng bộ thủ công. Phụ thuộc chỉ qua lời gọi phương thức `x.f()` thì bộ quét không thấy.
- Chuyển mã mà phải giữ API công khai: `tools/rustdoc_surface.py target/doc/pavo_ui` in API kèm chữ ký sau `cargo doc --no-deps`, lưu lại và `diff` hai bản.
- Test của công cụ: `python -m unittest discover -s tools -p "test_*.py"` (CI đã chạy lệnh này).
