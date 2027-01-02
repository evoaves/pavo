# Pavo Engine `1.17.0` (phát hành 2027-01-03): giới hạn đã biết

Ghi chú phát hành chung: [`RELEASE_NOTES.md`](../../RELEASE_NOTES.md) ở gốc repo. Cách dùng: [`SDK.md`](SDK.md). Các câu "chưa thử", "chưa kiểm" tính tới 2027-01-01. "Chạy bằng script" nghĩa là một chương trình thao tác thay người, không phải người đã kiểm.

## 1.17.0 (2027-01-03)

- **Đặt được hướng của đoạn chữ** (Experimental, issue #11): `TextDirection` (`Auto`, `Ltr`, `Rtl`) qua `TextStyle::with_direction` và `AccessTextRun::with_direction`; `pavo-ui` và SDK có `Element::text_direction`. `visual_order` cho biết thứ tự hiển thị các phần của một dòng. `Auto` (mặc định) theo chữ cái đầu như trước. **Mức đã kiểm:** test tự động với font thử Do Thái và Ả Rập, không mở cửa sổ; bộ gõ chỉ giả lập; chưa thử trình đọc màn hình.
- **Sửa con trỏ, vùng bôi đen và chuột với chữ Do Thái, Ả Rập** trong `TextInput`, `TextArea`, `RichText`, kể cả dòng trộn chữ Latin. Chữ chỉ đọc từ trái sang phải giữ như cũ. Trong từ Ả Rập con trỏ được đo nên có thể lệch tới 1,4 dp ở cỡ chữ 14 với font thử.
- **Sửa `single-instance` khi thư mục người dùng rất dài** (Linux, macOS): socket không vừa đường dẫn thì nằm ở `/tmp/pavo-instance-<uid>`, chỉ chủ mở được; app không được ghi `/tmp` (sandbox) vẫn nhận lỗi. Có test hai tiến trình thật trên Linux và trên CI macOS.

## 1.16.0 (2027-01-02)

- **Khung ít đổi chữ tốn ít CPU hơn:** chữ giống khung trước, hoặc chỉ dời nguyên điểm ảnh như khi cuộn, được chép lại thay vì tính lại từng glyph. API và ảnh vẽ ra không đổi. Đo trên một máy Linux với bộ vẽ phần mềm, lúc máy còn chạy việc khác; chưa đo với GPU thật, trên Windows hay macOS. Giới hạn: khung mà mọi chữ đều đổi tốn thêm khoảng 30 % (0,5 ms cho 3500 glyph trên máy đo); khi khung nào cũng vậy (như đổi màu dần toàn bộ chữ) thì engine nghỉ giữ, chỉ 2 trong 16 khung tốn thêm chừng đó, và sau đó mất tới 16 khung để nhanh lại; chữ có mức phóng không được giữ nên tốn như trước; mỗi bộ vẽ giữ thêm tối đa 4 MiB ở CPU, trả lại khi cửa sổ ẩn lâu.
- SDK (Experimental): gọi được tên `Dash`, `Path`, `Span`, `Zoom`, `TextAlign`, `MemoryPressure` và `PhysicalKey` của engine, cùng `Density` và `FakeClipboardWrite` của `pavo-ui`. Là chính các kiểu đó; engine không đổi API.

## 1.15.0 (2027-01-02)

- `pavo-ui` và SDK (Experimental): `UiCx::scroll_to_row` đưa một hàng của `VirtualList` hay `Table` vào tầm nhìn theo chỉ số, kể cả hàng chưa được dựng. **Mức đã kiểm:** test tự động không mở cửa sổ; chưa thử tay.
- SDK (Experimental): `pavo::drawing` có thêm `LinearGradient`, `RadialGradient`, `GradientStop`, `Spread` và `LineJoin`, là chính các kiểu của engine; trước đây ứng dụng chỉ dùng SDK không gọi được tên chúng. Engine không đổi.
- `pavo-ui` và SDK: nút chép (`IconButton::copying`, cả nút của khối mã trong Markdown) đổi thành dấu tick một giây khi chữ đã vào clipboard. Nút đọc lại clipboard rồi mới hiện tick, nên chép hỏng thì không hiện. Không đổi API, engine không đổi. Lần bấm của trình đọc màn hình vẫn chép nhưng không có tick, và trình đọc không được báo là đã chép.
- `pavo-ui`, và SDK theo nó: mỗi khung của một tin Markdown dài đang nhận chữ tốn ít CPU hơn khoảng một phần ba (tin 30 KB đang hiện: 4,4 ms thay vì 6,5 ms; một máy Linux dùng chung, bản release, không GPU, không cửa sổ). Phần tử không đổi dùng lại id và vị trí của khung trước. Không đổi API và cách chạy, engine không đổi. Chi phí vẫn tăng theo độ dài của tin đang hiện.

## 1.14.0 (2027-01-02)

- **Một bản trước của phần chữ mới đã được thử tay, ngắn, trên một máy Windows 11; cách chọn font trên Windows và macOS đổi sau đó và chưa thử tay. Chưa người đọc tiếng Ả Rập hay Hán nào xem chữ.** Còn lại chỉ có test tự động, phần lớn trên Linux. Trên máy Windows và macOS của CI, test dàn và tô chữ Latin, Việt, Ả Rập, Do Thái, emoji bằng font thật của hệ (Hán, Nhật, Hàn khi máy có font), và chỉ kiểm là có glyph và có mực, không kiểm là đẹp hay đúng hình. Chữ trông sai thì bật Cargo feature `legacy-text` của `pavo-engine` để dùng đường cũ.
- **Font theo hệ:** trên macOS, `SansSerif`, `Serif`, `Monospace` nay là San Francisco, Times New Roman, Menlo (trước chỉ tới font mà macOS không có); Windows và macOS có thêm họ thay thế cho chữ Hán và Nhật khi họ đầu không có; font chỉ có nét `hvgl` của Apple bị bỏ qua vì engine không vẽ được.
- **Engine tự tô chữ, và chỉ đọc phần tệp font cần dùng:** không `unsafe`, không thêm gói nào, API không đổi. Tệp khoá của ứng dụng bớt `swash`, `zeno`, `yazi` và bản thứ hai của `skrifa`, `read-fonts`, `font-types`. Chỗ và cỡ của mọi ảnh chữ giữ nguyên. Khác trước: (1) **mép chữ đổi nhẹ**: mỗi pixel nay cách độ phủ chính xác không quá 1/255, trừ chỗ hai đường viền của một chữ chồng nhau trong cùng pixel, có thể đậm quá như trước; so với bản cũ lệch nhiều nhất 30/255, khoảng một phần trăm số pixel có mực lệch quá 8/255, nên test so ảnh có chữ từng byte phải sinh lại ảnh; (2) nét viền trong font SVG có góc nhọn tới `stroke-miterlimit` (trước luôn vát khi nhọn hơn 90°), và phía trong góc không còn đậm hơn; (3) font CFF thiếu bảng `charset` có thể để trống chữ có dấu ghép kiểu `endchar` (chỉ thấy ở font dựng cho test). **Lần vẽ đầu và bộ nhớ** (bản release, một máy Linux, font tự tạo): emoji đầu tiên của tệp 13 MiB từ 7,9 còn 1,3 ms, chữ Hán đầu tiên của tệp 20 MiB từ 24,5 còn 14,5 ms, RAM riêng khi dùng cả Latin, Hán, emoji từ 35 còn 2,2 MiB. **Font Hán không có chương trình hinting, loại hay gặp, vẫn phải đọc hết phần nét:** 25 ms như trước, RAM 22 MiB; vài loại font biến thiên và CFF cũng vậy. Trên Windows, vùng nhớ cấp bằng cỡ tệp vẫn tính vào hạn mức cam kết bộ nhớ, tối đa 256 MiB cho các font được giữ. **Vẽ một chữ lần đầu chậm hơn:** 1,1 tới 2,2 lần ở cỡ 14 và 32 pixel (nhiều nhất thêm 13 µs mỗi chữ), tới khoảng 4 lần ở cỡ 120; chữ đã có trong atlas không tốn thêm, và emoji dạng ảnh vẽ nhanh hơn trước. Dàn một đoạn mới chậm hơn 2 tới 10 % (chậm nhất là Ả Rập). Tệp font bị thay khi chương trình đang chạy thì được đọc lại; chữ đã vẽ có thể giữ hình cũ tới khi chương trình chạy lại. `legacy-text` nay trả lại cả bộ tô cũ. **Mức đã kiểm:** so với `swash` 0.2.10 chỉ trên Linux, với font nhỏ; font lớn thật chỉ được kiểm là có mực (mục đầu); chưa chạy trên Android, iOS.
- **Engine tự tìm font và tự dàn chữ, không còn qua `cosmic-text` và `fontdb`:** gọi thẳng `harfrust`; không `unsafe`, không thêm gói nào, API không đổi. Tệp khoá của ứng dụng bớt 11 gói. Chữ một font, một kiểu cho kết quả trùng từng vị trí với bản cũ trong mọi phép so. Khác trước, phần lớn là sửa lỗi: (1) chữ Ả Rập đậm hay khác font ở giữa từ giữ đúng thứ tự và vẫn nối nét; (2) dấu phẩy trong từ Do Thái, Ả Rập đậm hay nghiêng mà font không có thì nằm đúng bên; (3) ô hẹp hơn một từ: không mất chữ Ả Rập trong dòng Latin, không cắt đôi emoji ghép; (4) từ trộn hai hệ chữ được dàn riêng từng hệ, thường lệch dưới một pixel; (4a) chỗ xuống dòng xét cả dòng cứng, nên dấu ngoặc và dấu câu cạnh chỗ đổi hướng chữ, như `(README.md)` trong câu Do Thái, ở lại với từ của chúng; (4b) dấu cách còn lại ở cuối dòng hiển thị theo hướng của dòng; (4c) ký tự không vẽ (như U+200B) mà font đơn cách không có thì rộng 0; (5) danh sách dự phòng của app đứng trước danh sách của hệ điều hành; `ja-JP`, `ko-KR`, `zh-Hant`... nay được hiểu; (5a) **emoji lấy từ font emoji khi máy có**, kể cả khi một font chữ đứng trước, hay chính font đã xin, có sẵn hình đen trắng của nó (😀 trên Linux có DejaVu Sans, ❤️ trên macOS trước đây không màu); font màu mà app tự xin thì được giữ; U+FE0F xin dạng emoji, U+FE0E xin dạng chữ; ký tự như ❤, ☎ không kèm U+FE0F vẫn là chữ, có thể đen trắng như trước; emoji có thể rộng hơn hình cũ nên dòng có thể gãy ở chỗ khác; `legacy-text` giữ cách chọn cũ; (6) chữ đậm có font dự phòng chỉ dàn một lần nên `TextStats::shapes` tăng ít hơn. **Bộ nhớ:** tệp font đang dùng được đọc vào RAM của tiến trình thay vì ánh xạ, giữ tối đa 64 MiB. Khi cùng dùng font Latin 1 MiB, Hán 20 MiB và emoji 13 MiB, RAM riêng từ 8,4 thành 34,8 MiB, phần ánh xạ từ 85 xuống 5 MiB; chỉ có chữ Latin thì thêm khoảng 1 MiB (mục trên giảm lại phần lớn). **Tốc độ** (bản release, một máy Linux): dàn đoạn tiếng Việt nhanh hơn 17 %, Ả Rập 31 %, đoạn cần nhiều font nhanh hơn 4 tới 12 lần; quét 603 mặt font 7,7 ms (trước 13,2 ms); emoji đầu tiên chậm hơn, 7,9 ms (trước 1,3 ms), vì đọc trọn tệp (mục trên đã giảm); một bố cục chiếm khoảng một phần bảy bộ nhớ so với trước. Font biến thiên không có `HVAR` mà mang quá 16 KiB biến thiên cho một glyph được dàn theo bề rộng ở độ đậm gốc; trước đây bước này không có trần. **Lối thoát tạm:** Cargo feature `legacy-text` (tắt mặc định) dùng lại bộ dàn `cosmic-text` trên kho font của engine; sẽ bị bỏ ở một bản sau. **Mức đã kiểm:** so với `cosmic-text` 0.19 bằng test tự động; chưa chạy trên Android, iOS (xem mục đầu).
- **Engine tự giữ bảng và luật Unicode** cho hướng chữ, chỗ xuống dòng, hệ chữ, và ranh giới ký tự, từ: không `unsafe`, không thêm gói nào, API không đổi. Tệp khoá của ứng dụng bớt `unicode-bidi`, `unicode-linebreak`, `unicode-script`; `unicode-segmentation` còn trong khoá vì `winit` dùng nó trên Windows. Phiên bản Unicode của từng luật giữ nguyên (hướng chữ 16.0, xuống dòng 15.0, còn lại 18.0). Khác trước: (1) **được xuống dòng trước ngoặc mở kiểu Đông Á đứng sau chữ cái hay chữ số**, như `Pavo（引擎）`, `abc「你好」`; trước đây cả từ xuống theo ngoặc, nên chữ loại này có thể gãy dòng ở chỗ khác; (2) màu da không tách khỏi một mã dành sẵn cho emoji tương lai; (3) mã chưa gán ký tự có hướng theo Unicode; (4) ngoặc đứng sau một đoạn cô lập (U+2066 tới U+2069) theo ký tự mạnh cuối cùng trước đoạn đó, đúng UAX #9. Một đoạn văn được dàn nhanh hơn tới 6 % hoặc chậm hơn 1 %; bộ nhớ không đổi. **Đạt tệp test của Unicode, trừ 34 trong 7654 ca xuống dòng:** các ca đó theo một biến thể cho chữ số, sẽ cho gãy giữa `.5`; engine giữ luật mặc định như trước. **Mọi ứng dụng, trên mọi hệ điều hành, nay phải kèm [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md)**; trước đây chỉ cần trên Windows, và trên macOS khi bật `file-dialog`. Tệp có thêm giấy phép của dữ liệu Unicode và của danh sách font; `cargo about` không tự tìm ra hai phần này vì chúng nằm trong mã của engine. **Mức đã kiểm:** chỉ test tự động, trên Linux.

## 1.13.0 (2027-01-02)

- **Mở liên kết bằng trình duyệt** (cờ `open-file`, Experimental): `Context::open_in_browser` nhận liên kết `http://` hay `https://` và trả lời bằng `PlatformEvent::LinkOpened`. Dùng được cho liên kết trong nội dung không tin được: mọi thứ khác, và liên kết có khoảng trắng, ký tự điều khiển, ký tự đảo chiều chữ hay không hiện gì, dấu `"`, tên người dùng (`https://bank.example@other.example/`) hay tên máy viết trá hình, bị từ chối bằng `OpenLinkError` nêu lý do, không được sửa. `open_file::check_link` là phép kiểm đó. Không thêm gói hay mã `unsafe` nào: đi cùng đường với `open_with_default_app`, và dùng chung tám chỗ với nó. **Mức đã kiểm:** test tự động với hệ thống giả; chưa mở trình duyệt thật nào ([`CHECK-OPEN-FILE.md`](CHECK-OPEN-FILE.md)).
- `pavo-ui` và SDK: `UiCx::open_in_browser`, nút chép `IconButton::copying` (Experimental), và `WidgetId` chia sẻ đường dẫn của nó.

## 1.12.0 (2027-01-02)

Thêm vai `AccessRole::Heading`, `AccessRole::Link` và `AccessNode::with_level` cho trình đọc màn hình (Experimental; hiện chỉ `Element::markdown` của `pavo-ui` dùng). `pavo-ui` và SDK (Experimental): hiện chữ Markdown bằng `Element::markdown`, cả khi chữ đang tới; liên kết đưa nguyên đích cho ứng dụng. **Mức đã kiểm:** test tự động không mở cửa sổ; chưa thử tay.

## 1.11.0 (2027-01-02)

Engine không đổi. `pavo-ui` và SDK (Experimental): kéo được một dòng của `ListView`, `VirtualList`, `Table` bằng `ListItem::on_drag`, `TableRow::on_drag`.

## 1.10.0 (2027-01-02)

- **Hộp thoại chọn tệp trên Linux và Windows dùng mã của engine, không còn qua `rfd`** (cờ `file-dialog`, Experimental): Linux hỏi portal của desktop qua phần D-Bus của khay, không có thì chạy `zenity` như `rfd`; Windows gọi `IFileOpenDialog`, `IFileSaveDialog` qua crate `windows` đã có sẵn. Không thêm gói nào, API không đổi. Ứng dụng Linux và Windows không còn biên dịch `rfd` (trên Linux cả `pollster`, mà chỉ `rfd` còn kéo); **macOS vẫn dùng `rfd`**, nên `Cargo.lock` không đổi: còn `rfd` và mọi gói của nó, kể cả `pollster`. **Huỷ và lỗi nay do hệ thống nói ra**, không đoán theo 100 ms: huỷ rất nhanh là `Cancelled`, lỗi tới chậm là `Failed`; macOS vẫn đoán, và trên Linux mã 2 của portal cũng vậy (trong 100 ms là `Failed`, muộn hơn là `Cancelled`, như trước), vì nhiều portal GTK và GNOME trả nó cả khi người dùng bấm Escape hay nút X. Khác trước: portal biến mất giữa chừng là `Failed` thay vì chờ mãi; chỉ portal đã nhận lời xin mới trả lời được; câu trả lời sai là `Failed`, không mở thêm hộp thoại bằng `zenity`; URI của máy khác hay có mã `%` sai bị bỏ thay vì thành đường dẫn sai; với `zenity`, tên tệp có xuống dòng khi chọn nhiều tệp vẫn là một đường dẫn, `|` trong tên bộ lọc hiện thành `/`, và mục không có đường dẫn bị bỏ thay vì ra `(null)`; thư mục đầu không tồn tại không còn làm `zenity` hỏng; `zenity` nhận tiêu đề; chọn thư mục không gửi bộ lọc cho portal hay `zenity`; trên Windows chọn nhiều tệp và chọn thư mục giữ các tuỳ chọn mặc định của hệ thống (chỉ nhận thứ đang có), thư mục đầu dạng `\\?\UNC\` dùng được, đuôi `*` không còn là đuôi mặc định khi lưu, đuôi rỗng là mọi tệp, thư mục đầu mà Windows từ chối không làm hỏng hộp thoại, và thư mục có tên không phải Unicode hợp lệ không còn bị bỏ qua; trên Windows và X11 cửa sổ không còn được giữ tới khi hộp thoại đóng. **Trên Wayland hộp thoại vẫn gắn với cửa sổ của ứng dụng như trước**, nay bằng mã của engine: xuất cửa sổ bằng `xdg-foreign` bản 2, không có thì bản 1 (`rfd` chỉ biết bản 2), và giữ cửa sổ tới khi hộp thoại đóng; compositor không có giao thức, không trả lời trong 1 giây hay báo lỗi thì hộp thoại vẫn mở mà không gắn; hộp thoại của `zenity` không gắn, như trước. **Cờ này nay thêm một module `unsafe` trên Windows và một trên Linux: mọi bản Linux có cờ này nay có một module `unsafe`** (hai lời gọi), kể cả khi chỉ chạy trên X11; bản Linux không bật cờ vẫn cấm `unsafe` tuyệt đối. **Mức đã kiểm:** Linux chỉ với portal giả trên `dbus-daemon` thật, `zenity` giả, và trên Wayland một cửa sổ `winit` thật trên compositor giả, có `rfd` 0.18 làm mốc so; compositor thật có giữ hộp thoại trước cửa sổ hay không thì chưa kiểm; Windows mới kiểm biên dịch và test phần không chạm hệ điều hành, một test tạo hộp thoại thật (không hiện ra) chạy trên máy Windows của CI; chưa ai thử với hộp thoại thật nào ([`CHECK-FILE-DIALOG.md`](CHECK-FILE-DIALOG.md)).

## 1.9.0 (2027-01-01)

- **Chép và dán trên Windows gọi thẳng Win32, không còn qua `arboard` và `clipboard-win`:** văn bản, danh sách tệp và ảnh, qua `windows-sys` đã có sẵn, không thêm gói nào. Bản Windows không còn biên dịch `arboard`, `clipboard-win`, `error-code`; tệp khoá còn tên chúng vì macOS. Khác trước: văn bản quá 16 MiB bị từ chối trước khi engine chép; thiếu bộ nhớ khi dán văn bản là lỗi thay vì dừng chương trình; danh sách tệp không kết thúc trong khối nhớ của nó là `NoFiles`; chữ trong `Os` đổi khi clipboard bị giữ lúc dán ảnh; ở bản debug văn bản dài chậm hơn vì engine tự đổi UTF-16 (10 MiB với clipboard giả: chép khoảng 1 giây, dán khoảng 2 giây; bản release dưới 0,1 giây mỗi việc). Giữ như trước: số lần thử lại và khoảng nghỉ, thứ tự PNG rồi `CF_DIBV5`, nghĩa của từng lỗi; không đánh dấu loại khỏi lịch sử clipboard, như trước. **Mọi bản Windows nay có một module `unsafe`**, kể cả khi không bật cờ nào. **Mức đã kiểm:** test tự động với clipboard giả, và bốn test với clipboard thật trên máy Windows của CI; chưa ai thử tay với chương trình khác ([`CHECK-CLIPBOARD.md`](CHECK-CLIPBOARD.md)).
- **Chép và dán văn bản, dán danh sách tệp trên Linux dùng mã của engine, không còn qua `arboard`:** nói X11 qua `x11rb`, và Wayland qua `wayland-client`, đều đã có sẵn, không `unsafe`, không thêm gói nào. macOS không đổi; Windows ở mục dưới. Khác trước: văn bản quá 16 MiB bị từ chối trước khi chép; văn bản từ khoảng 256 KB được gửi từng đợt (INCR); bên gửi được nghỉ tới 4 giây giữa hai đợt thay cho 10 ms; văn bản đã chép trên X11 có thêm các tên cũ `STRING` (chỉ khi mọi chữ thuộc Latin-1), `TEXT`, `text/plain`, và trả lời `TIMESTAMP`, `MULTIPLE`. Giữ như trước: thứ tự hỏi các kiểu, chờ 4 giây mỗi kiểu, và nhờ trình quản lý clipboard giữ hộ khi cửa sổ đóng, tối đa 100 ms (văn bản gửi từng đợt: tối đa 4 giây). **Wayland:** compositor có `ext-data-control-v1` hay `zwlr_data_control_manager_v1` thì văn bản đi thẳng đường đó, không cần XWayland và không phải bật gì; compositor khác (GNOME) vẫn qua X11 hay XWayland. Thứ tự chọn và các kiểu theo `arboard` 3.7.0 với cờ `wayland-data-control`, trừ việc văn bản thuần luôn được chọn trước HTML và JSON; cờ đó do ứng dụng bật không còn tác dụng với engine. Trên đường này, khi không có văn bản thuần thì kiểu văn bản khác mà ứng dụng kia đưa ra (HTML, JSON) được dán nguyên như vậy. **Còn lại:** danh sách tệp chỉ qua X11 và XWayland, dù với cờ đó `arboard` đọc được nó qua Wayland. **Mức đã kiểm:** chỉ test tự động với X server giả và compositor giả; trên X11 có `arboard` 3.7.0 chép, dán và làm mốc so; chưa thử trên desktop Linux thật, trình quản lý clipboard thật hay XWayland ([`CHECK-DESKTOP.md`](CHECK-DESKTOP.md)).

## 1.8.0 (2027-01-01)

- **Engine tự đọc và ghi PNG, không còn dùng `png`** (và tám gói chỉ nó kéo vào: `fdeflate`, `flate2`, `miniz_oxide` hai bản, `zlib-rs`, `crc32fast`, `adler2`, `simd-adler32`). Không `unsafe`. Bộ giải nén DEFLATE dùng chung với SVG nén gzip trong font.
  - **Đọc:** `decode_png` cho cùng điểm ảnh như trước, cùng nghĩa của `DecodeLimits` và cùng loại lỗi; câu chữ trong lỗi có thể khác. Có ba khác biệt, đều với tệp sai đặc tả. (1) Khi đã đủ điểm ảnh, lỗi trong dữ liệu nén phía sau điểm ảnh cuối không còn ảnh hưởng; trước đây một số tệp như vậy bị từ chối, tuỳ cách chia chunk. (2) Bảng màu dài không chia hết cho 3 nay là `Error::Image`, trước đây là panic. (3) Ký hiệu độ dài không có trong DEFLATE (286, 287) nay là `Error::Image`, trước đây được coi là hết khối. Như trước, Adler-32 của dữ liệu ảnh không được kiểm (CRC thì có), và hồ sơ màu bị bỏ qua.
  - **Tốc độ đọc** ảnh 2048 x 2048, một máy Linux, với tệp có một chunk `IDAT` lớn và tệp chia chunk 8 KiB: phần lớn tệp mất từ ít hơn 30 % tới nhiều hơn 10 % thời gian so với trước. Chậm hơn mức đó, đều ở tệp chia chunk 8 KiB: ảnh RGBA kiểu ảnh chụp không dùng bộ lọc dòng, 8 tới 11 % với 8 bit mỗi kênh (96 ms thành 107 ms ở lượt đo chậm hơn) và 12 tới 14 % với 16 bit (149 ms thành 170 ms); ảnh nhiễu không nén được, 26 tới 59 % (6 tới 13 ms thành 10 tới 16 ms).
  - **Ghi:** `Image::encode_png` và `write_png` cho tệp khác từng byte so với trước, cùng điểm ảnh. Cỡ trong test: từ nhỏ hơn 11 % tới lớn hơn 5 %. Ảnh 2048 x 2048 kiểu ảnh chụp ghi nhanh hơn hai lần; ảnh đơn giản mất 60 tới 100 ms, khoảng 1,3 lần trước.
  - **Mức đã kiểm:** test tự động, so với `png` 0.18.1 trên tệp tự tạo, tệp cắt cụt và tệp hỏng; chưa thử với tệp từ các phần mềm vẽ khác.

## 1.7.2 (2027-01-01)

Không đổi API.

- **Bỏ gói `glam` khỏi sản phẩm**: phép tính véctơ và ma trận của phần 3D nay do engine tự viết (`graphics/math3d.rs`), không `unsafe`. Ảnh vẽ ra và các ca bị từ chối không đổi. `glam` chỉ còn là `dev-dependency`, cho test và ví dụ. **Mức đã kiểm:** test tự động so từng phép tính, camera và dữ liệu gửi GPU với `glam`, trùng từng bit, gồm cả số rất lớn, rất nhỏ, NaN, vô cực và ma trận suy biến; ảnh 3D so với bộ vẽ chuẩn trên bộ vẽ phần mềm. **Tốc độ:** phần CPU của một khung 10.000 vật từ khoảng 2,5 ms thành 3,0 ms, 1.000 vật từ 0,35 ms thành 0,40 ms (bản release, bộ vẽ phần mềm, một máy Linux). Đặt chung một chương trình thì vòng lặp mới không chậm hơn bản dùng `glam`, nên chênh lệch đến từ cách trình biên dịch xếp mã; chưa đo trên GPU thật hay trên Windows.
- **Sửa trên Android:** Enter, Tab, Backspace, Escape và Delete tới ứng dụng là `NamedKey` như trên hệ khác; trước đó là ký tự điều khiển (`"\n"`, `"\t"`...). **Mức đã kiểm:** test tự động với sự kiện giả; đã thử trên một điện thoại Android 13 với phím gửi bằng `adb`, chưa thử tổ hợp phím và bàn phím thật.

## 1.7.1 (2027-01-01)

Không đổi API; ứng dụng không phải sửa gì.

- **Engine không còn khai báo `pollster` cho sản phẩm:** chỗ chờ GPU, hộp thoại chọn tệp và khay trên Linux nay dùng một hàm nội bộ, chỉ cần thư viện chuẩn, không `unsafe`, và chờ giống như trước. **Còn lại:** trên Linux, cờ `file-dialog` vẫn kéo `pollster` qua `rfd`; bật cờ này thì `Cargo.lock` có tên nó trên mọi hệ, nhưng chỉ Linux biên dịch nó. Test và hai ví dụ của engine vẫn dùng nó. **Mức đã kiểm:** test tự động, so từng ca với `pollster` 1.0.3; trên một máy Windows 11 đã thử tay mở cửa sổ, chọn tệp qua hộp thoại, ẩn xuống khay rồi mở lại; chưa thử nút Huỷ, chưa thử trên Linux và macOS.

## 1.7.0 (2027-01-01)

API chỉ thêm.

- **Đọc ảnh JPEG** (Experimental): `graphics::image::decode_jpeg` và `decode_jpeg_upright` (xoay theo hướng EXIF), cùng `DecodeLimits` với `decode_png`. Baseline, extended và progressive, 8 bit, xám hoặc YCbCr, lấy mẫu 4:4:4, 4:2:2, 4:2:0, 4:4:0, 4:1:1, có restart marker. Bộ giải mã do engine tự viết: không thêm gói nào, không `unsafe`. Ảnh 2048 × 2048, trung vị, một luồng, Xeon E5-2699 v3: 4:2:0 baseline 53 ms, progressive 70 ms; 4:4:4 baseline 54 ms, progressive 94 ms. **Còn lại:** CMYK, RGB không đổi màu, mã số học, 12 bit, lossless, hierarchical bị từ chối bằng lỗi nêu lý do; bỏ qua hồ sơ màu; ảnh progressive cần thêm 3 tới 6 byte mỗi điểm ảnh, tính vào `max_decoded_bytes`; tệp hỏng là lỗi, không có ảnh dở dang. **Mức đã kiểm:** test tự động so với libjpeg-turbo trên 17 ảnh nhỏ tự tạo (lệch tối đa 3/255), tệp cắt ở mọi vị trí, tệp hỏng ngẫu nhiên; chưa thử tay trong ứng dụng, chưa thử với ảnh từ máy ảnh hay điện thoại thật.
- **Ảnh trên vật 3D** (Experimental): `MeshData::with_uvs` thêm toạ độ ảnh, `Object3d::with_texture` đặt một texture của ứng dụng lên vật (`ObjectTexture`, `TextureWrap`). Ảnh nhân với màu vật; vật luôn đục. Vật không có ảnh vẽ như trước. Vật có ảnh mà lưới thiếu toạ độ, hay texture đã huỷ hoặc hỏng, bị bỏ và đếm ở `Diagnostics::mesh_draws_skipped`. Ví dụ `model_viewer` đọc ảnh màu PNG nằm trong tệp `.glb`; ảnh JPEG thì vật hiện màu và có một dòng báo. Không thêm gói nào. **Còn lại:** không có mipmap (ảnh lớn nhìn xa có thể lấp lánh), không lặp kiểu gương. **Mức đã kiểm:** test tự động trên bộ vẽ phần mềm, so với bộ vẽ chuẩn ở CPU; với ảnh PNG đã thử tay trong cửa sổ thật trên một máy Windows 11; chưa chạy trên trình duyệt.
- **Mở tệp bằng ứng dụng mặc định** (Experimental), sau cờ `open-file`, tắt mặc định: `Context::open_with_default_app(path)` và `PlatformEvent::FileOpened`, lỗi là `open_file::OpenFileError`. Chỉ nhận đường dẫn của tệp đang có; không URL, không tham số; không chặn vòng lặp. Windows dùng `ShellExecuteExW`, Linux dùng `xdg-open`, macOS dùng `open`; nơi khác trả `Unsupported`. **Engine không lọc loại tệp: trên Windows lời gọi này chạy `.exe`, `.bat`, `.lnk`...**, nên ứng dụng phải có danh sách loại được mở và không đưa vào đường dẫn không tin được. Không thêm gói nào; trên Windows cờ này thêm một module `unsafe`. **Mức đã kiểm:** test tự động với hệ thống giả; trên một máy Windows 11 đã mở tay tệp chữ và PDF, tệp không tồn tại báo lỗi, tệp đuôi lạ được Windows nhận; Linux chỉ thử với chương trình giả, mã macOS mới được biên dịch ([`CHECK-OPEN-FILE.md`](CHECK-OPEN-FILE.md)).
- **`DisplayList::push_scene3d`** (Experimental): thêm một ô 3D, như `push(Primitive::Scene3d(..))`.
- **`graphics::SimulatedGpu`** (Experimental): cấp tay cầm texture và lưới theo luật của bộ vẽ thật nhưng không vẽ gì, để lớp UI và ứng dụng kiểm việc tạo, huỷ và tạo lại tài nguyên mà không cần GPU. `lose` và `restore` giả lập mất GPU; `draws` cho biết một vật có được vẽ không. **Còn lại:** không có ngân sách, không có lỗi đến muộn, mọi lưới là `Ready`.

## 1.6.0 (2027-01-01)

API chỉ thêm.

- **Dán ảnh trên compositor wlroots cũ** (Experimental): trên Wayland, `Context::request_clipboard_image` nay dùng cả `zwlr_data_control_manager_v1` khi compositor không có `ext-data-control-v1`; có cả hai thì dùng `ext-data-control-v1`. Trước đây có thể trả `NoImage` dù clipboard có PNG. Trần byte và hạn chờ không đổi. Khai trực tiếp `wayland-protocols-wlr`, đã có trong `Cargo.lock` qua `winit`; không thêm gói nào. **Còn lại:** compositor không có giao thức nào trong hai (GNOME) vẫn đi qua XWayland, và có thể trả `NoImage` khi không cửa sổ X11 nào có focus. **Mức đã kiểm:** test tự động với compositor giả; chưa thử trên desktop Linux thật.
- Thêm `font_families` và `find_font` ở `TextSystem` và `Context`, cùng `text::FontFamilyInfo` và `text::FontFace` (Experimental): danh sách họ font của hệ điều hành và font app nạp, mỗi họ có tên, có tự khai đơn cách không, các độ đậm và kiểu nghiêng; `find_font` nhận đúng tên đó và cấp `FontId`. Danh sách dựng khi gọi, từ thông tin đã có, không mở tệp. **Còn lại:** font biến thiên chỉ hiện độ đậm mặc định; font cài sau khi mở app không có trong danh sách; đơn cách là lời khai của font, không phải số đo. **Mức đã kiểm:** test tự động trên Linux; Windows và web mới được biên dịch.
- Thêm `platform::notification` sau cờ `notifications`, tắt mặc định (Experimental): `Notifier::send` gửi một thông báo của hệ thống; ứng dụng nhận `Sent` hoặc `Failed`, và `Clicked` khi người dùng bấm, nếu hệ làm được. Windows dùng bong bóng của một icon khay tạm, Linux dùng `org.freedesktop.Notifications`; hệ khác trả `Unsupported`. Không thêm gói nào, không ghi registry; cờ này bật luôn `tray`. Giới hạn: [`SDK.md`](SDK.md). **Mức đã kiểm:** test tự động với máy chủ thông báo giả trên `dbus-daemon` thật và với Explorer giả. Trên một máy Windows 11 đã gửi và thấy thông báo; chưa thử trên desktop Linux nào ([`CHECK-NOTIFICATIONS.md`](CHECK-NOTIFICATIONS.md)).
- **Lưới path lớn không đổi chỉ tải lên GPU một lần**, không phải mỗi khung. Buffer được giữ tối đa 128 MiB, chỉ bằng phần ngân sách còn thừa, và nhường chỗ trước khi có hình nào bị bỏ. Đo trên Radeon RX 580 (RADV), vẽ offscreen, trung vị cả khung: 100 path lớn (87 MB đỉnh và chỉ số) từ 49 ms còn 4,6–6,5 ms; một path trong số đó dời mỗi khung: 5,0–5,3 ms; 1.000 nét 200 đoạn: 6,3 ms còn 3,8 ms. Không lợi gì với lưới tới 4 KiB hay khi mọi path lớn cùng dời mỗi khung. Thêm `ResourceStats::gpu_path_bytes` (Experimental) và mục `pavo.path_buffers` trong sổ cái bộ nhớ.
- Sửa lỗi: vùng tô khoảng 1.000 đoạn cong bậc ba uốn mạnh bị bỏ. Nay path sắp bị bỏ được tính lại theo số đoạn làm phẳng thật, rồi làm phẳng thô hơn, tối đa 0,2 px thay cho 0,05 px. **Mức đã kiểm:** test tự động với 700, 1.000 và 1.500 đoạn, theo hai hướng; 3.000 đoạn vẫn bị bỏ.
- Sửa lỗi: nét nối `Round` thò ra ngoài ở chỗ đường cong uốn gấp, tới 4,46 px với nét rộng 48 px. Nay phần thừa bên trong đường cong không quá 0,25 px. Dựng lưới nét `Round` có đường cong tốn thêm 9–14 %; vẽ lại từ cache thì không đổi. Lệch nhỏ ở chỗ nối gắt có cạnh ngắn vẫn còn (`SDK.md`, mục giới hạn).

## 1.5.0 (2027-01-01)

API chỉ thêm.

- Thêm `WindowCommand::Hide` (Experimental): ẩn cửa sổ, ứng dụng chạy tiếp; `Raise` hiện lại. `Context::can_hide_window` cho biết hệ thống có ẩn được không: Windows, macOS và Linux X11 có; Wayland, web, Android, iOS và headless không, và lệnh bị bỏ qua. `Context::has_window` là `false` khi chạy headless. **Mức đã kiểm:** test tự động với cửa sổ giả; chưa thử trên desktop thật nào.
- Khay (cờ `tray`): `TrayConfig::with_icon_events` bật `TrayEvent::IconChanged { shown }`, cho biết icon có đang hiện hay không trên mọi hệ thống, thay cho `AvailabilityChanged`. Không bật thì các sự kiện như cũ. Thêm `TrayConfig::validate` và các hàm dựng sự kiện của `TrayEvent` cho test. **Còn lại:** Explorer tắt mà không có gì đổi icon thì không ai báo. **Mức đã kiểm:** test tự động với Explorer giả và desktop Linux giả.
- Thêm `platform::instance` sau cờ `single-instance`, tắt mặc định (Experimental): lần mở thứ hai đưa tham số và thư mục đang đứng cho bản đang chạy rồi thoát. Windows, Linux, macOS; nền khác không làm gì. Không thêm gói nào vào `Cargo.lock`. Bật cờ trên Windows thì engine có thêm một module `unsafe`. **Mức đã kiểm:** test tự động trên Linux, có hai tiến trình thật; mã Windows và macOS mới được biên dịch. Chưa thử với cửa sổ thật.
- **Dán ảnh trên Linux** (Experimental): `Context::request_clipboard_image` nay đọc `image/png` trên X11 và Wayland (`ext-data-control-v1`, hoặc qua XWayland). Trước đây luôn trả `Unavailable`. Đọc ở luồng khác, có trần byte và hạn chờ (10 giây im lặng, 30 giây cả lần đọc). Không đổi API, không thêm crate. **Mức đã kiểm:** test tự động với X server giả và compositor giả; chưa thử trên desktop Linux thật ([`CHECK-DESKTOP.md`](CHECK-DESKTOP.md), L1 tới L6).
- **Dán ảnh trên macOS** (Experimental): cùng lời gọi, chỉ PNG, qua `NSPasteboard`. **Mức đã kiểm:** chỉ biên dịch; chưa chạy trên máy Mac.
- Sửa lỗi: trên web, lỗi GPU của một khung bị tính cho khung sau, và hết bộ nhớ bị báo thành `GpuError`. Nay mỗi lỗi về đúng khung và đúng loại, theo thứ tự các khung, dù trình duyệt trả lời đảo thứ tự. Khi hai khung còn chờ trả lời thì khung kế đợi. Lỗi của việc cấu hình bề mặt và của `present` trên web vẫn tính vào khung sau. **Mức đã kiểm:** test tự động với trình duyệt giả lập; chưa thử trên trình duyệt thật.
- Thêm `ResourceStats::gpu_layer_bytes` (Experimental): byte GPU của mọi texture mà engine vẽ vào (lớp, viewport, attachment, render target bền vững), đã nằm trong `gpu_bytes_held`. **Mức đã kiểm:** test tự động.

## 1.4.0 (2026-12-31)

API chỉ thêm.

- Thêm `WindowCommand::RequestAttention` (Experimental): xin chú ý ở thanh tác vụ hay Dock mà không lấy focus, tự hết khi cửa sổ có focus. Android, iOS, web và headless không làm gì. **Mức đã kiểm:** test tự động với cửa sổ giả; chưa thử trên desktop thật nào.
- Sửa lỗi: trên Windows, thư mục gợi ý của `FileDialog::with_directory` viết với `/` có thể bị hệ thống bỏ qua. Nay engine đổi thành `\` trước khi mở hộp thoại. **Mức đã kiểm:** test tự động cho phép đổi; chưa mở hộp thoại thật.

## 1.3.0 (2026-12-31)

Không đổi API.

- **Icon khay trên Linux (cờ `tray`) không còn dùng `zbus`:** engine tự nói D-Bus, và cờ này không kéo thêm gói nào trên Linux. Thông điệp của tiến trình khác được kiểm và có trần: thân dài hơn 1 MiB bị từ chối, thông điệp hỏng bị bỏ qua mà không mất kết nối. Lúc kết nối, bus có 10 giây cho mỗi câu trả lời; bus không đọc trong 5 giây thì coi như mất kết nối. Chỉ nối tới địa chỉ `unix:`, không nối qua `tcp:`.
- **Hàng chờ của khay có trần, cả trên Windows:** tối đa 1024 sự kiện chờ hàm của ứng dụng; quá thì cú bấm mới bị bỏ. Trạng thái có khay hay không (`AvailabilityChanged`) thì luôn giữ tin mới nhất. Trên Linux còn tối đa 64 cú bấm chờ luồng khay.
- **Mức đã kiểm:** test tự động với `dbus-daemon`, `busctl`, `gdbus`, `dbus-send` thật và một desktop giả. **Chưa chạy trên desktop Linux thật**, và khay trên Windows chưa kiểm tay lại ở bản này ([`CHECK-TRAY.md`](CHECK-TRAY.md)).
- Hộp thoại chọn tệp và dán ảnh chụp màn hình nay đã có người thử tay, trên một máy Windows 11 ([`CHECK-DESKTOP.md`](CHECK-DESKTOP.md), mục 3). `Raise` với cửa sổ đang thu nhỏ: ứng dụng đã gọi, chưa ai xác nhận cửa sổ lên trước.

## 1.2.0 (2026-12-30)

- Sửa lỗi: `WindowCommand::Raise` với cửa sổ đang thu nhỏ nay xin focus sau khi mở lại; trước đây chỉ mở lại, nên trên Windows cửa sổ có thể nằm sau ứng dụng đang dùng và không nhận bàn phím. macOS mở lại có hiệu ứng nên engine xin focus khi mở xong. X11 và Wayland không đổi. Mức đã kiểm: test tự động với cửa sổ giả; chưa thử trên cửa sổ thật (SDK.md, "Cần kiểm tay", mục 9).
- Đánh dấu lỗi thời: `TextStyle::family` và `TextStyle::wrapped`. Dùng `with_family` và `with_max_width`. Tên cũ vẫn chạy, chỉ bỏ ở 2.0.
- Tô được biểu đồ dài: biểu đồ gấp khúc 10.000 điểm và đường sóng 300 đoạn cong bậc ba nay vẽ được. Trước đây cả hình bị bỏ vì vượt trần công của một path. Trần không đổi; path trước đây đã tô được giữ nguyên lưới.
- Khung vẽ lại nhiều path lớn đã có lưới trong cache tốn ít CPU hơn: lưới trên 4 KiB được ghi thẳng vào buffer GPU, không qua bản sao ở CPU. Cảnh 100 nét, mỗi nét 1.000 đoạn cong (87 MB lưới mỗi khung): tổng `encode_ns` và `upload_ns` giảm hơn một nửa trên GPU phần mềm. Path nhỏ hơn vẫn ghi như trước. Ảnh, số byte tải lên và số buffer không đổi. Công tính đỉnh chuyển từ `encode_ns` sang `upload_ns`, nên `encode_ns` giảm mạnh còn `upload_ns` tăng. Vẫn còn: mỗi khung tạo buffer mới và tải lại toàn bộ lưới, kể cả khi path không đổi.
- Nhiều lớp hay viewport cùng cỡ đứng cạnh nhau nay dùng chung một texture tạm khi cách đó bớt được ít nhất 512 KiB cho mỗi pass phải thêm; nhiều lớp nhỏ thì giữ nguyên số pass. Cảnh 20 lớp 600 × 450 px: từ 21.600.000 B xuống 1.080.000 B. Ảnh không đổi; `FrameStats::passes` tăng (cảnh trên: từ 21 lên 40). Bộ đo GPU vẫn chỉ đo 16 pass đầu của mỗi khung, nên từ 9 lớp như vậy trở lên thời gian GPU chỉ là một phần và `gpu_passes_untimed` lớn hơn 0. Không áp dụng khi lớp chính vẽ nhiều mẫu.
- Lớp từng phải lùi vì thiếu ngân sách nay tự được thử lại sau 0,5; 1; 2; 4; 8; 8 giây, hoặc ngay khi ngân sách đủ chỗ (cách lần thử trước ít nhất 0,5 giây). Trước đây cửa sổ đứng yên giữ ảnh lùi mãi. Lớp của cửa sổ vừa phải lùi thì giữ mức đó ít nhất 0,5 giây, để không nháy khi ngân sách sát mép. Mức đã kiểm: test tự động với ngân sách giả; chưa thử trên cửa sổ thật.
- **Sửa lỗi: font có glyph SVG cố ý phá có thể làm ứng dụng hết bộ nhớ và chết.** Mỗi hình tô gradient chép lại mọi mốc màu, và số mốc không được tính vào trần công. Nay được tính; glyph vượt trần để trống và được đếm ở `Diagnostics::glyphs_unsupported`, như glyph quá phức tạp khác.
- **Sửa lỗi: font như vậy cũng có thể làm giao diện đứng hàng chục giây.** Trần của glyph SVG nay tính theo lượng dữ liệu phải đọc, mỗi lần dẫn tới tính một lần, và theo số lệnh được viền.
- **Sửa lỗi cùng loại ở glyph COLR v1 của font biến thiên:** công tính biến thiên nay cũng có trần. Biết từ đọc mã, chưa đo thời gian.
- **Sửa lỗi cùng loại ở nét chữ của font biến thiên** (bảng `gvar`, cả chữ thường và emoji COLR v1): công lấy nét nay tính theo số trục và số điểm mà mỗi bộ delta đọc, không chỉ theo số byte. 6 mặt font biến thiên có sẵn trên Windows (Segoe UI Variable, Bahnschrift, Sitka, Cascadia) dùng không quá 42 trong 4096 bước cho phần này. Còn lại: lúc dàn chữ, thư viện dàn chữ đo bề rộng glyph qua cùng bảng đó (khi font không có `HVAR`) và chưa có trần, nên font cố ý phá vẫn có thể làm chậm bước này.

## 1.1.1 (2026-12-29)

Chỉ sửa lỗi, tài liệu và test. Không đổi API, không thêm sự kiện.

**Sửa lỗi** (icon khay trên Windows, cờ `tray`)

- Explorer đang bận đúng lúc ứng dụng đặt icon thì icon có thể không bao giờ hiện. Nay engine tự thử lại sau 1, 2, 4… giây, cách nhau tối đa 30 giây, tới khi được. Khi icon còn thiếu, `set_menu` cũng thử lại ngay, như `set_tooltip` và `set_icon`.
- Đổi tooltip hay ảnh lúc Explorer bận có thể làm mất icon đang hiện. Nay icon giữ nguyên, và thay đổi được gửi lại tới khi Explorer nhận.
- **Mức đã kiểm:** test tự động với Explorer giả. Chưa tái hiện được lỗi với Explorer thật.

**Tài liệu**

- Toàn bộ rustdoc công khai nay viết bằng tiếng Anh. Vài chuỗi trong ví dụ mã còn tiếng Việt.
- Sửa các câu lệch với mã, trong đó: `load_font` trả `Error::Budget` khi quá số font hay quá ngân sách byte; `measure` trả cỡ 0 khi cỡ chữ không hợp lệ, kể cả với chữ rỗng; `FontMode` và `validate` kiểm font trước cỡ chữ; ảnh, path và nhóm clip có trong danh sách lệnh vẽ được hỗ trợ; `InputScript` từ chối cả `AccessibilityRequested`.
- Ví dụ chứng minh `match` phải có nhánh `_` (`PlatformEvent`, `Primitive`...) nay liệt kê đủ biến thể, nên hỏng đúng khi enum thôi `#[non_exhaustive]`.

**Bên trong**

- Pool texture đích đọc số byte từ tổng chạy sẵn thay vì cộng lại từng ô. Kết quả như cũ.

## 1.1.0 (2026-12-29)

Không có trong `v1.0.0`. Tóm tắt cả ba phần: [`RELEASE_NOTES.md`](../../RELEASE_NOTES.md) ở gốc repo.

**Tính năng mới**

- **Experimental:** trợ năng trên Windows. Ứng dụng đưa cây bằng `Context::set_accessibility_tree`, engine nối nó với UI Automation. **Chưa có người nghe thử bản này.** Đã kiểm tự động, qua UI Automation, và phần lớn các bước với Narrator chạy bằng script đọc lại lời Narrator nói, trên một máy Windows. Chưa làm các bước ở tỷ lệ 150 %; chưa thử NVDA. Nền khác chưa có. Các bước: [`CHECK-ACCESSIBILITY.md`](CHECK-ACCESSIBILITY.md). Bản Windows chứa AccessKit: phải kèm [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md).
  - **Giới hạn đã biết:** khi trợ năng đang bật, một chương trình cùng phiên đăng nhập gửi giá trị là UTF-16 hỏng qua UI Automation thì tiến trình dừng. Lỗi nằm trong AccessKit; biết từ đọc mã, chưa thử.
- **Experimental:** hộp thoại chọn tệp và thư mục, sau cờ `file-dialog` tắt mặc định: `Context::open_file_dialog`. Huỷ là `FileDialogError::Cancelled`, không mở được là `FileDialogError::Failed`; hệ điều hành từ chối chậm hơn 100 ms thì vẫn ra `Cancelled`. Trên Windows đã chạy bằng script trên một máy, không phải bước nào cũng đã làm; chưa chạy trên Linux và macOS. Các bước: [`CHECK-DESKTOP.md`](CHECK-DESKTOP.md).
- **Experimental:** dán ảnh từ clipboard, chỉ Windows: `Context::request_clipboard_image`. Đã chạy bằng script trên một máy với ảnh chụp bằng Win+Shift+S và Alt+PrtScn; chưa thử PrtScn cả màn hình, ảnh chép từ Paint hay từ trình duyệt.
- **Experimental:** icon khay hệ thống, sau cờ `tray` tắt mặc định. Module `platform::tray`: `Tray`, `TrayConfig`, `TrayMenu`, `TrayEvent`, `TrayError`. Icon có tooltip đổi được và một menu nhỏ, dùng được trong tiến trình không có cửa sổ. Có trên Windows (10 bản 1607 trở lên) và Linux (KDE Plasma; GNOME cần phần mở rộng AppIndicator); macOS, web, Android và iOS trả `TrayError::Unsupported`. Cách dùng: [`SDK.md`](SDK.md), mục "Icon khay".
  - **Mức đã kiểm:** trên Windows, icon, menu, Quit, Explorer tắt rồi mở lại khi khay đang chạy và mở ứng dụng lúc Explorer đang tắt đều đạt khi chạy bằng script, trên một máy Windows 11 ở tỷ lệ 100 %. **Chưa chắc bấm icon có đưa cửa sổ ra trước:** cửa sổ thu nhỏ được mở lại nhưng không phải lần nào cũng nằm trên cùng. Chưa kiểm: menu ở tỷ lệ 150 % và 200 %, chạy quyền quản trị. Linux mới chạy với một desktop giả qua D-Bus, chưa có trên khay thật. Các bước: [`CHECK-TRAY.md`](CHECK-TRAY.md).
  - Khay tự dừng thì ứng dụng nhận `TrayEvent::Stopped { error }`. Mất kết nối D-Bus trên Linux cũng báo như vậy, sau một lần thử kết nối lại.
  - Chưa ẩn được cửa sổ xuống khay trong cùng tiến trình: để tiến trình nền giữ khay và mở giao diện là tiến trình riêng.
  - Bật cờ trên Linux kéo `zbus` (MIT) và các gói của nó; trên Windows không thêm gói nào. Không cần ngoại lệ giấy phép.
  - Bản Windows có bật cờ chứa mã `unsafe`, trong đúng một tệp. Mọi bản khác vẫn cấm `unsafe`.
- **Experimental:** vật liệu nền cửa sổ Mica và Acrylic, Windows 11 22H2 trở lên: `WindowConfig::with_material`, `Context::window_material`. Nơi khác cửa sổ có nền đặc, không lỗi. Phần nhìn đã kiểm bằng script có ảnh chụp, trên một máy NVIDIA, chế độ sáng, tỷ lệ 100 %; chưa kiểm chế độ tối, tắt hiệu ứng trong suốt, theme tương phản, thả tệp vào cửa sổ, Windows 10 và 11 21H2. Các bước: [`CHECK-MATERIAL.md`](CHECK-MATERIAL.md).
- **Experimental:** `quad_group_status(group)` cho biết trên web nhóm tứ giác nào bị GPU từ chối. Mới kiểm bằng giả lập, chưa chạy trong trình duyệt thật.
- Emoji SVG được vẽ màu, trừ các loại nêu ở mục "Chữ".

**Thay đổi**

- **Chữ tối trên nền sáng đậm và rõ hơn**, nên ảnh chụp có chữ tối khác bản trước. Trên Windows, độ đậm nay gần bằng chữ xám của DirectWrite; trước đó chữ đen cỡ nhỏ nhạt hơn thấy rõ. Chữ sáng, bố cục và số đo chữ không đổi. **Experimental:** `FontConfig::with_contrast(TextContrast::Linear)` trả về cách vẽ cũ.
- Chữ chắc chắn ở xa vùng nhìn không còn được dàn, và glyph ẩn không chiếm atlas. `TextStats::shapes` vì vậy có thể thấp hơn trước. Chưa đo thời gian khung.
- Khung chỉ vẽ lại một phần báo vùng đổi cho trình ghép; thêm `DirectReason::UnusedTarget`. Vẽ một phần cho cả cửa sổ vẫn tắt.
- Mở cửa sổ tốn ít ngăn xếp hơn: vừa trong 1 MiB cả ở bản debug, có test kiểm.

**Sửa lỗi**

- Nhóm tứ giác: trên GPU AMD, hình đục có viền nét đứt để nền lọt qua rất mờ (tối đa 2 trên 255, thấy ở hình đen trên nền trắng). Nay hình đục ghi alpha đúng bằng 1.
- `OffscreenRenderer` ở nhiều luồng: một luồng vẽ liên tục có thể bắt luồng khác chờ rất lâu, kể cả luồng đang mở cửa sổ, vì khoá GPU chung không theo thứ tự. Nay luồng chờ lâu nhất được phục vụ trước. Vẫn chỉ một luồng vẽ tại một thời điểm.

## Nên đọc trước

- **GPU AMD và Intel chưa thử trên Windows.** Mọi lượt cửa sổ thật trên Windows chạy trên một máy, NVIDIA RTX 5060.
- **Bộ nhớ tăng khoảng 4 MiB mỗi giờ** khi vẽ liên tục 60 khung/giây trên Windows với Vulkan và NVIDIA. Ứng dụng chỉ vẽ khi có thay đổi thì tăng ít hơn. Chương trình nhỏ gọi thẳng Vulkan, không có engine, cũng tăng; nhiều khả năng do driver. Mới đo trên một GPU và một driver. Cách tránh có thể thử: đặt `WGPU_BACKEND=dx12`; phép thử không có engine trên DirectX 12 không tăng.
- **Mất GPU có thể để rò bộ nhớ.** Khi driver khởi động lại, engine tự tạo lại GPU; ứng dụng phải tạo lại texture, nhóm tứ giác và lưới 3D khi nhận `GpuRestored`. Nếu driver cũ không trả lời, engine bỏ lại GPU cũ mà không giải phóng, báo `GpuUnavailable`, và phải mở lại ứng dụng. Trong ca hiếm, thư viện đồ hoạ vẫn có thể làm tiến trình dừng đột ngột. Mới kiểm bằng giả lập, chưa gây được mất GPU hay mất surface thật.
- **Cửa sổ rảnh giữ nhiều bộ nhớ hơn mức dùng.** Đo một cửa sổ thật 1080p trên RTX 5060, trên bản phát triển trước 1.0.0:

  | Lúc rảnh | Bộ nhớ đồ hoạ | Private bytes | Working set |
  |---|---|---|---|
  | Vulkan | 216 MiB | 297 MiB | 134 MiB |
  | DirectX 12 | 268 MiB | 340 MiB | 101 MiB |

  Working set là RAM đang chiếm; private bytes là bộ nhớ đã xin. Ghi chú của 1.0.0 và 1.1.0 ghi 154/228 MiB (Vulkan) và 243/376 MiB (DirectX 12): các số đó đo bộ vẽ không có cửa sổ.

- **Trợ năng:** 1.0.0 chưa có, trình đọc màn hình không đọc được ứng dụng Pavo. Từ 1.1 có trên Windows, nhưng chưa có người nghe thử: mới chạy với Narrator bằng script, chưa thử NVDA.
- **Web và di động là thử nghiệm.** Web chỉ chạy qua `platform::run_on_canvas`; mới thử trong Edge và mở một lần trong Chrome, trên một máy Windows. Android mới chạy trên một điện thoại. iOS và macOS chưa chạy lần nào.

## Đã thử ở đâu

Các lượt cửa sổ và điện thoại dưới đây chạy trên bản phát triển **trước 1.0.0**, chưa làm lại trên bản này. Các lượt chạy bằng script cho tính năng mới của 1.1 ghi trong các tệp `CHECK-*.md`.

| Máy | Đã thử |
|---|---|
| Windows 11, RTX 5060, Vulkan | Kiểm tay 2026-12-23 và 2026-12-24: đổi cỡ, thu nhỏ, tỷ lệ 100/125/150/200 %, khoá máy, ngủ rồi thức, rút màn hình phụ, khung tự vẽ, Telex của Windows, clipboard, phím, texture, ảnh. Một lượt 8 giờ (2026-12-24): bộ nhớ +3 MiB, không lỗi GPU |
| Cùng máy, DirectX 12 | `texture_window` kiểm tay; 21 ví dụ chạy bằng script, không phím, không chuột |
| Bộ vẽ phần mềm (WARP, lavapipe) | Test tự động trong CI |
| Linux, GPU AMD Radeon RX 580 (Mesa, Vulkan) | Bộ test chạy thẳng trên card, trừ các test hết bộ nhớ thật. Không có cửa sổ, không đo thời gian. Chi tiết ở mục "GPU AMD" dưới đây |
| Linux, GPU Intel tích hợp và GPU NVIDIA | Một lượt test ngắn, không có cửa sổ |
| Linux, màn hình ảo (Xvfb) | Một lượt cửa sổ 90 giây, bộ vẽ phần mềm. Chưa mở cửa sổ trên màn hình thật |
| Điện thoại arm64, Android 13 | Khởi động, chữ sans và đơn cách, dấu tiếng Việt; với bản vá phông cục bộ: chạm, xoay, về màn hình chính rồi quay lại |

### GPU AMD

Soát ngày 2026-12-28 trên một Radeon RX 580 (Linux, driver RADV của Mesa 26.2.4, Vulkan), bằng bộ test vẽ ra ảnh:

- **Một lỗi của engine, đã sửa:** nền lọt qua viền nét đứt của nhóm tứ giác (xem "Sửa lỗi" ở trên).
- **Khác biệt làm tròn của card, không phải lỗi:** card xoá nền ở 1 mẫu và ở 4 mẫu có thể ra hai mã kề nhau khi màu nằm sát giữa hai mã; màu 8 bit nằm đúng mã nên không bị. Khi vẽ chồng có trộn, card cắt bớt màu nguồn về số thực 16 bit; màu lưu lệch tới 1,7 mã trên 255 so với phép tính chính xác (đen mờ trên nền trắng). Bộ test có giới hạn riêng cho card này, giới hạn của các card khác giữ nguyên.
- **Chưa soát:** AMD trên Windows, các đời AMD khác, driver khác RADV, cửa sổ thật, thời gian vẽ, và việc hết bộ nhớ GPU thật.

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
| Kiểm tay trên Windows và lượt cửa sổ 8 giờ | **Chưa làm lại trên bản này** (tính năng mới của 1.1 có lượt chạy bằng script, xem các tệp `CHECK-*.md`). Lượt 8 giờ gần nhất đạt ngày 2026-12-24, trên bản phát triển |

## Cửa sổ và nhập liệu

- Mỗi ứng dụng một cửa sổ.
- Kéo thả tệp không có trên Wayland, web và di động. Trên X11, sự kiện kết thúc một lần kéo có thể bị thiếu.
- Tệp từ clipboard: trên X11, lời gọi có thể chặn khoảng 4 giây khi ứng dụng kia không trả lời.
- Ảnh từ clipboard: chỉ đọc; Windows, và Linux, macOS từ 1.5.0 (chưa thử trên máy thật). Trên Windows ảnh chụp màn hình đã chạy bằng script và đã dán tay trên một máy Windows 11 (Win+Shift+S), chưa thử ảnh chép từ trình duyệt.
- Dán ảnh rất lớn làm bộ nhớ tăng tạm, kể cả khi ảnh vượt giới hạn và bị từ chối: Windows chép ảnh vào tiến trình trước khi engine biết cỡ của nó. Trong một lần thử với ảnh vượt giới hạn, bộ nhớ tiến trình tăng từ 263 MB lên 629 MB rồi mới giảm.
- Hộp thoại chọn tệp (feature `file-dialog`): hệ điều hành từ chối chậm hơn 100 ms thì ứng dụng thấy như người dùng huỷ; chưa thử trường hợp này.
- Hộp thoại chọn tệp: chọn một mục không có đường dẫn tệp (vd. ảnh trên điện thoại cắm USB ở Windows, URI từ portal không phải `file://` ở Linux) cũng ra `Cancelled`. Chọn nhiều tệp: một mục như vậy làm cả lượt ra `Cancelled` trên Windows; trên Linux mục đó bị bỏ khỏi danh sách.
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
- **Nội dung ngoài vùng nhìn:** chữ chắc chắn ở xa không được dàn, và glyph ẩn không chiếm chỗ trong atlas (glyph màu vẫn phải rasterize một lần để biết cỡ). Chữ ở ngoài nhưng gần mép vẫn được dàn, và mỗi lệnh vẫn tốn thời gian CPU. Danh sách dài thì chỉ nên thêm các hàng nhìn thấy.
- Cạnh path có răng cưa ở mặc định `Msaa::Off`. Muốn mịn thì bật `Msaa::Auto`.
- Path quá phức tạp bị bỏ cả hình, vd. một path có hàng nghìn cạnh cắt nhau. `Diagnostics::paths_dropped` đếm các path này. Biểu đồ tô 10.000 điểm bị bỏ ở 1.1.1, tô được từ bản sau. Vùng tô 1.000 và 1.500 đoạn cong bậc ba uốn mạnh tô được từ bản chưa phát hành; 3.000 đoạn vẫn bị bỏ.
- **Path gộp:** tường 5.000 viên gạch đã gần trần công của một path. Path bị từ chối có thể tốn tới bốn lần trần đó ở khung đầu tiên vẽ nó.
- Path tô bán trong suốt hiếm khi có chấm đậm. Nét kiểu `Round` có thể rộng hơn thiết kế khoảng 1 pixel ở góc gắt khi nét rất dày.
- **Nhóm tứ giác:** mỗi cạnh có viền trên cả chiều dài hoặc không có. Cạnh chỉ chung một phần thì tách hình ở chỗ đó.
- **3D nhiều vật:** chỉ các vật đứng liền nhau và chung lưới mới gộp thành một lệnh vẽ; các vật xen kẽ nhiều lưới thì không. Thời gian khung sau khi gộp chưa đo.
- Clip chữ nhật có cạnh cứng. Clip bo góc lồng nhiều nhất 4 lớp, và có thể lộ màu bên dưới ở mép, dày khoảng 1 pixel; chưa thử trên cửa sổ thật.
- Giải mã ảnh chỉ có PNG và, từ 1.7.0, JPEG (thử nghiệm). Texture chỉ dùng được với bộ vẽ đã tạo ra nó.
- Vài hệ thống Linux có bề mặt cửa sổ kiểu `PostMultiplied`: khi khung liên tiếp vượt ngân sách bộ nhớ, chế độ `Continuous` ngừng tự vẽ và ứng dụng phải tự xin khung. Chưa thử trên máy thật.

## Chữ

- Hướng đoạn chỉ tự dò, chưa ép được. Không có đậm giả: phông không có mặt chữ đậm thì vẽ chữ thường.
- Emoji SVG có chữ, ảnh, bộ lọc, mặt nạ, hoạ tiết, `<style>` hay nét đứt để trống; chưa thử với phông emoji SVG thật. Glyph SVG và COLR v1 lớn hơn 1.024 pixel hoặc quá phức tạp cũng để trống; các emoji Noto nặng nhất để trống từ khoảng 400 pixel.
- Glyph rất lớn để trống, không được vẽ phóng từ cỡ nhỏ hơn, trừ chữ có mức phóng (`TextPrimitive::with_zoom`).
- **Phóng chữ và path** (`geometry::Zoom`, thử nghiệm): mới kiểm trên bộ vẽ phần mềm, chưa đo thời gian khung trên GPU thật. Ảnh glyph không quá 512 px mỗi em, trên cỡ đó thì kéo giãn nên hơi mờ. Nhiều glyph rất lớn không cùng vừa atlas thì một số glyph dùng ảnh nhỏ hơn, mờ hơn. Sau khi dừng phóng, path lớn có thể còn là lưới cũ kéo giãn trong vài khung.
- Chữ Thái chưa ngắt dòng theo từ. Không có chữ dọc. Chưa kiểm Hangul và phông CJK đầy đủ.
- Phông cố ý làm hỏng: các đường đã biết làm việc vẽ chữ rất chậm đã được chặn. Vẫn chỉ nên nạp phông từ nguồn tin cậy.

## Web

- **Lời gọi tạo không báo thất bại ngay.** `create_quads`, `create_texture` và `create_mesh` trả `Ok` trước khi GPU trả lời. Tài nguyên là `Pending` tới khi trình duyệt trả lời, rồi thành `Ready` hoặc `Failed`: texture phát sự kiện `TextureStatus`, còn nhóm tứ giác và lưới 3D phải đọc bằng `quad_group_status` và `mesh_status`. Khung vẽ tài nguyên hỏng trước khi có câu trả lời vẫn có thể lỗi. Mới kiểm bằng giả lập, chưa chạy trong trình duyệt thật.
- **Một phần bộ nhớ vẫn đợi trình duyệt dọn rác:** buffer tạo cho mỗi lượt vẽ 3D và các buffer nội bộ mà engine thay khi chúng lớn lên.

## Hiệu năng

- Phần lớn ngân sách mới đo trên bộ vẽ phần mềm. Chưa đo có hệ thống trên GPU thật, và chưa đo độ trễ từ nhập đến hiển thị.
- Khung có path rất lớn mất hơn 100 ms mỗi khung trên máy đo. Từ 1.6.0, path không đổi không phải tải lại; khung mà mọi path lớn cùng dời vẫn tốn như trước (49 ms cho 87 MB lưới trên Radeon RX 580).
- Tạo nhiều GPU device cùng lúc từng treo hoặc sập, chưa rõ nguyên nhân. Engine khoá việc tạo và vẽ của `OffscreenRenderer`, nên nhiều bộ vẽ offscreen không chạy song song. Khoá này không bảo vệ việc vẽ khung của cửa sổ: chạy `OffscreenRenderer` ở luồng khác cùng lúc với cửa sổ là chưa kiểm.

## Đóng gói

- Gói `.crate` không có test, giấy phép và README. Hãy dùng git tag.
- `cargo deny` bỏ qua một cảnh báo: RUSTSEC-2026-0192, `ttf-parser` không còn được bảo trì. Đó không phải lỗ hổng đã biết. Engine nhận nó qua `cosmic-text`; bản mới nhất vẫn cần nó. Xem lại trước 2027-03-10.
