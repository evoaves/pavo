# Test hồi quy (H1–H11)

Chỉ dùng API công khai, dùng `tests/common` (watchdog, `skip_required`: thiếu adapter/font mà đặt `PAVO_REQUIRE_GPU` thì FAIL).

| Tệp | Trong CI (gpu-linux) | Nội dung |
|---|---|---|
| `tests/hardening_repro.rs` | 14 test nhẹ (c1–c6, c8, c10, c11, d1–d4, e1) | kích thước/scale bất thường, chữ gốc toạ độ cực đoan, chuỗi 100 000 ký tự, viewport suy biến/lồng, 300 khung đổi cỡ viewport |
| `tests/hardening_repro.rs` | không: `c7`, `c9` (`#[ignore]`) | c7 buffer instance vượt `max_buffer_size` (~1 GB RAM); c9 cỡ chữ/độ rộng cực đoan (chậm) |
| `tests/hardening_repro2.rs` | d2, f1, f2 | emoji được đếm trong `Diagnostics`, NFC/NFD, mọi chữ cái tiếng Việt vẽ ra pixel |
| `tests/hardening_repro2.rs` | không: b1, b2, c1, c2, c3, d1, e1 (`#[ignore]`) | nhiều viewport lớn, glyph flood 100k/1M, RAM phẳng qua 4000–5000 khung, atlas tràn 8192² |
| `tests/multi_layer_budget.rs` | `layers_over_total_budget_error_not_oom`, `layers_within_budget_all_drawn` | ngân sách nhiều lớp |
| `tests/multi_layer_budget.rs` | không: `glyph_peak_big_budget`, `glyph_peak_small_budget` (`#[ignore]`) | RAM đỉnh 2 triệu glyph, phải chạy từng cái trong tiến trình riêng |

## Chạy tay / nightly

```
PAVO_REQUIRE_GPU=1 cargo test --release -p pavo-engine --test hardening_repro2 -- --include-ignored --test-threads=1 --nocapture
PAVO_REQUIRE_GPU=1 cargo test -p pavo-engine --test hardening_repro -- --ignored
# RAM đỉnh (mỗi lệnh một tiến trình; B phải thấp hơn A ít nhất 64 MiB):
cargo test -p pavo-engine --test multi_layer_budget -- --exact glyph_peak_big_budget --ignored --nocapture
PAVO_GLYPH_PEAK_A_MIB=<đỉnh A> cargo test -p pavo-engine --test multi_layer_budget -- --exact glyph_peak_small_budget --ignored --nocapture
```

Test nặng có watchdog 3600 s; đặt `PAVO_TEST_TIMEOUT_SECS` nếu máy chậm. `QA_HR2_VIEWPORTS` chỉnh số viewport của b1. Số RAM đo bằng `tasklist` (Windows) hoặc `/proc/self/status` (Linux), nhiễu ±40 MiB.

Kết quả (Windows, WARP + RTX 5060): hardening_repro 14 + 2 ignored đều xanh; hardening_repro2 cả 10 xanh ở `--release` (385 s); multi_layer_budget xanh ở 2 test nhẹ và `glyph_peak_small_budget`.
