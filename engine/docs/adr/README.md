# Quyết định kiến trúc (ADR)

Thư mục này chứa các ADR (Architecture Decision Record) chính thức của `pavo-engine`: mỗi tệp ghi một quyết định kiến trúc, lý do và hệ quả, để người đến sau hiểu vì sao mã như hiện nay mà không phải đoán.

Các ADR cũ được viết khi engine và UI còn là hai repo riêng; nay cả hai nằm chung trong repo này, nên những chỗ nói tới "hai repo" hay ghim `rev` giữa chúng chỉ còn giá trị lịch sử.

## Chỉ mục

| Số | Tên | Trạng thái | Tệp |
|---|---|---|---|
| 0013 | Texture API công khai | Chấp nhận (2026-12-14) | [0013-texture-api.md](0013-texture-api.md) |
| 0014 | Sở hữu GPU và SharedGpu | Chấp nhận có điều kiện (2026-12-12) | [0014-gpu-ownership-sharedgpu.md](0014-gpu-ownership-sharedgpu.md) |
| 0015 | Hợp đồng tài nguyên GPU (G3) và hạ tầng đích vẽ dùng chung | Chấp nhận (2026-12-14) | [0015-gpu-resource-contract.md](0015-gpu-resource-contract.md) |
| 0016 | Text API: font qua `Context`, font hệ thống, clipboard, đậm/nghiêng | Chấp nhận (2026-12-13); mục 10 (canh lề, hướng đoạn) chấp nhận 2026-12-25; mục 11, 12 (clipboard của Linux và Windows) chấp nhận 2027-01-01 | [0016-text-api.md](0016-text-api.md) |
| 0017 | Retained UI và Incremental Rendering | Chấp nhận (2026-12-13) | [0017-retained-ui-incremental-rendering.md](0017-retained-ui-incremental-rendering.md) |
| 0018 | Web platform: Pavo trên trình duyệt (WASM + WebGPU) | Chấp nhận (2026-12-14) | [0018-web-platform-support.md](0018-web-platform-support.md) |
| 0019 | API hiệu ứng công khai: paint, bóng, lớp và hiệu ứng lớp | Chấp nhận (2026-12-14) | [0019-effects-api.md](0019-effects-api.md) |
| 0020 | API cảnh 3D: `Scene3d`, `create_mesh`, `destroy_mesh` | Chấp nhận, API Experimental (2026-12-25) | [0020-scene3d-api.md](0020-scene3d-api.md) |
| 0021 | Cây trợ năng: trình đọc màn hình trên Windows | Chấp nhận (2026-12-24); API chốt sau A0; mục 9 (bổ sung) chấp nhận 2026-12-25 | [0021-accessibility-tree.md](0021-accessibility-tree.md) |
| 0022 | Emoji màu COLR v1: vẽ trên CPU, không thêm crate | Chấp nhận (2026-12-25); mục 7 (glyph SVG) chấp nhận 2026-12-28 | [0022-colr-v1-emoji.md](0022-colr-v1-emoji.md) |
| 0023 | Nhóm tứ giác giữ trên GPU và camera 2D | Chấp nhận, API Experimental (2026-12-25) | [0023-quad-groups-camera.md](0023-quad-groups-camera.md) |
| 0024 | Icon khay hệ thống: tự viết phần nối, `unsafe` trong một module, API | Chấp nhận, API Experimental (2026-12-27) | [0024-tray-icon.md](0024-tray-icon.md) |
| 0025 | Vật liệu nền cửa sổ: Mica và Acrylic trên Windows 11 | Chấp nhận, API Experimental (2026-12-28) | [0025-window-material.md](0025-window-material.md) |
| 0026 | Hộp thoại chọn tệp và dán ảnh từ clipboard | Chấp nhận, API Experimental (2026-12-28) | [0026-file-dialog-clipboard-image.md](0026-file-dialog-clipboard-image.md) |
| 0027 | Chỉ một bản chạy | Chấp nhận, API Experimental (2026-12-31) | [0027-single-instance.md](0027-single-instance.md) |
| 0028 | Thông báo của hệ điều hành | Chấp nhận, API Experimental (2027-01-01) | [0028-notifications.md](0028-notifications.md) |
| 0029 | Mở tệp bằng ứng dụng mặc định của hệ điều hành | Chấp nhận, API Experimental (2027-01-01) | [0029-open-file.md](0029-open-file.md) |
| 0030 | Clipboard của Windows: gọi thẳng Win32, `unsafe` trong một module | Chấp nhận (2027-01-01) | [0030-windows-clipboard.md](0030-windows-clipboard.md) |
| 0031 | Hộp thoại chọn tệp của Linux và Windows: portal và COM, `unsafe` trong một module mỗi hệ | Chấp nhận (2027-01-01) | [0031-own-file-dialog.md](0031-own-file-dialog.md) |
| 0032 | Hiển thị Markdown trong `pavo-ui`: bộ đọc tự viết, app giữ kết quả đọc, liên kết là phần tử con của chữ | Chấp nhận (2027-01-02) | [0032-markdown.md](0032-markdown.md) |
| 0033 | Mở liên kết `http`, `https` bằng trình duyệt, cùng đường với ADR 0029; nút chép | Chấp nhận, API Experimental (2027-01-02) | [0033-open-in-browser.md](0033-open-in-browser.md) |
| 0034 | Phần chữ tự viết, từng lớp một (T0–T4) | Chấp nhận (2027-01-01); T0 tới T4 đã làm | [0034-text-layers.md](0034-text-layers.md) |

## Được tham chiếu nhưng chưa có văn bản trong repo này

Các ADR sau được mã hoặc tài liệu nhắc tới, nhưng văn bản của chúng không nằm trong repo này. Đừng suy diễn nội dung từ chỗ tham chiếu.

| Số | Nơi tham chiếu |
|---|---|
| 0007 | `deny.toml` (giấy phép `MIT OR Apache-2.0`) |
| 0008 | `crates/pavo-engine/tests/offscreen.rs`; `docs/research/benchmark.md`; `docs/research/core-acceptance-status.md` |
| 0009 | `deny.toml` (engine không phụ thuộc UI); `tools/check_boundaries.py`; `docs/research/core-acceptance-status.md` |
| 0011 | `docs/research/e3-runtime.md` (ghi trạng thái Proposed/Draft v1); `docs/research/e4-texture-api-spike.md` |
