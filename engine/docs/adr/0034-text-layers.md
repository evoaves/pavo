# ADR 0034: Phần chữ tự viết, từng lớp một (T0–T4)

- **Trạng thái:** Chấp nhận (2027-01-01) cho T0 tới T4. Cả năm bước đã làm: sản phẩm dùng kho font, bộ dàn, bảng Unicode và bộ tô của engine; T4 còn vài số so với bản cũ không đạt (mục 7). Cách nạp font là (a), xem mục 4. Mỗi bước sau ghi thêm một mục vào ADR này khi xong.
- **Phạm vi:** `crates/pavo-engine/src/text/`. API công khai không đổi ở bước nào.
- **Phiên bản đã đọc:** cosmic-text 0.19.0, fontdb 0.23, harfrust 0.5, `skrifa` 0.40 và 0.44, swash 0.2.10.

## 1. Bối cảnh

Engine dàn chữ bằng `cosmic-text` và tô glyph bằng `swash`. Ba điều không sửa được từ bên ngoài:

- **Chữ đậm và nghiêng phải dàn hai lần.** Thư viện chọn font dự phòng mà không xét kiểu chữ, nên engine dàn thử, tìm cụm sai font, rồi dàn lại (`styled_fallbacks`).
- **Hai bản `skrifa`.** `cosmic-text` kéo bản 0.40, `swash` kéo bản 0.44; ứng dụng mang cả hai.
- **Kiểu của thư viện nằm khắp nơi.** Khoá ảnh glyph, mã font và dòng đã dàn là kiểu của thư viện, tới tận bộ vẽ GPU. Không thay được từng phần.

Việc thay cả cụm một lần thì quá lớn để kiểm. Cần một thứ tự mà sau mỗi bước engine vẫn phát hành được.

## 2. Quyết định

### QĐ-1. Engine có kiểu riêng; thư viện dàn chữ nằm sau một lớp ngăn

Lớp ngăn là `text/cosmic.rs` và thư mục `text/cosmic/`. Ngoài đó không tệp nào, kể cả test, được nêu `cosmic_text`. `tools/check_boundaries.py` (kiểm tra 8) canh điều này; nó
cũng cấm lớp ngăn `pub use` hay đặt bí danh cho kiểu của thư viện, và cấm đổi tên phụ thuộc trong `Cargo.toml`.

| Kiểu | Nghĩa | Nằm ở |
|---|---|---|
| `FaceId`, `Face` | Mã một mặt font trong kho; thông tin của nó | `face.rs` |
| `Fonts`, `OpenFace` | Kho font cùng bộ dàn và bộ tô; mặt font đã mở | `fonts.rs` |
| `GlyphKey`, `GlyphFlags`, `SubpixelBin` | Khoá ảnh glyph | `glyph.rs` |
| `LaidGlyph` | Glyph đã đặt | `glyph.rs` |
| `Source`, `Look` | Đoạn chữ cần dàn; kiểu của một khoảng | `laid.rs` |
| `Laid`, `LaidLine` | Chữ đã dàn; một dòng hiển thị | `laid.rs` |

(Chỗ nằm ghi theo T2; ở T0 và T1 các kiểu này ở trong lớp ngăn.)

- **`Laid` giữ nguyên bộ đệm của thư viện** và đổi kiểu lúc đọc. Chép ra mảng riêng ngay ở T0 sẽ đổi số byte mà bộ nhớ đệm đếm, tức là đổi lúc nó bỏ mục cũ. T2 mới thay ruột của `Laid`.
- **`GlyphKey` có cùng cỡ với khoá của thư viện**, cũng vì bộ đếm byte. Có test so hai bên, và so cách gom phần lẻ của vị trí bút.
- **`skrifa` được khai thẳng**, đúng bản 0.40 đã có trong khoá, với đúng các feature thư viện đang dùng. Bật thêm `autohint_shaping` sẽ đổi nét chữ của mọi ứng dụng. Không có gói
  mới trong khoá. Khi `cosmic-text` ra đi ở T2, `skrifa` ở lại.
- `swash` và `zeno` có lớp ngăn riêng từ T4: `text/old_ink.rs`. Kiểm tra 8 canh cả hai lớp.

### QĐ-2. Thứ tự

| Bước | Việc | Cỡ (dòng) | Ra khỏi khoá |
|---|---|---|---|
| T0 | Lớp ngăn. Không đổi hành vi | 500–900 | |
| T1 | Kho font riêng: tìm thư mục, đọc tên, độ đậm, kiểu, độ giãn, đơn cách, `.ttc` | 1200–1800 | Chưa |
| T2 | Dàn chữ riêng, gọi thẳng `harfrust` | 2000–3000 | `cosmic-text`, `fontdb`, `skrifa` bản thứ hai |
| T3 | Bảng Unicode riêng: UAX #9, #14, #24, #29 | 1200–2000 | Các crate `unicode-*` của phần chữ |
| T4 | Bộ tô riêng: phủ, nét của SVG, CBDT/sbix, COLR v0 | 1500–2500 | `swash`, `zeno` |

- **T1 chạy song song với kho cũ.** Kho cũ vẫn cấp font cho `cosmic-text`; kho mới chỉ được so với nó. Số crate chưa giảm.
- **Đường đi của T2:** dòng cứng, BiDi, tách theo hệ chữ, font và kiểu mà không chia đôi một ký tự người đọc thấy, chọn font cho từng cụm, `harfrust`, ngắt dòng, thứ tự hiển thị của
  từng dòng, canh lề. Font được chọn theo thứ tự: font đã xin, danh sách của app, danh sách của hệ điều hành cho hệ chữ đó, rồi bất kỳ font nào có ký tự. Kiểu đậm và nghiêng được xét ngay
  ở bước chọn, nên bỏ được lần dàn thứ hai.
- **T2 cần một trần cho công của `harfrust`**, vì font và chuỗi đều không tin cậy.
- **T2 lấy `harfrust` bản dùng chung `read-fonts` với `swash`** để còn một bản `skrifa`. Chưa thử; nâng bản có thể đổi vị trí glyph, nên phải so riêng trước khi đổi bộ dàn.
- **T3 giữ nguyên phiên bản Unicode đang dùng**; bảng do script sinh ra và được kiểm bằng tệp test của Unicode.
- **T4 giữ bốn mức phần lẻ của vị trí bút, độ nghiêng giả 14° và cách làm tròn hộp ảnh.** `text/hidden.rs` chép phép tính hộp của `zeno`, nên phải đổi cùng lúc.
- **Dừng sau T2 vẫn ổn.** T3 và T4 độc lập với nhau.

`harfrust` và `skrifa` được giữ. Mỗi cái là 10 000 tới 20 000 dòng theo đặc tả OpenType, và lỗi ở đó chỉ lộ ra với người đọc hệ chữ đó.

### QĐ-3. Nạp font ở T1: đọc phần đầu khi quét, đọc cả tệp khi dùng

| Cách | `unsafe` | Crate | Được | Mất |
|---|---|---|---|---|
| **(a) Đọc thường. Chọn** | Không | Không | Tệp bị sửa hay cắt ngắn khi đang chạy không làm sập | Font đang dùng nằm trong RAM của tiến trình |
| (b) Ánh xạ tệp (`memmap2`) | Một module | Một | RAM dùng chung với hệ điều hành | Tệp bị cắt ngắn thì tiến trình chết; dữ liệu có thể đổi dưới một `&[u8]` |
| (c) Hỏi DirectWrite, fontconfig, CoreText | Ba chỗ nối | Tuỳ hệ | Đúng thứ tự của hệ điều hành | Mỗi hệ một kết quả, khó kiểm |

Lý do chọn (a):

- Không mở thêm module `unsafe` nào ngoài những module ADR 0024 và các ADR sau nó đã cho phép.
- Khi quét chỉ cần thư mục bảng, `name`, `OS/2`, `post`: vài KB mỗi tệp, không phải cả tệp.
- Giá phải trả có giới hạn. Font giao diện khoảng 1 MB, emoji 13 MB, chữ Hán 20 tới 37 MB. Kho giữ một số ít font lớn trong bộ nhớ, và đếm byte của chúng.

**Phải đo trước khi chốt T1:** thời gian mở cửa sổ đầu tiên (`text/bench_first_use.rs`) và RAM, trên một máy có nhiều font, với chữ Latin, chữ Hán và emoji. Chậm hơn kho cũ quá 10 % hay tốn
thêm quá một tệp font lớn nhất đang hiện thì quay lại xem (b).

### QĐ-4. So với bản cũ

| Phép so | Bước | Đạt khi |
|---|---|---|
| Ảnh golden `text_*`, `emoji_*`, `rtl_*` | T0–T3 | Giống từng byte |
| | T4 | Trong một dung sai đặt trước khi viết bộ tô, và có người xem ảnh |
| Cũ và mới trên cùng chuỗi: mã font, mã glyph, vị trí, chỗ ngắt dòng | T1, T2, T3 | Mỗi chỗ khác nhau được ghi ra và là cố ý |
| 134 chữ cái tiếng Việt có dấu, dạng dựng sẵn và tổ hợp | T2 | Như trên; dấu không rời khỏi chữ |
| Tệp test của Unicode | T3 | Đạt hết |
| Font hỏng (`text/nesting/fuzz_tests.rs`) | T1, T2, T4 | Không panic, không treo |
| Thời gian dàn, vẽ và bộ nhớ | Mọi bước | Chậm hơn 10 % thì phải nói trong ghi chú phát hành |

Chuỗi dùng để so gồm câu thật của nhiều ngôn ngữ và chuỗi trộn hệ chữ sinh ngẫu nhiên với hạt giống cố định. Thư viện cũ chuyển sang `dev-dependencies` để làm mốc, ít nhất trong một bản
phát hành. Trước khi phát hành T2 và T4, người đọc được tiếng Việt, tiếng Ả Rập và chữ Hán xem ảnh.

Chỗ dễ hỏng, mỗi chỗ cần một test trước khi thay: chọn sai font dự phòng, thiếu font người dùng tự cài, dấu tiếng Việt bị tách, chữ Ả Rập đứt nối khi đổi màu hay độ đậm, con trỏ ở
chỗ giáp Ả Rập và Latin, ngắt dòng khác, chữ nhỏ đậm hay nhạt hơn.

### QĐ-5. Quay lại

- **T0, T1, T3:** hoàn tác commit. Không có dữ liệu hay API nào phụ thuộc.
- **T2, T4:** bản phát hành đầu tiên mang cả hai đường. Cargo feature `legacy-text` (mặc định tắt) chọn đường cũ. Bản sau bỏ feature đó nếu không có lỗi chữ nào được báo. Nó là lối thoát tạm,
  không phải API ổn định.
- Mỗi bước tự cập nhật ba tệp `deny.toml`, `check_boundaries.py` và `THIRD_PARTY_NOTICES.md`.

## 3. Kết quả của T0

So bản trước và bản sau T0 trên cùng một máy Linux, bộ vẽ phần mềm:

- **Ảnh golden:** sinh lại cả 53 ảnh bằng mỗi bản; hai bộ giống nhau từng byte.
- **Ngoài golden:** 14 chuỗi (Latin, tiếng Việt, Ả Rập, Do Thái, Thái, Devanagari, Hán, emoji, trộn hướng, dòng trống) với ba họ font, bốn kiểu, ba cách canh lề, ba bộ cỡ, bề rộng và tỉ lệ,
  có và không có span, trên font của bộ test và font của máy: 6048 trường hợp. Vị trí và ảnh của mọi glyph, kích thước, đường cơ sở, con trỏ và vùng chọn đều giống.
- **Thời gian** (bản release, trung vị của sáu lượt xen kẽ mỗi bản):

| Việc | Trước | Sau |
|---|---:|---:|
| Dàn một đoạn chữ mới | 149,2 µs | 149,3 µs |
| Lấy một đoạn đã lưu | 219,5 ns | 219,9 ns |
| Dựng điểm dừng con trỏ của một đoạn | 13,02 µs | 13,05 µs |
| Tô một glyph | 28,69 µs | 28,69 µs |
| Vẽ khung 40 dòng, chữ đổi mỗi khung | 11,01 ms | 11,08 ms |
| Vẽ lại khung đó, chữ không đổi | 6,25 ms | 6,24 ms |

Mọi chênh lệch dưới 1 %, nhỏ hơn độ dao động giữa các lượt. Chưa đo trên Windows và macOS.

## 4. Kết quả của T1

Kho font riêng nằm ở `text/store.rs` và `text/store/`. Nó chỉ được biên dịch cho test: sản phẩm vẫn lấy font từ kho cũ, nên T1 không đổi gì với ứng dụng. Không thêm gói, không `unsafe`.

**So với kho cũ** (fontdb 0.23 và cosmic-text 0.19.0, trên một máy Linux). Mọi phép so dưới đây cho kết quả giống nhau:

- Thông tin mặt font: mọi font của bộ test, 20 000 bảng `name` ngẫu nhiên, mọi bản của `OS/2`, bảng bị cắt ở nhiều độ dài, 20 000 font hỏng (không panic, không treo).
- Chọn mặt font: 3000 kho ngẫu nhiên, 40 câu hỏi mỗi kho.
- Thư mục font và cấu hình fontconfig: cây thư mục và cấu hình dựng cho test. Đường dẫn của Windows, macOS, Android và iOS chỉ được kiểm với biến môi trường giả.
- Dàn chữ: 16 đoạn của nhiều ngôn ngữ, font và dữ liệu lấy từ từng kho. Mã font, mã glyph, vị trí và chỗ ngắt dòng giống nhau; với font của bộ test thì cả ảnh glyph cũng vậy.
- Ảnh golden: trong một bản thử, font mà test nạp đi qua kho mới. Các test ảnh vẫn đạt, và ảnh chúng sinh lại giống từng byte. Ảnh trong `golden/cpu` không được sinh lại ở lần thử này.

**Khác kho cũ, cố ý:**

- Mỗi tệp được nạp một lần. Kho cũ nạp lại tệp mà nó gặp qua liên kết hay thư mục lồng nhau. Khi liên kết trỏ về thư mục gốc thì thứ tự có thể khác.
- Có trần: 1024 mặt font mỗi tệp, 128 tên mỗi mặt, 1 KiB mỗi tên, 1 MiB tên mỗi tệp, 512 MiB mỗi tệp font; cấu hình fontconfig 4 MiB mỗi tệp, 4096 tệp, sâu 64 tầng. Kho cũ lặp tới bốn tỉ lần
  với một tệp `.ttc` khai số mặt font sai.
- Cấu hình fontconfig có khai báo DTD bên trong bị bỏ qua. Bí danh họ font trong cấu hình không được đọc, vì `cosmic-text` ghi đè các tên đó.

**Giá phải trả** (bản release, trung vị của sáu lượt xen kẽ mỗi bên, tệp đã ở trong bộ đệm của hệ điều hành). Bộ font tự tạo có 603 mặt: 600 mặt Latin nhỏ và ba tệp lớn là Latin 1 MiB, Hán
20 MiB, emoji 13 MiB. Kho cũ ánh xạ tệp; kho mới đọc cả tệp. Đo bằng `text/cosmic/store_cost.rs`, không mở cửa sổ:

| Việc | Kho cũ | Kho mới | Chênh |
|---|---:|---:|---:|
| Quét | 16,5 ms | 8,0 ms | -52 % |
| Quét, rồi vẽ chữ Latin lần đầu | 18,8 ms | 11,1 ms | -41 % |
| Thêm chữ Hán | 86,1 ms | 88,7 ms | +3 % |
| Thêm emoji | 87,4 ms | 96,6 ms | +10,5 % |
| Bộ nhớ riêng sau khi quét | 332 KiB | 392 KiB | +60 KiB |
| Bộ nhớ riêng khi hiện cả ba | 8,4 MiB | 42,7 MiB | +34 MiB |

**Chốt (2027-01-01): giữ (a), dù vượt ngưỡng.** Không `memmap2`, không `unsafe`. Lý do vẫn là lý do của QĐ-3; RAM thêm có trần (64 MiB tệp giữ sẵn, hay một tệp nếu nó lớn hơn).

**Tiêu chí của QĐ-3 không đạt khi Latin, Hán và emoji cùng hiện.** Thời gian vượt ngưỡng 10 % một chút, ít hơn độ dao động giữa các lượt. RAM vượt rõ: ba tệp cùng được giữ (34 MiB), trong khi
ngưỡng là một tệp lớn nhất (20 MiB). Theo QĐ-3 thì phải xem lại (b), và quyết định trên đã được đưa ra với các số này.

`cosmic-text` mở mọi tệp font có độ đậm khác độ đậm đang xin. Vì vậy trong phép đo, cả hai bên vẫn ánh xạ khoảng 85 MiB tệp font. T2 bỏ thư viện này; số đo ở mục 5.

Chưa đo: Windows, macOS, ổ đĩa chưa có bộ đệm, cửa sổ thật, font lớn thật. Máy đo chỉ có 8 mặt font thật; ở đó quét mất 0,3 ms so với 0,4 tới 0,8 ms.

## 5. Kết quả của T2

Sản phẩm lấy font từ `text/store.rs` và dàn chữ bằng `text/typeset.rs`. `harfrust`, `skrifa` và `swash` được gọi thẳng. Không thêm gói, không `unsafe`, API không đổi.

### Đường đi

1. Dòng cứng, rồi BiDi (`unicode-bidi`), rồi từ theo UAX #14 (`unicode-linebreak`, xét cả dòng cứng chứ không từng đoạn BiDi), rồi khúc cùng font và cùng hệ chữ. Không khúc nào cắt đôi một grapheme. Chữ chỉ gồm Latin bỏ qua BiDi và tách grapheme.
2. Font: mặt đã xin; mặt thường của họ đó; danh sách của app; với chữ đơn cách, các font đơn cách của máy; danh sách của hệ điều hành cho hệ chữ, rồi cho mọi hệ chữ; cuối cùng là mọi font. Chữ đậm và
   nghiêng theo cùng thứ tự họ với chữ thường, và dàn một lần.
3. Cụm thiếu glyph được thay bằng cụm của font sau, chỉ ở chỗ hai font cùng bắt đầu và cùng kết thúc cụm. Cụm không font nào có được nhớ lại, để không dò mọi font mỗi lần.
4. Xuống dòng, thứ tự hiển thị từng dòng (UAX #9, L1 và L2), canh lề.

Hỏi một font có ký tự nào chỉ đọc `cmap`, `OS/2`, `fvar`, `maxp`, không đọc cả tệp. Đây là cách giảm RAM rẻ nhất tìm được: chỉ font thật sự dùng mới vào bộ nhớ.

**Trần công.** `harfrust` tự giới hạn số phép, độ dài và độ lồng. Engine thêm: 64 glyph mỗi ký tự; font không có `HVAR` mà có glyph mang quá 16 KiB `gvar` được đo ở độ đậm gốc.

**`legacy-text`** chọn bộ dàn `cosmic-text` nhưng trên kho font của engine và cùng bộ tô. Lỗi của kho font thì feature này không tránh được.

### So với bản cũ

Trên cùng kho font, so dòng, glyph, vị trí, kích thước, đường cơ sở, con trỏ và vùng chọn (`text/typeset/tests.rs`):

- 16 đoạn của nhiều ngôn ngữ, chín kiểu, có và không có nửa đầu đậm: 288 trường hợp, 266 giống hệt, 22 khác và đều nằm trong danh sách của test.
- 134 chữ cái tiếng Việt, dựng sẵn và tách dấu, thường, đậm, nghiêng: giống hệt; không thiếu glyph; hai dạng viết rộng bằng nhau.
- 600 chuỗi ngẫu nhiên, mỗi từ một hệ chữ (Latin, Việt, Hán, Nhật, Hàn, Kirin, Hy Lạp, emoji, tab, khoảng trắng đặc biệt): giống hệt.
- 600 font hỏng: không panic, không treo.
- Ảnh golden: đạt, không sinh lại ảnh nào. Chữ đang gõ qua IME là chữ thường có span, nên đi cùng đường; test của ô nhập trong `ui` đạt.

**Khác bản cũ, cố ý:**

| Loại | Ví dụ | Bản cũ | Bản mới |
|---|---|---|---|
| Ả Rập, kiểu đổi giữa từ | `ورحمة`, ba chữ đầu đậm | Hai nửa của từ đảo chỗ, đứt nét nối | Đúng thứ tự, vẫn nối |
| Dấu câu trong từ phải sang trái khi font dự phòng không có mặt đậm | `עולם,` đậm | Dấu phẩy ở bên phải từ | Ở bên trái, sau từ |
| Ô hẹp hơn một từ | `عربي` trong dòng Latin, rộng 20 dp | Một dòng mất chữ | Đủ chữ |
| | 👨‍👩‍👧‍👦, rộng 20 dp | Cắt giữa emoji ghép | Giữ nguyên một khối |
| | `क्षि`, rộng 40 dp | Cắt giữa một âm tiết | Giữ nguyên một khối |
| Xuống dòng ở chỗ đổi hướng chữ | `הקובץ (README.md) נשמר`, cỡ 17, rộng 125 dp | `(` ở cuối dòng đầu, tách khỏi `README.md` | Dấu ngoặc và dấu câu ở lại với từ, trừ khi cả từ rộng hơn dòng |
| Dấu Ả Rập trong dòng có cả chữ Do Thái | `ם`, tab, `سَ` | Dấu lệch khỏi chỗ font định | Đúng chỗ, như khi chữ Ả Rập đứng riêng |
| Nhiều dấu cách ở chỗ xuống dòng, sau từ ngược hướng dòng | `שלום abc    wide`, rộng 90 dp | Dấu cách còn lại chen vào giữa dòng | Ở cuối dòng |
| Ký tự không vẽ mà font đơn cách không có | U+200B trong chữ đơn cách | Một ô trống có bề rộng | Rộng 0 |
| Từ trộn hai hệ chữ | `Ж)W€`, `ל-ל` liền `مر` | Khoảng cách được chỉnh qua ranh giới | Mỗi hệ chữ dàn riêng; thường lệch dưới một pixel, Ả Rập cạnh Do Thái có thể hơn |
| Thứ tự dự phòng | App đặt danh sách, hệ điều hành cũng có font cho chữ Hán | Font của hệ điều hành trước | Font của app trước |
| Emoji mà font chữ cũng có, ở dạng đen trắng | 😀 khi máy có DejaVu Sans; ❤ kèm U+FE0F | Font đứng trước trong danh sách, không màu | Font emoji; U+FE0E thì ngược lại, font chữ trước |
| Ngôn ngữ của máy | `ja-JP`, `ko-KR`, `zh-Hant` | Chỉ nhận đúng `ja`, `ko` và vài tên | Nhận mọi dạng |
| Ký tự không font nào có, chữ đơn cách đậm | Ô trống | Có thể bị nghiêng | Thẳng |
| Font của app không mở được | Tệp hỏng | Có thể panic | Dùng font kế tiếp |
| Bộ đếm | Chữ đậm có font dự phòng | `TextStats::shapes` tăng ba | Tăng một |

### Giá

Bản release, trung vị của bảy lượt xen kẽ mỗi bên, một máy Linux, cùng bộ font tự tạo 603 mặt của mục 4. "Trước" là commit ngay trước T2. Đo bằng `text/typeset/cost.rs`, không mở cửa sổ.

| Việc | Trước | T2 | Chênh |
|---|---:|---:|---:|
| Quét | 13,2 ms | 7,7 ms | -42 % |
| Quét, rồi vẽ chữ Latin lần đầu | 15,1 ms | 10,6 ms | -30 % |
| Thêm chữ Hán | 81,3 ms | 35,0 ms | -57 % |
| Thêm emoji | 82,6 ms | 42,9 ms | -48 % |
| Bộ nhớ riêng khi hiện cả ba | 8,4 MiB | 34,8 MiB | +26 MiB |
| Tệp được ánh xạ, lúc đó | 84,6 MiB | 5,3 MiB | -79 MiB |
| Dàn nhãn của một nút | 7,7 µs | 3,7 µs | -52 % |
| Dàn đoạn tiếng Việt, khoảng 450 ký tự | 241 µs | 201 µs | -17 % |
| Dàn đoạn Ả Rập | 478 µs | 330 µs | -31 % |
| Dàn đoạn trộn Latin, Hán, Ả Rập, emoji | 817 µs | 190 µs | -77 % |
| Đoạn đó, đậm | 2368 µs | 192 µs | -92 % |
| Bộ nhớ của bố cục đoạn tiếng Việt | 192 KiB | 29 KiB | -85 % |

- Tính riêng từng bước thì hai việc chậm hơn: vẽ chữ Latin lần đầu (1,9 thành 2,9 ms) và vẽ emoji lần đầu (1,3 thành 7,9 ms, vì đọc trọn tệp 13 MiB). Mỗi tệp chỉ trả giá đó một lần.

- RAM riêng tăng vì tệp font nằm trong tiến trình (34 MiB với cả ba tệp); đổi lại, phần ánh xạ giảm nhiều. Chỉ hiện chữ Latin thì RAM riêng thêm khoảng 1 MiB.
- Bố cục nhỏ hơn nhiều nên cùng trần 32 MiB, bộ nhớ đệm giữ nhiều đoạn hơn.

Chưa đo: Windows, macOS, ổ đĩa chưa có bộ đệm, cửa sổ thật, font lớn thật.

### Gói

- `Cargo.lock` của `ui`, `sdk` và ứng dụng bớt 11 gói, trong đó có `cosmic-text`, `fontdb` và `ttf-parser`; hai tệp `deny.toml` đó không còn phải bỏ qua RUSTSEC-2026-0192.
- Khoá của `engine` còn các gói này, vì test và `legacy-text`.
- **Còn hai bản `skrifa`** (0.40 của engine, 0.44 của `swash`), khác với dự kiến ở QĐ-2. Muốn còn một bản phải lên `harfrust` mới hơn, mà `cosmic-text` còn giữ bản 0.5, nên đó sẽ là gói mới trong khoá của `engine`. Làm khi bỏ `legacy-text`.

### Còn lại

- Người đọc tiếng Việt, Ả Rập và chữ Hán xem ảnh trước khi phát hành (QĐ-4).
- Chạy trên Windows, macOS, Android, iOS.
- `--all-features` bật cả `legacy-text`, nên test trong `tests/` lúc đó chạy bộ dàn cũ. Muốn kiểm bộ dàn mới thì phải chạy chúng với feature mặc định; test trong `src/` luôn dùng bộ dàn mới.
- Chữ Devanagari hay Hàn tách rời bị ép hướng bằng U+202E, trong ô hẹp hơn một từ, còn có thể bị cắt giữa một ký tự người đọc thấy; con trỏ ở đó lệch. Dấu đứng ngay sau dấu cách cũng có thể xuống dòng một mình.

## 6. Kết quả của T3

Phần Unicode nằm ở `src/unicode.rs` và `src/unicode/`, ngoài `text/`, vì tiêu đề cửa sổ, khay và thông báo cũng cắt chữ theo grapheme. Không thêm gói, không `unsafe`, API không đổi.

| Tệp | Việc | Phiên bản Unicode | Thay cho |
|---|---|---|---|
| `bidi.rs` | UAX #9: mức của từng ký tự, luật L1 | 16.0.0 | `unicode-bidi` 0.3.18 |
| `lines.rs` | UAX #14: chỗ được xuống dòng | 15.0.0 | `unicode-linebreak` 0.1.5 |
| `unicode.rs` | UAX #24: hệ chữ | 18.0.0 | `unicode-script` 0.5.9 |
| `segments.rs` | UAX #29: grapheme và từ | 18.0.0 | `unicode-segmentation` 1.14.0 |
| `tables.rs` | Bảng, do `tools/generate_unicode_tables.py` sinh | | |

- **Mỗi thuật toán giữ đúng phiên bản mà thư viện cũ dùng** (QĐ-2). Đưa cả bốn về một phiên bản là đổi hành vi, nên để thành việc riêng.
- Bảng ba tầng, khoảng 82 KB cho cả năm bảng. Mọi thuật toán chạy theo độ dài chuỗi, kể cả với chuỗi cố ý phá (ngoặc hay đoạn cô lập lồng nhau); có test với chuỗi 200 KB.
- Bốn thư viện cũ chuyển sang `dev-dependencies` làm mốc so. `legacy-text` còn kéo `unicode-script`, vì một hàm của `cosmic-text` nhận kiểu của nó.

### Tệp test của Unicode

Tệp ở `tests/unicode/`, nén, cùng phiên bản với bảng.

| Tệp | Số ca | Kết quả |
|---|---:|---|
| `BidiTest` | 770 241 | Đạt hết |
| `BidiCharacterTest` | 91 707 | Đạt hết |
| `GraphemeBreakTest` | 853 | Đạt hết |
| `WordBreakTest` | 1944 | Đạt hết |
| `LineBreakTest` | 7654 | 7620 đạt; 34 khác, cố ý |

**34 ca của `LineBreakTest` không theo, khác với tiêu chí "đạt hết" của QĐ-4.** Đầu tệp đó ghi rằng nó dùng cách riêng cho chữ số (ví dụ 7, mục 8.2 của UAX #14), không phải luật mặc định LB25. Theo nó thì được xuống dòng giữa `.` và `5`
trong `là .5`, giữa `/` và `2` trong `a/2`, giữa `$` và `(` trong `$(5)`. Thư viện cũ giữ luật mặc định, và engine cũng vậy. Test đòi mỗi chỗ khác phải đúng là một cặp của LB25, và đúng 34 ca. Thư viện cũ sai 59 ca; 25 ca kia
nay đã đạt.

### So với bản cũ

- Mọi ký tự Unicode: lớp BiDi, hệ chữ và lớp ngắt dòng bằng nhau, trừ các chỗ trong bảng dưới.
- 60 000 chuỗi ngẫu nhiên cho mỗi thuật toán: mức BiDi, grapheme và từ giống hệt; chỗ xuống dòng chỉ khác theo hai luật đầu trong bảng.
- Lần soát sau đó: 1,5 triệu chuỗi từ ký tự của mọi tổ hợp lớp, và 60 000 chuỗi lồng sâu. Grapheme và từ vẫn giống hệt, xuống dòng vẫn chỉ khác theo hai luật đó; mức BiDi khác ở một chuỗi, do lỗi của thư viện cũ (dòng cuối của bảng).
- Bố cục của bản trước và sau T3: 6016 chuỗi, chín kiểu, 54 144 trường hợp, so glyph, vị trí tới 0,1 px, con trỏ và vùng chọn. 682 trường hợp khác, tất cả đều có ngoặc mở kiểu Đông Á. Trong đó 54 là chữ không giới hạn bề rộng: chuỗi trộn nhiều hệ chữ, nơi
  từ được dàn riêng ở chỗ mới được cắt.
- Ảnh golden của `offscreen`, `image` và chữ phải sang trái (21 ảnh): sinh lại bằng hai bản, giống từng byte.

| Khác, cố ý | Ví dụ | Bản cũ | Bản mới |
|---|---|---|---|
| Ngoặc mở kiểu Đông Á sau chữ cái hay chữ số (LB30) | `Pavo（引擎）`, `abc「你好」` | Không được xuống dòng trước ngoặc, nên cả `abc` xuống theo | Được |
| Màu da sau một mã dành sẵn cho emoji (LB30b) | U+1F02C rồi U+1F3FF | Được xuống dòng ở giữa | Không |
| Hướng của mã chưa gán: 135 mã trong các khối Ả Rập, 3835 mã vô hình | U+1ED4F, U+2065 | Phải sang trái thường; trái sang phải | Theo lớp mặc định của Unicode 16: chữ Ả Rập; không có hướng |
| Ngoặc đứng sau một đoạn cô lập (N0) | `a`, `א`, U+2066, `b`, U+2069, rồi `(ב)` | Ngoặc theo ký tự mạnh đầu tiên của phần trước đoạn cô lập (`a`) | Theo ký tự mạnh cuối cùng (`א`), đúng UAX #9 |

**Giữ như thư viện cũ, khác UAX #14:** dấu của chữ Thái, Lào, Khmer, Miến có lớp AL, không phải CM như LB1. Đã thử theo LB1: dấu Thái đứng sau chữ Hán thành một cụm mà không font nào có, và chữ Hán hiện thành ô trống.

### Giá

Bản release, trung vị của bảy lượt xen kẽ mỗi bên, cùng máy và bộ font của mục 5. "Trước" là commit cuối của T2.

| Việc | Trước | T3 | Chênh |
|---|---:|---:|---:|
| Quét | 8,2 ms | 8,3 ms | +1 % |
| Vẽ chữ Latin lần đầu | 3,1 ms | 3,1 ms | -2 % |
| Thêm chữ Hán | 24,5 ms | 24,1 ms | -2 % |
| Thêm emoji | 7,9 ms | 8,0 ms | +1 % |
| Bộ nhớ riêng khi hiện cả ba | 34,8 MiB | 34,8 MiB | 0 |
| Dàn nhãn của một nút | 5,9 µs | 5,9 µs | 0 |
| Dàn đoạn tiếng Việt, khoảng 450 ký tự | 207 µs | 210 µs | +1 % |
| Dàn đoạn Ả Rập | 326 µs | 313 µs | -4 % |
| Dàn đoạn trộn Latin, Hán, Ả Rập, emoji | 186 µs | 175 µs | -6 % |

Đo riêng từng thuật toán trên đoạn tiếng Việt: BiDi 17,4 thành 11,5 µs, hệ chữ 16,2 thành 1,0 µs, ngắt dòng 1,8 thành 2,7 µs, grapheme 5,0 thành 5,1 µs, từ 4,6 thành 4,0 µs.

### Nhìn lại ba giá của T2

Đo từng phần của lần vẽ đầu, tệp đã ở trong bộ đệm của hệ điều hành:

| Phần | Latin 1 MiB | Emoji 13 MiB | Hán 20 MiB |
|---|---:|---:|---:|
| Đọc cả tệp | 0,6 ms | 7,5 ms | 11,0 ms |
| Mở font | 0,1 ms | dưới 0,1 ms | dưới 0,1 ms |
| Dàn và tô | 0,7 ms | 0,5 ms | 0,3 ms |

Ngoài ra, lần đầu có ký tự mà font đã xin thiếu thì phải đọc bảng ký tự của mọi font: 12 ms cho 603 mặt, một lần.

Gần hết thời gian và RAM của emoji và chữ Hán là đọc cả tệp, không phải phần Unicode, nên T3 không giảm được. Các cách an toàn, không `unsafe`:

1. **Chỉ đọc phần font được dùng.** Cấp vùng nhớ bằng cỡ tệp nhưng để trống, đọc các bảng nhỏ trước, rồi đọc nét hay ảnh của từng glyph khi tô. Giảm được cả thời gian lẫn RAM. Phải kiểm tệp không đổi giữa hai lần đọc, và bộ tô phải nói trước nó cần byte nào, nên
   nên làm cùng T4. Chưa thử, chưa có số đo.
2. **Hạ trần 64 MiB của tệp giữ sẵn.** RAM giảm khi nhiều hệ chữ không còn hiện, nhưng phải đọc lại khi cần. Không giúp trường hợp cả ba cùng hiện.

Giữ nguyên cả ba giá ở bước này.

### Gói

- `Cargo.lock` của `ui` và `sdk` bớt ba gói: `unicode-bidi`, `unicode-linebreak`, `unicode-script`. `unicode-segmentation` còn trong khoá vì `winit` dùng nó trên Windows; engine không dùng nữa.
- Khoá của `engine` không đổi: bốn gói là mốc so của test.
- `check_boundaries.py` không cần luật mới: gói chỉ có trong `dev-dependencies` thì mã sản phẩm nêu tên là không biên dịch được. `deny.toml` không đổi: `Unicode-3.0` đã được phép.

Chưa đo và chưa chạy: Windows, macOS, Android, iOS. Hai feature `default` và `legacy-text` đều phải qua test, vì `--all-features` chạy bộ dàn cũ.

## 7. T4: dung sai và kết quả

### Dung sai so ảnh

Đặt ngày 2027-01-02, trước khi viết dòng nào của bộ tô mới. Số đo ở cuối mục; không nới các số dưới đây cho vừa kết quả.

Ảnh của bộ tô cũ không phải là đáp án đúng. Nó cắt toạ độ xuống 1/256 pixel, làm phẳng đường cong với sai số tới khoảng 0,06 pixel, và cắt phần lẻ của độ phủ. Vì vậy có hai phép so: với bản cũ, để biết chữ không đổi với mắt người;
và với độ phủ tính chính xác, để biết bản mới không sai.

| Phép so | Đạt khi |
|---|---|
| Hộp ảnh (trái, trên, rộng, cao) của mặt nạ | Giống hệt bản cũ |
| Mặt nạ, với bản cũ, mỗi pixel | Lệch nhiều nhất 32/255; ít nhất 99 % số pixel có mực lệch không quá 8/255 |
| Mặt nạ, với bản cũ, mỗi glyph | Lệch trung bình trên pixel có mực không quá 1,5/255; tổng mực lệch không quá 0,5 %, hay không quá một pixel đặc với glyph nhỏ |
| Mặt nạ, với độ phủ tính bằng `f64` trên đường cong chia rất mịn | Lệch nhiều nhất 2/255 mỗi pixel |
| Nét sau khi co theo cỡ chữ và hinting, với bản cũ | Cùng số lệnh; mỗi toạ độ lệch không quá 1/32 pixel |
| COLR v0, với bản cũ | Hộp giống hệt; mỗi kênh lệch nhiều nhất 32/255, ít nhất 99 % số pixel có mực không quá 8/255, trung bình không quá 4/255. Bản cũ chia cho 256 thay vì 255 ở mỗi lớp, nên chỗ phủ kín của nó ra 253 |
| CBDT và sbix, với bản cũ | Hộp giống hệt; lệch nhiều nhất 4/255 mỗi kênh |
| Nét viền của SVG, với bản cũ | Như mặt nạ, trừ chỗ nối và đầu nét mà bản cũ vẽ khác đặc tả SVG (chỗ nối nhọn hơn 90° luôn bị vát; góc trong của chỗ nối bị tính phủ hai lần); các chỗ đó được ghi ra |
| Ảnh golden có chữ | Trong các số của mặt nạ. Ảnh nào lệch quá dung sai của bộ test thì sinh lại, và người đọc xem |

"Pixel có mực" là pixel khác 0 ở ít nhất một trong hai ảnh. Mỗi phép so chạy trên font của bộ test và font của máy đo, cỡ 8 tới 200 pixel, bốn mức phần lẻ, thường, đậm, nghiêng thật và nghiêng giả, có và không có hinting.
Chỗ nào vượt thì ghi ra cùng lý do.

### Kết quả

Bộ tô nằm trong `text/`. Không thêm gói, không `unsafe`, API không đổi.

| Tệp | Việc |
|---|---|
| `outline.rs` | Nét: điểm, lệnh, hộp bao |
| `coverage.rs` | Độ phủ của mỗi pixel, tính bằng diện tích, không lấy mẫu |
| `stroke.rs` | Nét viền của SVG |
| `strikes.rs` | Ảnh có sẵn: `sbix`, `CBLC`/`CBDT` |
| `draw.rs` | Ảnh của một glyph: nét, COLR v0, ảnh có sẵn |
| `parts.rs`, `store/bytes.rs` | Chỉ đọc phần font được dùng |
| `old_ink.rs` | Bộ tô cũ, cho `legacy-text` và làm mốc so trong test |

`legacy-text` nay chọn cả bộ dàn cũ và bộ tô cũ, và đọc trọn tệp font. Kho font vẫn là của engine.

**So với dung sai.** 5400 mặt nạ của font bộ test, 31 239 mặt nạ của họ DejaVu:

| Phép so | Kết quả | |
|---|---|---|
| Hộp ảnh của mặt nạ | Giống hệt | Đạt |
| Với bản cũ, lệch nhiều nhất | 30/255 | Đạt |
| Với bản cũ, số pixel lệch quá 8/255 | Font bộ test 1,12 %; DejaVu 0,88 % | **Không đạt** ở font bộ test (trần 1 %) |
| Với bản cũ, lệch trung bình mỗi glyph không quá 1,5/255 | 1982 và 9756 ảnh vượt; nhiều nhất 18,0 | **Không đạt** |
| Với bản cũ, tổng mực | 45 và 412 ảnh vượt | **Không đạt** |
| Với độ phủ chính xác | Lệch nhiều nhất 0,98/255, trừ chỗ hai đường viền chồng nhau (xem dưới) | Đạt |
| Nét sau hinting | Cùng lệnh; toạ độ lệch không quá 0,00003 pixel | Đạt |
| COLR v0 (30 ảnh) | Hộp giống hệt; lệch nhiều nhất 4/255 | Đạt |
| CBDT và sbix (390 ảnh) | Hộp giống hệt; lệch nhiều nhất 4/255 | Đạt |
| Ảnh golden có chữ | 13 ảnh được sinh lại; lệch nhiều nhất 18 tới 34/255 tuỳ ảnh, sau khi trộn và đổi sang sRGB | **Một ảnh vượt** 32 (`rtl_hebrew_100`, 34) |

**Vì sao ba số không đạt, và vì sao không sửa.** Trên những ảnh vượt trần trung bình, bộ tô mới cách độ phủ chính xác trung bình 0,19/255, bộ tô cũ cách 2,4 tới 2,5/255. Phần lệch là sai số của bản cũ. Hai yêu cầu "sát bản cũ" và
"sát đáp án đúng" vì vậy mâu thuẫn ở các ảnh này; engine giữ cái thứ hai. Dung sai ở trên được để nguyên như lúc đặt.

**Kiểm lại bằng một mốc thứ hai.** "Độ phủ chính xác" ở trên cộng diện tích có dấu của từng nét, cùng định nghĩa với bộ tô mới, nên không thấy được sai số của chính định nghĩa đó. Mốc thứ hai viết riêng, ngoài engine: nó tìm phần nằm trong hình trên từng
dòng quét theo luật khác không, chia dòng tại mọi đỉnh. 4956 mặt nạ của font bộ test và DejaVu, cỡ 9 tới 48 pixel, 899 625 pixel có mực; tính trên mọi ảnh, không chỉ các ảnh vượt trần:

| Lệch so với mốc thứ hai | Bộ tô cũ | Bộ tô mới |
|---|---:|---:|
| Trung bình | 1,09/255 | 0,22/255 |
| 99 % số pixel lệch không quá | 11,9/255 | 0,73/255 |
| Số pixel lệch quá 8/255 | 28 753 | 2554 |

Không ảnh nào của bản mới lệch trung bình hơn bản cũ quá 0,05/255.

- Kết luận về ba số trên vì vậy đứng vững: phần lệch là của bản cũ.
- **Cả 2554 pixel còn lại nằm ở chỗ hai đường viền của một chữ chồng lên nhau trong cùng pixel.** Ở đó cả hai bản đều cộng diện tích hai lần, lệch tới 128/255, trung bình 23/255 ở cả hai. Bản mới kém bản cũ quá 8/255 ở 154 pixel loại này. FreeType cũng tính như vậy.
- Nét viền, 240 đường ngẫu nhiên: tổng sai số của bản mới bằng 0,56 lần bản cũ. Bản mới kém quá 12/255 ở 201 pixel, bản cũ kém ở 2124. Bốn đường lệch nhất đều lệch ở chỗ mép nét gấp lại hay quay về sát mình, nhiều nhất 111/255.

**Ảnh golden sinh lại:** `text_1x`, `text_1_5x`, `text_2x`, `emoji_1x`, `emoji_2x`, và `rtl_arabic`, `rtl_hebrew` ở 100, 125, 150, 200 %. Hình và chỗ của chữ giữ nguyên, chỉ pixel ở mép đổi. Ở emoji, chỗ phủ kín của bản cũ thiếu 2/255, nên màu
đen đặc ra xám 22/255 sau khi đổi sang sRGB; nay là đen. Dung sai của bộ test vẫn là 3/255; riêng `legacy-text` được 48/255, vì nó vẫn tô như cũ.

**Nét viền của SVG** được so với định nghĩa của nó (mọi điểm cách đường không quá nửa bề rộng, cộng chỗ nối và đầu nét), tính riêng trong test. Phần lớn lệch không quá 7/255; cao nhất 32/255, ở tối đa 4 pixel quanh góc có đường cong.
Tổng sai số bằng khoảng một phần tư bản cũ (5527 so với 20 134).

**Khác bản cũ, cố ý:**

| Chỗ | Bản cũ | Bản mới |
|---|---|---|
| Chỗ nối nhọn hơn 90° của nét SVG | Luôn bị vát | Nhọn, tới giới hạn `stroke-miterlimit`. Pixel ở mũi có thể lệch tới 250/255 |
| Góc trong của chỗ nối | Phủ bị tính hai lần | Một lần |
| Chỗ phủ kín của COLR v0 | 253 | 255 |
| Cách tách 20 ký tự có từ sau Unicode của `swash` | Không tách | Tách theo Unicode 16 |

**Font hỏng:** bộ font hỏng của `nesting/fuzz_tests.rs` và các ảnh, mục lục, nét bị phá trong test của từng tệp đều không panic, không treo. Lần soát sau đó tìm ra, và đã chặn, bốn chỗ mà font ngẫu nhiên không chạm tới:

- `CBLC` có 1024 bộ ảnh dùng chung một danh sách khối dài: tìm một glyph mất gần một phút ở bản debug. Nay xem nhiều nhất 65 536 khối.
- Hàng nghìn glyph ghép trỏ vào cùng một danh sách thành phần dài: bước đọc từng phần chép ra hàng trăm triệu mục. Nay quá 65 536 mục thì đọc trọn bảng nét, và glyph bị từ chối như trước.
- Thư mục khai 65 535 bảng chồng lên nhau: mỗi khối 4 KiB nay chỉ được xem một lần.
- Mục lục của `SVG ` bị cắt giữa một mục: phép cộng bị tràn, panic ở bản debug.

Một chữ rất lớn cũng không còn để lại vùng nhớ tới 64 MiB trong bộ tô.

### Chỉ đọc phần font được dùng

Tệp trên 2 MiB được cấp một vùng nhớ bằng cỡ tệp, để trống, rồi đọc từng khối 4 KiB khi cần. Mở font thì đọc mọi bảng trừ thân của `glyf`, `gvar`, `CBDT`, `EBDT`, `sbix`, `SVG `, và `CFF ` loại CID. Trước khi tô một glyph thì đọc phần
của nó, gồm các thành phần ghép và các lớp màu. Mỗi lần đọc kiểm cỡ và giờ sửa của tệp; tệp đã đổi thì mở lại từ đầu, không trộn hai bản. Hinting đã dựng và các glyph đã bị từ chối gắn với lần đọc
tệp, không chỉ với mã font, nên cũng được tính lại. Ảnh đã nằm trong atlas và bố cục đã lưu thì không, nên chữ đã vẽ có thể giữ hình cũ tới khi chương trình chạy lại.

Mỗi font giữ một tay cầm tệp; tệp nhỏ hơn 2 MiB không giữ. Với trần 256 MiB ở dưới, kho giữ nhiều nhất 128 tay cầm.

Bản release, trung vị của bảy lượt xen kẽ mỗi bên trên mã cuối, một máy Linux, font tự tạo như mục 4. "Trước" là T3 với cùng phép đo.

| Việc | Trước | T4 |
|---|---:|---:|
| Chữ Latin đầu tiên, tệp 1 MiB | 3,1 ms | 3,3 ms |
| Chữ Hán đầu tiên, tệp 20 MiB có chương trình hinting | 24,5 ms | 14,5 ms |
| Chữ Hán đầu tiên, tệp 20 MiB **không có** chương trình hinting | 24,8 ms | 25,0 ms |
| Emoji đầu tiên, tệp CBDT 13 MiB | 7,9 ms | 1,3 ms |
| RAM riêng khi hiện cả ba, font Hán có hinting | 34,8 MiB | 2,2 MiB |
| RAM riêng khi hiện cả ba, font Hán không có hinting | 34,9 MiB | 22,1 MiB |

Khoảng 12 ms trong thời gian của chữ Hán là đọc bảng ký tự của 603 mặt để tìm font (mục 6), không đổi ở bước này.

**Những font vẫn phải đọc trọn phần nét:**

- Font không có chương trình hinting (`skrifa` tự căn nét): bước đó lấy mẫu nhiều glyph khác của font. Nhiều font chữ Hán thuộc loại này, nên với chúng chỉ emoji được lợi.
- Font biến thiên không có `HVAR`, và font không có `GPOS` khi chữ có dấu kết hợp: việc dàn cần nét của glyph.
- `CFF ` không phải loại CID, và `CFF2`: cả bảng được đọc khi mở.

**Trần:** kho giữ tối đa 64 MiB phần đã đọc, và 256 MiB vùng đã cấp. Trên Windows vùng để trống vẫn tính vào hạn mức cam kết bộ nhớ của tiến trình, dù không chiếm RAM.

**Vẽ một glyph** (bản release, trung vị của 41 lượt xen kẽ, 20 font của bộ test): **glyph nét chậm hơn bản cũ.** Vì bộ tô mới chia đường cong mịn hơn nhiều. Mỗi glyph chỉ trả giá này một lần, rồi nằm trong atlas. Ảnh có sẵn nhanh hơn.

| Loại | Cỡ 14 và 32 pixel | Cỡ 120 pixel |
|---|---|---|
| Nét | 1,1 tới 2,2 lần bản cũ; nhiều nhất thêm 13 µs | 1,3 tới 3,1 lần; nhiều nhất thêm 30 µs |
| COLR v0 | 1,2 tới 1,6 lần | 2,7 tới 3,9 lần; nhiều nhất thêm 33 µs |
| CBDT, sbix | 0,55 tới 0,72 lần | 0,5 tới 0,83 lần |

Số này vượt ngưỡng 10 % của QĐ-4, nên được nói trong ghi chú phát hành.

**Thời gian dàn** (ba lượt xen kẽ trên mã cuối): đoạn tiếng Việt 210 thành 215 µs (+3 %), đoạn trộn 174 thành 187 µs (+7 %), đoạn Ả Rập 308 thành 338 µs (+10 %), nhãn của nút không đổi. Lượt đo trước đó cho 2, 4 và 6 %. Đoạn Ả Rập ở ngay ngưỡng 10 % của QĐ-4.

### Gói

- `Cargo.lock` của `ui` và `sdk` bớt `swash`, `zeno`, `yazi`, và bản thứ hai của `skrifa`, `read-fonts`, `font-types`. Ứng dụng nay chỉ còn một bản `skrifa` (0.40), như QĐ-2 muốn.
- Khoá của `engine` không đổi: `legacy-text` và test còn dùng `swash`.
- `THIRD_PARTY_NOTICES.md` không đổi: nó chưa từng nêu các gói này, và bảng tách ký tự lấy từ cùng dữ liệu Unicode 16 đã ghi ở đó.

### Còn lại

- Người đọc tiếng Việt, Ả Rập và chữ Hán xem ảnh trước khi phát hành (QĐ-4).
- Chưa chạy trên Android, iOS. Font Hán và emoji trong phép đo là font tự tạo; font lớn thật chỉ được kiểm là có mực (mục dưới). `CFF ` loại CID chỉ được thử trên một bảng dựng trong test.
- `read-fonts` 0.37 khắt khe hơn bản 0.41 mà `swash` dùng, với font CFF: không ghép chữ có dấu kiểu `endchar` khi font bỏ toán tử `charset` (glyph để trống), không nhận vài toán tử của Type 1, và bỏ cả Private DICT khi mục lục chương trình con bị cắt cụt. Test ghim ba điều này.
- Hộp của COLR v0 được tính như bản cũ, nên một hàng pixel rất nhạt ở mép lớp có thể bị cắt.
- Bỏ `legacy-text`, `old_ink.rs` và lớp ngăn `cosmic` ở bản sau (QĐ-5).

### Font thật của Windows và macOS (2027-01-02)

Trước bản phát hành, mã được đọc lại cho hai hệ này. Đã sửa bốn chỗ:

- **Họ generic của macOS.** `Open Sans`, `DejaVu Serif`, `Noto Sans Mono` không có trên macOS, nên không generic nào có font chính. Nay là `.SF NS`, `Times New Roman`, `Menlo`, thiếu thì theo `fallback_face` như iOS.
- **Chữ Hán và Nhật.** PingFang chỉ có trên macOS sau khi được tải, và vài font Hán của Windows là phần cài thêm. Mỗi danh sách nay có thêm họ thay thế ở cuối; phần đầu vẫn là danh sách của `cosmic-text` (có test).
- **Chữ Do Thái trên macOS** có thêm `Arial Hebrew`.
- **Font chỉ có nét `hvgl`** (dạng riêng của Apple) bị kho bỏ qua: `cmap` của nó nói có chữ nhưng `skrifa` không đọc được nét, nên chữ sẽ trống mà không ai đếm.

`text/real_fonts.rs` dàn và tô chữ bằng font của máy đang chạy: Latin và tiếng Việt thường, đậm, nghiêng; Ả Rập (có nối nét), Do Thái, Hán, Nhật, Hàn, emoji màu, và font đơn cách. CI chạy nó trên Windows (job `engine-gpu`, phần `rest`), macOS (job `macos`, chỉ phần này) và Linux, và ghi họ font đã dùng vào tóm tắt của job (`REAL FONTS`). Chữ Hán, Nhật, Hàn chỉ bắt buộc khi máy có tệp font của chúng; không có thì dòng đó ghi `NOT CHECKED`. Test chỉ thấy glyph có thật và có mực, không thấy chữ đẹp hay đúng hình.

Các tên họ và tên tệp của hai hệ lấy theo hiểu biết về bộ font của chúng, chưa đọc từ máy thật; lượt CI đầu tiên là lần đầu chúng được thử.

## 8. Lựa chọn khác đã xem

| Lựa chọn | Vì sao không |
|---|---|
| Thay cả cụm trong một bước | Khi ảnh khác đi thì không biết do kho font, bộ dàn hay bộ tô |
| Một trait cho bộ dàn chữ, hai bản cài đặt | Chỉ có một bản chạy ở mỗi thời điểm. Trait thêm một tầng mà không giúp so sánh |
| Chép dòng và glyph ra kiểu của engine ngay ở T0 | Đổi bộ nhớ của mỗi bố cục, nên không còn là bước không đổi hành vi |
| Gửi bản sửa cho `cosmic-text` | Chỉ giải quyết được việc dàn hai lần; không bỏ được bản `skrifa` thứ hai theo lịch của mình |

## 9. Hệ quả

- Trong bản phát hành đầu tiên của T2 và T4, engine nuôi hai đường chữ. Đường cũ bị bỏ ở bản sau.
- Người đọc mã phần chữ không cần biết thư viện dàn chữ nào đứng sau, trừ khi sửa `text/cosmic`.
