# ADR 0031: Hộp thoại chọn tệp của Linux và Windows do engine tự mở

- **Trạng thái:** Chấp nhận (2027-01-01). Thay ADR 0026 QĐ-1 và phần "phân biệt bằng thời gian" của QĐ-2 trên Linux và Windows; macOS và các Unix khác giữ nguyên.
- **Phạm vi:** `platform/file_dialog.rs` và thư mục `platform/file_dialog/`, sau cờ `file-dialog`. API công khai không đổi.

## 1. Bối cảnh

`rfd` trả `None` cho cả "người dùng huỷ" lẫn "không mở được", nên engine phải đoán: dưới 100 ms là lỗi. ADR 0026 chọn `rfd` vì tự viết trên Linux khi đó cần thêm một thư
viện D-Bus. Nay engine có D-Bus riêng (ADR 0024 QĐ-2), và crate `windows` đã có sẵn kiểu COM.

## 2. Quyết định

### QĐ-1. Mỗi hệ một cách, không thêm gói

| Hệ | Cách | Tệp |
|---|---|---|
| Linux | `org.freedesktop.portal.FileChooser`; không có thì `zenity` | `linux.rs`, `linux/portal.rs`, `linux/wayland.rs`, `linux/wayland/foreign.rs`, `linux/zenity.rs` |
| Windows | `IFileOpenDialog`, `IFileSaveDialog` | `windows.rs`, `windows/win32.rs` |
| macOS, Unix khác | `rfd` như cũ, kể cả phép đoán 100 ms | `with_rfd.rs` |

`rfd` ở lại trong `[dev-dependencies]` của Linux làm mốc so, như `arboard` và `png`. `Cargo.lock` không đổi vì macOS: còn `rfd` và các gói của nó.

### QĐ-2. Linux

- **D-Bus dùng chung với khay**, không chép: `platform/mod.rs` khai báo `tray/linux/bus.rs` và `wire.rs` khi có cờ `tray` hay `file-dialog`. Thêm vào đó: hạn cho một lần đọc, trần thân thông
  điệp do bên đọc chọn (64 MiB cho câu trả lời của portal; danh sách hàng chục nghìn tệp dài hơn 1 MiB).
- **Mỗi hộp thoại một kết nối.** Portal đóng hộp thoại khi kết nối đóng.
- **Huỷ hay lỗi:** mã 1 của `Response` là huỷ. Câu trả lời sai kiểu, portal mất tên trên bus, mất kết nối hay mã lạ là lỗi.
- **Mã 2 có hai nghĩa**, nên ở đó vẫn phải đoán bằng thời gian: tới trong 100 ms sau khi portal nhận là lỗi, muộn hơn là huỷ, như trước với `rfd`. Portal GTK từ 1.8 tới 1.15.3 (bản phát hành mới nhất
  ngày 2027-01-01) và portal GNOME 42, 46 trả 2 khi người dùng bấm Escape hay nút X; nhánh chính của portal GTK đã đổi thành 1. Nhưng portal nào cũng trả 2 khi không hiện được hộp thoại. Portal KDE trả 1 khi đóng.
- **Khi nào dùng `zenity`:** portal chưa nhận lời xin, tức là chưa có gì hiện ra: không có bus, không có portal, portal từ chối, hay im lặng 25 giây (hạn mặc định của libdbus mà `rfd` dùng). Đã nhận rồi mới
  hỏng thì là lỗi, không mở hộp thoại thứ hai. `rfd` thì vẫn mở.
- **Không tin dữ liệu từ bus:** chỉ tên riêng đã nhận lời xin được trả lời; URI không phải tệp của máy, hay có mã `%` sai, bị bỏ.
- **`zenity`:** mã thoát 1 mà không in gì là huỷ; mã khác mà không in gì là lỗi, kèm dòng cuối của stderr. Đối số như `rfd`, thêm `--title`. Hai chỗ khác: các đường dẫn được tách bằng `//`, vì tên
  tệp có thể có xuống dòng; và dấu `|` trong tên bộ lọc đổi thành `/`, vì `zenity` coi dấu đầu tiên là hết tên. Mục mà `zenity` in là `(null)` bị bỏ.

### QĐ-3. Cửa sổ cha trên Linux

- X11: `x11:<số hiệu>`, lấy bằng hàm an toàn của `winit`.
- **Wayland: xuất cửa sổ bằng `xdg-foreign`** (sửa 2027-01-02; bản đầu của ADR này không gắn, vì engine khi đó cấm `unsafe` ngoài Windows). `zxdg_exporter_v2`, không có thì `zxdg_exporter_v1`; compositor trả
  về một cái tên, portal nhận `wayland:<tên>`. Việc này phải làm trên chính kết nối của `winit`: kết nối thứ hai không thấy được cửa sổ của kết nối thứ nhất, và `winit` 0.30 không có hàm an toàn nào đưa kết nối ra.
- **`unsafe` trong module thứ sáu**, `linux/wayland/foreign.rs`, chủ dự án duyệt cho riêng việc này. Đúng hai lời gọi: `Backend::from_foreign_display` và `ObjectId::from_ptr`. Phần giao thức ở `linux/wayland.rs` không
  `unsafe`. Hệ quả: **mọi bản Linux có cờ `file-dialog` nay có một module `unsafe`**, kể cả khi chỉ chạy trên X11; `lib.rs` chỉ còn `forbid(unsafe_code)` khi không phải Windows, và không phải Linux có cờ này.
- **Không thêm gói:** cờ bật `system` của `wayland-client` và `unstable` của `wayland-protocols`. `winit` đã bật sẵn phần libwayland mà `system` cần, nên cách liên kết với libwayland không đổi.
- **Không hỏng hộp thoại, không treo vòng lặp:** xuất ở luồng nền của hộp thoại, trên hàng đợi riêng, cả hai lượt chờ chung một hạn 1 giây. Không có giao thức, im lặng, tên rỗng hay mất kết nối thì mở hộp thoại không gắn. Compositor
  im lặng làm hộp thoại mở muộn 1 giây; compositor không có giao thức thì không.
- **Vòng đời:**

| Thứ | Chủ | Trả lại |
|---|---|---|
| Cửa sổ (`Arc<Window>`), và qua nó bề mặt cùng kết nối của `winit` | `Shared`, trường cuối | Thả sau cùng, khi hộp thoại đã đóng. Ứng dụng bỏ cửa sổ, hay vòng lặp kết thúc trước, thì cửa sổ vẫn còn tới lúc đó |
| `Backend` dựng lại từ con trỏ | `Shared`, và hàng đợi cục bộ của `ask` | Thả trước cửa sổ. Nó không đóng kết nối |
| Phần đã xuất | `Exported` | Gửi `destroy` khi hộp thoại đã đóng, hay ngay khi hết hạn, trước mọi thứ ở trên |

- Đổi lại: chương trình còn làm việc khác sau khi vòng lặp kết thúc thì cửa sổ còn trên màn hình tới khi hộp thoại đóng, như trước với `rfd`. Mỗi hộp thoại để lại một `wl_registry` phía compositor tới khi kết nối đóng, vì giao thức không có lệnh huỷ nó;
  `rfd` cũng vậy.
- `zenity` không nhận được cửa sổ Wayland, nên hộp thoại của nó không gắn.

### QĐ-4. Windows: `unsafe` trong một module thứ năm

- Dùng crate `windows` 0.62 mà `wgpu` đã kéo, không phải `windows-sys`: nó có sẵn bảng hàm COM và tự giữ số tham chiếu, nên không phải tự khai báo bố cục bộ nhớ. Bật thêm ba feature, chỉ khi có cờ `file-dialog`.
- `win32.rs` chỉ gọi COM. Đổi chữ, mẫu đuôi tệp, đường dẫn và đọc mã lỗi nằm ở `windows.rs`, không `unsafe`, test chạy trên mọi hệ.

| Thứ | Chủ | Trả lại |
|---|---|---|
| COM của luồng | `Com`, không `Send` | `CoUninitialize` khi bị thả, trên cùng luồng |
| Hộp thoại, mục đã chọn | Kiểu của crate `windows` | `Release` khi bị thả. `Dialog` mượn `Com` nên bị thả trước |
| Chuỗi của `GetDisplayName` | `Allocated` | `CoTaskMemFree` khi bị thả |
| Chuỗi đưa cho Windows | `Text`, biến cục bộ | Sống qua lời gọi; Windows chép |

- **Huỷ:** đúng mã `0x800704C7` từ `Show`. Mọi lỗi khác là `Failed`, kèm lời và mã của Windows.
- **Luồng:** `Show` chạy ở luồng nền riêng của hộp thoại, trong STA. Khởi động COM không được là lỗi.
- Khác `rfd`, có chủ đích: giữ tuỳ chọn mặc định của Windows khi chọn nhiều tệp và chọn thư mục (`rfd` ghi đè, nên mất "chỉ nhận thứ đang có"); không đặt `*` làm đuôi mặc định; thư mục đầu không đặt được thì bỏ qua;
  hiểu tiền tố `\\?\UNC\`, và thư mục mà tên không phải UTF-16 hợp lệ; đuôi rỗng là mọi tệp, như trên Linux; cửa sổ không bị giữ sống tới khi hộp thoại đóng.
- Mục không có đường dẫn tệp vẫn ra `Cancelled`, như tài liệu của `FileDialogError` đã hứa.

## 3. Đối chiếu S1–S9 của ADR 0024

**`windows/win32.rs`:** S1, S2, S3 và S9 áp dụng: mọi khối có SAFETY và một lời gọi, không con trỏ nào ra khỏi tệp, đối tượng gắn với luồng, mọi lỗi được trả ra. Số hiệu cửa sổ cha đi vào từ `winit`, chỉ để đưa cho `Show`; cửa sổ đã huỷ thì
Windows báo lỗi. S4 tới S8 không áp dụng: không có cửa sổ, hàm gọi lại hay icon của ta. Thất bại được bỏ qua có chủ đích: `SetFolder`, và `GetDisplayName` (mục không có đường dẫn).

**`linux/wayland/foreign.rs`:** S1 đạt: hai khối, mỗi khối một lời gọi và một SAFETY. S2 đạt một phần: không con trỏ nào ra khỏi tệp, nhưng `Shared` cho mượn `Connection`, kiểu chép được, nên `linux/wayland.rs`, tệp duy nhất thấy nó, phải
không giữ bản sao nào lâu hơn `Shared`. S3: một chủ, không `Clone`, không `unsafe impl`. S9: mọi lỗi đều thành "không gắn". S4 tới S8 không áp dụng. Tệp này **đã được soát riêng** (2027-01-02, mục 4).

## 4. Mức đã kiểm

- **Linux:** portal giả trên `dbus-daemon` thật và `zenity` giả. Lời xin của engine được so với lời xin của `rfd` 0.18, gửi bằng libdbus. Chưa chạy trên desktop thật.
- **Wayland:** cửa sổ thật của `winit` và libwayland thật, trên một compositor giả: bản 1, bản 2, không có giao thức, im lặng, tên rỗng, mất kết nối, cửa sổ hay cả vòng lặp bị bỏ khi hộp thoại còn mở. `rfd` đưa cho portal cùng
  một cửa sổ cha. Compositor thật có nhận tên đó và giữ hộp thoại trước cửa sổ hay không thì **chưa kiểm** (bước L2).
- **`foreign.rs` đã được soát riêng** bởi bên không viết nó (2027-01-02): đọc nó cùng `linux/wayland.rs`, `winit` 0.30.13, `wayland-backend` 0.3.17, `wayland-client` 0.31.15 và `calloop` 0.13. Không tìm thấy lỗi; hai lời gọi giữ nguyên.
  - *Con trỏ:* `wl_display` sống nhờ trạng thái cửa sổ bên trong `winit` giữ một `Connection` mạnh. Các đối tượng Wayland khác mà cửa sổ giữ chỉ trỏ yếu tới kết nối, và đây là chi tiết riêng của `winit`, nên **nâng `winit` thì phải xem lại**;
    test bỏ cả vòng lặp khi hộp thoại còn mở canh điều này. Bề mặt chỉ bị huỷ khi cửa sổ bị thả, và `ObjectId::from_ptr` tự so loại đối tượng.
  - *Luồng và sự kiện:* đối tượng của engine nằm trên hàng đợi riêng. Bên nào đọc socket thì libwayland cũng xếp sự kiện vào đúng hàng đợi, và không đọc khi bên kia còn giữ quyền đọc mà chưa thức. Engine giữ quyền đó tới 1 giây, nhưng `winit`
    chỉ đọc khi chính socket có dữ liệu, không phải khi có ping hay yêu cầu vẽ lại, nên không phải chờ engine. Test mới đo điều này trên vòng lặp thật với compositor im lặng.
  - *Huỷ:* phần đã xuất, rồi bề mặt mượn, kết nối mượn, cuối cùng là cửa sổ; cả khi hàm trả về sớm.
  - *Panic:* hàm gọi lại từ C chỉ xếp sự kiện vào hàng đợi; mã của engine chạy sau đó, ngoài khung C. Luồng hộp thoại panic thì ứng dụng nhận `Failed`.
  - *Giới hạn:* kết nối là của chung, nên một lỗi giao thức do lời xin xuất gây ra sẽ đóng luôn kết nối của ứng dụng. Lỗi duy nhất `xdg-foreign` định nghĩa cho lời xin này là bề mặt không phải cửa sổ chính; cửa sổ `winit` luôn là cửa sổ chính.
- **Windows:** mã COM mới được **biên dịch** (clippy cho `x86_64-pc-windows-msvc`). Hai test tạo hộp thoại thật mà không hiện nó, cho CI của Windows; lúc viết ADR này chúng **chưa chạy lần nào**.
- **`win32.rs` đã được soát** bởi bên không viết nó (2027-01-01), như ADR 0024 đòi: đọc mã, chưa chạy. Thêm một chỗ: `GetDisplayName` thành công mà trả null thì coi là mục không có đường dẫn.
- Các bước kiểm tay: [`CHECK-FILE-DIALOG.md`](../CHECK-FILE-DIALOG.md).
