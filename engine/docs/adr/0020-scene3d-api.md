# ADR 0020 — API cảnh 3D: `Primitive::Scene3d`, `create_mesh`, `destroy_mesh`

- **Trạng thái:** Chấp nhận, API Experimental (hướng thiết kế 2026-12-23; chữ ký API 2026-12-25; texture trên lưới 2027-01-01, mục 6)
- **Ngày:** 2026-12-23
- **Phạm vi:**
  - Vẽ lưới tam giác đặc, có depth, trong một ô chữ nhật của khung 2D; một đèn hướng và ánh sáng nền.
  - Lưới bền trên GPU do ứng dụng tạo và huỷ.
  - Một ảnh bề mặt cho mỗi vật (mục 6).
  - **Ngoài phạm vi:** đọc tệp mô hình (để ngoài engine), trong suốt, PBR, nhiều đèn, bóng đổ, hoạt hình xương, instancing, shader của ứng dụng, cho ứng dụng chạm `wgpu`.
- **Đã quyết:** 3D trước hết để xem mô hình; dùng `glam` trong engine và `gltf` ngoài engine; phần vẽ 3D nằm trong `pavo-engine`.
- **Liên quan:** ADR 0013 (texture: mẫu cho tay cầm, lỗi, trạng thái), ADR 0015 (sổ ngân sách, vòng đời, kế hoạch khung), ADR 0018 (web), ADR 0019 (phương án lùi, bộ đếm hiệu ứng).
- Lúc soạn chưa chạy pass 3D nào trên GPU: mọi điều về GPU ở mục 2 là thiết kế, không phải số đo.

---

## 1. Bối cảnh

- Engine chỉ vẽ 2D. Mọi pipeline đặt `depth_stencil: None`, render pass chỉ có đính kèm màu, và không có buffer nào sống qua khung do ứng dụng sở hữu.
- `Primitive::Viewport` chứa một `DisplayList` 2D. Nó không cho ứng dụng tự vẽ bằng GPU.
- Có thể vẽ một khối lồi bằng `PathPrimitive` và phép chiếu ở CPU, nhưng vật đan vào nhau thì sai vì không có depth.
- Phần thuần CPU của ADR này đã viết, đều `pub(crate)`: `graphics/scene3d.rs` (lưới, camera, tia chọn) và `graphics/scene3d_ref.rs` (bộ vẽ chuẩn). Cả hai chỉ biên dịch trong test.

## 2. Quyết định

### QĐ-1 — 3D là một primitive trong khung 2D

`Primitive::Scene3d` mang một cảnh và một ô chữ nhật (dp). Nó nằm trong thứ tự vẽ như mọi primitive: thứ vẽ trước ở dưới, thứ vẽ sau (chữ, nút) ở trên.

| Phương án | Kết luận |
|---|---|
| **(A) Biến thể mới của `Primitive`** | **Chọn.** Một device, một ngân sách, ghép thẳng với 2D. `Primitive` đã `#[non_exhaustive]` nên không phá mã đang dùng |
| (B) Bộ vẽ 3D riêng, trả ảnh | Loại: phải chép ảnh về CPU rồi nạp lại mỗi khung |
| (C) Cho ứng dụng dùng `wgpu::Device` | Loại: trói API của Pavo vào phiên bản `wgpu` (ADR 0014, phương án D) |

### QĐ-2 — Hệ toạ độ

- Thuận tay phải, **Y hướng lên**, camera nhìn theo −Z của nó. Giống glTF, nên mô hình `.glb` không phải đổi trục.
- Mặt trước của tam giác có thứ tự đỉnh **ngược chiều kim đồng hồ**. Ma trận soi gương đổi chiều đỉnh và đổi dấu ma trận phụ hợp cùng lúc, nên không cần bù riêng. Shader phải dùng ma trận phụ hợp, không dùng nghịch đảo chuyển vị (khác dấu khi định thức âm).
- Mặt được lật theo chiều đỉnh. Mô hình có chiều đỉnh sai mà pháp tuyến đúng thì không thủng, nhưng mặt ngoài bị tối; bộ đọc tệp phải sửa chiều đỉnh.
- **Vẽ cả hai mặt**, không bỏ mặt quay lưng. Mặt sau dùng pháp tuyến lật về phía camera. Lý do: mô hình lấy từ ngoài hay hở hoặc sai chiều; bỏ mặt sẽ làm chúng thủng. Bỏ mặt quay lưng để tăng tốc là phần cộng thêm về sau.
- Ma trận là `[[f32; 4]; 4]` theo **cột**, giống glTF và WGSL.

### QĐ-3 — Depth

- Định dạng `Depth32Float`, depth **đảo**: mặt gần cho 1, mặt xa cho 0, xoá về 0, so `Greater`.
- Lý do: `f32` dày ở gần 0, còn phép chia phối cảnh dồn depth thường về gần 1; đảo lại thì hai độ lệch bù nhau. Cảnh có tỷ lệ far/near lớn ít bị nhấp nháy giữa hai mặt gần nhau.
- Hai mặt trùng nhau tuyệt đối: vật đứng trước trong danh sách thắng. Ngoài ca này, đổi thứ tự vật không đổi ảnh.
- `near` và `far` do ứng dụng đưa. Phần ngoài khoảng đó bị cắt, không có nắp đậy.

### QĐ-4 — Lưới: `MeshData` và `MeshHandle`

- `MeshData::new(positions, normals, indices)` kiểm **trước** khi có tay cầm: không rỗng; số pháp tuyến bằng số đỉnh; số chỉ số chia hết cho 3; chỉ số trong phạm vi; toạ độ hữu hạn, trị tuyệt đối tới 1e9; pháp tuyến hữu hạn và khác 0. Sai thì trả lỗi, không panic. Pháp tuyến được chuẩn hoá.
- Trần: 2²² đỉnh và 2²² tam giác mỗi lưới, tức 96 MiB đỉnh và 48 MiB chỉ số. Cả hai dưới `max_buffer_size` 256 MiB của `Limits::default()` (wgpu 31.0.1). Đề xuất, chưa đo.
- 24 byte mỗi đỉnh (vị trí, pháp tuyến), chỉ số `u32`.
- Mô hình không có pháp tuyến: bộ đọc tệp tính, không phải engine.
- `create_mesh` có mặt ở `Context` và `OffscreenRenderer`, theo đúng hợp đồng của `create_texture` (ADR 0013 QĐ-5): lỗi CPU trả `Err` ngay; lỗi GPU tới sau qua trạng thái. Lưới chờ xác nhận vẫn vẽ được.
- Lưới **bất biến**. Đổi hình thì tạo lưới mới; đổi vị trí thì đổi ma trận của vật.
- `destroy_mesh`: tay cầm chết ngay, byte trả khi GPU xong việc (ADR 0015 QĐ-5). Huỷ lần hai, tay cầm giả hay của bộ vẽ khác trả `Error::InvalidHandle`.
- Mất device: lưới chết, engine không giữ bản CPU, ứng dụng tạo lại (như texture).

### QĐ-5 — Ánh sáng và màu

- Mỗi vật một màu đặc (`Color`, sRGB, alpha bị ép về 1). Không trong suốt ở V1.
- `màu = màu vật × min(1, nền + đèn × max(0, n · l))`, tính trong màu tuyến tính, pháp tuyến nội suy theo phối cảnh rồi chuẩn hoá.
- Màu tính một lần mỗi pixel cho mỗi tam giác. Shader phải dùng nội suy `centroid`, để không ngoại suy ra ngoài tam giác ở mép.
- Pháp tuyến đổi bằng ma trận phụ hợp của phần 3×3, nên đúng cả khi ma trận kéo giãn không đều.
- Màu nền của ô là `Color`, được phép trong suốt để thấy nội dung 2D phía dưới.

### QĐ-6 — Bộ nhớ, MSAA và phương án lùi

- Ô 3D vẽ vào target tạm rồi ghép vào cha. Theo cấu hình `Msaa` của bộ vẽ: 4 mẫu tốn 36 byte mỗi pixel (màu 16, depth 16, ảnh kết quả 4), 1 mẫu tốn 8. Số tính: 31,6 MiB ở 1280×720 và 71,2 MiB ở 1920×1080 với 4 mẫu.
- Byte target tính vào `ResourceBudget`, nhóm Khung. Byte lưới tính vào trần cứng như texture của ứng dụng (loại mới `AppMesh`).
- Thiếu chỗ thì hạ về 1 mẫu, đếm `effects_degraded`. Vẫn thiếu thì bỏ ô 3D, đếm `scenes_skipped`; phần 2D vẫn vẽ, khung vẫn `Ok`.

### QĐ-7 — Lỗi và bộ đếm

| Tình huống | Kết quả |
|---|---|
| Dữ liệu lưới sai | `Error::InvalidScene(String)` (biến thể mới) từ `MeshData::new`; chuỗi nói rõ lỗi ở lưới |
| Tham số camera không cho phép chiếu (mắt trùng đích, `up` song song hướng nhìn, góc mở ngoài khoảng, `near`/`far` sai, số không hữu hạn) | `Error::InvalidScene(String)` từ `Camera3d::new`; chuỗi nói rõ lỗi ở camera |
| Vượt ngân sách khi tạo lưới | `Error::Budget` |
| Device đã mất | `Error::DeviceLost` |
| Vật có tay cầm chết hoặc ma trận không hữu hạn | Bỏ vật đó, đếm `Diagnostics::mesh_draws_skipped`; khung `Ok` |
| Cả ô bị bỏ vì thiếu bộ nhớ | `Diagnostics::scenes_skipped`; khung `Ok` |

Hàng cuối của ma trận vật phải là (0, 0, 0, 1). Khác thì bỏ vật đó và đếm như ma trận không hữu hạn.

### QĐ-8 — Lồng, damage và khung không có 3D

- Ô 3D được phép nằm trong clip, segment, viewport và lớp. Nó dùng cây target của lớp, không phải một đường riêng.
- Với damage (ADR 0017), ô 3D là khối nguyên: cảnh đổi thì cả ô hỏng, cũ ∪ mới. Cảnh không đổi thì không vẽ lại.
- Khung không có `Scene3d` không tạo pipeline, target hay pass nào cho 3D. Kế hoạch khung và ảnh golden 2D phải giữ nguyên từng byte. Cấu trúc này là điều kiện **bắt buộc**. Trần thời gian CPU cho khung đó (chậm thêm không quá 1 % trung vị, đo bản phát hành) là số đo kèm theo: nhiễu A/A' trên 1 % thì ghi "chưa đủ dữ liệu", không ghi đạt. **Chưa đo.**

### QĐ-9 — Kiểm chứng

- Bộ vẽ chuẩn ở CPU (`scene3d_ref`) là ảnh mà pass GPU phải khớp. Nó được kiểm bằng giá trị tính tay và bằng tia chọn vật, một đường tính không dùng raster.
- Dung sai GPU phải ghi **trước** khi chạy bước 7, theo cách của `path_ref`: mẫu sát cạnh tam giác được đánh dấu không chắc, còn lại lệch tối đa 1/255. Mẫu sát đường giao của hai mặt cũng không chắc, vì depth của GPU là `f32`.
- Ở 4 mẫu, pixel có mẫu khác nhau được lệch 2/255 (một lần làm tròn khi lưu mẫu,
  một lần khi resolve), và khoảng màu lấy trên các mẫu bị phủ ở mọi pixel, vì phần cứng tự chọn điểm `centroid`. Ở 1 mẫu giữ 1/255. Luật đầy đủ: `//!`
  của `scene3d_ref.rs`.
- Chạy trên lavapipe và WARP trong CI. Cửa sổ thật do người xem.
- Engine nhân ma trận vật với ma trận camera bằng `f64` ở CPU rồi mới đổi sang `f32` cho từng vật, để vật đặt xa gốc không bị rung. `scene3d_ref` đổi theo ở bước 7.

### QĐ-10 — Web và phụ thuộc

- Mọi API ở đây thuộc nhóm đồng bộ của ADR 0018 QĐ-13, trừ kết quả GPU của `create_mesh`.
- `glam` 0.34.4 (MIT OR Apache-2.0) đạt `deny.toml`, không kéo gói nào khác với `default-features = false`. Kiểu của `glam` không xuất hiện ở API công khai.
- **Ghi chú 2027-01-01:** mã sản phẩm không còn dùng `glam`. Các phép cần dùng nằm ở `graphics/math3d.rs`, trùng từng bit với `glam`; `glam` ở lại làm `dev-dependency` để so trong test và cho ví dụ.

## 3. API — chữ ký chốt 2026-12-25 (Experimental)

```rust
// graphics/scene3d.rs
pub struct MeshData { /* riêng tư; clone rẻ */ }
impl MeshData {
    pub fn new(positions: Vec<[f32; 3]>, normals: Vec<[f32; 3]>, indices: Vec<u32>) -> Result<Self, Error>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MeshHandle { /* riêng tư, như TextureHandle */ }

/// `fov_y` là góc mở dọc, radian.
pub struct Camera3d { /* riêng tư */ }
impl Camera3d {
    pub fn new(eye: [f32; 3], target: [f32; 3], up: [f32; 3], fov_y: f32, near: f32, far: f32) -> Result<Self, Error>;
}

#[non_exhaustive]
pub struct Light3d { pub to_light: [f32; 3], pub diffuse: f32, pub ambient: f32 }

#[non_exhaustive]
pub struct Object3d { pub mesh: MeshHandle, pub transform: [[f32; 4]; 4], pub color: Color }

#[non_exhaustive]
pub struct Scene3dPrimitive {
    pub rect: Rect,               // dp
    pub background: Color,
    pub camera: Camera3d,
    pub light: Light3d,
    pub objects: Arc<[Object3d]>,
}

// display_list.rs: enum Primitive { …, Scene3d(Scene3dPrimitive) }

// runtime/context.rs (Context) và offscreen.rs (OffscreenRenderer)
pub fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshHandle, Error>;
pub fn destroy_mesh(&mut self, mesh: MeshHandle) -> Result<(), Error>;
/// Tên và kiểu trạng thái chốt ở bước 6.
pub fn mesh_status(&self, mesh: MeshHandle) -> Result<MeshStatus, Error>;
```

Các struct `#[non_exhaustive]` có `new` và `with_*` như phần còn lại của engine.

## 4. Hệ quả

- Cộng thêm, không phá biên dịch: một biến thể `Primitive`, một biến thể `Error`, hai trường `Diagnostics`, một module.
- Mọi `match` đầy đủ trên `Primitive` trong crate phải thêm nhánh.
- `gpu/draw.rs`, `gpu/plan.rs` và `gpu/targets/` phải sửa ở các bước sau.
- Thêm `glam` vào cây phụ thuộc của mọi ứng dụng, kể cả ứng dụng không dùng 3D: chỉ từ khi pass 3D vào. Trước đó `glam` là `dev-dependency`. Từ 2027-01-01 nó lại chỉ là `dev-dependency` (ghi chú ở QĐ-10).

## 5. Câu hỏi đã quyết (2026-12-23)

| # | Câu hỏi | Quyết |
|---|---|---|
| Q1 | Hình dạng API ở mục 3 | Đồng ý hướng (chữ ký chốt 2026-12-25). Giữ `MeshData`, `MeshHandle`, `Camera3d`, `Light3d`, `Object3d`, `Scene3dPrimitive`, `create_mesh`, `destroy_mesh`, `mesh_status`. Không có `create_mesh_blocking` ở V1. Một lỗi mới `Error::InvalidScene(String)`. Chữ ký cuối được chốt trước khi mở công khai ở bước 8 |
| Q2 | Vẽ cả hai mặt ở V1 (QĐ-2) | Có; tuỳ chọn bỏ mặt quay lưng chỉ thêm khi có số đo |
| Q3 | Depth đảo (QĐ-3) | Có. Không thấy từ API; đổi được tới khi có golden 3D |
| Q4 | Trần 2²² đỉnh và 2²² tam giác mỗi lưới | Có. Không đưa thành hằng công khai. Khi tạo buffer vẫn phải kiểm `max_buffer_size` thật của device và ngân sách |
| Q5 | Công khai camera xoay quanh vật và tia chọn vật? | Không. Ứng dụng mẫu ở bước 9 tự viết; nếu nó chứng tỏ cần thì mở riêng `Camera3d::ray`. Nếu bước 9 không dùng `OrbitCamera` trong engine thì chuyển nó ra ứng dụng mẫu |
| Q6 | Sự kiện trạng thái của lưới hay chỉ hàm đọc? | Chỉ hàm đọc `mesh_status`, không thêm sự kiện ở V1. Lưới chờ xác nhận vẫn vẽ được, lưới hỏng đã có bộ đếm; thêm sự kiện về sau không phá mã |
| Q7 | Trần chậm 1 % cho khung không có 3D (QĐ-8) | Có, nhưng đổi cách chặn: chặn bằng cấu trúc, 1 % là số đo kèm theo (QĐ-8) |

## 6. Bổ sung 2027-01-01 — texture trên lưới

Lúc đầu texture trên lưới nằm ngoài phạm vi; nay mở, trong ba giới hạn: ảnh do ứng dụng đưa vào ở dạng đã giải mã (`DecodedImage`, PNG qua `decode_png` sẵn có), không thêm phụ thuộc, engine không đọc tệp mô hình.

### QĐ-11 — UV nằm trong `MeshData`, ở buffer riêng

- `MeshData::with_uvs(uvs)`: một cặp `[f32; 2]` mỗi đỉnh. (0, 0) là góc **trên-trái** của ảnh, `v` đi xuống, như glTF. Giá trị ngoài `[0, 1]` hợp lệ (QĐ-13).
- Số cặp khác số đỉnh, số không hữu hạn, hoặc trị tuyệt đối trên 1e9 thì trả `Error::InvalidScene`, chuỗi nói rõ lỗi ở UV.
- `f32` có 24 bit: UV quanh 1000 trên ảnh cạnh 4096 chỉ còn chính xác tới khoảng 1/4 texel. Ứng dụng nên giữ UV gần 0.
- Trên GPU, UV ở buffer đỉnh riêng, 8 byte mỗi đỉnh. Lưới không có UV giữ đúng 24 byte mỗi đỉnh, cùng buffer và cùng layout như trước. Ở trần 2²² đỉnh, UV thêm 32 MiB.

| Phương án | Kết luận |
|---|---|
| **(A) Buffer riêng** | **Chọn.** Lưới cũ không đổi gì; pipeline cũ không phải sửa |
| (B) Xen vào đỉnh (32 byte) | Loại: mọi lưới phải trả thêm byte, hoặc phải có hai layout đỉnh cho cùng một pipeline |
| (C) Hàm tạo thứ hai nhận cả bốn mảng | Loại: `with_uvs` cộng thêm được mà không lặp phép kiểm |

### QĐ-12 — Vật trỏ tới ảnh bằng `TextureHandle`

- `Object3d::texture: Option<ObjectTexture>`, mặc định `None`. `ObjectTexture` gồm `TextureHandle` (ADR 0013), cách lấy mẫu và cách lặp mép. Không có loại texture hay kho thứ hai: tạo, cập nhật, huỷ, trạng thái đều qua API texture sẵn có.
- Ảnh nằm ở vật, không ở lưới: nhiều vật dùng chung lưới mà khác ảnh; đổi ảnh không phải tạo lại lưới.
- Vật bị **bỏ và đếm** ở `Diagnostics::mesh_draws_skipped`, khung vẫn `Ok`, khi ảnh không vẽ được: tay cầm đã huỷ, của bộ vẽ khác, của GPU đã mất, hoặc `Failed`. Ảnh `Pending` vẽ được (ADR 0013 QĐ-5). Cùng luật với lưới chết (QĐ-7).
- Lưới **không có UV** mà vật đặt ảnh: cũng bỏ và đếm. Chỗ này không trả lỗi được vì `Object3d` là dữ liệu thuần, không thấy `MeshData`.
- Không tự lùi về màu đặc: hình sai mà không ai đếm thì khó thấy hơn vật thiếu. Ứng dụng muốn lùi thì đặt `texture` về `None`.
- Mất GPU: lưới và texture đều chết, ứng dụng tạo lại cả hai khi nhận `GpuRestored`.
- Nội dung ảnh đổi (`update_texture`, huỷ, `Failed`) mà danh sách không đổi: mọi ô có vật dùng ảnh đó hỏng, như khi lưới đổi trạng thái (QĐ-8).

### QĐ-13 — Lấy mẫu, lặp mép

- Lọc: `ImageSampling` sẵn có, mặc định `Linear`. Kiểu này chuyển định nghĩa xuống `graphics::texture`, vì `graphics` không được phụ thuộc `display_list`; đường dẫn `display_list::ImageSampling` vẫn dùng được.
- Mép: `TextureWrap { Repeat (mặc định), Clamp }`, `#[non_exhaustive]`, áp cho cả hai trục. `Repeat` là mặc định của glTF. Lặp soi gương và khác nhau theo trục: cộng thêm về sau.

### QĐ-14 — Màu và alpha

- `màu bề mặt = màu vật × (ảnh + (1 − alpha))`, tính trong màu tuyến tính, rồi nhân ánh sáng như QĐ-5. `ảnh` là màu **đã nhân alpha**, dạng mà kho texture lưu (ADR 0013 QĐ-3).
- Ảnh đục: đúng bằng `màu vật × ảnh`. Màu vật trắng thì thấy nguyên ảnh.
- Ảnh có alpha: vật **vẫn đục**. Chỗ trong suốt hiện màu vật, như hình dán lên bề mặt. Không chia ngược cho alpha: màu ở alpha 0 đã mất khi tải lên, và phép chia khuếch đại sai số 8 bit ở alpha thấp.
- glTF `alphaMode: OPAQUE` bảo bỏ qua alpha. Ứng dụng muốn đúng thế thì đặt alpha về 255 trước khi tạo texture (ví dụ `model_viewer` làm vậy).
- sRGB: ảnh lưu ở `Rgba8UnormSrgb`, phần cứng đổi sang tuyến tính trước khi lọc. Không đổi không gian màu thêm lần nào.

### QĐ-15 — Nhìn xa: lọc trong shader, chưa có mipmap

Ảnh bề mặt của mô hình thường có cạnh 2048 tới 4096, còn mô hình chiếm vài trăm pixel, nên mỗi pixel phủ nhiều texel. Lấy một mẫu song tuyến thì ảnh nhiễu và lấp lánh khi xoay: **phải** lọc thu nhỏ.

| | (A) Không làm gì | (B) Mipmap | **(C) Lấy nhiều mẫu trong shader** |
|---|---|---|---|
| Nhìn xa | Nhiễu từ 2 texel mỗi pixel | Đúng ở mọi cỡ; mờ khi nhìn xiên nếu không thêm lọc dị hướng | Chi tiết từ 2 texel trở lên: đủ tới 8 texel mỗi pixel mỗi chiều. Nhỏ hơn, hay xa hơn: còn nhiễu |
| Byte GPU | 0 | Thêm 1/3 (ảnh 4096²: 64 → 85,3 MiB) | 0 |
| Lúc tạo | 0 | Thu nhỏ cả ảnh: CPU đọc lại mọi texel, hoặc thêm pipeline và một submit | 0 |
| `update_texture` một vùng | Không đổi | Phải dựng lại các mức; kho không giữ bản CPU nên phải làm trên GPU | Không đổi |
| Lúc vẽ, mỗi pixel | 1 mẫu | 1 mẫu, lọc thêm giữa hai mức | 1 mẫu khi phóng to; tối đa 16 mẫu khi thu nhỏ |
| API | 0 | Cờ lúc tạo texture, vì ảnh 2D không cần | 0 |

- **Chọn (C).** Shader lấy bước UV giữa hai pixel kề nhau (`dpdx`, `dpdy`), và mỗi chiều dùng `ceil(số texel / 2)` mẫu, kẹp trong 1..4, rải đều trên vùng pixel phủ. Hai chiều tính riêng nên mặt nhìn xiên không bị mờ oan.
- Từ 2 texel trở xuống thì là đúng một mẫu ở tâm.
- Các mẫu cách nhau tới 2 texel, nên hoạ tiết xen kẽ từng texel một (bàn cờ một texel) chỉ bớt tương phản chứ không thành xám đều. Muốn hết hẳn thì phải cách nhau 1 texel, tức gấp bốn số mẫu. Ảnh bề mặt thường không có hoạ tiết như vậy.
- Chi phí GPU của 16 mẫu **chưa đo** trên card thật. Mipmap vẫn cộng thêm được về sau mà không phá API.

### QĐ-16 — Pipeline và gộp lệnh vẽ

- Vật có ảnh dùng pipeline riêng; vật không có ảnh giữ nguyên pipeline, bản ghi và buffer như trước, nên ảnh không đổi. Pipeline có ảnh và sampler chỉ được tạo ở khung đầu tiên có vật mang ảnh.
- Vật liền nhau gộp thành một lệnh khi cùng lưới **và** cùng `ObjectTexture` (tay cầm, lọc, mép). Không đổi thứ tự vật để gộp (QĐ-3).
- Hai mặt trùng nhau tuyệt đối, một mặt có ảnh và một mặt không: depth đi qua hai pipeline. Cả hai dùng cùng phép tính, nhưng WGSL chỉ hứa kết quả giống từng bit khi có `@invariant`. Không thêm thuộc tính đó, vì nó có thể đổi ảnh của vật không có ảnh. Vật đứng trước thắng trong ca này **không** được hứa.

### QĐ-17 — Ngân sách và web

- Byte UV tính vào byte lưới (`AppMesh`); byte ảnh đã tính ở kho texture. Target của ô không đổi (QĐ-6). Không có cấp phát GPU mới nào theo khung.
- Lưới có UV vượt ngân sách: `Error::Budget` từ `create_mesh`, như trước.
- Web: chỉ dùng thứ có trong WebGPU gốc (`Rgba8UnormSrgb` lọc được, đạo hàm trong fragment). Mới biên dịch, chưa chạy trên trình duyệt.

### QĐ-18 — Kiểm chứng

- `scene3d_ref` vẽ được vật có ảnh (lọc, lặp, alpha) ở nơi mỗi pixel phủ tới 2 texel; so với GPU theo luật của QĐ-9. Hai đầu của khoảng màu lấy riêng từng kênh, vì màu không còn là một màu nhân một hệ số.
- Phần thu nhỏ (QĐ-15) kiểm bằng tính chất: bàn cờ đen trắng có ô 2 texel, nhìn ở 6,8 texel mỗi pixel, phải ra xám gần đều. Chỗ đặt và số mẫu của từng chiều thì so từng pixel trên tường nhìn thẳng, nơi bước uv là hằng số. Mặt nhìn xiên không so từng pixel, vì WGSL cho phép đạo hàm khác nhau giữa các phần cứng.

### API thêm

```rust
impl MeshData {
    pub fn with_uvs(self, uvs: Vec<[f32; 2]>) -> Result<Self, Error>;
}

#[non_exhaustive]
pub enum TextureWrap { Repeat, Clamp }

#[non_exhaustive]
pub struct ObjectTexture { pub texture: TextureHandle, pub sampling: ImageSampling, pub wrap: TextureWrap }
impl ObjectTexture {
    pub const fn new(texture: TextureHandle) -> Self;
    pub const fn with_sampling(self, sampling: ImageSampling) -> Self;
    pub const fn with_wrap(self, wrap: TextureWrap) -> Self;
}

// Object3d: thêm trường `pub texture: Option<ObjectTexture>`
impl Object3d {
    pub fn with_texture(self, texture: ObjectTexture) -> Self;
}
```

Cộng thêm, không phá biên dịch: `Object3d` là `#[non_exhaustive]`, nên ngoài crate không ai dựng hay khớp nó theo đủ trường.

## Chưa kiểm chứng

- Vật có ảnh (mục 6): card thật, trình duyệt, và thời gian vẽ khi lấy 16 mẫu mỗi pixel đều chưa chạy.
- Pass 3D đã khớp `scene3d_ref` trên lavapipe; WARP cũng khớp (CI, 12 lượt, 0 pixel sai); RTX 5060 chưa biết.
- Thời gian khung 2D trước và sau (QĐ-8): chưa đo. Thời gian tạo lưới ở trần và thời gian vẽ mới đo trên một card (RTX 5060, Vulkan, 2026-12-26).
- Cửa sổ thật có ô 3D, và khung có cả ô 3D lẫn nhóm tứ giác (ADR 0023) trên card thật: chưa chạy.
