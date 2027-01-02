# Làm việc trong `engine/`

Hướng dẫn cho người đóng góp vào workspace `engine/`. Câu ngắn, lệnh y như CI (`.github/workflows/ci.yml` ở gốc repo, chạy trong `engine/`).

## 1. Bối cảnh

- Một workspace, một crate: `crates/pavo-engine` (version `1.16.0`, edition 2024, `MIT OR Apache-2.0`, `publish = false`).
- Engine là nền tảng runtime và đồ họa 2D dùng chung (wgpu, winit; phần chữ do engine tự dàn, ADR 0034). Không biết widget.
- Quan hệ một chiều: `pavo-ui` phụ thuộc engine, không ngược lại.
- `docs/ARCHITECTURE.md` là tổng quan viết tay: các tầng, đường đi một khung, vòng đời tài nguyên, ranh giới, trạng thái tính năng.
- `docs/CODEMAP.md` là bản đồ module (tự sinh, kèm `docs/CODEMAP.json` máy đọc). Cách dùng engine: `docs/SDK.md`. Số đo và nghiên cứu: `docs/research/`.

## 2. Lệnh

Cần Rust stable 1.101 trở lên (`rustup update stable`): cargo cũ hơn từ chối `trim-paths` trong `.cargo/config.toml`. Đừng chuyển khoá này vào `Cargo.toml` gốc: ứng dụng dùng cargo cũ sẽ không build được.

Job `engine-check` (ubuntu, windows):

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo check --workspace --locked
cargo test --workspace --locked
cargo test -p pavo-engine --release --locked --test release_paths
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test -p pavo-engine --all-features --locked --lib -- file_dialog one_dialog platform::background open_file
cargo test -p pavo-engine --all-features --locked --doc
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features --locked
```

Trên Windows, CI thay `cargo test --workspace` bằng phần không trùng job `engine-gpu`: bỏ test lib và `GPU_TESTS`, giữ test tích hợp khác, ví dụ có test và doctest (danh sách lấy từ `cargo metadata`). Job `engine-gpu` trên Windows chạy phần đó với `PAVO_REQUIRE_GPU=1`; test lib chia ba phần theo `LIB_OFFSCREEN_1` trong `ci.yml`, module mới tự rơi vào phần còn lại. Trên Linux (lavapipe) job `engine-gpu` chia test lib cũng theo cách đó, thêm một job cho test tích hợp; `tools/check_ci_shards.py` kiểm hai hệ không thiếu hay trùng phần nào.

Cờ `tray` (icon khay, ADR 0024) tắt mặc định, nên các lệnh trên không biên dịch nó. Sửa phần khay thì chạy thêm:

```sh
cargo clippy --workspace --all-targets --locked --features pavo-engine/tray -- -D warnings
cargo test -p pavo-engine --locked --features tray --lib platform::tray
cargo test -p pavo-engine --locked --features tray --test tray_dbus --test tray_dbus_wire
```

`tray_dbus` và `tray_dbus_wire` chỉ chạy trên Linux, cần `dbus-daemon`, `dbus-run-session`, `dbus-send`, `dbus-monitor`, `gdbus` và `busctl` (Debian, Ubuntu: `apt-get install dbus dbus-daemon dbus-bin libglib2.0-bin systemd`); thiếu một cái thì đỏ. Khay tự viết phần D-Bus, nên người chấm phải là các công cụ này, không phải mã của engine. Kiểm tay: `docs/CHECK-TRAY.md`.

Cờ `notifications` (thông báo, ADR 0028) cũng tắt mặc định và bật luôn `tray`. Sửa phần thông báo thì chạy thêm, với cùng `dbus-daemon`:

```sh
cargo clippy --workspace --all-targets --locked --features pavo-engine/notifications -- -D warnings
cargo test -p pavo-engine --locked --features notifications --lib -- platform::notification platform::tray
cargo test -p pavo-engine --locked --features notifications --test notification_dbus
```

Kiểm tay: `docs/CHECK-NOTIFICATIONS.md`.

Cờ `open-file` (mở tệp bằng ứng dụng mặc định, ADR 0029; mở liên kết bằng trình duyệt, ADR 0033) cũng tắt mặc định. Test của nó không mở ứng dụng nào:

```sh
cargo clippy --workspace --all-targets --locked --features pavo-engine/open-file -- -D warnings
cargo test -p pavo-engine --locked --features open-file --lib -- open_file platform::background
```

Kiểm tay: `docs/CHECK-OPEN-FILE.md`.

Job `engine-boundaries`:

```sh
python -m unittest discover -s tools -p "test_*.py"
python tools/check_boundaries.py
python tools/generate_codemap.py --check
```

Chạy một test GPU tích hợp (tên tệp trong `crates/pavo-engine/tests/`, không có `.rs`):

```sh
PAVO_REQUIRE_GPU=1 cargo test -p pavo-engine --test <tên>
```

Kiểm biên dịch web như job `engine-wasm` (cần `rustup target add wasm32-unknown-unknown`; chỉ biên dịch, chưa chạy trên trình duyệt):

```sh
RUSTFLAGS="-D warnings" cargo check -p pavo-engine --target wasm32-unknown-unknown --locked
```

Kiểm biên dịch di động như job `engine-mobile` (cần `rustup target add aarch64-linux-android aarch64-apple-ios`; chỉ `cargo check`, không link nên không cần NDK hay Xcode; chưa chạy trên thiết bị hay giả lập). CI chạy thêm cùng lệnh với `--tests`:

```sh
RUSTFLAGS="-D warnings" cargo check -p pavo-engine --target aarch64-linux-android --locked
RUSTFLAGS="-D warnings" cargo check -p pavo-engine --target aarch64-apple-ios --locked
```

Kiểm biên dịch macOS như job `macos` (chạy ở cả `engine`, `ui`, `sdk`; cần `rustup target add aarch64-apple-darwin`; chưa chạy trên máy Mac. CI còn chạy trên runner macOS các test không cần GPU hay cửa sổ):

```sh
RUSTFLAGS="-D warnings" cargo check --workspace --tests --target aarch64-apple-darwin --locked
```

Ví dụ headless như CI (adapter phần mềm, phải in `CHECK OK: 62 khung`):

```sh
cargo run -p pavo-engine --locked --example runtime_headless -- --software --check --out target/runtime_headless
```

## 3. Quy ước

- `unsafe` bị cấm, trừ đúng sáu tệp: `src/platform/tray/windows/win32.rs` (ADR 0024 QĐ-3), `src/platform/instance/windows/win32.rs` (ADR 0027 QĐ-4), `src/platform/open_file/windows/win32.rs` (ADR 0029 QĐ-5), `src/platform/clipboard_windows/win32.rs` (ADR 0030), `src/platform/file_dialog/windows/win32.rs` (ADR 0031 QĐ-4) và `src/platform/file_dialog/linux/wayland/foreign.rs` (ADR 0031 QĐ-3). Sửa chúng thì đối chiếu S1–S9 của ADR và cần một lượt soát riêng. Ba lớp canh: `unsafe_code = "deny"` ở `Cargo.toml` gốc; dòng `forbid(unsafe_code)` ở `lib.rs` cho mọi bản, trừ Windows và Linux có cờ `file-dialog`; `tools/check_boundaries.py`. Chỗ khác muốn `unsafe` phải có ADR riêng.
- `missing_docs = "warn"` và clippy `-D warnings`: mục `pub` (kể cả module công khai) thiếu tài liệu là lỗi. `//!` đầu tệp là quy ước của repo, không bị lint ép (vd. `src/text/tests.rs` không có); tệp mới nên có.
- `tools/check_boundaries.py` giữ các ranh giới:
  - engine không phụ thuộc crate Pavo nào;
  - API riêng của OS chỉ nằm trong module `platform`;
  - kiểu `wgpu`/`winit`/`glam`/`accesskit`/`rfd`, và của các crate khay (`windows_sys`, `zbus`), không lộ ở API công khai; ngoại lệ duy nhất là câu `pub use` `AndroidApp` ở `platform/android.rs` (`PUBLIC_REEXPORT_ALLOW`, vì vòng lặp sự kiện trên Android bắt buộc có nó);
  - `runtime/` không import `platform`, `headless`, `gpu` hay `offscreen`, và không dùng `winit`/`wgpu`;
  - `headless` được dùng `offscreen` (ngoại lệ có chủ đích, để dựng ảnh) nhưng không import trực tiếp `platform` hay `gpu`, và không dùng `winit`/`wgpu`;
  - không thêm vòng phụ thuộc giữa các module;
  - từ khoá `unsafe` chỉ có trong `platform/tray/windows/win32.rs`, `platform/instance/windows/win32.rs`, `platform/open_file/windows/win32.rs`, `platform/clipboard_windows/win32.rs`, `platform/file_dialog/windows/win32.rs` và `platform/file_dialog/linux/wayland/foreign.rs`, và `allow(unsafe_code)` tối đa một lần mỗi tệp, ở câu khai báo module đó của `platform/tray/windows.rs`, `platform/instance/windows.rs`, `platform/open_file/windows.rs`, `platform/clipboard_windows.rs`, `platform/file_dialog/windows.rs` và `platform/file_dialog/linux/wayland.rs`; quét mọi tệp `.rs` của crate, kể cả test và ví dụ, nên thuộc tính `path` không được trỏ ra ngoài crate;
  - `std::time::Instant` chỉ nêu trong `src/time.rs` (seam thời gian, ADR 0018 QĐ-2); mã khác (trừ test) dùng `crate::time::Instant`.
- Toán 3D của mã sản phẩm dùng `src/graphics/math3d.rs`. `glam` chỉ là `dev-dependency`: mốc so trong test, và toán cho ví dụ. Thêm một phép vào `math3d` thì thêm test so từng bit với `glam`.
- Sẵn sàng cho web (ADR 0018 mục 3): mã mới không thêm `Instant::now`, `SystemTime`, `std::thread`, `block_on` (hàm nội bộ ở `src/block_on.rs`, chặn luồng), `std::fs`, `std::env`, `std::process` ngoài mô-đun nền tảng/seam. Phụ thuộc chỉ native đặt dưới `cfg(not(target_arch = "wasm32"))`; riêng `arboard` và `rfd` chỉ dành cho macOS và các Unix khác, đặt dưới `cfg(not(any(windows, target_arch = "wasm32", target_os = "android", target_os = "ios", target_os = "linux")))`, và mã dùng chúng (`platform/clipboard.rs`, `platform/file_dialog/with_rfd.rs`) theo đúng cổng đó; trên Linux chúng chỉ là mốc so trong test của `platform/clipboard_linux` và `platform/file_dialog/linux`. Điểm vào còn chặn luồng (vòng lặp cửa sổ, tạo GPU, headless thời gian thật) trả lỗi trên `wasm32` bằng `if cfg!(target_arch = "wasm32") { return Err(..) }` (`cfg!`, không `#[cfg]`, để phần sau vẫn biên dịch, không thành mã chết).
- PNG và DEFLATE do engine tự đọc và ghi (`src/graphics/image/png_decoder.rs`, `png_encoder.rs`, `src/zlib`). Crate `png` chỉ nằm trong `[dev-dependencies]`, làm mốc so cho test; mã sản phẩm không dùng. Đo tay ở bản release: `cargo test --release -p pavo-engine --lib large_ -- --ignored --nocapture`.
- Bảng Unicode (`src/unicode/tables.rs`) và tệp test ở `crates/pavo-engine/tests/unicode/` do `tools/generate_unicode_tables.py` sinh: KHÔNG sửa tay. `python tools/generate_unicode_tables.py --data <thư mục> --fetch` tải nguồn từ unicode.org rồi sinh; thêm `--check` để chỉ so. Không nằm trong CI vì cần mạng. Các crate `unicode-*` chỉ là mốc so trong test.
- `docs/CODEMAP.md` và `docs/CODEMAP.json` (bản máy đọc, schema mô tả ở đầu `CODEMAP.md`) do `tools/generate_codemap.py` sinh cùng lúc: KHÔNG sửa tay. Đổi module, mục `pub`, phương thức trong `impl`, `//!` hoặc test thì chạy `python tools/generate_codemap.py` rồi `python tools/generate_codemap.py --check`, và commit cả hai tệp. `--check` xác nhận nội dung trên đĩa; dùng checkout sạch khi cần xác nhận hai tệp trong commit. Chạy một lượt ghi tại một thời điểm: hai lượt đồng thời có thể để cặp lệch. Dòng mô tả crate là đoạn đầu của `//!` ở `lib.rs`. Bộ quét văn bản Rust dùng chung với `check_boundaries.py` nằm ở `tools/rust_scan.py`.
- Thêm test GPU tích hợp thì thêm đúng một dòng (tên tệp, không `.rs`) vào `GPU_TESTS` trong `ci.yml`.
- `PlatformEvent`, `Primitive`, `NamedKey`, `Key`, `PhysicalKey`, `CursorIcon`, `PinchPhase`, `TextureStatus`, `TextureFailure`, `Msaa` (và `Error`) là `#[non_exhaustive]`: bên ngoài crate `match` phải có nhánh `_`. Biến thể `PlatformEvent::Key`, `Pinch`, `FilesHovered` và `FilesDropped` cũng `#[non_exhaustive]`: dựng bằng `PlatformEvent::key(..)`/`key_with_physical(..)`, `pinch(..)`, `files_hovered(..)` và `files_dropped(..)`, pattern phải có `..`.
- `OffscreenConfig`, `HeadlessConfig`, `WindowConfig`, `ResourceBudget`, `ResourceStats`, `Diagnostics` là `#[non_exhaustive]`: ngoài crate dựng bằng `new`/`with_*`/`default()`, không dùng struct literal.
- `TrayConfig`, `TrayEvent` (cả từng biến thể) và `TrayError` (cờ `tray`) cũng `#[non_exhaustive]`: dựng cấu hình bằng `new`/`with_*`.
- `Notification`, `NotificationEvent` (cả từng biến thể) và `NotificationError` (cờ `notifications`) cũng `#[non_exhaustive]`: dựng thông báo bằng `new`/`with_*`, sự kiện bằng `sent`/`failed`/`clicked`.
- `OpenFileError`, `OpenLinkError` (cờ `open-file`) cũng `#[non_exhaustive]`. `PlatformEvent::FileOpened` thì không: test của ứng dụng dựng nó bằng struct literal. `PlatformEvent::LinkOpened` thì có, và được dựng bằng `PlatformEvent::link_opened`.
- `Claim`, `Launch` và `InstanceError` (cờ `single-instance`) cũng `#[non_exhaustive]`: dựng `Launch` bằng `new`.
- `TextureInfo` là `#[non_exhaustive]` và chỉ để đọc (do `texture_info` trả về). `GlyphReport`, `TextStats` cũng vậy (do `TextSystem` trả về); cần dựng ngoài crate thì `default()` rồi gán trường.
- Ví dụ mở cửa sổ hoặc cần GPU trong rustdoc phải là ` ```no_run `; `cargo test --workspace` chạy doctest ở nơi không có GPU và không có màn hình.

## 4. Cảnh báo

- KHÔNG chạy nhiều tiến trình `cargo test` dùng GPU cùng lúc: khoá GPU chỉ có trong một tiến trình, nhiều tiến trình từng gây treo hoặc crash (xem `docs/research/gpu-concurrency.md`).
- Không chạy hai lệnh cargo trên cùng thư mục `target/` cùng lúc.
- Trên CI đặt `PAVO_REQUIRE_GPU=1` để thiếu adapter là lỗi, không "xanh giả". Cục bộ thiếu adapter thì test in `SKIPPED`: đó không phải là qua.
- `PAVO_UPDATE_GOLDEN` ghi đè ảnh golden. Chỉ dùng có chủ đích và phải xem lại ảnh trước khi commit.
- Ví dụ cửa sổ (`runtime_window`, `runtime_animation`) không chạy được trên CI, chỉ biên dịch.
- Không `cargo publish`, không bỏ `publish = false` (chưa kiểm tên crate và nhãn hiệu).

## 5. Ngôn ngữ

- Rustdoc (`//!`, `///`) của mục công khai viết tiếng Anh.
- Tài liệu khác, comment và rustdoc của mục không công khai viết tiếng Việt có dấu.
- Ngoại lệ: `README.md` viết tiếng Anh.
- Code, identifier và thông báo commit theo lịch sử repo (tiếng Anh).
