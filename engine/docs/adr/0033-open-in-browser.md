# ADR 0033: Mở liên kết bằng trình duyệt

- **Trạng thái:** Chấp nhận, API Experimental (2027-01-02).
- **Phạm vi:** `Context::open_in_browser`, `PlatformEvent::LinkOpened`, `open_file::OpenLinkError`, `open_file::check_link`, `UiCx::open_in_browser`; cờ `open-file` có sẵn. Cùng bản này: `IconButton::copying`.

## 1. Bối cảnh

`Element::markdown` đưa cho ứng dụng đích của liên kết đúng như người viết đã viết (ADR 0032 QĐ-4). Trong một ứng dụng chat, người viết là một bên không tin được. Ứng dụng muốn mở liên kết đó, mà mọi cách có sẵn của hệ điều hành đều mở được nhiều
thứ hơn một trang web: một tệp, một chương trình, hay một ứng dụng khác qua địa chỉ riêng của nó (`ms-settings:`, `file:`...).

## 2. Quyết định

### QĐ-1. Chỉ `http` và `https`, từ chối chứ không sửa

`check_link` xét theo thứ tự: độ dài, phần đầu `http://` hay `https://` (không phân biệt hoa thường), từng ký tự, tên máy.

| Từ chối | Vì sao |
|---|---|
| Phần đầu khác, kể cả `https:/`, khoảng trắng đứng trước, chữ toàn hình | Không thứ gì ngoài trang web được mở |
| Khoảng trắng và ký tự điều khiển, kể cả của Unicode | Tách tham số, xuống dòng; không có trong một địa chỉ |
| Ký tự đảo chiều chữ, ký tự không hiện gì (U+200B, U+00AD, các thẻ U+E0000...) | Chữ hiện ra khác địa chỉ thật, hay giấu được thông tin gửi đi |
| `"` `<` `>` `\` `^` dấu huyền ngược `{` `\|` `}` | Địa chỉ hợp lệ viết chúng bằng `%`. Trên Windows địa chỉ nằm giữa hai dấu `"` trong dòng lệnh của trình duyệt, nên một dấu `"` thoát ra được thành tham số |
| Không có tên máy | `https:///a.b` được trình duyệt hiểu thành `https://a.b` |
| `@` trước đường dẫn | `https://bank.example@other.example/` mở `other.example`. Tên người dùng trong địa chỉ gần như chỉ còn dùng để giả tên trang |
| Trong tên máy: `%`, ký tự ASCII khác ngoài chữ, số, `-`, `.`, `_`, và khối ký hiệu, chữ toàn hình của Unicode | Trình duyệt giải mã `%` và đổi `／` thành `/`, `℀` thành `a/c`; `⁄` chỉ trông giống `/` |
| Cổng không phải số tới 65535, `[...]` không phải địa chỉ IPv6, chữ thừa sau `]` | Hai chương trình có thể đọc thành hai máy khác nhau |
| Dài hơn 2048 byte | Windows không nhận quá 2083 đơn vị |

- Không mã hoá hộ: địa chỉ được sửa là một địa chỉ khác với cái ứng dụng đã hiện cho người dùng.
- Sau tên máy thì `@` và `%` là ký tự thường: nhiều trang dùng `https://a.example/@ten`.
- Chữ cái ngoài ASCII được nhận (`https://ví-dụ.vn/`), kể cả trong tên máy. Chữ của bảng chữ cái khác có thể trông như chữ Latin; phân biệt được cần bảng dữ liệu Unicode, và trình duyệt đã tự làm. Tài liệu nói ứng dụng phải hiện cả đích.
- Lỗi nêu ký tự bằng số của nó (`U+202E`), không in chính nó ra nhật ký hay màn hình.
- Phép kiểm chạy trước khi xét nền có mở được hay không, nên một liên kết sai bị từ chối như nhau ở mọi nơi, kể cả trong test.

### QĐ-2. Đi cùng đường với tệp, không thêm `unsafe`

Luồng nền, tám chỗ (chung với tệp), một câu trả lời cho mỗi lời gọi được nhận, và cờ `open-file` là của ADR 0029. Không thêm gói, feature hay lời gọi Win32 nào.

- **Windows:** đúng hàm `win32::open` của tệp. `SHParseDisplayName` đổi địa chỉ thành một mục của shell rồi `ShellExecuteExW` mở mục đó. Không có `lpFile` và không dòng lệnh nào được dựng ở đây. Không đưa thư mục làm việc.
- **Linux:** `xdg-open` với địa chỉ là một tham số. Bản thân nó là một đoạn shell của hệ thống; những ký tự mà nó hiểu khác đi (xuống dòng, `\`, khoảng trắng) đã bị từ chối ở QĐ-1. Mã của bản 1.2.1 đã được đọc: địa chỉ luôn nằm giữa hai dấu nháy, không đi qua `eval`. Khi nó hỏng, engine hỏi `xdg-mime` ứng dụng cho
  `x-scheme-handler/http` hay `https` để phân biệt "không có trình duyệt" với lỗi khác.
- **macOS:** `/usr/bin/open`, cũng với một tham số.
- Hai chương trình đó chạy từ `/`: `open` mở một tệp trùng tên trước khi hiểu chữ là địa chỉ, và `https://a` cũng là đường dẫn tương đối `https:/a`.

Phương án bị loại: cho `open_with_default_app` nhận cả địa chỉ. Khi đó một chuỗi lạ quyết định được nó là tệp hay trang.

### QĐ-3. API riêng, mở rộng được

`OpenLinkError` tách khỏi `OpenFileError`: các lý do từ chối không có nghĩa với tệp. Enum và biến thể `LinkOpened` đều `#[non_exhaustive]`; `LinkOpened` đứng cuối `PlatformEvent` và được dựng bằng `PlatformEvent::link_opened`. `check_link` công khai vì host
giả của `pavo-ui` phải từ chối như cửa sổ thật: nếu không, test của ứng dụng xanh với một liên kết mà cửa sổ thật từ chối.

Thư viện không tự gọi hàm này ở đâu cả, `Element::markdown` cũng không.

### QĐ-4. Nút chép: một hàm, không lộ hình

`IconButton::copying(text, name)` mang sẵn hình và việc chép của nút trên khối mã. Không công khai hằng số hình hay thêm một biến thể `Icon`: hình đó chỉ có nghĩa cùng với việc chép.

## 3. Hệ quả

- Người dùng hay hệ thống có thể đã chọn một ứng dụng khác trình duyệt cho địa chỉ web, hay cho vài trang; ứng dụng đó mở ra.
- `Ok` nghĩa là hệ thống đã nhận địa chỉ, không phải trang đã hiện.
- Địa chỉ có dấu cách hay `|` viết thẳng, mà vài trang vẫn dùng, bị từ chối. Cũng vậy với tên máy có biểu tượng cảm xúc, hay chữ Ba Tư có U+200C: chúng phải được viết dạng `xn--` hay `%E2%80%8C`.

## 4. Mức đã kiểm

Test tự động: luật, số chỗ, luồng nền, shell giả của Windows, `xdg-open`, `xdg-mime` và `open` giả. Một test chỉ chạy trên Windows cho shell thật **đọc** một địa chỉ mà không mở. **Chưa mở trình duyệt thật nào trên hệ nào.** Các bước: [`CHECK-OPEN-FILE.md`](../CHECK-OPEN-FILE.md).
