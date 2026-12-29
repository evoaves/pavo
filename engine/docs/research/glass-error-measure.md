# Phép đo của tấm kính trên card thật

Phép đo này trả lời các điều kiện ở mục 12.6 của [ADR 0019](../adr/0019-effects-api.md). Phải có kết quả đạt trên RTX 5060 trước khi nối
kính vào bộ vẽ. **Chưa có số nào từ card thật.** Bộ vẽ hiện vẫn vẽ tấm kính bằng nền đặc, và phép đo không đổi điều đó.

Mã đo: `crates/pavo-engine/src/gpu/effect_draw/backdrop_tests/hardware.rs`.

## Cách chạy

Trong `engine/`, trên máy có card, khi không có chương trình nào khác dùng nhiều GPU:

```sh
WGPU_BACKEND=vulkan cargo test -p pavo-engine --release --lib --locked -- --ignored --nocapture --test-threads=1 on_this_card
```

PowerShell:

```powershell
$env:WGPU_BACKEND = "vulkan"
cargo test -p pavo-engine --release --lib --locked -- --ignored --nocapture --test-threads=1 on_this_card
```

- Các test vẽ vào texture, không mở cửa sổ và không cố dùng hết bộ nhớ GPU.
- Trên Windows chạy thêm một lượt với `WGPU_BACKEND=dx12`. Mỗi backend có cặp sai số riêng.
- Dòng `MEASURED adapter` đầu tiên của mỗi test phải ghi đúng card cần đo. Phép đo lấy adapter mạnh nhất của backend đã chọn.
- Không có adapter thì test đỏ, không bỏ qua.

## Đo gì

| Test | Điều kiện của 12.6 | Đạt khi |
|---|---|---|
| `glass_errors_on_this_card` | Cặp sai số đọc và ghi của card | Không có trần riêng. Cặp vừa đo được dùng cho mọi khoảng bên dưới |
| | Độ lệch ảnh so với ảnh lý tưởng, target mờ 8 bit và `Rgba16Float`, opacity 0,75 và 1 | `Rgba16Float` lệch không quá 3 mã khi `d = 1`, 8 mã khi `d > 1`. Số của 8 bit chỉ in để so |
| | Khoảng cộng dồn cả chuỗi, opacity 0,75 | Rộng không quá 24 mã, không pixel nào ngoài khoảng (nới 1 mã) |
| | Khoảng của từng pass `Down`, `H`, `V` và lệnh ghép ở opacity 1 | Như trên, mỗi khoảng tính từ đầu vào đọc lại từ GPU. Target `Rgba16Float` không được nới |
| `glass_time_on_this_card` | Thời gian cả hiệu ứng (N-K1) | p95 của 200 khung, sau 5 khung khởi động: không quá 1,5 ms ở 1080p và 2,5 ms ở 1440p |

Phần sai số chạy sáu cảnh, năm σ (4, 12, 24, 48, 128 px) và bốn lọc màu, giống các test của renderer phần mềm.

Cảnh đo thời gian có bốn bảng, mỗi bảng 25 % màn hình, σ 24 px, bão hoà 1,8, phủ trắng 0,12, góc 16 px, opacity 1, không có nội dung.
Khoảng thời gian bắt đầu khi pass vẽ nền xong và gồm:

1. bốn lần chép nền `B̂`;
2. mười hai pass mờ;
3. bốn đoạn tiếp nối của pass gốc, mỗi đoạn có một lệnh ghép;
4. một lần chép gốc sang đích và một pass rỗng để ghi mốc cuối.

Bước 4 có cả ở khung không có kính, nên số đo cao hơn phần kính thêm vào. Test cũng kiểm byte target ở 1080p với mục 12.3 của ADR, và kiểm
một ô giữa mỗi bảng để chắc rằng khung được đo vẽ đúng.

## Đọc kết quả

- `MEASURED`: số đo. `ĐẠT` hoặc `KHÔNG ĐẠT`: từng điều kiện. Phép đo chạy hết rồi mới báo đỏ, nên một lượt đỏ vẫn có đủ số.
- 12.6 chỉ đạt khi **cả hai** test có dòng `KẾT QUẢ: mọi điều kiện của phép đo này đạt` trên RTX 5060.
- Trên renderer phần mềm, dòng `KẾT QUẢ` ghi rằng đó chỉ là chạy thử. Thời gian ở đó được in với chữ `THỬ` và không được phán.
- Có điều kiện không đạt thì không nối kính và mở lại ADR 0019. Không nới trần.

Khi có kết quả, ghi vào tệp này: ngày, commit, card, backend, driver, hai dòng `MEASURED cặp`, bảng độ lệch và khoảng, hai dòng thời
gian. Muốn chạy cả bộ test GPU trên card đó thì thêm cặp sai số vào `AdapterLimits` (`src/gpu/srgb_probe_tests.rs`).

## Chưa gồm

- Gốc 4 mẫu (MSAA): cảnh đo thời gian dùng gốc 1 mẫu.
- Đường vẽ thật của engine: kính chưa nối vào bộ vẽ, nên phép đo tự ghi lệnh theo đúng thứ tự pass của ADR.
- Hết bộ nhớ GPU, và đánh giá bằng mắt.
