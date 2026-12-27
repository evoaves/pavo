# Pavo Engine `1.0.0`: giới hạn đã biết

Ghi chú phát hành chung: [`RELEASE_NOTES.md`](../../RELEASE_NOTES.md) ở gốc repo. Cách dùng: [`SDK.md`](SDK.md). Các câu "chưa thử", "chưa kiểm" tính tới 2026-12-27.

## Nên đọc trước

- **GPU AMD và Intel chưa thử trên Windows.** Mọi lượt cửa sổ thật trên Windows chạy trên một máy, NVIDIA RTX 5060.
- **Bộ nhớ tăng khoảng 4 MiB mỗi giờ** khi vẽ liên tục 60 khung/giây trên Windows với Vulkan và NVIDIA. Ứng dụng chỉ vẽ khi có thay đổi thì tăng ít hơn. Chương trình nhỏ gọi thẳng Vulkan, không có engine, cũng tăng; nhiều khả năng do driver. Mới đo trên một GPU và một driver. Cách tránh có thể thử: đặt `WGPU_BACKEND=dx12`; phép thử không có engine trên DirectX 12 không tăng.
- **Mất GPU có thể để rò bộ nhớ.** Khi driver khởi động lại, engine tự tạo lại GPU; ứng dụng phải tạo lại texture, nhóm tứ giác và lưới 3D khi nhận `GpuRestored`. Nếu driver cũ không trả lời, engine bỏ lại GPU cũ mà không giải phóng, báo `GpuUnavailable`, và phải mở lại ứng dụng. Trong ca hiếm, thư viện đồ hoạ vẫn có thể làm tiến trình dừng đột ngột. Mới kiểm bằng giả lập, chưa gây được mất GPU hay mất surface thật.
- **Cửa sổ rảnh giữ nhiều bộ nhớ hơn mức dùng.** Đo ở 1080p trên RTX 5060:

  | Lúc rảnh | Bộ nhớ đồ hoạ | Bộ nhớ tiến trình |
  |---|---|---|
  | Vulkan | 154 MiB | 228 MiB |
  | DirectX 12 | 243 MiB | 376 MiB |

- **Chưa có trợ năng.** Trình đọc màn hình không đọc được ứng dụng Pavo.
- **Web và di động là thử nghiệm.** Web chỉ chạy qua `platform::run_on_canvas`; mới thử trong Edge và mở một lần trong Chrome, trên một máy Windows. Android mới chạy trên một điện thoại. iOS và macOS chưa chạy lần nào.

## Đã thử ở đâu

Các lượt cửa sổ và điện thoại dưới đây chạy trên bản phát triển **trước 1.0.0**, chưa làm lại trên bản này.

| Máy | Đã thử |
|---|---|
| Windows 11, RTX 5060, Vulkan | Kiểm tay 2026-12-23 và 2026-12-24: đổi cỡ, thu nhỏ, tỷ lệ 100/125/150/200 %, khoá máy, ngủ rồi thức, rút màn hình phụ, khung tự vẽ, Telex của Windows, clipboard, phím, texture, ảnh. Một lượt 8 giờ (2026-12-24): bộ nhớ +3 MiB, không lỗi GPU |
| Cùng máy, DirectX 12 | `texture_window` kiểm tay; 21 ví dụ chạy bằng script, không phím, không chuột |
| Bộ vẽ phần mềm (WARP, lavapipe) | Test tự động trong CI |
| Linux, GPU AMD Radeon RX 580 (Mesa, Vulkan) | Bộ test đạt, trừ hai test hết bộ nhớ thật không chạy; các test đòi bộ vẽ phần mềm chạy bằng llvmpipe, không trên card AMD. Không có cửa sổ, không đo thời gian |
| Linux, GPU Intel tích hợp và GPU NVIDIA | Một lượt test ngắn, không có cửa sổ |
| Linux, màn hình ảo (Xvfb) | Một lượt cửa sổ 90 giây, bộ vẽ phần mềm. Chưa mở cửa sổ trên màn hình thật |
| Điện thoại arm64, Android 13 | Khởi động, chữ sans và đơn cách, dấu tiếng Việt; với bản vá phông cục bộ: chạm, xoay, về màn hình chính rồi quay lại |

## Chưa đo hoặc chưa thử

| Phần | Tình trạng |
|---|---|
| Nhóm tứ giác | Thử trên một máy Windows (RTX 5060), bản desktop và trong Edge: 100.000 hình tốn 0,2 tới 0,4 ms CPU mỗi khung trên web và khoảng 0,1 ms GPU trên desktop. Chưa thử Chrome, GPU tích hợp và điện thoại. Cỡ nhỏ nhất, viền và chọn cạnh có viền mới chạy trên bộ vẽ phần mềm, chưa đo thời gian |
| 3D | Đo thời gian trên RTX 5060 (Vulkan, 1920 × 1080, 4 mẫu): trung vị 0,74 ms với 1.000 vật và 5,13 ms với 10.000 vật (đo khi mỗi vật còn là một lệnh vẽ, chưa đo lại). Ảnh, bộ nhớ và cửa sổ thật chưa kiểm trên GPU thật. Ảnh hưởng tới thời gian khung 2D chưa đo. Trên web mới biên dịch |
| Nét đứt, path gộp | Chỉ trên bộ vẽ phần mềm; thời gian dựng lưới chưa đo đúng cách |
| Chụm hai ngón | Test đơn vị, và chạm giả lập trong Edge. Chưa thử trên màn cảm ứng hay touchpad |
| Kéo thả tệp, tệp từ clipboard, app id | Chỉ test đơn vị; chưa kéo tệp thật, chưa thử với trình quản lý tệp hay màn hình nền Linux |
| Gỡ khỏi trang web | Thử trong Edge chạy ẩn trên RTX 5060: sau 20 vòng không còn gì sót lại. Ở các vòng không nghỉ, tiến trình GPU của trình duyệt tăng 22 tới 59 MB rồi về dưới mức ban đầu trong vòng một phút. Chưa thử Chrome hay cửa sổ Edge thường |
| Bộ nhớ và việc chờ GPU trên web | Giả lập trên bộ vẽ phần mềm. Chưa mở trong trình duyệt; mức bộ nhớ thật chưa đo |
| Bỏ nội dung ngoài vùng nhìn | Chi phí của phép kiểm thêm cho mỗi hình và glyph, và phần lợi ở danh sách dài, chưa đo |
| Lớp và blur nền (nội bộ) | Khung không có lớp đạt trần thời gian CPU trên một máy Linux với bộ vẽ phần mềm, đo trước khi có các bước blur nền. Chưa thử GPU thật |
| Đường dẫn build trong tệp release | Một test tự động tìm trong tệp test bản release trên Linux và Windows. Chưa kiểm trên macOS |
| Nạp font ở `web_map`, vị trí con trỏ khi cuộn trên web | Chưa thử trong trình duyệt; phần cuộn mới kiểm bằng test trên native |
| Kiểm tay trên Windows và lượt cửa sổ 8 giờ | **Chưa làm trên bản này**. Lượt 8 giờ gần nhất đạt ngày 2026-12-24, trên bản phát triển |

## Cửa sổ và nhập liệu

- Mỗi ứng dụng một cửa sổ.
- Kéo thả tệp không có trên Wayland, web và di động. Trên X11, sự kiện kết thúc một lần kéo có thể bị thiếu.
- Tệp từ clipboard: trên X11, lời gọi có thể chặn khoảng 4 giây khi ứng dụng kia không trả lời. Chưa đọc được ảnh từ clipboard.
- Màn cảm ứng và bút trên Windows: chỉ ngón đầu tiên (hoặc đầu bút) có tác dụng, như chuột, trừ khi bật chụm hai ngón. Vuốt không cuộn, giữ lâu không thành nút phụ, không có lực bút; khung tự vẽ không kéo hay đổi cỡ được bằng ngón. Chưa thử trên máy có màn cảm ứng.
- Cỡ nhỏ nhất, cửa sổ không đổi cỡ, biểu tượng và theme hệ thống: đã kiểm tay trên một máy Windows 11 ở một bản phát triển trước, chưa kiểm lại trên bản này; chưa thử trên cửa sổ thật ở hệ điều hành khác.
- Chưa thử: tắt IME giữa lúc đang soạn; mở menu hệ thống trong lúc đang kéo; từng mục của menu do ứng dụng mở.
- Một lần, khi UniKey đang chạy, ứng dụng không nhận sự kiện nhả của phím Shift. Chưa tái hiện được.
- Con trỏ chuột chỉ có năm hình; chưa đặt được ảnh riêng.
- Đóng ứng dụng khi driver treo: cửa sổ ẩn ngay, tiến trình chờ tối đa 5 giây. Chưa thử với driver treo thật.
- `WGPU_BACKEND` sai tên, hoặc nêu backend mà máy không có, là lỗi; engine không tự chọn backend khác.
- Android: chưa kiểm vùng an toàn, chữ serif và bộ nhớ khi nạp phông. Hệ thống huỷ rồi tạo lại ứng dụng có thể gây treo.

## Vẽ 2D và 3D

- Chưa có: blur và hiệu ứng lớp; gradient cho chữ hay viền; bóng cho chữ hay path; clip theo path; render pass riêng; mipmap.
- Cửa sổ vẽ lại toàn bộ ở mỗi khung, kể cả khi chỉ một phần nhỏ đổi.
- **Nội dung ngoài vùng nhìn:** chữ ở đó vẫn được dàn, glyph ẩn ở gần mép vẫn chiếm chỗ trong atlas và cache glyph, và mỗi lệnh vẫn tốn thời gian CPU. Danh sách dài thì chỉ nên thêm các hàng nhìn thấy.
- Cạnh path có răng cưa ở mặc định `Msaa::Off`. Muốn mịn thì bật `Msaa::Auto`.
- Path quá phức tạp bị bỏ cả hình, vd. tô biểu đồ 10.000 điểm. `Diagnostics::paths_dropped` đếm các path này.
- **Path gộp:** tường 5.000 viên gạch đã gần trần công của một path. Path bị từ chối có thể tốn tới ba lần trần đó ở khung đầu tiên vẽ nó.
- Path tô bán trong suốt hiếm khi có chấm đậm. Nét kiểu `Round` có thể rộng hơn thiết kế vài pixel khi nét rất dày.
- **Nhóm tứ giác:** mỗi cạnh có viền trên cả chiều dài hoặc không có. Cạnh chỉ chung một phần thì tách hình ở chỗ đó.
- **3D nhiều vật:** chỉ các vật đứng liền nhau và chung lưới mới gộp thành một lệnh vẽ; các vật xen kẽ nhiều lưới thì không. Thời gian khung sau khi gộp chưa đo.
- Clip chữ nhật có cạnh cứng. Clip bo góc lồng nhiều nhất 4 lớp, và có thể lộ màu bên dưới ở mép, dày khoảng 1 pixel; chưa thử trên cửa sổ thật.
- Giải mã ảnh chỉ có PNG. Texture chỉ dùng được với bộ vẽ đã tạo ra nó.
- Vài hệ thống Linux có bề mặt cửa sổ kiểu `PostMultiplied`: khi khung liên tiếp vượt ngân sách bộ nhớ, chế độ `Continuous` ngừng tự vẽ và ứng dụng phải tự xin khung. Chưa thử trên máy thật.

## Chữ

- Hướng đoạn chỉ tự dò, chưa ép được. Không có đậm giả: phông không có mặt chữ đậm thì vẽ chữ thường.
- Emoji SVG để trống. Glyph COLR v1 lớn hơn 1.024 pixel hoặc quá phức tạp cũng vậy; các emoji Noto nặng nhất để trống từ khoảng 400 pixel.
- Glyph rất lớn để trống, không được vẽ phóng từ cỡ nhỏ hơn, trừ chữ có mức phóng (`TextPrimitive::with_zoom`).
- **Phóng chữ và path** (`geometry::Zoom`, thử nghiệm): mới kiểm trên bộ vẽ phần mềm, chưa đo thời gian khung trên GPU thật. Ảnh glyph không quá 512 px mỗi em, trên cỡ đó thì kéo giãn nên hơi mờ. Nhiều glyph rất lớn không cùng vừa atlas thì một số glyph dùng ảnh nhỏ hơn, mờ hơn. Sau khi dừng phóng, path lớn có thể còn là lưới cũ kéo giãn trong vài khung.
- Chữ Thái chưa ngắt dòng theo từ. Không có chữ dọc. Chưa kiểm Hangul và phông CJK đầy đủ.
- Phông cố ý làm hỏng: các đường đã biết làm việc vẽ chữ rất chậm đã được chặn. Vẫn chỉ nên nạp phông từ nguồn tin cậy.

## Web

- **Lời gọi không báo việc tạo thất bại.** `create_quads` trả `Ok`, texture thành `Ready` và lưới 3D vẫn `Pending` dù GPU đã từ chối. Lỗi hiện ở một khung sau và không nêu tên tài nguyên.
- **Một phần bộ nhớ vẫn đợi trình duyệt dọn rác:** buffer tạo cho mỗi lượt vẽ 3D và các buffer nội bộ mà engine thay khi chúng lớn lên.

## Hiệu năng

- Phần lớn ngân sách mới đo trên bộ vẽ phần mềm. Chưa đo có hệ thống trên GPU thật, và chưa đo độ trễ từ nhập đến hiển thị.
- Khung có path rất lớn mất hơn 100 ms mỗi khung trên máy đo, kể cả khi path không đổi.
- Tạo nhiều GPU device cùng lúc từng treo hoặc sập, chưa rõ nguyên nhân. Engine khoá việc tạo và vẽ của `OffscreenRenderer`, nên nhiều bộ vẽ offscreen không chạy song song. Khoá này không bảo vệ việc vẽ khung của cửa sổ: chạy `OffscreenRenderer` ở luồng khác cùng lúc với cửa sổ là chưa kiểm.

## Đóng gói

- Gói `.crate` không có test, giấy phép và README. Hãy dùng git tag.
- `cargo deny` bỏ qua một cảnh báo: RUSTSEC-2026-0192, `ttf-parser` không còn được bảo trì. Đó không phải lỗ hổng đã biết. Engine nhận nó qua `cosmic-text`; bản mới nhất vẫn cần nó. Xem lại trước 2027-03-10.
