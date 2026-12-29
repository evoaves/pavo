# Ví dụ `web_map_3d`: bản đồ mà mỗi lô là một ngôi nhà

Cùng dữ liệu và cùng cách nói chuyện với trang như [`web_map`](../web_map/README.md), nhưng mỗi lô hiện thành một ngôi nhà 3D nhìn nghiêng:
sân, tường, cửa sổ, cửa, mái và bóng trên nền. Mái mang màu đậm của tình trạng, tường mang màu nhạt: xanh là còn trống,
cam là đang giữ, đỏ là đã bán. Nhà do mã dựng, không tải tệp mô hình nào.

| Thao tác | Việc |
|---|---|
| Kéo chuột trái, hoặc kéo một ngón | Dịch; điểm mặt đất đã nắm luôn ở dưới con trỏ |
| Cuộn, hoặc chụm hai ngón | Phóng quanh điểm mặt đất dưới con trỏ |
| Giữ chuột phải rồi kéo | Xoay quanh giữa cửa sổ; kéo dọc thì đổi góc nghiêng |
| Bấm một nhà hoặc sân của nó | Trang nhận mã lô, nhà và sân đổi sang vàng |

API 3D và chạy trên web đều là **Experimental**. Phần đã kiểm và chưa kiểm: cuối trang.

## Các tệp

| Tệp | Nội dung |
|---|---|
| `house.rs` | Hình của một nhà: ba kiểu, các mặt, bóng, bấm trúng, gộp thành lưới |
| `camera.rs` | Camera nghiêng: dịch, phóng, xoay, đổi giữa cửa sổ và mặt đất |
| `town.rs` | Khu nhà đang hiện: phản ứng với chuột và chạm, các lưới, chỗ của nhãn. `tests/web_map_3d.rs` kiểm ba tệp này |
| `main.rs` | `App` nối `town.rs` với engine, và các hàm cho trang gọi |
| `native.rs`, `sample.rs` | Bản cửa sổ, `--check`, và dữ liệu mẫu |
| `index.html` | Trang |

Phần đọc JSON và hộp thư `Inbox` là tệp `../web_map/map.rs`, dùng nguyên.

## Dựng và chạy

Bản cửa sổ:

```sh
cargo run --release -p pavo-engine --example web_map_3d               # 60 lô
cargo run --release -p pavo-engine --example web_map_3d -- --lots 2000
```

Không cần màn hình: chạy cùng ứng dụng theo một kịch bản chuột, kiểm từng khung và ghi `nha.1.png` tới `nha.6.png`:

```sh
cargo run --release -p pavo-engine --example web_map_3d -- --check --software --out nha.png
```

Bản web cần một lần: `rustup target add wasm32-unknown-unknown`, và `wasm-bindgen-cli` đúng phiên bản `wasm-bindgen` trong `Cargo.lock`
(hiện là `cargo install wasm-bindgen-cli --version 0.2.130 --locked`). Từ gốc repo:

```sh
cargo build -p pavo-engine --example web_map_3d --target wasm32-unknown-unknown --release --locked
wasm-bindgen --target web --no-typescript --out-dir target/web_map_3d target/wasm32-unknown-unknown/release/examples/web_map_3d.wasm
cp crates/pavo-engine/examples/web_map_3d/index.html target/web_map_3d/
cp crates/pavo-engine/tests/fonts/BeVietnamPro-Regular.ttf crates/pavo-engine/tests/fonts/OFL.txt target/web_map_3d/
python -m http.server 8080 --bind 127.0.0.1 --directory target/web_map_3d
```

Mở `http://localhost:8080/`. WebGPU cần `https` hoặc `localhost`; mở tệp trực tiếp (`file://`) không chạy.

## Trang và ứng dụng nói chuyện thế nào

`startMap`, `stopMap`, `setLots`, `setFont` và `onLotClick` cùng tên, cùng tham số và cùng JSON với `web_map`: trang đang dùng `web_map` chỉ cần
đổi tên module. Định dạng JSON, gỡ và mở lại, nạp font, đặt canvas vào trang: xem [README của `web_map`](../web_map/README.md).

Nhà suy ra từ hình chữ nhật của lô: rộng 76 % cạnh ngắn, dài nhất gấp đôi bề rộng, chiều cao theo bề rộng. Cửa luôn ở phía `y` lớn, vì dữ
liệu không nói mặt nào của lô giáp đường. Kiểu nhà theo diện tích lô:

| Diện tích lô | Kiểu |
|---|---|
| dưới 80 m² | Nhà một tầng, mái hai dốc, nóc theo cạnh dài |
| từ 80 m² | Nhà phố hai tầng, mái bằng |
| từ 120 m² | Biệt thự hai tầng, mái bốn dốc |

Bóng là hình nhà chiếu xuống nền theo tia đèn, vẽ bằng một lưới đục phẳng nằm ngay trên mặt sân.

## Giới hạn

**Của API 3D**

- **Mỗi vật có một màu, và chỉ các vật liền nhau chung lưới mới gộp thành một lệnh vẽ**. Vẽ mỗi nhà bằng ba bốn vật có lưới
  riêng thì 2.000 lô là 6.000 tới 8.000 lệnh mỗi khung. Ví dụ gộp mọi mặt cùng màu vào một lưới: 11 lưới cho cả khu, thêm một cho nhà đang chọn, 60 hay 2.000 lô
  cũng vậy.
- **Lưới bất biến.** Vì gộp như trên, mỗi lần `setLots`, kể cả khi chỉ một lô đổi tình trạng, là dựng lại và tải lại cả 11 lưới. Bấm chọn
  chỉ tạo lại lưới của một nhà.
- **Ngân sách lưới.** Mỗi nhà tốn khoảng 4,2 KB GPU, quá nửa là cửa sổ: 60 lô là 0,25 MB, 2.000 lô là 8,4 MB, so với ngân sách mặc định 1 GiB.
  Trần 4.194.304 đỉnh mỗi lưới chạm trước ở lưới cửa sổ (96 đỉnh mỗi nhà hai tầng), khoảng 43.000 lô. Quá trần hay hết ngân
  sách thì lưới đó không hiện và lý do được ghi ra Console.
- **Trên web ví dụ không báo lưới bị GPU từ chối.** Lúc vừa tạo, `mesh_status` là `Pending` tới khi trình duyệt trả lời, rồi thành `Ready`
  hoặc `Failed` mà không có sự kiện. Ví dụ chỉ đọc nó ngay sau khi tạo, nên không thấy `Failed`; lưới bị từ chối chỉ không được vẽ.
  Phần này của engine mới kiểm bằng giả lập, chưa chạy trong trình duyệt thật.
- **Không có bóng đổ, texture hay vật trong suốt.** Nhà đang chọn vì vậy đổi hẳn màu chứ không có viền sáng. Bóng là hình giả: một màu trên
  cả sân lẫn đường, không leo lên tường nhà bên, và giữ nguyên màu khi nhà được chọn.
- **Không có hàm chiếu hay tia công khai.** Ví dụ tự tính lại phép chiếu của `Camera3d` để đặt nhãn và để biết nhà nào bị bấm.
- **Khử răng cưa cao nhất là 4 mẫu, nên mép mái vẫn hơi gợn.** Ví dụ đã bật `Msaa::Auto`, ô 3D vẽ ở 4 mẫu: giữa mái và sân có tối đa ba bậc
  màu. API không có mức cao hơn và ô 3D không vẽ được ở độ phân giải lớn hơn chỗ hiện, nên màn hình tỷ lệ 100 % còn thấy bậc ở mép xiên có
  màu tương phản mạnh. 4 mẫu tốn 36 byte mỗi pixel của canvas: 75 MB ở 1920 × 1080. Thiếu chỗ thì engine tự hạ về 1 mẫu, và ví dụ ghi một
  dòng ra Console.

**Của ví dụ**

- Không xoay được bằng cảm ứng: chụm hai ngón chỉ báo tỷ lệ, không báo góc.
- Lô chồng lên nhau thì mặt sân chồng nhau và có thể nhấp nháy.
- Nhãn luôn nằm trên nhà, kể cả khi chỗ của nó khuất sau nhà, và không tự tránh nhau.
- Toạ độ lưới là `f32` tính từ giữa khu đất: khu rộng hơn khoảng 100 km thì nhà ở rìa bắt đầu lệch cỡ centimet.

## Đã kiểm và chưa kiểm

Đã kiểm (2026-12-27, Linux, bộ vẽ phần mềm llvmpipe):

- 22 test của phần tính toán (`cargo test -p pavo-engine --test web_map_3d`), gồm phép chiếu đối chiếu với `glam` và bấm trúng mái cả 60 nhà.
- `--check` với 60 và 2.000 lô: bấm trúng nhà, mái của nó thành màu vàng, phóng, xoay, dịch, tạo lại lưới sau khi mất GPU, không vật nào bị bỏ,
  không khung nào mất khử răng cưa. Đã xem ảnh của kịch bản 60 lô.
- Bản `wasm32` biên dịch được.

**Chưa kiểm:** bản web trước đã được xem trong trình duyệt, nhưng các kiểu nhà, cửa sổ và bóng hiện nay thì chưa. Chưa mở cửa sổ, chưa đo độ mượt
trên GPU thật.

Kiểm tay trên Chrome và Edge, cửa sổ thường, mở F12 xem Console:

| # | Làm | Phải thấy |
|---|---|---|
| 1 | Mở trang | "Đang chạy.", ba dãy nhà đủ ba kiểu nằm trọn trong canvas, bóng đổ về một phía và không nhấp nháy, bốn nhãn đủ dấu, Console không có lỗi |
| 2 | Bấm một mái nhà, rồi bấm sân của nhà khác, rồi bấm mặt đường | Nhà vừa bấm thành vàng và "Lô vừa bấm" ghi đúng mã; bấm mặt đường thì hết vàng, "chỗ trống" |
| 3 | Kéo chuột trái từ một góc sân | Góc đó đi theo con trỏ; "Lô vừa bấm" không đổi |
| 4 | Giữ chuột phải rồi kéo ngang, kéo dọc | Khu nhà xoay theo tay; nghiêng dừng ở hai mức; không hiện menu chuột phải |
| 5 | Cuộn với con trỏ trên góc một sân | Góc đó đứng yên; phóng hết cỡ mắt vẫn ở trên mái; trang không cuộn |
| 6 | "Gửi 2.000 lô", thu nhỏ, kéo và xoay | Mượt; ghi lại nếu giật |
| 7 | "Đổi tình trạng" nhiều lần | Màu đổi, khung nhìn và nhà đang chọn giữ nguyên |
| 8 | "Gửi JSON hỏng", "Gửi danh sách rỗng", "Gửi 60 lô" | Bị từ chối kèm lý do và hình không đổi; trống; hiện lại ở khung nhìn cũ |
| 9 | "Gỡ bản đồ", "Mở lại" | Nhà và nhãn hiện lại, bấm vẫn trúng |
| 10 | Kéo góc dưới bên phải của khung bản đồ | Nhà không méo, giữa cửa sổ vẫn là chỗ cũ |
