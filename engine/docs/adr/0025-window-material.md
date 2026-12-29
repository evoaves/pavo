# ADR 0025 — Vật liệu nền cửa sổ: Mica và Acrylic trên Windows 11

> **Nói ngắn gọn**
> 1. Windows 11 có sẵn hai kiểu nền cửa sổ: **Mica** (ánh màu nhạt của hình nền desktop) và **Acrylic** (kính mờ, thấy thứ nằm sau cửa sổ).
>    ADR này cho ứng dụng Pavo bật chúng bằng một dòng trong `WindowConfig`.
> 2. **Làm được, đã thử trên máy thật** bằng một chương trình thử riêng: một máy, một card NVIDIA, giao diện sáng. Chưa thử trong engine.
> 3. Máy không hỗ trợ thì cửa sổ vẫn mở, nền là **màu đặc do ứng dụng chọn**. Không có lỗi, không có vùng đen, không có cửa sổ thủng.
> 4. Cái giá chỉ rơi vào khung **thật sự có vùng trong suốt**: thêm một lượt vẽ, và thêm bộ nhớ GPU (khoảng 8 MB ở 1080p, 33 MB ở 4K). Khung tô nền đặc
>    thì vẽ thẳng như cửa sổ thường.
> 5. Không thêm `unsafe`, không thêm gói nào vào `Cargo.lock`: hỏi bản Windows bằng gói `windows` của Microsoft mà wgpu đã kéo sẵn.
> 6. Ứng dụng không bật thì không có gì đổi.

- **Trạng thái:** Chấp nhận (2026-12-28), API Experimental. Q1, Q5, Q6 theo đề xuất ban đầu; Q2, Q3, Q4, Q7 chấp nhận với sửa đổi đã ghi trong văn bản này
- **Ngày:** 2026-12-28
- **Liên quan:** ADR 0014 (chọn backend, phục hồi khi mất GPU), ADR 0015 QĐ-8 (màu và alpha; ADR này **sửa hai điểm** của nó, xem QĐ-3 và QĐ-4),
  ADR 0017 (vẽ lại vùng thay đổi), ADR 0018 (web), ADR 0019 (hiệu ứng). ADR 0024 (khay) còn là đề xuất: việc nới `unsafe` ở QĐ-3 của nó chưa được quyết,
  và mã hôm nay vẫn `forbid`. ADR này không dựa vào nó và chạy được dưới `forbid`.
- "Đã thử" là chạy trên máy thật bằng chương trình thử, không nằm trong repo này. "Đọc mã" là đọc đúng bản trong `Cargo.lock` (wgpu 31.0.1, winit 0.30.13), chưa chạy.

## Các câu đã quyết

| # | Câu hỏi | Quyết định | Phương án không chọn |
|---|---|---|---|
| Q1 | Có làm không, và tới đâu? | **Có.** Chỉ Windows 11 bản dựng 22621 (22H2) trở lên, hai vật liệu Mica và Acrylic. Nền tảng khác bỏ qua tuỳ chọn | Không làm: ứng dụng Pavo trông khác ứng dụng Windows 11 bản địa, không mất gì khác |
| Q2 | Biết Windows có hỗ trợ bằng cách nào? | **Gói `windows`** của Microsoft, đã có trong `Cargo.lock` vì wgpu cần; chỉ bật thêm feature `System_Profile`. Không gói mới, không `unsafe` | Thêm gói `windows-version`: dùng được nhưng thừa. Tự gọi Win32: cần `unsafe` (QĐ-5) |
| Q3 | Có trả giá để màu bán trong suốt đúng không? | **Có, nhưng chỉ ở khung thật sự có vùng trong suốt** (màu xoá có alpha dưới 1). Khung nền đặc vẽ thẳng | Luôn luôn: tốn cả khi không có gì để sửa. Không bao giờ: chữ và bóng sáng màu trên nền sáng bị cháy trắng |
| Q4 | Driver Vulkan không cho cửa sổ trong suốt thì sao? | **Thử lại một lần** bằng đường khác của Vulkan, không được thì nền đặc **mà vẫn giữ thuộc tính vật liệu của cửa sổ**, để không lúc nào cửa sổ thủng | Đặt vật liệu về `Auto` khi lùi: lúc GPU mất và bề mặt đã thả, không còn gì che phía sau |
| Q5 | Đổi Mica sang Acrylic lúc đang chạy? | **Chưa.** Tắt nền trong suốt lúc chạy thì đã làm được: ứng dụng chỉ cần tô nền đặc | Làm luôn: thêm một lệnh và phải thử thêm |
| Q6 | Ứng dụng để giao diện tối trong khi Windows để sáng (hoặc ngược lại)? | **Bản đầu ghi rõ giới hạn:** chỉ bật vật liệu khi ứng dụng theo chế độ của hệ thống. Lệnh đặt chế độ cho cửa sổ làm sau | Làm luôn: thêm API, và phải tránh làm sai `system_theme()` |
| Q7 | Cần thử máy nào trước khi phát hành? | **Gộp mã được ngay** ở mức Experimental, rustdoc nói rõ chưa thử. **Chưa quảng bá** (ghi chú phát hành, trang giới thiệu) khi chưa thử ít nhất một card Intel hoặc AMD. Card Intel tích hợp nên là máy đầu tiên | Không đòi: rủi ro là lỗi đầu tiên do người dùng tìm ra |

---

## 1. Bối cảnh

**Đã thử** (Windows 11 Pro 10.0.26300, RTX 5060). Vật liệu hiện ra khi có đủ ba điều:

1. Cửa sổ tạo với `with_no_redirection_bitmap(true)` và `with_system_backdrop(..)`. Cả hai có sẵn trong winit và gọi không cần `unsafe`.
2. Bề mặt cấu hình `CompositeAlphaMode::PreMultiplied`.
3. Khung được xoá bằng màu có alpha dưới 1.

| Đường đưa hình lên cửa sổ | `PreMultiplied` | Mica, Acrylic |
|---|---|---|
| Vulkan (mặc định của wgpu) | Driver báo; card thử có | Có |
| Vulkan qua "visual" (`VulkanSwapchainKind::DxgiFromVisual`) | wgpu luôn báo có | Có |
| DX12 qua "visual" (`Dx12SwapchainKind::DxgiFromVisual`) | wgpu luôn báo có | Có |
| DX12 mặc định | Không, chỉ `Opaque` | Không, vùng trong suốt ra đen (thử với Mica) |

Khung tự vẽ (`WindowFrame::Custom`) cũng có vật liệu. `with_transparent(true)` của winit **không** làm được việc này: vùng trong suốt ra trắng.

**Engine hôm nay** (đọc mã):

- `choose_alpha_mode` (`gpu/surface.rs`) luôn ưu tiên `Opaque`, nên vật liệu không thể hiện ra.
- `descriptor` (`gpu/backend.rs`) dùng mặc định của wgpu cho cả hai kiểu swapchain ở bảng trên.
- `PostMultipliedOutput` (`gpu/unpremultiply.rs`) đã có sẵn khuôn cần dùng: vẽ vào đích trung gian, rồi một lượt cuối đổi màu lên bề mặt, có tính byte vào ngân sách.
- winit bỏ qua mã lỗi khi đặt vật liệu, nên engine không biết Windows có nhận hay không.
- `Renderer::resize` bỏ qua `configure` khi cỡ là 0, và cất lỗi của `configure` vào `deferred` để báo ở khung sau. Lúc mở, `Renderer::open` vẫn trả `Ok`.

**Nguy cơ phải tránh:** trên Windows không có vật liệu, cửa sổ trong suốt sẽ **thủng**: thấy thẳng thứ nằm phía sau.

---

## 2. Quyết định

### QĐ-1 — API công khai, mức Experimental

```rust
// pavo_engine::platform

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowMaterial { Mica, Acrylic }

// WindowConfig: thêm trường `pub material: Option<WindowMaterial>`, mặc định None
impl WindowConfig {
    pub fn with_material(self, material: WindowMaterial) -> Self;
}

impl Context<'_> {
    /// Vật liệu đang có hiệu lực. `None`: không xin, hoặc máy không hỗ trợ.
    pub fn window_material(&self) -> Option<WindowMaterial>;
}
```

Cách dùng: xin vật liệu, rồi xoá khung bằng màu trong suốt. Vật liệu hiện ở chỗ không có gì đè lên.

```rust
let config = WindowConfig::new("App", size).with_material(WindowMaterial::Mica);

// Trong RedrawRequested. RGB là màu nền đặc dùng khi máy không có vật liệu; alpha 0 để lộ vật liệu.
ctx.clear(Color::new(0.95, 0.95, 0.95, 0.0));
ctx.draw(list);
```

- **Luật màu nền (mới, chỉ khi ứng dụng đã xin vật liệu):** vật liệu không có hiệu lực thì engine coi alpha của màu xoá là 1 và giữ nguyên RGB. Ví dụ
  trên ra nền xám nhạt đặc. Vì vậy ứng dụng đơn giản **không phải hỏi** gì cả. Rustdoc phải nói: đừng để RGB bằng 0, vì đó là nền đen; không gọi
  `clear` thì màu xoá là đen đặc như hôm nay, nên vật liệu bị che.
- **`window_material()`** dành cho ứng dụng muốn vẽ khác đi, ví dụ bỏ thẻ mờ khi nền đặc. Có giá trị từ sự kiện đầu tiên. Giá trị chỉ có thể đổi khi GPU được
  tạo lại, nên đọc lại ở `GpuRestored`; không thêm sự kiện mới.
- **"Có hiệu lực" nghĩa là gì:** bản Windows đủ mới **và** bề mặt nhận được trong suốt. Nó **không** nói người dùng đang thấy hiệu ứng. Windows tự thay bằng màu đặc
  khi cửa sổ không hoạt động, khi tắt "Transparency effects", khi tiết kiệm pin, hoặc trên máy yếu ([tài liệu Mica](https://learn.microsoft.com/en-us/windows/apps/design/style/mica)).
  Các ca đó Windows lo, ứng dụng không phải làm gì.
- **Lúc GPU đang mất:** `window_material()` giữ giá trị cũ tới khi có bộ vẽ mới.
- **Không có lỗi mới:** không hỗ trợ không phải là lỗi của `platform::run`, như các tuỳ chọn cửa sổ khác. Engine ghi một dòng ra stderr nêu lý do.
- **Lúc đang chạy:** không đổi được loại vật liệu (Q5). Khả năng trong suốt phải chọn lúc tạo cửa sổ. Sau này có thể thêm lệnh đổi giữa Mica và Acrylic cho cửa sổ
  đã xin vật liệu: winit có `set_system_backdrop`, chưa thử.
- **SemVer 1.x:** toàn phần thêm. `WindowConfig` đã `#[non_exhaustive]`, enum mới cũng vậy; phương thức mới của `Context` không đụng gì cũ. Mặc định `None` giữ nguyên hành vi.
- **Mica Alt** (cho cửa sổ có tab) chưa thử nên chưa đưa vào. Thêm biến thể sau này không phá gì.

### QĐ-2 — Tạo cửa sổ

Trước khi tạo cửa sổ, engine hỏi bản Windows (QĐ-5):

- **Dưới 22621:** tạo cửa sổ như hôm nay, không gắn thuộc tính nào. Đây là chỗ chặn cửa sổ thủng.
- **Từ 22621:** `platform/material.rs` gắn `with_no_redirection_bitmap(true)` và `with_system_backdrop(..)` (`MainWindow` cho Mica, `TransientWindow` cho Acrylic).

Mốc 22621 theo [tài liệu Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute). Tài liệu winit ghi 22523; ta theo số của Microsoft.

### QĐ-3 — Alpha mode, backend và cách lùi

**Alpha mode:** cửa sổ có vật liệu chỉ nhận **`PreMultiplied`**. Không có thì coi là không hỗ trợ.

> **Sửa ADR 0015 QĐ-8.** ADR đó định sẵn cho cửa sổ trong suốt thứ tự `PreMultiplied` > `PostMultiplied` > `Inherit`. Bản thử cho thấy trên đường visual của DX12,
> `PostMultiplied` được báo là có nhưng tạo swapchain thất bại, còn `Inherit` và `Auto` ra nền đen. Với vật liệu trên Windows, hai bước lùi đó bị bỏ.
> Cửa sổ thường vẫn giữ thứ tự cũ (`Opaque` trước).

**Backend:** giữ thứ tự của wgpu, Vulkan trước (ADR 0014 mục 9.13.1). Chỉ đổi kiểu swapchain, và chỉ cho cửa sổ có vật liệu:

| Lần | Cấu hình | Phủ máy nào |
|---|---|---|
| 1 | Vulkan thường; DX12 đặt sẵn `DxgiFromVisual` | Vulkan có `PreMultiplied`; máy không có Vulkan (wgpu tự chọn DX12) |
| 2 | Thêm `VulkanSwapchainKind::DxgiFromVisual`. Chỉ chạy khi lần 1 đã chọn một card Vulkan | Driver Vulkan không có `PreMultiplied` |
| 3 | Như cửa sổ thường, `Opaque` | Còn lại: nền đặc, `window_material()` là `None` |

- **Lần 2 xin Vulkan, nhưng có thể ra DX12.** Engine không tự đòi DX12, vì ADR 0014 chưa đổi mặc định sang đó. Nhưng driver Vulkan không dùng được đường visual
  (thiếu LUID, semaphore...) thì wgpu có thể tự chọn DX12 ngay trong lần 2 (suy từ tài liệu wgpu, chưa gặp). **Nhận kết quả đó** và ghi tên card cùng backend ra
  stderr: wgpu vốn cũng tự chọn DX12 trên máy không có Vulkan. Không nhận card phần mềm nếu lần 1 đã có card thật: vật liệu không đáng để mất card.
- **Lỗi `configure` phải thấy ngay trong chuỗi thử.** wgpu có thể báo đủ mode rồi mới lỗi lúc `configure`, ví dụ card quá cũ; hoặc âm thầm về Vulkan thường khi thiếu
  DX12 (đọc mã). Vì vậy mỗi lần thử đọc lại danh sách mode của chính bề mặt đó, gọi `configure` trong error scope, và coi lỗi là hỏng lần thử, không cất vào `deferred`.
  Hỏng thì thả hẳn bề mặt, device và instance rồi mới sang lần sau: Windows không cho gắn hai đích cùng lớp vào một cửa sổ.
- **Cửa sổ cỡ 0 (đang thu nhỏ)** thì chưa `configure` được, nên lần thử được nhận tạm. Lần `configure` đầu tiên sau đó mà lỗi thì bề mặt bị coi là hỏng hẳn, và đường
  phục hồi có sẵn thay bộ vẽ: chuỗi thử chạy lại, lúc này với cỡ thật. Lúc mở thì cửa sổ đang ẩn ở cỡ thật, nên ca này gần như chỉ gặp khi phục hồi GPU.
- **Giá:** mỗi lần thử thêm tốn thời gian mở cửa sổ (ADR 0014 mục 1.5 ghi khoảng 0,2 giây cho adapter và device). Lần 1 loại được ngay sau khi có adapter, chưa tạo device.
- **`WGPU_BACKEND`** vẫn được tôn trọng ở mọi lần. Đặt `gl` thì đi thẳng tới lần 3 nếu không có `PreMultiplied`.
- **Lùi ở lần 3 thì giữ nguyên vật liệu của cửa sổ**, không đặt về `Auto`; `window_material()` là `None`. Cửa sổ vẫn mang thuộc tính "không có redirection bitmap", vì
  không gỡ được sau khi tạo. Nếu bỏ vật liệu thì những lúc không có bề mặt nào (GPU mất, đang đổi bộ vẽ) cửa sổ sẽ thủng. Đổi lại, thanh tiêu đề hệ thống có ánh Mica trong khi
  nội dung là nền đặc. Bản thử cho thấy DX12 đục vẫn hiện nội dung trên cửa sổ như vậy. Vulkan đục: test cửa sổ thật present được, nội dung **chưa ai nhìn**.
- **Mất GPU rồi phục hồi:** chạy lại đúng chuỗi trên, vì card hay backend có thể đổi. Kết quả mới có trước khi `GpuRestored` tới ứng dụng. Bề mặt mất mà device còn sống thì
  giữ đường cũ (`create_matching` đã kiểm lại alpha mode).

### QĐ-4 — Sửa màu bán trong suốt

**Vấn đề.** Engine trộn màu theo ánh sáng thật (tuyến tính), còn Windows trộn cửa sổ với nền phía sau trên giá trị đã mã hoá sRGB. Đó là hai quy ước khác nhau, không
phải một bên tính sai. Ghi thẳng khung của engine lên bề mặt thì RGB đã nhân alpha theo quy ước của engine, rồi bị Windows cộng theo quy ước của Windows: tổng có thể vượt mức
trắng nhất và bị cắt. Lượt sửa đổi phép nhân alpha sang quy ước của Windows. Vùng trong suốt hẳn và vùng đục hẳn không đổi; chỗ đổi là mép chữ, mép bo góc, bóng, và lớp phủ mờ.

Giá trị 0 tới 255, tính theo công thức sRGB, chưa đo trên màn hình:

| Lớp vẽ | Nền phía sau | Không sửa | Có sửa | Engine tự vẽ trên thẻ đục cùng màu |
|---|---|---|---|---|
| Trắng 50 % | 32 (Mica tối) | 204 | 144 | 189 |
| Trắng 50 % | 243 (Mica sáng) | 255, bị cắt | 249 | 249 |
| Đen 50 % | 32 | 16 | 16 | 20 |
| Đen 50 % | 243 | 122 | 122 | 179 |

Lượt sửa **không** làm màu trên vật liệu giống màu trên thẻ đục; nó bảo đảm không bị cắt và đúng quy ước trộn của Windows:

- **Nền sáng, chữ sáng:** đáng nhất, kết quả trùng với engine.
- **Nền tối, chữ sáng:** chữ mảnh và tối hơn so với trên thẻ đục (144 so với 189); không sửa thì sáng hơn (204). Người duyệt phải nhìn ca này (M3).
- **Chữ đen:** lượt sửa không đổi gì, vì đen nhân gì cũng là đen. Nhưng trên Mica sáng chữ đen vẫn đậm hơn rõ so với trên thẻ đục (122 so với 179). Không cách nào ở đây sửa được.

> **Sửa ADR 0015 QĐ-8.** ADR đó ghi `PreMultiplied` là "đúng sẵn". Với Windows thì không: phép nhân alpha phải làm trên giá trị đã mã hoá. Bản thử đo được trắng 50 % ghi thẳng ra 188 trên nền đen,
> còn quy ước của Windows là 127 hoặc 128.

**Khi nào sửa.** Bề mặt luôn được cấu hình ở định dạng 8 bit **không** sRGB. Từng khung chọn một trong hai đường:

| Khung | Đường vẽ |
|---|---|
| Màu xoá có alpha 1, và card cho bề mặt có view sRGB (`DownlevelFlags::SURFACE_VIEW_FORMATS`) | **Vẽ thẳng** lên view sRGB của bề mặt, như cửa sổ thường. Mọi phép trộn của engine giữ alpha 1 trên nền đục, nên không có gì để sửa. Đích trung gian được thả |
| Màu xoá có alpha dưới 1, hoặc card không cho view sRGB | Qua **lượt sửa màu** ở dưới |

Ứng dụng tắt nền trong suốt bằng cách tô nền đặc (Q5) vì vậy hết tốn thêm. Ứng dụng đổi qua lại từng khung thì phải tạo lại đích trung gian mỗi lần.

**Cách sửa.** Vẽ cả khung vào đích trung gian (sRGB 8 bit, như hôm nay), rồi một lượt cuối ghi lên bề mặt:

```text
a = 0:  ra (0, 0, 0, 0)
a > 0:  ra (ma_hoa_sRGB(min(rgb / a, 1)) × a, a)
```

- Mở rộng `PostMultipliedOutput` thành lượt cuối có hai kiểu (chia alpha, sửa màu), không viết bản thứ hai. Phần đích trung gian, ngân sách, error scope và thả khi đổi cỡ dùng chung.
- Bên trong engine không đổi gì: hợp đồng "tuyến tính, nhân sẵn alpha" giữ nguyên, mọi shader khác giữ nguyên.
- Bề mặt phải có định dạng 8 bit không sRGB tương ứng trong danh sách driver báo. Không có thì coi như không hỗ trợ ở lần thử đó.
- **Vẫn còn một khác biệt không sửa được:** mép chữ trên vật liệu do Windows trộn, mép chữ trên thẻ đục do engine trộn, nên độ đậm của cùng một chữ khác nhau rõ (bảng số ở trên).
- **HDR chưa kiểm.** Microsoft ghi rằng ở chế độ HDR, Windows ghép cửa sổ trong không gian tuyến tính. Công thức trên dựa vào phép trộn đã mã hoá, nên màu bán trong suốt có
  thể sai ở đó. Kiểm bằng M13 trước khi quyết có cần đường riêng không.

**Cái giá, chỉ ở khung qua lượt sửa màu:**

| | Thêm |
|---|---|
| Bộ nhớ GPU | **Một ảnh cỡ cửa sổ**, rộng × cao × 4 byte: khoảng 8 MB ở 1080p, 15 MB ở 1440p, 33 MB ở 4K. Tính vào `ResourceBudget` |
| Bộ nhớ GPU khi có `R` (ADR 0017) | **Hai ảnh cỡ cửa sổ**: `R` và đích trung gian, vì đường đi là `R` → chép sang đích trung gian → lượt sửa. Khoảng 17 MB ở 1080p, 66 MB ở 4K |
| Mỗi khung | Một lượt vẽ phủ cả cửa sổ. Tính ra khoảng 1 GB/s ở 1080p và 4 GB/s ở 4K dữ liệu đọc và ghi thêm, ở 60 khung mỗi giây. **Chưa đo thời gian**; phải đo trên card tích hợp (M12) |
| Khi đứng yên | Engine không vẽ gì. Hình nền desktop đổi thì Windows tự ghép lại |
| Ngân sách quá nhỏ | Khung bị từ chối và báo `ResourceExhausted`, như bề mặt `PostMultiplied` hôm nay |

**Làm sau, không chặn bản đầu:** khi `R` có nội dung thì lượt sửa đọc thẳng `R`, bỏ được một ảnh và một lần chép.

### QĐ-5 — Biết Windows có hỗ trợ, không thêm `unsafe`

| Phương án | Được | Mất | Kết luận |
|---|---|---|---|
| **A. Gói `windows`** (Microsoft), `AnalyticsInfo::VersionInfo()?.DeviceFamilyVersion()?` | Hàm an toàn, không `unsafe` trong engine; đã có trong `Cargo.lock` của engine, UI và SDK; trả lời **trước** khi tạo cửa sổ | Thành phụ thuộc trực tiếp: wgpu đổi bản `windows` thì phải đổi theo, không thì có hai bản. Biết "bản này có hỗ trợ", không biết "lời gọi này đã được nhận" | **Chọn** |
| A2. Gói `windows-version` (Microsoft) | Như A | Thêm một gói cho cùng câu trả lời | Không |
| B. Tự gọi Win32 qua `windows-sys`: đặt rồi đọc lại bằng `DwmGetWindowAttribute` | Không thêm gói; biết chắc Windows đã nhận | Cần `unsafe`, trong khi mã hôm nay `forbid` nó ở mọi nơi. Câu trả lời tới **sau** khi cửa sổ đã tạo | Không |
| C. Chạy lệnh `ver` rồi đọc chữ | Không gói, không `unsafe` | Mở một tiến trình mỗi lần khởi động; dễ gãy vì định dạng chữ; phần mềm bảo vệ có thể chặn | Không |
| D. Để ứng dụng tự khai | Engine không phải biết | Ứng dụng khai sai là cửa sổ thủng | Không |
| E. Tách ra gói riêng ngoài engine | Engine sạch | Vật liệu phải gắn lúc tạo cửa sổ và cần đổi cả bề mặt, đều nằm trong engine | Không |

**Vì sao A đủ:** thứ cần chặn là cửa sổ thủng trên Windows cũ, và câu hỏi đó phải trả lời trước khi tạo cửa sổ. Phần còn hở là Windows đủ mới mà vẫn từ chối; tài liệu
không nêu ca nào như vậy. Nếu gặp thật thì xét lại B bằng ADR riêng.

**Cách tính:** `DeviceFamilyVersion` là một số 64 bit viết dạng chuỗi; bản dựng là `(số >> 16) & 0xffff`. Tài liệu Microsoft không mô tả định dạng này; đã đối chiếu với bản thật
trên một máy (26300). Lỗi ở bất kỳ bước nào thì coi là không hỗ trợ.

**Điều kiện:**

- Chỉ khai cho `cfg(windows)`, chỉ bật feature `System_Profile`, chỉ gọi trong `platform/` (`tools/check_boundaries.py` đã nhận ra `windows::`). `Cargo.lock` không được có gói
  mới. Kiểu của gói không lộ ra API công khai.
- ADR 0024 loại gói này vì hàm Win32 của nó vẫn `unsafe`. Lý do đó không áp ở đây: đây là hàm WinRT, an toàn.
- Lần gọi đầu có thể bật COM kiểu đa luồng cho tiến trình, còn winit cần kiểu đơn luồng trên luồng cửa sổ. Phải kiểm cửa sổ vẫn mở được sau lời gọi, và kéo thả cùng bộ gõ
  vẫn chạy (M14).
- Chỉ hỏi khi ứng dụng xin vật liệu.

### QĐ-6 — Tương tác với phần còn lại

| Phần | Ảnh hưởng |
|---|---|
| **Vẽ lại vùng thay đổi** (`R`, ADR 0017) | Chạy được, không đổi thuật toán. `R` giữ alpha, và bước xoá vùng **ghi đè** chứ không trộn, nên nền trong suốt không bị cộng dồn. Ở khung có vùng trong suốt, kết quả vào đích trung gian, rồi lượt sửa màu vẫn phủ cả cửa sổ: phần tiết kiệm là vẽ cảnh, không phải lượt đó. Ở khung nền đặc, `R` lên bề mặt bằng một lượt blit. Cờ này còn là nội bộ, mặc định tắt |
| **Blur, bóng** | Đúng như trên nền trong suốt khác; lượt sửa màu chạy ở cuối |
| **Tấm kính của engine** (`Backdrop`, glass, ADR 0019; chưa có API công khai) | Chỉ làm mờ thứ **engine đã vẽ**. Nó không thấy được Mica hay cửa sổ khác. Trên vùng trong suốt, tấm kính chỉ còn lớp màu phủ, và vật liệu hiện qua lớp đó. Công thức ghép của ADR 0019 QĐ-3 đã tính nền có alpha. Màu lùi của tấm vẫn đặc |
| **MSAA** | Không đổi: gộp mẫu trước khi vào đích trung gian. Phải có test |
| **Offscreen, headless** | Ngoài phạm vi. Tuỳ chọn bị bỏ qua, `window_material()` là `None`, ảnh giữ alpha như hôm nay; luật màu nền ở QĐ-1 không áp |
| **Web, Android, iOS** | Ngoài phạm vi, bỏ qua tuỳ chọn. Luật màu nền ở QĐ-1 vẫn áp, nên trang không bị lộ qua canvas |
| **Linux** | Ngoài phạm vi, nền đặc. Không có API chung: làm mờ nền là phần riêng của từng desktop |
| **macOS** | Ngoài phạm vi, nền đặc. Hệ thống có vật liệu riêng (`NSVisualEffectView`), cần mã riêng và máy để thử |
| **Khay** (ADR 0024) | Không liên quan, và không phải chờ nó |
| **Gỡ lỗi** | RenderDoc không dùng được trên đường visual (tài liệu wgpu) |

**Sáng và tối.** Vật liệu có bản sáng và bản tối. winit đặt theo chế độ của hệ thống, nên ứng dụng luôn tối trên Windows sáng có thể gặp chữ trắng trên nền sáng. Bản đầu
ghi giới hạn này trong rustdoc (Q6). Làm lệnh đặt chế độ cho cửa sổ thì phải lưu ý: `set_theme` của winit 0.30.13 không lưu lựa chọn, nên lần đổi cài đặt
hệ thống kế tiếp sẽ ghi đè nó (đọc mã).

**`pavo-ui` và SDK** là việc riêng, sau ADR này. `pavo-ui` phải để nền gốc trong suốt và chọn màu chữ cho hợp; SDK thêm một hàm vào `Application`. Trước đó, chỉ ứng dụng dùng
thẳng engine có lợi.

---

## 3. Các phương án lớn đã bỏ

| Phương án | Vì sao không |
|---|---|
| Luôn dùng DX12 cho cửa sổ có vật liệu | Trái quyết định của ADR 0014; Vulkan thường đã chạy trên máy thử |
| Luôn dùng Vulkan visual, bỏ lần 1 | Kém công cụ gỡ lỗi, có thể tốn thêm bộ nhớ (tài liệu wgpu), và đòi hỏi card nhiều hơn |
| Đổi cả engine sang trộn trên giá trị đã mã hoá | Phá hợp đồng màu của ADR 0015 và mọi ảnh mẫu, cho một tính năng tuỳ chọn |
| Mở "cửa sổ trong suốt" nói chung thay vì vật liệu | Kéo theo bấm xuyên cửa sổ, bóng, và ba nền tảng. Cần thì có ADR riêng |
| Tự làm mờ thứ nằm sau cửa sổ | Engine không đọc được hình của cửa sổ khác |

---

## 4. Các bước thực hiện

Mỗi bước soát và gộp riêng được. API ra sau cùng, nên các bước đầu không đổi gì với ứng dụng.

| Bước | Việc | Xong khi |
|---|---|---|
| B1 | **Bản Windows:** khai gói `windows` đã có trong lock, hàm thuần "bản dựng này có hỗ trợ không" | Test hàm xanh; `Cargo.lock` không có gói mới; ranh giới xanh |
| B2 | **Lượt sửa màu:** kiểu thứ hai trong `gpu/unpremultiply.rs`, shader mới | Test điểm ảnh xanh trên lavapipe và WARP; test `PostMultiplied` cũ không đổi |
| B3 | **Bề mặt:** ý định "có vật liệu" đi từ `platform` xuống `gpu`, chọn alpha mode và định dạng, đường vẽ thẳng cho khung nền đặc, chuỗi ba lần thử, đường phục hồi | Test hàm thuần và test bằng nhà máy giả xanh; cửa sổ thật mở được ở cả ba lần thử |
| B4 | **API:** QĐ-1, luật màu nền, ví dụ `window_material`, `docs/CHECK-MATERIAL.md`, `docs/SDK.md`. Sửa hai điểm của ADR 0015. **Chưa** ghi vào ghi chú phát hành (Q7) | Cổng đầy đủ xanh, gồm biên dịch web |
| B5 | `pavo-ui` và SDK | Kế hoạch riêng |

### 4.1 Máy kiểm được

- **Chọn cấu hình:** mọi tổ hợp alpha mode và định dạng; cửa sổ có vật liệu không bao giờ nhận `PostMultiplied`, `Inherit`, `Auto`; cửa sổ thường chọn y như cũ.
- **Mốc bản dựng:** 22620 không, 22621 có, không đọc được thì không.
- **Chuỗi thử:** lần 1 thiếu mode, lần 1 trên DX12 (bỏ lần 2), lần 2 lỗi lúc `configure`, lần 2 âm thầm về Vulkan thường, lần 2 ra card phần mềm, cả hai hỏng. Đếm: không quá ba lần, cái cũ thả trước khi tạo cái mới.
- **Màu của lượt sửa màu:** so với công thức tính trên CPU; trắng 50 % ra 127 hoặc 128; alpha 0 ra 0; vùng đục trùng từng byte với đường thường; RGB không bao giờ vượt alpha.
- **Khung nền đặc:** vẽ thẳng, không giữ đích trung gian, và trùng từng byte với cửa sổ thường.
- **Vẽ một phần và vẽ cả khung** cho cùng kết quả trên nền trong suốt; cả với MSAA và viewport.
- **Luật màu nền:** không hiệu lực thì alpha thành 1 và RGB giữ nguyên; không xin vật liệu thì không đổi gì.
- **Ngân sách, đổi cỡ, khung lỗi:** byte của đích trung gian vào và ra sổ đúng.
- **Thuộc tính cửa sổ** có mặt với cả hai kiểu khung, và vắng mặt khi không xin hoặc Windows cũ.
- **Web, Android, iOS** vẫn biên dịch.

### 4.2 Phải kiểm tay

Không test nào ở trên thấy được vật liệu: nó do Windows ghép, ngoài tầm đọc của engine.

| # | Kiểm | Phải thấy |
|---|---|---|
| M1 | Mica và Acrylic, khung hệ thống và khung tự vẽ | Vật liệu ở vùng trống, nội dung đúng màu |
| M2 | Bấm sang cửa sổ khác rồi quay lại | Thành màu phẳng, rồi có lại |
| M3 | Chữ sáng, chữ tối, bóng, lớp phủ 50 % trên vật liệu, ở cả hai chế độ sáng và tối | Không viền sáng; chữ trắng trên Mica tối còn đủ đậm |
| M4 | **Làm đầu tiên.** Windows để chế độ tối; đổi sáng/tối lúc đang chạy | Vật liệu đổi theo, chữ đọc được. winit báo chế độ tối bằng một API không công bố, nên chưa chắc Mica theo; không theo thì tính năng hỏng với mọi người dùng chế độ tối |
| M5 | Tắt "Transparency effects"; tiết kiệm pin; tương phản cao | Nền đặc, không đen, không thủng |
| M6 | Kéo đổi cỡ nhanh, phóng to, thu nhỏ, chuyển màn hình khác tỷ lệ | Không viền trống, không nháy đen |
| M7 | Windows 10, và Windows 11 21H2 (22000) | Nền đặc, `None` |
| M8 | Card AMD, card Intel, máy hai card | Có vật liệu, hoặc nền đặc và `None`; ghi lại lần thử nào thành công |
| M9 | `WGPU_BACKEND=dx12`; ép lần 2; ép lần 3 | Hai ca đầu có vật liệu; ca cuối nền đặc, hiện đủ nội dung, không thủng |
| M10 | Mất GPU rồi phục hồi (khởi động lại driver), cả khi đang ở lần 3 | Vật liệu có lại, hoặc nền đặc; không lúc nào thủng |
| M11 | Remote Desktop | Không đen, không thủng |
| M12 | Đo thời gian khung, bộ nhớ, điện năng, có và không có vật liệu, ở 1080p và 4K, **trên card tích hợp** | Ghi số vào ADR này |
| M13 | Màn hình đang bật HDR: lặp lại M3 | Màu bán trong suốt không cháy, không quá tối |
| M14 | Kéo tệp vào cửa sổ, gõ bằng bộ gõ | Như cửa sổ không xin vật liệu |

Mã gộp được khi cổng máy xanh, vì tính năng tắt mặc định và ở mức Experimental. M1 tới M7, M9 và M14 bắt buộc trước khi phát hành; M7 làm được trên máy ảo. M8 (ít nhất
một card Intel hoặc AMD) bắt buộc trước khi quảng bá tính năng (Q7). Các bước bấm gì thấy gì: `docs/CHECK-MATERIAL.md`.

---

## 5. Hệ quả và rủi ro

| Rủi ro | Mức | Cách giảm |
|---|---|---|
| Card AMD, Intel xử lý khác: thiếu `PreMultiplied`, hoặc báo có mà hình sai | **Cao**, chưa có số liệu | Chuỗi ba lần thử; M8; ghi rõ card đã thử; chưa quảng bá |
| Cửa sổ thủng vì Windows từ chối vật liệu mà engine không biết | Thấp | Chặn theo bản dựng (QĐ-5); M7 |
| Bộ nhớ và điện năng tăng trên máy yếu | Trung bình | Chỉ khi bật; M12. Ứng dụng tự chọn |
| Chữ khó đọc trên Acrylic hoặc khi sáng/tối lệch nhau | Trung bình | Rustdoc: Mica cho nền cửa sổ chính, Acrylic cho cửa sổ ngắn hạn; Q6 |
| Đổi `gpu/surface.rs` làm hỏng cửa sổ thường | Thấp | Cửa sổ thường đi đúng đường cũ; test so lựa chọn cũ và mới |
| Nâng bản wgpu hay winit làm đổi hành vi | Thấp, lâu dài | M1 thành một bước kiểm mỗi lần nâng |

**Chưa biết:** thời gian thật của lượt sửa màu; card AMD và Intel nào thiếu `PreMultiplied`; màu ở chế độ HDR; Vulkan đục trên cửa sổ "không có redirection bitmap"; dựng lại bề mặt visual trên cùng cửa sổ khi phục hồi GPU; mọi mục ở 4.2
ngoài phần đã thử ở mục 1.
