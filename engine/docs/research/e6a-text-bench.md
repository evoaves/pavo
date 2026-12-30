# Độ phức tạp của layout_text / caret / hit_test / selection_rects

Ví dụ: `cargo run --release --example text_bench` (`crates/pavo-engine/examples/text_bench.rs`).
Font nhúng Be Vietnam Pro, 16 dp, văn bản Latin / tiếng Việt có dấu / hỗn hợp, có và không xuống
dòng (480 dp). Windows, một máy, một lần chạy: đây là SỐ ĐO của máy này, không phải ngân sách.
`caret1st` là caret_rect đầu tiên (dựng bảng điểm dừng); `caret100`/`hit100` là 100 lần hỏi.

## Trước khi sửa (đã đo): bảng điểm dừng là O(n²) với một dòng dài

| văn bản (không xuống dòng) | layout | caret1st (dựng bảng) |
|---|---|---|
| Latin 10k | 3,8 ms | 28,9 ms |
| Latin 100k | 37,9 ms | **3 366 ms** |
| Tiếng Việt 100k | 42,6 ms | **3 432 ms** |
| Hỗn hợp 100k | 38,3 ms | **4 123 ms** |

Gấp 10 lần độ dài thì bảng điểm dừng chậm ~115 lần: O(n²). Nguyên nhân: `x_at` quét mọi glyph của
dòng cho mỗi ranh giới grapheme, và mỗi dòng lại lọc lại toàn bộ danh sách ranh giới.
Test hồi quy `building_caret_stops_scales_linearly_with_line_length`: ĐỎ trước sửa (x16,0 khi gấp
4 lần văn bản; tuyến tính là x4).

## Sau khi sửa (chỉ mục glyph theo dòng + tìm nhị phân ranh giới)

| văn bản | wrap | layout | caret1st | caret100 | hit100 | selAll |
|---|---|---|---|---|---|---|
| Latin 1k | không | 0.79 | 0.141 | 0.179 | 0.114 | 0.004 |
| Latin 1k | có | 0.41 | 0.136 | 0.188 | 0.010 | 0.004 |
| Latin 10k | không | 3.96 | 1.360 | 1.709 | 1.130 | 0.031 |
| Latin 10k | có | 3.72 | 1.252 | 1.893 | 0.014 | 0.037 |
| Latin 100k | không | 37.34 | 14.831 | 17.544 | 11.622 | 0.309 |
| Latin 100k | có | 40.54 | 11.792 | 19.811 | 0.048 | 0.383 |
| Tiếng Việt 1k | không | 0.64 | 0.157 | 0.378 | 0.113 | 0.003 |
| Tiếng Việt 1k | có | 0.44 | 0.118 | 0.400 | 0.010 | 0.005 |
| Tiếng Việt 10k | không | 4.29 | 1.535 | 3.764 | 1.108 | 0.031 |
| Tiếng Việt 10k | có | 4.37 | 1.083 | 3.977 | 0.014 | 0.040 |
| Tiếng Việt 100k | không | 44.53 | 16.981 | 46.219 | 11.232 | 0.315 |
| Tiếng Việt 100k | có | 49.78 | 10.868 | 41.352 | 0.049 | 0.384 |
| Hỗn hợp 1k | không | 0.52 | 0.163 | 0.263 | 0.119 | 0.003 |
| Hỗn hợp 1k | có | 0.43 | 0.123 | 0.280 | 0.011 | 0.004 |
| Hỗn hợp 10k | không | 3.93 | 1.793 | 2.636 | 1.111 | 0.032 |
| Hỗn hợp 10k | có | 3.84 | 1.186 | 2.814 | 0.014 | 0.039 |
| Hỗn hợp 100k | không | 37.90 | 16.985 | 26.438 | 11.098 | 0.324 |
| Hỗn hợp 100k | có | 39.39 | 11.807 | 28.933 | 0.045 | 0.376 |

(ms, đủ 18 hàng của ví dụ.) Từ 10k lên 100k: layout x9-11, bảng điểm dừng x10-11 (tuyến tính). Bảng
điểm dừng 100k không xuống dòng: 3,4 s → 15-17 ms (~200 lần nhanh hơn).

## Còn lại (không sửa vì không phải O(n²))
- Mỗi lần `caret_rect`/`hit_test` tìm tuyến tính trong điểm dừng: ~0,1-0,4 ms ở 100k ký tự cho một
  lần hỏi (O(n) mỗi lần, không bình phương). Ứng dụng soạn thảo hỏi một lần mỗi khung nên ổn;
  nếu sau này cần hỏi hàng nghìn lần mỗi khung thì dùng tìm nhị phân.
- `selection_rects` toàn bộ 100k: ~0,4 ms.
- Chưa đo: văn bản RTL/bidi hỗn hợp, văn bản có span, thời gian bộ nhớ đỉnh.
- Test hồi quy dùng bộ đếm thao tác xác định (`text::caret::tests::table_work_is_linear_in_the_text`:
  ≤ 8 thao tác/ký tự và tỉ lệ ≈ 4 khi gấp 4 lần văn bản), không dùng đồng hồ nên không flaky;
  mô phỏng lại bản O(n²) làm test đỏ (36 triệu thao tác ở 6k ký tự).

## F1: `hit_test` mỗi lần gọi, có RTL/BiDi (đo, "máy này")

`text_bench` nay có thêm văn bản Hebrew, Arabic và BiDi (Hebrew + Latin + số + Arabic) và cột
`hit/call(us)` (thời gian trung bình MỘT lần `hit_test`, 100 điểm rải đều). `hit_test` dựng một `Vec`
ứng viên cho dòng được trúng (cấp phát mỗi lần gọi). Số đo trước khi quyết có sửa không (bản hiện tại,
một dòng không xuống dòng; trung vị của 3 lần chạy; xuống dòng thì dòng ngắn nên 0,3-0,9 us):

| văn bản | 1k ký tự | 10k | 100k |
|---|---|---|---|
| Latin | 3,1 us | 31 us | 690 us |
| Hebrew | 3,0 us | 29 us | 640 us |
| Arabic | 3,1 us | 32 us | 622 us |
| BiDi hỗn hợp | 4,0 us | 37 us | 1181 us |

Thí nghiệm A/B (hai tệp thực thi xen kẽ 3 lần, cùng máy): bản KHÔNG cấp phát `Vec` (hai lượt qua điểm
dừng) nhanh ~1,9x ở Latin/Hebrew 100k (690 -> 368 us) và ~3,2x ở BiDi 100k (1181 -> 372 us), nhưng chậm
hơn ~20% ở 1k-10k (3,1 -> 3,7 us; 30 -> 37 us).

Kết luận: KHÔNG sửa. Một lần gọi tối đa ~1,2 ms ở trường hợp cực đoan (một dòng 100k ký tự, BiDi), còn
~0,03 ms ở 10k, tức < 1 khung (16,7 ms) với mỗi lần di chuột/chạm một lần gọi; chênh lệch tuyệt đối
của việc bỏ `Vec` không đáng kể ở cỡ văn bản thực tế (và còn xấu đi ở văn bản nhỏ). Nếu sau này cần
hỏi hàng nghìn lần mỗi khung, hướng đúng là tìm nhị phân trên điểm dừng (dòng thuần một hướng), không
phải bỏ `Vec`. Số đo là của máy chạy lúc đó (máy dùng chung, dao động theo tải), không phải ngân sách.

## Lần đầu dùng mỗi độ đậm và kiểu nghiêng (đo 2026-12-28)

Lệnh: `cargo test -p pavo-engine --release --lib text::bench_first_use -- --ignored --nocapture`, 10 `TextSystem` mới cho mỗi dòng, ghi trung vị của
`measure`. Máy Linux dùng chung, tải trung bình khoảng 5 tới 6 lúc đo, 8 mặt font hệ thống: chỉ để biết cỡ độ lớn.

| font | face | chữ | kiểu | lần đầu, ms trung vị | chuỗi khác cùng kiểu, ms trung vị | shape lần đầu |
|---|---:|---|---|---:|---:|---:|
| nhúng | 2 | một font | thường | 0.083 | 0.032 | 1 |
| nhúng | 2 | một font | 600 | 0.068 | 0.023 | 1 |
| nhúng | 2 | một font | đậm | 0.066 | 0.022 | 1 |
| nhúng | 2 | một font | nghiêng | 0.065 | 0.022 | 1 |
| nhúng | 2 | một font | đậm nghiêng | 0.064 | 0.022 | 1 |
| nhúng | 2 | có dự phòng | thường | 0.090 | 0.026 | 1 |
| nhúng | 2 | có dự phòng | 600 | 0.141 | 0.067 | 3 |
| nhúng | 2 | có dự phòng | đậm | 0.134 | 0.065 | 3 |
| nhúng | 2 | có dự phòng | nghiêng | 0.132 | 0.061 | 3 |
| nhúng | 2 | có dự phòng | đậm nghiêng | 0.130 | 0.061 | 3 |
| hệ thống | 8 | một font | thường | 0.513 | 0.048 | 1 |
| hệ thống | 8 | một font | 600 | 1.602 | 0.178 | 3 |
| hệ thống | 8 | một font | đậm | 1.054 | 0.155 | 3 |
| hệ thống | 8 | một font | nghiêng | 0.718 | 0.106 | 3 |
| hệ thống | 8 | một font | đậm nghiêng | 0.681 | 0.093 | 3 |
| hệ thống | 8 | có dự phòng | thường | 0.684 | 0.162 | 1 |
| hệ thống | 8 | có dự phòng | 600 | 1.162 | 0.421 | 3 |
| hệ thống | 8 | có dự phòng | đậm | 0.957 | 0.371 | 3 |
| hệ thống | 8 | có dự phòng | nghiêng | 0.767 | 0.336 | 3 |
| hệ thống | 8 | có dự phòng | đậm nghiêng | 0.910 | 0.350 | 3 |

- Lần đầu dùng một kiểu tốn 0,06 tới 0,14 ms với font nhúng và 0,5 tới 1,6 ms với font hệ thống. Các lần sau với chuỗi khác tốn dưới 0,5 ms.
- Chữ đậm hay nghiêng có ký tự mà mặt font được xin không có thì shape **ba lần** thay vì một (dàn thử, dàn chữ thường để biết font dự phòng, dàn lại).
  Với font nhúng, chuỗi như vậy tốn khoảng 2,3 tới 2,6 lần chữ thường, ở mỗi chuỗi mới. Chuỗi đã có trong bộ nhớ đệm thì không shape lại.
- Ở bảng font hệ thống, cả chữ Việt không có chữ Hán cũng shape ba lần. Nguyên nhân có thể là mặt đậm hay nghiêng của máy đó không phủ hết chữ; chưa kiểm.
- **Chưa đo:** Windows và macOS, máy có hàng trăm mặt font, và máy rảnh.

## Bỏ chữ ngoài vùng nhìn: giá của phép kiểm và phần lợi (đo 2026-12-29)

Lệnh: `cargo test -p pavo-engine --release --lib long_list_time_bench -- --ignored --nocapture`. Máy Linux dùng chung, GPU giả lập trên CPU (lavapipe),
tải trung bình khoảng 6. Danh sách dòng cao 20 dp, thấy 30 dòng. Thời gian khung là cả lượt vẽ offscreen, có đọc ảnh về; trung vị của 40 khung (khung đầu: một
lần đo).

Một lần hỏi `text_misses`: 18 ns với chữ trong khung, khoảng 270 ns với chữ ở xa.

| dòng | cách vẽ | khung đầu, ms | khung y hệt, ms | khung cuộn một dòng, ms | dàn mỗi khung cuộn |
|---:|---|---:|---:|---:|---:|
| 30 | bỏ chữ ẩn | 19,3 | 1,20 | 1,39 | 0 |
| 30 | dàn tất cả | 24,4 | 1,67 | 1,70 | 0 |
| 1.000 | bỏ chữ ẩn | 28,1 | 2,89 | 2,95 | 1 |
| 1.000 | dàn tất cả | 37,4 | 2,41 | 2,97 | 0 |
| 10.000 | bỏ chữ ẩn | 30,9 | 6,00 | 7,18 | 1 |
| 10.000 | dàn tất cả | 197,3 | 149,8 | 153,9 | 10.000 |

- 10.000 dòng: khung cuộn nhanh khoảng 21 lần. Phép kiểm chiếm khoảng 2,7 ms trong 7,2 ms (10.000 lần hỏi).
- 1.000 dòng: không thấy lợi ở các khung sau, vì bố cục của mọi dòng còn nằm trong bộ nhớ đệm; chênh lệch cỡ nửa mili giây là mức dao động của máy.
- Chữ đang thấy gần như không tốn thêm.
- **Chưa đo:** GPU thật, Windows.

## Vì sao chữ mềm và mảnh ở tỉ lệ 100 % (đo 2026-12-29)

Lệnh: `cargo test -p pavo-engine --lib text::sharpness_probe -- --ignored --nocapture` (thêm `TEXT_PROBE_DIR=<thư mục>` để có ảnh). Be Vietnam Pro 12 tới 20 dp,
tỉ lệ 1, offscreen. Mỗi hàng đổi đúng một thứ so với cách vẽ mặc định (`enhanced`). Độ đậm: tổng tương phản nhìn thấy; lõi đặc: phần pixel có mực đạt trên 0,9; mép
dọc: càng lớn thì mép càng gọn.

| nền | cách vẽ | độ đậm | lõi đặc | mép dọc |
|---|---|---:|---:|---:|
| sáng | trộn tuyến tính, không bù (bản 1.0) | 3830 | 0,185 | 1,073 |
| sáng | mặc định | 4797 | 0,205 | 0,918 |
| sáng | mặc định, bút ngang ở pixel nguyên | 4799 | 0,207 | 0,926 |
| sáng | mặc định, tắt hinting | 4612 | 0,182 | 0,919 |
| tối | trộn tuyến tính, không bù (bản 1.0) | 6212 | 0,358 | 0,761 |
| tối | mặc định | 6212 | 0,358 | 0,761 |
| tối | mặc định, bút ngang ở pixel nguyên | 6197 | 0,375 | 0,764 |
| tối | mặc định, tắt hinting | 6091 | 0,319 | 0,766 |

- **Trộn tuyến tính** là nguyên nhân lớn nhất trong ba thứ đã thử: bù độ phủ cho chữ tối làm chữ đậm thêm 25 %. Đã có từ 1.1.0 (`TextContrast::Enhanced`).
- **Vị trí lẻ:** chiều dọc luôn ở pixel nguyên (`pens_are_fractional_only_across`). Chiều ngang theo bước 1/4 pixel; làm tròn chỉ đổi các số dưới 1 % trên nền sáng và
  lõi đặc 5 % trên nền tối, lại làm khoảng cách chữ không đều. Không đổi.
- **Hinting** đang bật, chỉ theo chiều dọc; tắt đi thì chữ nhạt hơn. Không đổi.
- **Còn lại:** khử răng cưa là thang xám, không có ClearType. Phép đo này không dùng Segoe UI; chữ có đủ sắc hay không cần mắt người.
