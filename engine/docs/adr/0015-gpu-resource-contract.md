# ADR 0015 — Hợp đồng tài nguyên GPU (G3) và hạ tầng đích vẽ dùng chung

- **Trạng thái:** Chấp nhận — 2026-12-14
- **Ngày:** 2026-12-13
- **Phạm vi:**
  - **G3 — Resource Registry Contract** mà ADR 0014 mục 5 mới duyệt nguyên tắc ("chưa freeze"): sở hữu, handle có thế hệ, phân loại tài nguyên, **một** sổ ngân sách, vòng đời và giải phóng chờ, lỗi. ADR này đề nghị **freeze** phần nguyên tắc đó.
  - **Một hạ tầng render-to-texture dùng chung** cho mọi thứ cần vẽ vào texture rồi đọc lại trên GPU: viewport (đã có), render target bền vững `R` (ADR 0017 QĐ-9, E-D3), cache lớp của bộ ghép lớp (ADR 0017 E-C1..E-C6), FX1 Render to Texture, FX2 Layer Compositing, FX3 Group Opacity và các pass hiệu ứng (shadow, blur, backdrop, glass, refraction). **Không** có hệ thứ hai.
  - Hợp đồng màu và alpha bên trong engine (premultiplied tuyến tính).
  - Chữ ký trong ADR này phần lớn là **nội bộ** (`pub(crate)`). Phần công khai chỉ gồm trường mới của `ResourceStats`/`Diagnostics`. Không thêm biến thể `CacheKind` (xem QĐ-4). API hiệu ứng công khai là ADR sau (ADR 0019).
  - Một số điểm cần đổi ADR 0017 (đã chấp nhận). Các điểm đó ghi ở mục 9.2.
  - **Không** có chữ ký nào được freeze.
- **Liên quan:** ADR 0013 (Texture API công khai, cùng gói), ADR 0014 (Chấp nhận có điều kiện; mục 4.4 định danh, 4.6 ngân sách, 5 G3, 9.4 giải phóng, 9.5 sổ device, 9.7 capabilities; M-3, M-4, M-9 chưa quyết), ADR 0017 (**Chấp nhận** 2026-12-13; QĐ-8 damage, QĐ-9/9.1/9.2 `R`, QĐ-12/12.1–12.4 `MemoryLedger`, mục 7.6 E-C*, bảng quyết định 9.1). Trạng thái và thứ tự phụ thuộc: mục 1.6.
- **Đường dẫn và số dòng:** đường dẫn không ghi gốc nằm trong `crates/pavo-engine/src/`; số dòng là lúc soạn và có thể đã trôi. Từ khi có kế hoạch khung không còn `gpu/viewport.rs`: pool ở `gpu/targets.rs` và `gpu/targets/book.rs`. Hành vi wgpu đọc từ `wgpu-types` 31.0.1, chưa chạy.
- Khẳng định hành vi dựa trên đọc mã. Điều chưa kiểm chứng ghi ở mục "Chưa kiểm chứng".

---

## 1. Bối cảnh — hiện trạng (đã đọc mã)

### 1.1 Lịch pass

- Mỗi lớp: một encoder, **một** render pass, **một** submit (`gpu/draw.rs:99-158`). Pass luôn `LoadOp::Clear` (`gpu/draw.rs:111`), không có `resolve_target` (`:108`).
- Lượt vẽ: lệnh liên tiếp cùng loại và cùng scissor gộp thành một lượt (`gpu/batch.rs:54-66`). Đổi clip chặt lượt. Clip chỉ là scissor chữ nhật (`gpu/draw.rs:121-122`, `gpu/clip.rs:34-45`).
- Viewport được vẽ **đệ quy trong lúc dựng** lớp cha, vào texture riêng, và **submit trước** lớp cha (`gpu/draw.rs:58-60`, `:240-253`). Đúng cho viewport độc lập. **Sai** cho mọi hiệu ứng cần nội dung đã vẽ phía sau (backdrop): lúc vẽ viewport, nền của lớp cha chưa có.
- Viewport lồng bị bỏ: lớp con dựng với `allow_viewports = false` và nhánh chỉ `continue` (`gpu/draw.rs:209-211`, `:252`), **không** tăng `viewports_skipped`.
- MSAA: không có. Mọi texture `sample_count: 1` (`gpu/viewport.rs:67`, `offscreen.rs:299`), mọi pipeline `MultisampleState::default()` (`gpu/pipeline.rs:48`, `:127`).
- Đo GPU: một query set 2 timestamp; mỗi lớp ghi đầu/cuối pass rồi chờ GPU đồng bộ (`gpu/timer.rs:51-57`, `:68-94`, dòng `:78`). Chỉ offscreen có timer (ADR 0017 1.3).

### 1.2 Ba cơ chế đích/tài nguyên đang có hoặc đang được đề xuất riêng rẽ

| Cơ chế | Trạng thái | Khoá/định danh | Kế toán | Nguồn |
|---|---|---|---|---|
| `ViewportPool` | Có | Theo **kích thước** (`gpu/viewport.rs:49-57`), không theo danh tính | 4 B/px cố định (`:119-125`); kiểm trước khi tạo (`gpu/draw.rs:220-239`); thả cuối khung (`:154-161`) và khi thiếu chỗ (`:145-151`) | mã |
| `ImageTable<T>` | Có, `dead_code` | Generational `(context, index, generation)` | `max_bytes` riêng, bộ đếm thứ hai (`graphics/image.rs:346-389`) | mã |
| Render target `R` | Đã duyệt (ADR 0017), chưa cài (E-D3) | Một texture cỡ cửa sổ | `try_reserve` loại `GpuLayer` **và** trần cứng; cộng vào `gpu_bytes_held` | ADR 0017 QĐ-9, QĐ-12.3 |
| Pool lớp gắn danh tính, cây lớp | Hướng đã duyệt, sau Beta, mỗi gói việc cần ADR con | Theo danh tính lớp | `MemoryLedger` loại `GpuLayer` | ADR 0017 7.6 E-C1..E-C6 |
| `MemoryLedger` | Đã duyệt (ADR 0017 QĐ-12); đã có mã (R0-MEM; `memory/mod.rs`) | Đăng ký theo `(name, instance)` | Hạn mức mềm theo loại và profile | ADR 0017 QĐ-12; `memory/mod.rs` |
| Pool viewport dưới sổ | R0-MEM (`gpu/viewport.rs`, cache `pavo.viewport_pool`) | Theo kích thước | Texture trong khung: trần cứng; giữ qua khung: `try_reserve` `GpuLayer` cuối khung, bị từ chối thì không giữ; cắt theo hạn mức sau mỗi sự kiện và cuối khung | `gpu/viewport.rs` (`pavo.viewport_pool`) |
| `DeviceLedger::try_reserve` | Đề xuất, chờ M-4 | Theo `RendererId` | Trần device, chỗ tạm RAII | ADR 0014 9.5 |

Nếu mỗi dòng được cài riêng, engine sẽ có ít nhất ba pool texture (viewport, lớp, hiệu ứng), hai bảng handle và bốn bộ đếm byte có thể đếm trùng hoặc bỏ sót. ADR này hợp nhất chúng.

### 1.3 Màu và alpha

- CPU đổi sRGB → tuyến tính (`gpu/instance.rs:8-20`); giá trị xoá giữ RGB không nhân alpha (`gpu/instance.rs:64-71`).
- Shader hình và chữ trả alpha thẳng (`gpu/rect.wgsl:55`, `gpu/text.wgsl:39`); glyph màu bỏ nhân rồi trả alpha thẳng (`gpu/text_color.wgsl:1`, `:38-48`). Mọi pipeline dùng `ALPHA_BLENDING` (`gpu/pipeline.rs:42`, `:121`).
- `ALPHA_BLENDING`: RGB = `Cs·As + Cd·(1−As)`, A = `As + Ad·(1−As)`. `PREMULTIPLIED_ALPHA_BLENDING`: cả hai `Cs + Cd·(1−As)` ([wgpu-types 31.0.1] `src/render.rs:195-208`).
- Blit viewport trả `textureSample(..) * tint` (`gpu/blit.wgsl:37-38`) qua `ALPHA_BLENDING`. Texture viewport nền trong suốt chứa `(C·a, a)` sau khi vẽ một hình alpha `a`; blit cho đóng góp `C·a·a`. **Nhân alpha hai lần** với nội dung bán trong suốt trên nền viewport trong suốt. Suy từ mã, chưa có test pixel.
- Đầu ra offscreen công khai hứa "8 bit sRGB, alpha thẳng" (`offscreen.rs:98`).
- Gradient tham chiếu CPU và golden CPU dùng Linear RGB premultiplied (`graphics/gradient.rs:3-6`, `graphics/golden_cpu.rs:12-15`).

### 1.4 Ngân sách

- `Accounting` một bộ vẽ: `budget`, `reserved_gpu/cpu` (đích offscreen), `pending_instance`, `surface_bytes`, `diagnostics` (`resource/mod.rs:210-223`). `headroom`, `viewport_fits`, `gpu_over_budget` là phép tính thuần (`resource/mod.rs:229-267`).
- `gpu_bytes_held` = atlas + atlas màu + viewport + ước tính surface (`gpu/context.rs:57-64`).
- `ResourceStats` và `Diagnostics` đã `#[non_exhaustive]` (`resource/mod.rs:107`, `:137`).

### 1.5 Định dạng được bảo đảm

- `Rgba8UnormSrgb`: attachment, lấy mẫu, chép, MSAA 4x + resolve; **không** storage ([wgpu-types 31.0.1] `src/texture/format.rs:930-941`, `:989`).
- `Rgba16Float`: như trên **và** storage ([wgpu-types 31.0.1] `src/texture/format.rs:1004`).
- `Limits::default()`: cạnh texture 8192, 16 texture lấy mẫu mỗi stage, 32 byte attachment mỗi mẫu ([wgpu-types 31.0.1] `src/limits.rs:456`, `:464`, `:486`). Engine tạo device với giới hạn mặc định (ADR 0013 1.1).

### 1.6 Phụ thuộc giữa các ADR, trạng thái và thứ tự triển khai

Trạng thái lúc soạn (2026-12-13), trừ khi ghi khác.

| Nguồn | Trạng thái | Điều ADR này dùng |
|---|---|---|
| ADR 0014 | Chấp nhận có điều kiện (2026-12-12). G2 chưa bắt đầu | G3 mục 5 (chưa freeze). 9.4 H1–H5 và `pending_release` thuộc **M-3**; `DeviceLedger` và bất biến B-1/B-2 (9.5) thuộc **M-4**; bảo trì tự hẹn lại 9.5 (b)–(e) thuộc **M-9**. Cả ba chưa quyết (ADR 0014 6.2) và thuộc gói **G2.5** (ADR 0014 9.11.2). M-8 (`set_budget` hoãn) cũng thuộc G2.5 |
| ADR 0017 | Chấp nhận (2026-12-13; bảng 9.1) | QĐ-8, QĐ-9/9.1/9.2, QĐ-10, QĐ-12/12.1–12.4, 7.6. Các câu trả lời ở 9.1 mà ADR này dựa vào: Q2 (damage rỗng vẫn present: đường C), Q7 (chưa thêm dependency), Q8 (cho GPU Layer về 0 khi cửa sổ ẩn lâu), Q9 (damage rendering opt-in ở Alpha), Q11 (profile `Balanced`), Q12 (benchmark RTX 5060 chạy tuần tự). Chỗ nào ADR này dựa vào cách diễn giải ở 9.1 (không phải câu trả lời trực tiếp) thì ghi rõ |
| R0-MEM | Đã cài | Cài `MemoryLedger` theo ADR 0017. Pool viewport đăng ký cache `pavo.viewport_pool` loại `GpuLayer`; texture tạo trong khung là bộ nhớ làm việc của khung (trần cứng); giữ qua khung phải `try_reserve` cuối khung, bị từ chối thì bỏ; cắt theo hạn mức sau mỗi sự kiện của app và cuối khung; tiền tố tên `pavo.` dành cho cache của engine. Có test (`memory/tests.rs`) và số đo (`docs/research/r0-mem.md`). QĐ-3, QĐ-4 của ADR này khớp cách làm đó, không đòi R0-MEM sửa |
| R0-PROFILE | Đã cài (`profile.rs` có `FrameStats`) | `FrameStats`, timestamp không chặn (ADR 0017 QĐ-14, QĐ-15). QĐ-12 của ADR này thêm bộ đếm vào đó |

**Thứ tự triển khai:**
1. **R0-MEM** **đã cài**. `ResourceLedger` của ADR này dựa trên `MemoryLedger` đã có, không thay nó.
2. **R0-PROFILE** **đã cài**. Làn mã `gpu/draw.rs` của ADR 0017 7.7 bắt đầu từ đây.
3. **Sổ tài nguyên** (ADR 0013: `ResourceTable`, nhân alpha CPU) và phần thuần CPU của `ResourceLedger` (tầng 1 và tầng 3, cùng `pending_release` thuần CPU với xác nhận của chủ và bảo trì theo tiến độ báo vào sổ; chưa có tầng 2) chạy song song được với các bước khác sau khi ADR 0013/0015 được duyệt. Không đụng `gpu/draw.rs`. `pending_release` ở trong sổ tài nguyên vì nó là điều kiện đúng đắn của bất biến "`used` không nhỏ hơn byte của đối tượng GPU chủ còn giữ" (QĐ-5), còn M-3 nói về cận thời điểm VRAM thật được trả.
4. **G2.5** (ADR 0014) khi M-3, M-4, M-9 có kết luận (chưa quyết): H1–H5 và cận thời điểm trả VRAM thật (M-3), `DeviceLedger` và tầng 2 (M-4), bảo trì tự hẹn lại 9.5 (b)–(e) (M-9). Bác M-3 thì dùng phương án lùi của QĐ-5 (trả byte ngay khi thả đối tượng wgpu, thay vòng đời chờ của sổ tài nguyên); bác M-4 thì bỏ tầng 2 của QĐ-4.
5. **G3**: phần còn lại của QĐ-1..QĐ-6 (nối `pending_release` của sổ vào submit và callback hoàn tất thật của `Gpu`, kho texture/T3 của ADR 0013) sau G2.5. G3 nhận thêm phần đưa target của `TargetPool` (gồm `R`) vào `ResourceLedger`, do kế hoạch khung để lại (bước 6).
6. **Kế hoạch khung** (`TargetPool` + `FramePlan`, QĐ-7) trong làn `gpu/draw.rs`, **trước** E-D3 để `R` sinh ra đã là `SceneTarget` của pool (QĐ-9). Nếu E-D3 làm trước khi có kế hoạch khung thì E-D3 phải quay lại ADR này trước (QĐ-7 "Ràng buộc với các gói việc"). E-D3a được xếp trước khi có kế hoạch khung theo ngoại lệ ngày 2026-12-15 (QĐ-7, "Ngoại lệ tạm thời E-D3a"). Thực tế kế hoạch khung đã chạy trước G2.5 và G3: byte của target vẫn đếm qua `Accounting` và `CacheLink` như R0-MEM, chưa qua `ResourceLedger` (bước 5).
7. E-D3, rồi hợp đồng alpha, ảnh, các gói việc hiệu ứng.

---

## 2. Nguyên tắc

1. **Một kho** tài nguyên GPU mỗi bộ vẽ, **một sổ** byte, **một bộ lập kế hoạch pass**, **một hợp đồng alpha**.
2. Mọi thứ vẽ vào texture (viewport, `R`, lớp cache, hiệu ứng, render texture của ứng dụng) là **target** của cùng pool, khác nhau ở **vòng đời** và **chủ sở hữu**, không khác ở đường vẽ.
3. Mọi byte GPU của bộ vẽ chịu trần cứng `ResourceBudget`. Tài nguyên **phục vụ khung hiện tại** (target tạm, attachment MSAA, buffer đọc về, texture viewport trong khung) chỉ chịu trần cứng. Tài nguyên **giữ lại qua các khung** mà engine có thể bỏ rồi dựng lại (`R`, cache lớp, cache hiệu ứng, mục rảnh của pool) chịu thêm hạn mức `GpuLayer` của `MemoryLedger` theo ADR 0017 QĐ-12, và bị thu hồi trước. Texture của ứng dụng giữ qua khung nhưng không phải cache, nên chỉ chịu trần cứng (QĐ-3). Lưới path thường trú trên GPU là cache giữ qua khung nhưng là buffer, không phải target: chịu trần cứng và một trần nội bộ riêng, không chịu hạn mức `GpuLayer` (QĐ-3).
4. Không có hiệu ứng nào làm khung lỗi. Thiếu tài nguyên thì hạ chất lượng, rồi bỏ hiệu ứng có phương án lùi, và đếm.
5. Thứ có thể kiểm bằng CPU (kế hoạch pass, khoảng sống, sổ, bảng handle) phải test được không cần GPU.

---

## 3. Quyết định

### QĐ-1 — Sở hữu

- Mọi tài nguyên GPU thuộc **một bộ vẽ** (G3-1). Thả bộ vẽ = huỷ mọi tài nguyên của nó (G3-2).
- Kho nội bộ `GpuResources` nằm trong `Gpu` (`gpu/context.rs:20-27`), cạnh `TextRenderer`, và **thay** `ViewportPool`:
  - `textures: ResourceTable<AppTexture>` — tài nguyên có handle công khai (ADR 0013);
  - `targets: TargetPool` — mọi target nội bộ (QĐ-7);
  - `ledger: ResourceLedger` — sổ duy nhất (QĐ-4).
- Khi G2 tách `SharedGpu` (ADR 0014 4.1), `GpuResources` là phần **riêng của bộ vẽ**; mục lưu `DeviceId` (ADR 0014 4.4) để không cản chia sẻ cấp device về sau. Chia sẻ đó vẫn có thể phá API (ADR 0014 5.2) và cần ADR riêng.
- Không `Drop` tự huỷ trên handle công khai. Target nội bộ do engine tự quản.

### QĐ-2 — Handle có thế hệ: `ResourceTable<T>`

- Tổng quát hoá `ImageTable<T>` (`graphics/image.rs:346-461`) thành `ResourceTable<T>` trong module dữ liệu thuần (đề xuất `resource/table.rs` hoặc giữ trong `resource.rs`; `runtime` và `gpu` cùng import được).
- Giữ nguyên các quy tắc đã có test: handle `(context, index, generation)`; `context` = `RendererId` (G3-1); ô có generation chạm `u32::MAX` bị loại, không quay vòng (`:453-456`); index giả, handle bộ vẽ khác, handle đã huỷ ⇒ `InvalidHandle`, không panic.
- **Bỏ** `max_bytes` khỏi bảng. Bảng chỉ cấp/tra/thu hồi ô; byte đi qua sổ (QĐ-4). Hết bộ đếm thứ hai (ADR 0014 4.6).
- Mục lưu thêm `DeviceId` và **trạng thái vòng đời** (QĐ-5).
- Handle công khai chỉ cho tài nguyên của ứng dụng: `TextureHandle` (ADR 0013), về sau `BufferHandle` (G5). Câu "`TextureHandle`, `ImageHandle` dùng chung bảng" của ADR 0014 5.2 sửa thành: `ImageHandle` giữ chữ ký, không được API mới dùng (ADR 0013 QĐ-1).
- Target nội bộ **không** có handle công khai: target tạm định danh bằng `TargetId` (chỉ số trong khung), target bền bằng `TargetOwner` (QĐ-7).

### QĐ-3 — Phân loại tài nguyên

Hai nhóm vòng đời quyết định ngân sách:
- **Khung** (phục vụ khung hiện tại): tạo hoặc lấy từ pool trong khung, hết dùng khi khung kết thúc. Chỉ chịu trần cứng `ResourceBudget` (tầng 1, và tầng 2 nếu M-4). Đây đúng là "bộ nhớ làm việc của khung, do trần cứng quyết" của ADR 0017 QĐ-12.3 bước 3, và cách R0-MEM xử lý texture viewport trong khung.
- **Giữ lại** (sống sang khung sau): `R`, cache lớp, cache hiệu ứng, mục rảnh của pool. Phải qua trần cứng **và** `MemoryLedger::try_reserve` loại `GpuLayer` **trước** khi trở thành "giữ lại" (trước khi tạo với `R` và cache lớp; cuối khung với mục rảnh của pool, như R0-MEM). Bị từ chối thì đi đường không cache của ADR 0017 QĐ-12.3 bước 3.

| Loại | Ví dụ | Vòng đời | Nhóm | Thiếu chỗ thì |
|---|---|---|---|---|
| `AppTexture` | Ảnh ứng dụng tải lên; về sau render texture | Tường minh (`destroy_*`) | Giữ lại, nhưng **không** phải cache: chỉ trần cứng, không vào `MemoryLedger` | `Error::Budget` lúc tạo |
| `SceneTarget` | `R` (ADR 0017 QĐ-9); texture cảnh cho backdrop (QĐ-9) | Bền, một mỗi bộ vẽ cửa sổ | Giữ lại (`GpuLayer`) | Đường D của ADR 0017, tắt backdrop (phương án lùi), đếm `direct_no_budget_frames` và `effects_skipped` |
| `LayerCache` | Lớp giữ lại của E-C1; kết quả hiệu ứng cache (FX15) | Bền, theo `LayerKey`, LRU | Giữ lại (`GpuLayer`) | Không cache: vẽ lại mỗi khung |
| `ViewportTarget` | Nội dung viewport | Trong khung; mục rảnh giữ qua khung (như R0-MEM); bền theo danh tính ở E-C2 | Khung khi đang vẽ; Giữ lại khi được giữ qua khung | Trong khung: bỏ viewport, đếm `viewports_skipped` (như nay). Giữ qua khung bị từ chối: không giữ |
| `EffectTransient` | Ping-pong blur, bản chép backdrop, lớp nhóm opacity | Trong khung; mục rảnh có thể giữ qua khung | Khung, **hạ được**; mục rảnh: Giữ lại | Hạ độ phân giải, rồi bỏ hiệu ứng có phương án lùi, đếm |
| `MsaaAttachment` | Attachment nhiều mẫu khi bật MSAA | Trong khung, mỗi target vẽ hình | Khung | Khung đó vẽ 1 mẫu (không khử răng cưa bằng MSAA) và đếm `effects_degraded`; khung không bị bỏ. Câu này là của phần 2D; ô 3D hạ riêng từng ô (QĐ-10, ngoại lệ pass 3D) |
| `Readback` | Buffer đọc về offscreen | Trong `render` | Khung | `Error::Budget` (như nay, `offscreen.rs:272-285`) |
| `Atlas` | Atlas glyph R8, atlas màu | Cố định | Trần cứng; `MemoryLedger` loại `Atlas` chỉ ghi nhận (ADR 0017 QĐ-12) | Như nay |
| Buffer vẽ của khung (không có `ResourceKind`; đếm bằng `Demand::instance`) | Buffer instance; buffer đỉnh, chỉ số và bản ghi của path (chưa có mã) | Trong khung | Khung | Bỏ primitive và đếm `Diagnostics`; offscreen `Error::Budget` (như nay) |
| Cache lưới path (bộ nhớ CPU, không có `ResourceKind`, chưa có mã) | Lưới tam giác đã tessellate | Qua khung, LRU | Không thuộc hai nhóm trên: không vào `GpuLayer`, ở V1 không tính vào `max_cpu_bytes`. Hạn mức nội bộ của cache; `MemoryLedger` loại `CacheKind::Other` chỉ ghi nhận. Hàng riêng `CacheKind::PathMesh` là hướng sau | Thu hồi LRU, tessellate lại khi cần |
| Lưới path thường trú trên GPU (có mã, xem ghi chú dưới bảng) | Buffer đỉnh và chỉ số của lưới path được giữ lại; khác cache CPU ở hàng trên | Qua khung, LRU | Không thuộc hai nhóm trên: không nhập vào cache lưới CPU, không vào `GpuLayer`. Trần cứng tính `held + reserved + pending_release` đúng một lần; trần nội bộ ban đầu 8 MiB; `MemoryLedger` loại `CacheKind::Other` chỉ để báo | Thả mục rảnh của kho trước `R` và trước khi bỏ primitive (QĐ-4); không đủ chỗ để giữ lưới thì vẽ bằng đường streamed (hàng "Buffer vẽ của khung"); không đợi GPU trên đường cửa sổ |

**Ghi chú triển khai của "Lưới path thường trú trên GPU"** (`gpu/path_buffers.rs`), chỗ mã khác bảng và các gạch cùng tên ở QĐ-4, QĐ-5:
- Trần nội bộ là 128 MiB, không phải 8 MiB: cảnh cần nó nhất (100 path lớn) giữ 83 MiB lưới, nên 8 MiB không giúp gì. Kho chỉ nhận phần ngân sách mà khung và mọi thứ đang giữ không cần, tính lại mỗi khung, nên trần lớn không lấy chỗ của thứ khác.
- Chỉ giữ lưới trên 4 KiB, từ khung thứ hai liền nhau thấy nó ở cùng chỗ; thả sau 8 khung có vẽ mà không dùng (khung chỉ chép `R` không tính). Kho vượt phần được nhận thì thả cả kho, không theo LRU.
- Áp lực `Low` cũng thả hết: ngoài khung không có mục nào ghim.
- Byte của buffer đã thả rời sổ ngay, không qua phần chờ trả, như buffer vẽ của khung trước.

- Nhóm là thuộc tính của loại và trạng thái (đang dùng trong khung hay đang được giữ), cố định trong mã, không do người gọi chọn.
- Mục rảnh của pool thuộc nhóm Giữ lại bất kể loại target: một texture blur được giữ để dùng lại ở khung sau chiếm VRAM y như một texture viewport được giữ.

### QĐ-4 — Một sổ: `ResourceLedger`

**Vấn đề:** ba ý tưởng ngân sách đang sống song song: trần cứng mỗi bộ vẽ (`ResourceBudget`, có trong mã), trần device (ADR 0014 9.5, chờ M-4), hạn mức mềm theo loại cache (ADR 0017 QĐ-12).

| | **(A) Một sổ, ba tầng kiểm, một đường cấp** | (B) Ba sổ độc lập, mỗi chủ tự kiểm | (C) Chỉ `ResourceBudget`, bỏ hạn mức mềm |
|---|---|---|---|
| Đếm trùng/sót | Không: mỗi byte vào `ResourceLedger` đúng một lần; `MemoryLedger` là lớp hạn mức độc lập, chỉ thấy nhóm Giữ lại | Có nguy cơ (mỗi chủ tự cộng `R` vào một bộ đếm riêng) | Không |
| Giảm khi ẩn cửa sổ | Có | Có | Không |
| Thứ tự lỗi rõ | Có | Không | Có |

**Khuyến nghị (A).**
- `ResourceLedger` (dữ liệu thuần, test được không cần GPU) giữ byte theo **loại** (QĐ-3) và theo **ba trạng thái**:
  - `held`: đã xác nhận (tài nguyên đã tạo xong, error scope sạch);
  - `reserved`: đã cấp chỗ nhưng **chưa** xác nhận (đang tạo, hoặc chờ kết quả error scope);
  - `pending_release`: đã vô hiệu, chờ GPU xong (QĐ-5).
- **Định nghĩa duy nhất:** `used = held + reserved + pending_release`. Cách gọi này khác chữ của ADR 0014 9.5, nơi `reserved` đã gồm cả `held`; hai cách cho cùng một `used`.
- Một đường cấp duy nhất:
  ```
  try_reserve(kind, bytes) -> Result<ResourceGrant, Refusal>
  ```
  (không đặt là `Reservation` để không trùng kiểu công khai `Reservation` của `MemoryLedger`, ADR 0017 mục 4.) Thứ tự kiểm:
  1. **Trần cứng bộ vẽ:** `used + bytes ≤ ResourceBudget.max_gpu_bytes` (`used` đã gồm atlas, ước tính surface, phần giữ ngoài như hiện nay). Bộ đệm CPU tạm (vd. nhân alpha của ADR 0013 QĐ-3) kiểm `max_cpu_bytes` theo cùng công thức với sổ CPU.
  2. **Trần device** (chỉ khi M-4 được duyệt): `DeviceLedger::try_reserve` của ADR 0014 9.5, điều kiện `used_device + bytes ≤ cap`. Bác M-4 thì bỏ tầng này.
  3. **Hạn mức mềm** (chỉ nhóm Giữ lại, QĐ-3): `MemoryLedger::try_reserve(&handle, bytes)` trên cache của engine tương ứng (dưới đây), đúng ADR 0017 QĐ-12.3. `Denied` ⇒ engine, là chủ cache, đuổi LRU **của chính cache đó** rồi hỏi lại **một** lần (QĐ-12.3 bước 2); vẫn `Denied` ⇒ đường không cache (QĐ-12.3 bước 3).
- **Cấp là tất cả hoặc không có gì — chỉ cho phần ĐẶT TRƯỚC CỦA CHÍNH yêu cầu đó.** Một lần `try_reserve` thành công khi và chỉ khi mọi tầng áp dụng đều đồng ý. Tầng sau từ chối ⇒ mọi phần đặt trước **của yêu cầu này** ở các tầng trước được hoàn trả **trong cùng lời gọi**, trước khi trả `Refusal`. **Việc đuổi (eviction) đã làm hợp lệ trong lúc đi thang từ chối (QĐ-4, thang bên dưới; đuổi LRU của tầng 3) KHÔNG được hoàn tác**: tài nguyên đã bị đuổi đã thật sự không còn được giữ (byte vào `pending_release`, hạn mức `GpuLayer` đã `release`); khôi phục chúng là bất khả thi và vô nghĩa: tầng 1 trừ `reserved`, tầng 2 hoàn chỗ tạm của `DeviceLedger`, tầng 3 gọi `MemoryLedger::release` (kiểu `Reservation` của `MemoryLedger` là enum `Granted`/`Denied`, không RAII, nên hoàn trả là `release` tường minh).
- `ResourceGrant` là RAII và giữ phần của cả ba tầng. Nó là token "đối tượng GPU **chưa** tồn tại"; ngay khi đối tượng tồn tại (lời gọi tạo trả về nó), engine đổi token sang `HeldGrant` (`object_created()`), và từ đó không còn đường hoàn trả:
  - `HeldGrant::commit()` khi có kết quả GPU của lần tạo, **với mọi kết quả** (thành công, OOM, validation, mất device): tầng 1 chuyển `reserved → held`; tầng 2 xác nhận chỗ của `DeviceLedger`; tầng 3 không đổi (`MemoryLedger` tính byte vào `held` từ lúc `Granted`). Kết quả lỗi chỉ đổi trạng thái công khai (ADR 0013 QĐ-5): chủ vẫn giữ đối tượng tới khi huỷ, và mất device không chứng minh GPU chưa cấp bộ nhớ. Byte rời sổ qua vòng đời QĐ-5. Chủ bỏ đối tượng trước khi có kết quả thì `HeldGrant::begin_release` (cùng vòng đời).
  - `ResourceGrant` bị bỏ **trước khi đối tượng tồn tại** (lỗi trước hoặc trong lời gọi tạo, panic khi unwind): hoàn trả **cả ba tầng** như trên (mẫu ADR 0014 9.5 "xác nhận hoặc hoàn trả").
- **Bất biến** (kiểm trong test, T-ledger):
  - (L1) Ngay sau mỗi lần cấp thành công: `used ≤ max_gpu_bytes` (và B-1 của ADR 0014 9.5 cho tầng 2). `used` vượt trần chỉ có thể do trần **giảm** (`set_budget` hoãn, M-8), không bao giờ do cấp.
  - (L2) **Hoàn trả theo từng grant; không so sánh cứng cả snapshot.** Mỗi `ResourceGrant g` ghi phần của mình ở từng tầng (`g.tier1`, `g.tier2`, `g.tier3`). Các lời gọi của sổ tuần tự (`&mut self`), nên trong một lời gọi **không** grant nào khác đổi.
    - **(L2a, yêu cầu thất bại)** Yêu cầu `g` thất bại ở bất kỳ tầng nào **không tạo ra grant mở và không để lại reservation nào**: mọi phần `g` đã đặt tạm ở từng tầng trong lời gọi được hoàn trả trước khi trả `Refusal`, nên **tổng reservation của sổ không tăng** qua lời gọi thất bại (không có "trừ" nào đối với grant chưa từng tồn tại).
    - **(L2b, huỷ grant đang mở)** Việc **thả một grant đã mở mà chưa `commit`** (chỉ có ở `ResourceGrant`, khi đối tượng GPU chưa tồn tại) là một thao tác khác: chỉ lúc đó phần của grant ấy mới bị trừ: `reserved −= g.tier1`, phần chờ `DeviceLedger −= g.tier2`, `held` của cache trong `MemoryLedger −= g.tier3` (qua `release`); các grant mở khác **không đổi** ở cả hai thao tác (lời gọi của sổ tuần tự).
    - **(L2c, đẳng thức sổ, kiểm sau mọi thao tác)** `reserved = Σ grant mở tier1`; `held = Σ byte tài nguyên đang sống`; `pending_release = Σ byte tài nguyên đã rời trạng thái sống mà chưa trả (chờ chủ xác nhận đã thả đối tượng GPU, hoặc chờ GPU xong; QĐ-5)`; `used = held + reserved + pending_release`; phần chờ `DeviceLedger = Σ grant mở tier2`; `held` của mỗi cache trong `MemoryLedger = Σ byte tài nguyên Giữ lại còn sống của cache đó + Σ grant mở tier3 của cache đó` (`MemoryLedger` tính byte ngay khi `Granted`, trước `commit`, nên reservation tầng 3 của grant đang mở nằm trong `held` của cache; `commit` chỉ chuyển nó từ "grant mở" sang "tài nguyên sống", tổng không đổi).
    - **(L2d, biến động hợp lệ trong một lời gọi, được liệt kê rõ)** (1) **đuổi** `E` (QĐ-4, chỉ mục không bị pin, QĐ-14): `held −= bytes(E)`, `pending_release += bytes(E)`, `MemoryLedger::release` tương ứng; **không hoàn tác**; (2) **bảo trì** bước 4 của thang (`complete_up_to`): `pending_release` giảm, `used` giảm, **chỉ** cho khoản mà chủ đã xác nhận thả đối tượng GPU và GPU đã xong (QĐ-5); **không hoàn tác**; (3) `set_budget` hoãn áp dụng (M-8). Không biến động nào ngoài ba loại này. Byte của mục vừa bị đuổi trong lời gọi **không** được trả trong chính lời gọi đó (chủ chưa thả đối tượng), nên yêu cầu đã phải đuổi để có chỗ bị từ chối; chủ thả đối tượng, xác nhận, rồi thử lại; lời thử lại trước khi xác nhận không đuổi thêm.
    - **(L2e, không tăng)** Lời gọi thất bại **không làm `used` tăng**: `used_sau ≤ used_trước` (bằng, hoặc nhỏ hơn đúng bằng biến động (1)(2)). Mỗi mục của `E` đếm đúng một lần vào `evictions`. Một lần thất bại **vẫn có thể** làm cache nhỏ đi hoặc `pending_release` giảm: đó là hành vi định nghĩa, không phải rò rỉ.
  - (L3) Khi không còn `ResourceGrant` nào mở (vd. cuối khung): `reserved = 0`, và `held` theo loại bằng tổng byte của tài nguyên đang sống (đối chiếu từng byte, như B-2 của ADR 0014 9.5).
- **Thang từ chối** khi tầng 1 hoặc 2 thiếu chỗ (mỗi bước rồi thử lại một lần):
  1. thả mục rảnh của pool (như `release_idle` hiện nay, `gpu/viewport.rs:145-151`), kèm `MemoryLedger::release`;
  2. thu hồi `LayerCache` theo LRU, **chỉ mục không bị pin** (QĐ-14);
  3. thả `R` **nếu khung hiện hành không dùng nó** (QĐ-14; về Vắng, ADR 0017 QĐ-9.1 hàng "trần cứng không còn chỗ": `R` bị thả **trước** khi engine bỏ bất kỳ primitive nào; ngoại lệ cho target của lớp cũng ở đó). **Khung có pass đọc cảnh (`scene_reads`)**: `R` được cấp **trước khi dựng** khung (kể cả khung đổi cỡ, ADR 0017 QĐ-9.2) và được giữ; thiếu chỗ thì hạ bậc backdrop (bước 5) trước, không thả `R`. Không vượt trần cứng; không cấp được `R` ⇒ backdrop gốc `R` dùng phương án lùi (QĐ-9). `R` chỉ được giữ **khi còn backdrop đọc nó**, tức backdrop có gốc là `R` chưa lùi (backdrop lồng không đọc `R`, ADR 0019 QĐ-5).
     - **Khi không còn backdrop nào đọc `R`** (mọi backdrop gốc `R` đã lùi, hoặc khung chỉ có backdrop lồng) mà vẫn thiếu chỗ cho primitive: huỷ kế hoạch và **dựng lại một lần** không có `R` (đường D), rồi mới tới bước 6; không bỏ primitive vì `R`. Lượt này là lượt dựng lại duy nhất của khung (QĐ-14): đã dùng rồi, hoặc dựng lại vẫn thiếu, thì sang bước 6.
     - **Chống dao động:** sau lần lùi đó, khung sau **chỉ** thử cấp `R` lại khi `budget_generation` đổi hoặc tới hạn `T_RETRY` (QĐ-15); thay đổi do chính việc thả `R` của lần lùi không tính. Ngoài hai lúc đó khung đi đường D, kể cả khi có damage.
  4. chạy một lần bảo trì giải phóng chờ (QĐ-5);
  5. với `EffectTransient`/`MsaaAttachment`: hạ chất lượng (QĐ-10). Với `MsaaAttachment`, bước này nói về phần 2D; mỗi ô `Scene3d` đi thang riêng: số mẫu ô xin, rồi 1 mẫu, ở mỗi số mẫu thử giữ mọi thứ, thả ô rảnh của pool, thả cả `R` khi khung không dùng nó (bước 3); vẫn thiếu thì bỏ ô (ADR 0020 QĐ-6);
  6. từ chối: tài nguyên nhóm Khung ⇒ bỏ phần đó, đếm `Diagnostics` (cửa sổ) hoặc `Error::Budget` (offscreen, như nay); `AppTexture` ⇒ `Error::Budget`.
  - **Lưới path thường trú:** khi trần cứng thiếu chỗ, mục rảnh của kho mà GPU đã xong được thả sau mục rảnh của pool (bước 1) và trước `R` (bước 3), trước khi bỏ primitive. Mục GPU chưa xong thì không thả để lấy chỗ và không đợi GPU trên đường cửa sổ. Thu hồi đã làm không hoàn tác, như gạch "Cấp là tất cả hoặc không có gì" ở trên.
- **Byte** của một target = `w × h × bytes_per_pixel × sample_count`. Target MSAA và target resolve tính riêng. Kế toán dùng **tổng vật lý đang giữ** (mục rảnh trong pool, mục khác khoá không dùng chéo được, mục chờ trả đều tính), không dùng đỉnh lý thuyết (bản nháp G6a 3.3).
- **Quan hệ với `MemoryLedger` (ADR 0017 QĐ-12):**
  - `ResourceLedger` và `MemoryLedger` là **hai lớp độc lập**, đúng ADR 0017 QĐ-12 "một cấp phát GPU của engine phải qua cả hai". Trong mỗi lớp, mỗi byte được tính đúng một lần.
  - Chỉ nhóm **Giữ lại** vào `MemoryLedger`, loại `GpuLayer`, qua các cache của engine (tiền tố `pavo.`): `pavo.viewport_pool` đã có từ R0-MEM cho mục rảnh của pool; `R` và cache lớp có cache riêng để ADR 0017 QĐ-12.2 chia hạn mức được (vd. `R` khai `min_bytes = bytes(R)`). Tên cụ thể, và việc mở rộng `pavo.viewport_pool` thành pool của mọi loại target, do kế hoạch khung quyết. Đổi tên một cache là đổi tên thấy được trong `MemoryStats`, ghi `docs/RELEASE_NOTES.md`.
  - Nhóm **Khung** **không** báo vào `MemoryLedger`. Báo chúng vào `GpuLayer` sẽ làm `held` của cache vượt `q_i` ở mọi khung có hiệu ứng, tăng `over_quota_reports` vô nghĩa và chặn `R` hay cache lớp (ADR 0017 QĐ-12.3).
  - Atlas: `CacheKind::Atlas`, chỉ ghi nhận, như ADR 0017 QĐ-12.
  - Lưới path thường trú trên GPU: `CacheKind::Other`, chỉ để báo, như ADR 0017 QĐ-12; byte báo gồm cả phần chờ trả.
  - `AppTexture`: **không** vào `MemoryLedger`. Byte của nó đã thấy qua `ResourceStats::texture_bytes` (ADR 0013 QĐ-11). Không thêm `CacheKind::AppTexture`, nên ADR 0017 mục 4 không phải đổi vì điểm này.
- `ResourceBudget` vẫn là **trần cứng** (ADR 0017 QĐ-12 giữ nguyên). Sổ này là cách cài trần đó cho mọi loại, thay cho các phép cộng rời trong `gpu_bytes_held` (`gpu/context.rs:57-64`). `Accounting::headroom`/`viewport_fits` (`resource/mod.rs:229-261`) chuyển thành phép kiểm trên sổ, cùng công thức.

### QĐ-5 — Vòng đời và giải phóng chờ

Trạng thái của một mục:

```
Live ──destroy / thả target / thu hồi / đuổi──▶ Invalidated ──(ngay)──▶ PendingRelease ──chủ thả đối tượng GPU + xác nhận, rồi GPU xong (hoặc device của mục đã mất)──▶ Released
PendingRelease gồm hai bước: Releasing (chủ còn giữ đối tượng) ──xác nhận──▶ AwaitingGpu (chờ GPU)
Mất device: không đưa mục nào sang trạng thái khác; chỉ bỏ điều kiện "GPU xong" cho mục của device đã mất.
```

- **Xác nhận của chủ.** Byte của một đối tượng GPU đã tạo chỉ rời `used` khi chủ đã xác nhận thả đối tượng (nộp phiếu giải phóng của mục) **và** GPU đã xong submit cuối của mục. Quy tắc áp cho mọi đường: huỷ, đuổi, huỷ tài nguyên còn chờ kết quả tạo, mất device. Bất biến: `used` không nhỏ hơn tổng byte của đối tượng GPU mà chủ còn giữ.
- **Mất device.** Mục sống và khoản chờ chủ xác nhận ở nguyên trong sổ (byte vẫn tính, hạn mức mềm vẫn giữ) tới khi chủ thả đối tượng và xác nhận; khoản chủ đã thả được trả ở lần bảo trì kế tiếp, không chờ submit của device đã mất. Tiến độ hoàn tất ghi theo device: báo hoàn tất của device đã mất bị bỏ; device mới bắt đầu ở "chưa xong submit nào". Hệ quả: sau mất device, ngân sách chỉ trống lại khi chủ (kho texture, pool, cache lớp) thả đối tượng của device cũ. **Ghi chú (ADR 0014 9.13; chưa có mã):** khi cửa sổ hoặc headless tự phục hồi (ADR 0014 9.13), bộ vẽ mới có `ResourceLedger` mới, sổ cũ bị thả cùng bộ vẽ cũ. Đường đó **không** dùng cơ chế thế hệ device trong một sổ; hợp đồng của gạch này không đổi. `MemoryLedger` của vòng lặp giữ nguyên.
- **H1–H5 của ADR 0014 9.4 áp nguyên.** Lookup chết ngay; công việc đã encode/submit tiếp tục; bộ nhớ trả theo vòng đời riêng; vẽ handle chết ⇒ bỏ + đếm; không gọi `Texture::destroy()` khi còn encoder chưa submit.
- **`PendingRelease` tính vào trần cứng** tới khi trả. Đây là thay đổi hành vi đã nêu ở ADR 0014 6.3 (ii): ngay cả pool viewport hiện nay (thả ngay cuối khung, `gpu/viewport.rs:154-161`) sẽ giữ byte lâu hơn. Phần này phụ thuộc M-3 (chưa xác nhận, mục 1.6).
- **`PendingRelease` và `MemoryLedger`:** khi một tài nguyên nhóm Giữ lại bị đuổi, engine gọi `MemoryLedger::release` **ngay** (cache không còn giữ nó, hạn mức `GpuLayer` được trả theo ADR 0017 QĐ-12.3), còn byte GPU nằm trong `pending_release` của `ResourceLedger` tới khi GPU xong. Hạn mức mềm đo cache; trần cứng đo VRAM engine tự quản.
- **Đánh dấu hoàn tất:** mỗi submit mang một chỉ số tăng dần trong một device. Mục chuyển sang `PendingRelease` ghi chỉ số submit cuối có thể tham chiếu nó. Cửa sổ: `Queue::on_submitted_work_done` ghi atomic "đã xong tới k"; offscreen: lần chờ cuối `render` (ADR 0014 9.5).
- **Bảo trì:** theo ADR 0014 9.5 (a)–(e) nếu M-3 và M-9 được duyệt (hạn bảo trì tự hẹn lại khi cửa sổ đứng yên, không sinh khung). **Nếu M-3 bị bác:** phương án lùi là trả byte ngay khi thả đối tượng wgpu (như nay), ghi rõ trong tài liệu `ResourceBudget` là **không có cận** về thời điểm VRAM thật được trả (ADR 0014 9.4 cuối).
- **Chính sách mục rảnh của pool.** Một mục rảnh chỉ được giữ sang khung sau khi **cả bốn** điều kiện đúng:
  1. đặt trước được ở `MemoryLedger` (`GpuLayer`) vào cuối khung, như R0-MEM; bị từ chối thì thả;
  2. `idle ≤ N_IDLE`, với `idle` = số `end_frame` liên tiếp mục không được dùng và `N_IDLE = 2` (đề xuất, chưa đo); mục bị thả ở `end_frame` làm `idle` thành `N_IDLE + 1`;
  3. không dùng quá `T_IDLE` theo thời gian (đề xuất 1 s, chưa đo). Đếm khung thôi không đủ: cửa sổ đứng yên không vẽ khung nào thì mục rảnh sống mãi;
  4. phần giữ của cache không vượt hạn mức hiện hành; hạn mức giảm (cache khác đăng ký, đổi profile, áp lực, ADR 0017 Q8 cho GPU Layer về 0 khi cửa sổ ẩn lâu) ⇒ cắt ngay theo ADR 0017 QĐ-12.4 (I2).
  - **Khi nào kiểm (3) và (4):** cuối mỗi khung, sau mỗi sự kiện của app (R0-MEM đã cắt theo hạn mức ở hai điểm này), và ở lần bảo trì của ADR 0014 9.5 (b) nếu M-9 được duyệt. ADR này **không** thêm lần đánh thức event loop nào chỉ để thu hồi mục rảnh. Nếu M-9 bị bác và cửa sổ không nhận sự kiện nào, mục rảnh nằm lại tới sự kiện kế tiếp; phần đó luôn bị chặn bởi hạn mức `GpuLayer` (điều kiện 4) và về 0 khi cửa sổ ẩn lâu (Q8).
  - Thả ngay khi thang từ chối cần (QĐ-4 bước 1).
  - Mã lúc soạn thả mọi mục không dùng ở cuối **mỗi** khung (`gpu/viewport.rs:154-161`), nên viewport đổi cỡ liên tục tạo texture mỗi khung; `N_IDLE` giảm việc đó. `N_IDLE` và `T_IDLE` chốt bằng bộ đếm `targets_created` và số đo trong kế hoạch khung (tiêu chí ở 6.2).
- **Mất device:** mọi handle và target của device đó không dùng được nữa. Thao tác ⇒ `Error::DeviceLost`, `destroy_*` ⇒ `Ok` (K7 của ADR 0013). Mục và byte của chúng ở lại sổ tới khi chủ thả đối tượng và xác nhận (gạch "Mất device" ở trên); khoản đã xác nhận được trả ở lần bảo trì kế tiếp, không chờ submit hay callback của device đã mất (ADR 0014 9.5 (e)). Cache lớp mất toàn bộ nội dung: chủ cache thả mọi mục của device cũ và byte rời sổ theo cùng đường xác nhận. Khung sau vẽ toàn khung (ADR 0017 QĐ-8, gạch "Vẽ toàn khung khi": mất device).
- **Lưới path thường trú: mất device, áp lực, đổi sổ.** Mất device: kho thả mọi buffer của device đó và byte của kho, kể cả phần chờ trả, về 0 ngay, không chờ submit của device đã mất. Áp lực bộ nhớ: `Low` thả mọi mục không ghim, `Hidden` thả hết; byte của mục GPU chưa xong nằm ở phần chờ trả, vẫn tính vào trần cứng tới khi GPU xong. Đổi sổ (`attach_memory`): kho thả mọi mục và rời sổ cũ; byte chờ trả vẫn thuộc kho, vẫn tính vào trần cứng, không trả sớm và không mất; gắn được sổ mới thì kho báo byte đó ở sổ mới.

### QĐ-6 — Lỗi và chẩn đoán

| Tình huống | Đường cửa sổ | Đường headless/offscreen |
|---|---|---|
| Tạo `AppTexture` vượt trần | `Error::Budget` từ lời gọi | như cửa sổ |
| Handle chết/giả/khác bộ vẽ trong thao tác | `Error::InvalidHandle` | như cửa sổ |
| Vẽ primitive tham chiếu handle chết | Bỏ, `Diagnostics::images_skipped` | như cửa sổ, khung `Ok` (ADR 0014 H4) |
| `EffectTransient` bị hạ chất lượng | `Diagnostics::effects_degraded` | như cửa sổ |
| Hiệu ứng bị bỏ (dùng phương án lùi) | `Diagnostics::effects_skipped` | như cửa sổ, khung `Ok` |
| `LayerCache` bị từ chối hoặc thu hồi | Không lỗi; `MemoryStats` đếm thu hồi (ADR 0017) | như cửa sổ |
| Kế hoạch pass sai (lỗi cài đặt: đọc trước khi ghi, đọc-ghi cùng target) | `debug_assert`; bản phát hành bỏ nhóm, `effects_skipped`; **không panic** | như cửa sổ |
| OOM thật bắt qua error scope | `FrameOutcome::ResourceExhausted` (như nay) | `Error::Budget` (như nay) |
| Mất device | Như nay (`runtime/frame.rs`) | `Error::DeviceLost` |

- Phương án lùi bắt buộc cho mỗi hiệu ứng (định nghĩa ở ADR hiệu ứng công khai): shadow ⇒ không bóng; blur lớp ⇒ nội dung không mờ; backdrop/glass ⇒ nền tint đặc cùng hình; refraction ⇒ glass không khúc xạ.
- `Diagnostics` thêm `effects_degraded`, `effects_skipped` (cộng thêm; struct `#[non_exhaustive]`).

### QĐ-7 — Hạ tầng đích vẽ dùng chung

**Mô tả target** (nội bộ):

```rust
pub(crate) struct TargetDesc {
    pub size: (u32, u32),          // pixel vật lý
    pub format: TargetFormat,      // sRGB 8 bit của đích (Beta, QĐ-8/QĐ-10), Rgba16Float (tuỳ chọn, QĐ-10)
    pub samples: u32,              // 1 hoặc 4; > 1 chỉ là attachment, luôn có resolve
    pub usage: TargetUsage,        // Attachment | Sampled | CopySrc | CopyDst (bitset)
}
pub(crate) enum TargetLifetime { Transient, Persistent(TargetOwner) }
pub(crate) enum TargetOwner {
    Scene,                         // R / texture cảnh (QĐ-9)
    Layer(LayerKey),               // cache lớp E-C1, cache hiệu ứng FX15
    Viewport(ViewportKey),         // E-C2: viewport gắn danh tính
    App(TextureHandle),            // render texture của ứng dụng (ADR 0013 4.3)
}
```

**Pool** (`TargetPool`, thay `ViewportPool`):
- Khoá tái dùng: `(size, format, samples, usage)`. Không chỉ kích thước như `gpu/viewport.rs:49-57`. Mục tạm cùng khoá được tái dùng trong khung và giữa các khung (theo chính sách mục rảnh của QĐ-5: hạn mức `GpuLayer`, `N_IDLE`, `T_IDLE`); mục bền không bao giờ được lấy làm mục tạm.
- Pool kế thừa cách gắn `MemoryLedger` của `ViewportPool` từ R0-MEM (texture trong khung chỉ chịu trần cứng; giữ qua khung phải đặt trước), mở rộng cho mọi loại target.
- Mỗi mục giữ texture, view và bind group "lấy mẫu" dựng sẵn (như `Entry` của `gpu/viewport.rs:5-12`).
- Byte theo định dạng và số mẫu (QĐ-4), không 4 B/px cố định.

**Kế hoạch pass** (`FramePlan`, nội bộ, dựng trên CPU rồi mới encode):

```rust
pub(crate) struct PassDesc {
    pub target: TargetRef,              // Surface | Transient(TargetId) | Persistent(TargetOwner)
    pub load: Load,                     // Clear(Color premultiplied) | Load
    pub store: Store,                   // Store | Discard
    pub resolve_to: Option<TargetRef>,  // chỉ khi target nhiều mẫu
    pub region: PixelRect,              // viewport + scissor của pass
    pub reads: SmallVec<[TargetRef; 2]>,
    pub work: PassWork,
}
pub(crate) enum PassWork {
    Draw(DrawRange),                    // một đoạn instance/batch đã dựng như hôm nay
    Copy { src: TargetRef, rect: PixelRect },
    Downsample { src: TargetRef },      // giảm một nửa, lọc 4 mẫu song tuyến
    Blur { src: TargetRef, axis: Axis, sigma_px: f32 },
    Composite(CompositeDesc),           // src, mặt nạ SDF hình, tint, opacity, ma trận màu, nhiễu, khúc xạ
}
```

- **Kiểm trước khi encode** (thuần CPU, test được): mọi target được đọc đã được ghi bởi pass trước trong cùng khung (hoặc là target bền có nội dung hợp lệ); không pass nào vừa đọc vừa ghi cùng target; `Load` chỉ sau `Store`; resolve khớp định dạng, kích thước, số mẫu; pipeline khớp attachment (định dạng, số mẫu); khoảng sống `[dùng đầu, dùng cuối]` của mỗi target tạm (dùng = đọc, ghi, resolve) để tái dùng và tính đỉnh.
- **Encode:** một encoder cho cả kế hoạch, **một submit** theo thứ tự kế hoạch. Thay "submit viewport trước lớp cha". Timestamp ghi theo nhóm pass (ADR 0017 QĐ-15 mở rộng cho `1 + M` pass).
- **Viewport** trở thành trường hợp riêng: `Draw` vào target `ViewportTarget` rồi ghép vào lớp cha. Ghép là một lượt vẽ trong pass `Draw` của cha (cha khai target viewport ở `reads`; cách kế hoạch khung cài, số pass giữ `1 + M`) hoặc một pass `Composite` riêng, do bộ dựng kế hoạch chọn. Viewport lồng: giữ hành vi bỏ qua; ADR 0017 QĐ-10 đề xuất đếm vào `viewports_skipped` (đổi hành vi nhỏ, theo ADR 0017).
- **Khung không có hiệu ứng, không bật damage rendering:** kế hoạch có đúng một pass `Draw` lên `Surface`, tương đương mã hôm nay. Không tạo texture cảnh (QĐ-9).
- **Lớp** (nội bộ, nguồn của FX2/FX3 và E-C1):
  ```rust
  pub(crate) struct LayerDesc {
      pub bounds: PixelRect,     // sau transform, trong đích, đã mở rộng theo hiệu ứng
      pub clip: ClipShape,
      pub opacity: f32,
      pub effects: SmallVec<[Effect; 2]>, // Blur, DropShadow, Backdrop, ColorMatrix, Refraction…
      pub cache: Option<LayerKey>,        // có ⇒ thử dùng LayerCache
  }
  ```
  Bộ dựng kế hoạch biến mỗi lớp thành chuỗi pass: vẽ nội dung vào target tạm (hoặc lấy từ cache), áp hiệu ứng, `Composite` vào cha với opacity **một lần** sau khi ghép xong nhóm.
- **Ràng buộc với các gói việc:** cache lớp của ADR 0017 (E-C1..E-C6), `R` (E-D3), FX1, FX2, FX3 và mọi pass hiệu ứng **phải** dùng `TargetPool` + `FramePlan`. Gói việc nào cần đường vẽ riêng phải quay lại ADR này trước khi cài.
- **Ngoại lệ tạm thời E-D3a.** E-D3a (đường D và F của `R`; P và C thuộc E-D3b, ADR 0017 mục 7.5 hàng E-D3) được xếp trước khi có kế hoạch khung và được cài khi `R` **chưa** là `SceneTarget` của `TargetPool`, với các điều kiện sau:
  - **Phạm vi:** `R` nằm ở module riêng `gpu/retained.rs` (máy trạng thái thuần ở `gpu/retained/policy.rs`), có **một** chủ (`Retained` của bộ vẽ). `R` mô tả bằng đúng các trường `TargetDesc` ở trên: `size` = cỡ đích, `format` = định dạng đích, `samples` = 1, `usage` = `RENDER_ATTACHMENT | TEXTURE_BINDING | COPY_SRC` (Attachment | Sampled | CopySrc). Byte của `R` vào trần cứng `ResourceBudget` và vào sổ cái bộ nhớ qua cache riêng `pavo.scene_target` (loại `GpuLayer`; QĐ-4, gạch "`R` có cache riêng"). Ngoại lệ chỉ áp cho `R`; không áp cho cache lớp (E-C*), FX1–FX15 hay pass hiệu ứng nào.
  - **Bắt buộc:** kế hoạch khung chuyển `R` thành target `Persistent(TargetOwner::Scene)` của `TargetPool` + `FramePlan`, giữ máy trạng thái QĐ-9.1/QĐ-9.2 của ADR 0017.
  - **Cấm** duy trì hai hệ thống quản lý render target: sau kế hoạch khung, texture `R` chỉ được cấp và thả qua `TargetPool`; không gói việc nào dựng thêm target trên module riêng này trong thời gian ngoại lệ còn hiệu lực.
  - **Điều kiện đóng ngoại lệ:** kế hoạch khung merge. Tới lúc đó, gạch "Ràng buộc với các gói việc" ở trên vẫn áp nguyên cho mọi gói việc khác.

**Phương án loại:**
- *Giữ mô hình đệ quy, thêm hiệu ứng từng cái:* backdrop không làm đúng được (1.1); trái nguyên tắc "hệ pass dùng chung".
- *Render graph công khai:* freeze API quá sớm; chưa có nhu cầu 3D hay custom effect thật. Cần ADR riêng về sau.

### QĐ-8 — Hợp đồng màu và alpha: premultiplied tuyến tính bên trong

- **Bên trong engine:** mọi texture trung gian, mọi đầu ra shader, mọi blend state đều **màu tuyến tính, alpha premultiplied**, blend `PREMULTIPLIED_ALPHA_BLENDING`. Mã hoá sRGB do phần cứng làm khi ghi định dạng `*Srgb` (áp lên RGB đã nhân).
  - Hình: `vec4(color.rgb · a, a)` với `a = color.a · coverage`.
  - Glyph mặt nạ: `vec4(C · cov · opacity, cov · opacity)`.
  - Glyph màu: atlas premultiplied **trong sRGB mã hoá**: bỏ nhân (`rgb / a`) → giải mã sRGB → nhân alpha tuyến tính (không bỏ bước bỏ nhân).
  - Giá trị xoá: RGB nhân alpha.
  - Blit/composite: lấy mẫu texture premultiplied, nhân **cả RGBA** với opacity, blend premultiplied. Hết nhân hai lần (1.3).
  - Ảnh ứng dụng: lưu premultiplied (ADR 0013 QĐ-3).
- **Tại biên:**
  - Offscreen/headless: `Image` công khai giữ hứa alpha thẳng (`offscreen.rs:98`). Đọc về rồi đổi trên CPU: giải mã sRGB → chia alpha → mã hoá sRGB; `α = 0` ⇒ RGB = 0. Không đổi API.
  - **Surface — định dạng.** Mã chọn định dạng sRGB đầu tiên trong capabilities, không có thì định dạng đầu tiên (`gpu/surface.rs:59-65`), và cấu hình `view_formats: vec![]` (`:78`). Khi định dạng không phải sRGB, shader ghi giá trị tuyến tính mà không mã hoá, nên màu tối hơn đúng. Suy từ mã, chưa kiểm; đây là lỗi có sẵn, không do ADR này sinh ra. Quy tắc:
    1. Định dạng có biến thể sRGB (`add_srgb_suffix() != f`, vd. `Bgra8Unorm`): cấu hình `view_formats` gồm biến thể sRGB và vẽ qua view sRGB. Phần cứng mã hoá như trường hợp sRGB.
    2. Không có biến thể sRGB (vd. `Rgba16Float`, `Rgb10a2Unorm`): pass cuối trước present (blit từ `R` hoặc từ một target trung gian) mã hoá trong shader theo không gian màu của surface. Khung có pass này không vẽ thẳng lên surface.
    3. Target trung gian **luôn** dùng định dạng sRGB 8 bit (biến thể sRGB của định dạng đích, hoặc `Rgba8UnormSrgb`), không phụ thuộc surface. `R` chỉ chép thẳng được khi cùng định dạng; khác định dạng thì blit (ADR 0017 QĐ-9 đã có nhánh này).
  - **Surface — alpha mode.** Mã lấy alpha mode **đầu tiên** của capabilities, không có thì `Auto` (`gpu/surface.rs:73-77`), nên hành vi với màu xoá trong suốt phụ thuộc nền tảng. `WindowConfig` hôm nay không có tuỳ chọn cửa sổ trong suốt (đã `grep`), tức cửa sổ có ý định đục. Quy tắc chọn: `Opaque` nếu có; không thì `PreMultiplied`; không thì `PostMultiplied`; cuối cùng `Inherit`. Không dùng `Auto` (wgpu tự chọn giữa `Opaque` và `Inherit`). Hành vi từng mode:
    - `Opaque`: trình ghép bỏ alpha. Engine vẫn ghi premultiplied, nên pixel `α < 1` hiện như đã ghép lên nền đen. Ghi tài liệu.
    - `PreMultiplied`: đúng sẵn khi nền đặc. Vùng bán trong suốt thì không, vì trình ghép của Windows trộn trên giá trị đã mã hoá sRGB: cần một pass cuối ([ADR 0025](0025-window-material.md) QĐ-4).
    - `PostMultiplied`: pass cuối chia RGB cho alpha **trong không gian tuyến tính, trước khi mã hoá sRGB**; `α = 0` ⇒ RGB = 0.
    - `Inherit`: nền tảng quyết; engine coi như `Opaque` và ghi rõ là chưa kiểm.
    - Khi có tuỳ chọn cửa sổ trong suốt (ADR khác), thứ tự đổi thành `PreMultiplied` > `PostMultiplied` > `Inherit`, và `Opaque` nghĩa là không làm trong suốt được (đếm, log một lần). **Đã thay cho vật liệu cửa sổ trên Windows** ([ADR 0025](0025-window-material.md) QĐ-3): chỉ nhận `PreMultiplied`, không có thì nền đặc.
  - Logic chọn định dạng và alpha mode là hàm thuần trên capabilities, test được không cần GPU (T-surface). Hành vi thật trên từng nền tảng chưa kiểm.
- **Thứ tự:** T-α (mục 7) chứng minh lỗi `a²` bằng pixel **trước**; phần sửa alpha áp hợp đồng **trước** mọi shader mới (gradient, shadow, ảnh) để chúng chỉ viết một lần.
- **Golden:** với nền đục, `Cs·a + Cd(1−a)` của hai cách là một phép tính nên golden hiện có phải giữ nguyên trong dung sai 3/255 (`docs/research/offscreen-golden.md`). Golden viewport bán trong suốt **đổi có chủ đích**. Mọi golden đổi phải xem lại từng ảnh và ghi lý do.

### QĐ-9 — Texture cảnh `S` chính là `R` của ADR 0017

- Backdrop (FX8) cần đọc "mọi thứ đã vẽ phía sau" trên GPU. Surface chỉ `RENDER_ATTACHMENT` (`gpu/surface.rs:67`) nên không đọc được. Cần một texture cảnh cỡ cửa sổ, `Attachment | Sampled | CopySrc`.
- ADR 0017 QĐ-9 (đã chấp nhận) định nghĩa đúng texture đó (`R`, cùng định dạng surface, usage `RENDER_ATTACHMENT | TEXTURE_BINDING | COPY_SRC`) cho damage rendering, với các đường D/F/P/C (QĐ-9, QĐ-9.2) và máy trạng thái Vắng/Cũ/Hợp lệ (QĐ-9.1).
- **Quyết định: một target `SceneTarget` duy nhất** phục vụ cả hai. Quy tắc tồn tại:
  ```
  R được muốn  ⇔  damage_rendering bật  ∨  khung này (hoặc một trong K_SCENE khung gần nhất) có pass đọc cảnh
  R tồn tại    ⇔  R được muốn  ∧  qua trần cứng  ∧  MemoryLedger::try_reserve(GpuLayer, bytes(R)) = Granted
  ```
  với `K_SCENE = 60` khung (đề xuất, chưa đo) để không tạo/thả `R` liên tục khi một bảng kính hiện/ẩn. Khi cờ damage rendering tắt, `R` cũng hết được muốn sau `T_SCENE = 1 s` (đề xuất, chưa đo) kể từ khung đọc cảnh cuối; vòng lặp sự kiện thức một lần để thả, không vẽ lại. Đặt trước và rơi về đúng như ADR 0017 QĐ-9.2 và QĐ-12.3: `Denied` ⇒ đường D, backdrop dùng phương án lùi (nền tint, QĐ-6), đếm `direct_no_budget_frames` và `effects_skipped`.
  - Nhánh "cờ damage rendering tắt nhưng có pass đọc cảnh" **khác** ADR 0017 QĐ-9.1 (hàng "Tắt cờ damage rendering" ⇒ `R` Vắng) và QĐ-9.2 (cờ tắt ⇒ D). Đây là sửa đổi ADR 0017 (mục 9.2, điểm 2).
- Khung có `R`: vẽ lên `R`, backdrop đọc `R`, cuối khung chép `R` sang swapchain (chép nếu capabilities có `COPY_DST` và cùng định dạng, ngược lại blit; ADR 0017 QĐ-9).
- **Damage và backdrop — Beta: vẽ toàn khung.**
  - **Vì sao không vẽ một phần được với quy tắc đơn giản.** `R` chứa ảnh **hoàn chỉnh** của khung trước. Trong đường P, pixel ngoài vùng hỏng giữ nội dung cũ đó, gồm cả các lớp nằm **phía trước** phần tử backdrop (và chính phần tử đó). Backdrop chỉ được đọc các lớp **phía sau** nó, đúng thứ tự ghép. Vùng thu của backdrop (bounds mở rộng theo bán kính blur) có thể nằm một phần ngoài vùng hỏng, nên lúc pass backdrop chạy nó đọc cả tiền cảnh cũ. Mở rộng damage ra **bounds** của phần tử rồi lặp tới điểm bất động là không đủ, vì vành ngoài bounds trong vùng thu vẫn mang tiền cảnh cũ, và mở rộng damage không sửa thứ tự ghép.
  - **Quy tắc:** khung có ít nhất một phần tử backdrop và `a > 0` ⇒ vẽ toàn khung (`a = 1`, như các kích hoạt toàn khung của ADR 0017 QĐ-8) lên `R` (đường F). `a = 0` đi C **chỉ khi cờ damage rendering bật** và `R` Hợp lệ: không có gì đổi, `R` Hợp lệ đã chứa kết quả backdrop đúng. Cờ tắt thì bộ chọn của ADR 0017 QĐ-9.2 trả F trước khi xét C (khớp ADR 0017 QĐ-8 và QĐ-9 hàng C).
  - Khung có backdrop **không** đi đường D, vì surface không đọc được. Trường hợp duy nhất là phương án lùi khi không có `R` (thiếu ngân sách): backdrop dùng nền tint và đếm `effects_skipped`. Quy tắc "damage lớn kéo dài ⇒ D" của ADR 0017 QĐ-9.2 vì vậy không áp cho khung có backdrop; đây là sửa đổi ADR 0017 (mục 9.2, điểm 2).
  - **Điều kiện để bật vẽ một phần cho backdrop** (tiêu chí của một gói việc riêng, gọi tạm vẽ một phần cho backdrop; chưa lên lịch):
    1. Có thuật toán phụ thuộc **chính xác**, được viết thành sửa đổi ADR và được duyệt: với mỗi phần tử backdrop `B` theo thứ tự vẽ, mọi pixel `B` đọc phải bằng, tại lúc pass của `B` chạy, nội dung vẽ toàn khung của các lớp phía sau `B`.
    2. Test oracle `max_channel_diff == Some(0)` trên lavapipe (như tiêu chí (1) của E-D3, ADR 0017 7.5), fuzz có seed, so P với vẽ toàn khung, gồm ít nhất các ca: damage chỉ ở tiền cảnh trên backdrop; damage chỉ ở nền sau backdrop; damage chạm vành blur ngoài bounds; hai backdrop chồng nhau; backdrop trong lớp có opacity; bán kính blur ở mọi bậc hạ chất lượng (QĐ-10).
    3. Bộ đếm tất định: số khung có backdrop bị ép vẽ toàn khung (`FrameStats`, QĐ-12), để đo lợi ích trước khi làm.
  - Tới khi cả ba điều kiện xong, không cài vẽ một phần cho khung có backdrop.
- Byte `R`: 1920×1080 → 7,91 MiB; 2560×1440 → 14,06 MiB; 3840×2160 → 31,64 MiB (số tính, định dạng 4 B/px). Loại `SceneTarget`, nhóm Giữ lại, cache `GpuLayer` của engine (QĐ-4).
- Áp lực: ADR 0017 9.1 Q8 cho hạn mức GPU Layer về 0 khi cửa sổ ẩn lâu. `R` khi đó Vắng (ADR 0017 QĐ-9.1); khung đầu khi hiện lại đi F nếu có ngân sách, không thì D (backdrop dùng phương án lùi tới khi `R` có lại). Câu "hiện lại thì vẽ toàn khung rồi dựng lại `R`" là cách diễn giải ở ADR 0017 9.1, có thể đổi.

### QĐ-10 — Định dạng trung gian và hạ chất lượng

- **Beta:** mọi target trung gian dùng **định dạng sRGB 8 bit của đích** (biến thể sRGB của định dạng đích; cửa sổ có thể là `Bgra8UnormSrgb`; surface không có biến thể sRGB thì `Rgba8UnormSrgb`, QĐ-8). Pipeline đã được tạo theo định dạng đích (`gpu/context.rs:30-50`), nên trong trường hợp thường không nhân đôi pipeline.
- **`Rgba16Float`** chỉ cho chuỗi blur/backdrop, **chỉ khi** golden hoặc người xem thấy dải màu ở 8 bit (Q4). Khi đó pipeline blur/composite có thêm biến thể theo định dạng. Byte gấp đôi.
  - Bật cho chuỗi mờ của `Backdrop` (ADR 0019 QĐ-8 và mục 12): target của ba pass `Down`, `H`, `V` là `Rgba16Float`; `Cap`, bản chép nền và mọi target trung gian khác giữ 8 bit. Căn cứ là lệch đo được so tham chiếu `f64` (5 mã, trần 3), không phải người xem thấy dải. Chỉ pipeline mờ có thêm biến thể; pipeline ghép không đổi vì nó ghi ra đích 8 bit. Byte gấp đôi ở target mờ; cả hiệu ứng tăng 17,8 % (1080p, σ 24 px) tới 92,6 % (bảng 64 × 64 px, σ 8 px). Thời gian mới đo trên một card, chưa gồm chép nền và ghép (ADR 0019 mục 12.3, 12.4). Mã chỉ nối vào bộ vẽ sau tag Beta và khi đạt các phép đo ở ADR 0019 mục 12.6; không đạt thì xem lại quyết định.
- **Không dùng compute shader** cho hiệu ứng ở giai đoạn này: định dạng sRGB 8 bit không có storage (1.5), và đường fragment chạy được trên mọi backend mà engine nhắm.
- **Bậc hạ chất lượng** cho `EffectTransient` (thang từ chối bước 5): độ phân giải xử lý blur `1 → 1/2 → 1/4 → 1/8` mỗi cạnh; sau bậc cuối mà vẫn thiếu ⇒ bỏ hiệu ứng, dùng phương án lùi (QĐ-6). Mỗi bậc hạ đếm `effects_degraded` một lần mỗi khung.
- **MSAA:** số mẫu thuộc từng **pass** vẽ hình, bộ vẽ chọn mỗi khung từ cấu hình MSAA (MSAA quyết mặc định) và ngân sách (thiếu chỗ thì 1 mẫu, QĐ-3). Ở `Off` và `X4`, mọi pass vẽ hình của một khung cùng số mẫu; `Auto` chỉ dùng 4 mẫu ở pass có path. Target của pass toàn màn hình (blur, composite) luôn 1 mẫu. Attachment nhiều mẫu dùng usage `TRANSIENT_ATTACHMENT` khi device cho phép ([wgpu-types 31.0.1] `src/texture/format.rs:940-941`); vẫn tính byte đầy đủ vì không biết driver có cấp bộ nhớ thật hay không.
  - **Ngoại lệ, pass 3D (ADR 0020 QĐ-6).** Ở `X4` và `Auto`, mỗi ô `Scene3d` xin 4 mẫu, thiếu chỗ thì 1, độc lập với pass 2D và với ô 3D khác. Ở `Off`, ô 3D luôn 1 mẫu. Luật "cùng số mẫu" vẫn áp cho mọi pass vẽ hình 2D của khung. Trong một pass 3D, attachment màu, depth và pipeline vẫn cùng số mẫu (K6, K7, K14). Ô 3D vẽ vào target riêng và chỉ đưa ảnh 1 mẫu cho lớp cha, nên lệch số mẫu không làm sai kế hoạch khung. Số mẫu của ô 3D không tính vào "MSAA bật" ở gạch dưới: ô là khối nguyên với damage (ADR 0020 QĐ-8) và được ghép như ảnh. Cái giá: mép ô bị hạ có răng cưa cạnh nội dung 2D mịn, ứng dụng biết qua `effects_degraded`. Phương án bị loại: hạ cả khung về 1 mẫu (2D xấu đi vì 3D); bỏ ô thay vì hạ mẫu (trái ADR 0020 QĐ-6, mất cả cảnh).
- **MSAA và vẽ một phần:** lập luận "vẽ lại vùng cho pixel trùng khít" của ADR 0017 QĐ-10 dựa trên tiền đề không dùng MSAA. ADR này **không** khẳng định nó còn đúng khi MSAA bật. Quy tắc: MSAA bật ⇒ không đi đường P (khung có `a > 0` vẽ toàn khung) cho tới khi test oracle `max_channel_diff == Some(0)` của E-D3, chạy với MSAA bật, qua trên lavapipe và RTX 5060. "MSAA bật" xét theo số mẫu hiệu lực của pass gốc (lớp chính) trong khung đó, không theo cấu hình; `R` đã vẽ ở số mẫu khác thì khung cũng vẽ toàn bộ. Oracle này là tiêu chí của E-D3b, không phải của MSAA, vì engine chưa có đường P. Quy tắc là sửa đổi ADR 0017 (mục 9.2, điểm 5).

### QĐ-11 — Khoá cache lớp

- `LayerKey` là **struct đầy đủ trường**, so bằng `Eq` trên mọi trường: `SegmentKey` hoặc id lớp do UI cấp, nội dung (dưới đây), transform, clip, tham số hiệu ứng, scale, định dạng/số mẫu đích, `DeviceId`, thế hệ device, thế hệ chữ (ADR 0017 QĐ-8). **Hash chỉ dùng để tìm ô** trong bảng; trùng hash thì so đủ trường. Không bao giờ kết luận cache hợp lệ chỉ vì hash bằng nhau (khóa 64 bit có thể trùng, ADR 0017 R-9).
- **Nội dung:** `Arc::ptr_eq` của `SegmentPrimitive` trước, `PartialEq` sau (ADR 0017 QĐ-7). Không băm toàn bộ display list mỗi khung.
- **Tài nguyên tham chiếu:** mỗi mục cache lưu **tập phụ thuộc** `{(TextureHandle, content_revision)}` của mọi texture mà nội dung của nó lấy mẫu (kể cả trong segment lồng), ghi lúc vẽ vào cache. Mục chỉ hợp lệ khi mọi handle trong tập còn sống với **đúng** revision đó (QĐ-13). So tập này tốn O(số phụ thuộc). Display list bằng nhau **không** đủ: `update_texture` giữ nguyên handle và `Arc<DisplayList>`.
- **Transform:** so **chính xác** (bit `f32` của ma trận). Lượng tử hoá chỉ được dùng để chọn ô hash, không dùng để kết luận hợp lệ. Dùng lại mục cache khi transform chỉ khác nhau một phép tịnh tiến **nguyên pixel vật lý** là một tối ưu cần chứng minh: chỉ bật sau khi test oracle (ghép mục cache ở vị trí đã tịnh tiến so với vẽ lại từ đầu, `max_channel_diff == Some(0)`, nhiều scale và vị trí lẻ) qua. Tới lúc đó, transform khác ⇒ miss.
- Cache kết quả backdrop chỉ hợp lệ khi vùng thu không bị damage (QĐ-9). Damage gồm cả damage do tài nguyên (QĐ-13).
- Mất device hoặc đổi device ⇒ mọi mục mất hiệu lực.
- Beta chỉ chốt các trường và luật so. Cài đặt là cache hiệu ứng (= E-C1/E-C6 của ADR 0017, cùng một gói việc).

### QĐ-12 — Đo

- `FrameStats` của ADR 0017 QĐ-14 (đã cài ở R0-PROFILE) thêm (đề xuất): `passes`, `targets_created`, `transient_peak_bytes`, `effect_passes`, `effects_cached`, `resource_damage_rects` (số vùng hỏng sinh từ revision texture, QĐ-13), `backdrop_full_redraws` (khung bị ép vẽ toàn khung vì backdrop, QĐ-9). Bộ đếm tất định, dùng làm cổng CI.
- **Nghĩa của `transient_peak_bytes` (Q-P3):** nó **giữ nghĩa đỉnh khoảng sống** của target tạm trong kế hoạch khung, không phải tổng byte vật lý của các ô pool. Byte vật lý là số riêng `transient_physical_bytes`, `pub(crate)`, chưa thêm API công khai; nó là tiêu chí bộ nhớ (ADR 0019 mục 6, hàng Lớp).
- Thời gian GPU theo nhóm pass (vẽ cảnh, blur, composite) trong vòng query không chặn của ADR 0017 QĐ-15. Thời gian chỉ đo trên máy dev; CI không cổng theo thời gian (ADR 0017 QĐ-16).

### QĐ-13 — Revision nội dung tài nguyên và vô hiệu phụ thuộc

**Vấn đề.** Ứng dụng gọi `update_texture` (ADR 0013) nhưng giữ cùng `TextureHandle` và cùng `Arc<DisplayList>`. Diff của ADR 0017 QĐ-8 thấy segment cùng con trỏ hoặc bằng nhau nên bỏ qua cả nhánh. Đường P hoặc C khi đó giữ pixel cũ của ảnh trong `R`, và cache lớp (QĐ-11) trả kết quả cũ. Damage và cache hiện chỉ nhìn display list, không nhìn tài nguyên mà nó tham chiếu.

**Quyết định.**
- Mỗi mục trong `ResourceTable` có `content_revision: u64`, tăng đơn điệu, không quay vòng (bộ đếm 64 bit chung của bộ vẽ; mỗi lần đổi lấy giá trị mới).
- **Cạn bộ đếm là bão hoà.** Bộ đếm tới `u64::MAX` thì mọi lần đổi sau đó vẫn thành công và lấy đúng giá trị đó: báo `Failed` và huỷ không bao giờ bị chặn. Tạo nội dung mới (tạo, cập nhật) bị từ chối ở bước CPU, trước mọi thao tác GPU. Từ lúc đó revision không còn phân biệt phiên bản: bên dùng revision (QĐ-11, damage ở dưới) coi giá trị bão hoà là luôn không hợp lệ (không trúng cache, luôn cộng vào damage).
- **Bảng trạng thái, nội dung và revision của ADR 0013 QĐ-5 là nguồn duy nhất.** Tóm tắt: lỗi CPU ⇒ giữ nguyên texture và revision; **được nhận** (`Pending`) ⇒ revision **+1**, nội dung theo thứ tự thực thi GPU, **không cam kết pixel cũ**; `Ready` ⇒ revision **không đổi**, không sinh khung; `Failed` ⇒ revision **+1**, texture bị bỏ khi vẽ, yêu cầu một khung. Revision tăng khi:
  - `update_texture` (ADR 0013 4.1);
  - `render_to_texture` (ADR 0013 4.3, sau Beta): tăng khi pass ghi texture vào `FramePlan` của khung; kế hoạch pass bảo đảm pass ghi chạy trước mọi pass đọc trong cùng khung (QĐ-7);
  - `destroy_texture`: handle chết (H1); mọi primitive tham chiếu bị bỏ khi vẽ (H4), nên pixel của chúng phải về nền: xử lý như một lần đổi nội dung.
  - Thao tác bị **từ chối ngay ở bước CPU** (lỗi trả về, không vào hàng đợi) không tăng revision.
- **Damage do tài nguyên.** Bản ghi khung trước của ADR 0017 QĐ-8 thêm, cho mỗi quad ảnh đã phát: `(TextureHandle, content_revision, biên pixel)`, kèm chỉ mục ngược `handle → các biên`. Đầu khung, engine lấy tập handle có revision đổi kể từ khung trước (engine biết vì mọi thao tác đi qua `ResourceService`) và cộng các biên đã ghi của chúng vào damage, **kể cả khi** segment chứa chúng được diff là không đổi. Chi phí O(số handle đổi + số quad của chúng), không phụ thuộc kích thước list.
  - Hệ quả: khung có revision đổi luôn có `a > 0` nếu ảnh đó đang hiển thị, nên không đi đường C với pixel cũ.
  - Ảnh nằm trong viewport: damage của viewport là khối nguyên (ADR 0017 QĐ-10), nên revision đổi ⇒ hỏng cả rect viewport.
- **Cache:** tập phụ thuộc của QĐ-11.
- **Phương án loại: đưa revision vào `SegmentKey`.** `SegmentKey` là định danh do UI chọn (ADR 0017 QĐ-7, `SegmentPrimitive::new(key, content)`), engine không ghi vào nó được; đổi khoá theo nội dung còn làm diff coi segment là "xoá + thêm" (damage = biên cũ ∪ biên mới) và trộn định danh với nội dung. Revision nằm trong bản ghi khung của engine và trong tập phụ thuộc của mục cache, cho cùng hiệu quả vô hiệu.
- Đây là thay đổi bản ghi và diff của ADR 0017 QĐ-8. Xem mục 9.2, điểm 1.
- Kiểm: T-revision (mục 7) và V14 của ADR 0013.

---

### QĐ-14 — Pin tài nguyên theo khung: không thu hồi thứ kế hoạch đang dùng

**Vấn đề.** Thang từ chối của QĐ-4 (bước 2 và 3) được thu hồi `LayerCache` và `R`, nhưng khi đó `FramePlan` có thể đã tham chiếu chính các target ấy (đọc làm nguồn `Composite`, đích `Draw`, đọc cảnh của backdrop) và đang dựng hoặc đã encode. Thu hồi lúc đó cho pass đọc target đã thả hoặc đã bị cấp lại cho thứ khác.

**Quyết định.**
- **Pin lấy khi builder NHẬN tài nguyên để dùng**, không đợi pass được thêm vào kế hoạch: tại `acquire` của pool (mượn mục), lúc tra cache trúng (`LayerCache::lookup` trả mục), lúc cấp target tạm, lúc chọn/giữ `R` cho khung. Từ đó tới cuối khung, mục nằm trong `FramePins` (cấu trúc `{TargetId | LayerKey | SceneTarget}` do `FramePlanBuilder` giữ). Nhả khi khung đã `submit` và thế hệ khung đó đã vào giải phóng chờ (QĐ-5). Mục mượn mà builder bỏ không dùng thì nhả khi builder gọi `release_unused`.
- **Mọi đường đuổi tôn trọng `FramePins`, không ngoại lệ.** Các đường: (i) bước 1..3 của thang từ chối trần cứng (QĐ-4); (ii) **đuổi LRU khi `MemoryLedger::try_reserve` `Denied` ở hạn mức mềm** (tầng 3 của QĐ-4, ADR 0017 QĐ-12.3 bước 2); (iii) cắt pool khi hạn mức giảm/áp lực (QĐ-4 chính sách mục rảnh, 4, ADR 0017 QĐ-12.4 I2), kể cả `release_idle`; (iv) cắt theo sự kiện của app và cuối khung (R0-MEM); (v) thu hồi cache lớp của E-C*. **Cách bảo đảm là cấu trúc, không phải kỷ luật:** mọi hàm đuổi trong engine có chữ ký nhận `&FramePins` (hoặc nhận bộ lọc `Evictable` dẫn xuất từ nó) và chỉ có thể chọn mục không bị pin; không có hàm đuổi nào không nhận pin. Đường cắt ngoài khung (iv) chạy khi `FramePins` rỗng.
- **Hạn mức mềm giảm giữa khung khi mục đang bị pin:** không đuổi mục pin. Phần vượt ghi thành **nợ** `pinned_over_quota_bytes`, **trả ở cuối khung** (đuổi ngay khi pin nhả, trước khung kế) và đếm `FrameStats`; ngoài ra chấp nhận hạn mức bị vượt tạm trong đúng một khung (khác trần cứng, vốn không bao giờ vượt, L1). Hạn mức mềm tính trên cache; trần cứng vẫn là ràng buộc cứng (đuổi pin không được thay cho hạ chất lượng, xem dưới).
- **Nợ do grant đang mở.** Gạch trên nói nợ do mục bị pin; gạch này thêm trường hợp phần vượt nằm ở **grant đang mở** của cache.
  - **Điều kiện.** Hạn mức của một cache Giữ lại giảm (đổi hồ sơ, áp lực, cache khác đăng ký hoặc đổi trọng số; ADR 0017 QĐ-12.4) trong lúc cache đó còn grant mở: `ResourceGrant` (đối tượng GPU chưa tồn tại) hoặc `HeldGrant` (đối tượng đã tồn tại, chưa `commit`), QĐ-4. Grant mở không đuổi được, nên phần vượt nằm ở đó được **ghi nợ**, như phần nằm ở mục bị pin. Trong mã, hạn mức của cache giảm qua `MemoryLedger`, còn `ResourceLedger::set_budget` đổi trần cứng (gạch `set_budget` dưới).
  - **Bất biến.** (N1) `held_cache_bytes()` của cache (đọc qua `ResourceLedger::held_cache`) là byte tầng 3 cache còn giữ theo L2c: mục sống của cache cộng grant mở của cache. Mục đã bị đuổi không còn trong đó (hạn mức trả ngay khi đuổi, QĐ-5); byte GPU của nó nằm ở `pending_release` tới khi chủ xác nhận. (N2) Nợ = `max(0, held_cache_bytes() − hạn mức)`. (N3) Engine **không hoàn byte khi chủ còn giữ tài nguyên GPU**: không lời gọi nào của sổ (cắt, cấp, áp ngân sách) đuổi hay hoàn trả grant mở. Byte của grant mở chỉ rời trạng thái mở do chính chủ: thả `ResourceGrant` khi đối tượng chưa từng tồn tại (L2b); `HeldGrant::begin_release` (vòng đời QĐ-5: hạn mức trả ngay, byte GPU chờ chủ xác nhận và GPU xong); hoặc `commit` (thành mục sống, đuổi được ở lần cắt sau nếu không bị pin).
  - **`trim_cache`** đuổi LRU các mục sống không bị lọc của cache, so `held_cache_bytes()` với hạn mức sau mỗi lần đuổi và dừng khi `≤`. Nó trả `TrimOutcome { evicted, pinned_over_quota }`, với `pinned_over_quota` là nợ N2 (phần ở mục bị pin cộng phần ở grant mở). Sổ không lưu nợ: mỗi lần cắt đo lại. Sau khi grant commit (và pin nhả), lần cắt kế tiếp trả nợ bằng cách đuổi mục sống.
  - **`try_reserve`** cho cache đang nợ: tầng 3 hỏi `MemoryLedger::try_reserve` trên `held` của cache, vốn đã gồm nợ, nên phần thiếu gồm cả nợ lẫn byte mới. `Denied` thì đuổi LRU mục sống không bị lọc của chính cache nếu tổng của chúng đủ bù phần thiếu, rồi hỏi lại một lần; không đủ thì không đuổi gì và trả `Refusal::SoftQuota` mà không để lại grant hay reservation nào (L2a). Nợ của một cache tính vào trần của loại `GpuLayer`, nên cache khác cùng loại có thể bị từ chối ở trần loại; cache đó chỉ đuổi mục của chính nó. Yêu cầu nhóm Khung không qua tầng 3.
  - **`set_budget`** (trần cứng `ResourceBudget`, hoãn tới `apply_budget`, M-8) không sinh nợ của gạch này và không đổi hạn mức của cache. Áp trần thấp hơn không đuổi và không hoàn byte nào; `used` được vượt trần (L1); chỉ cấp mới bị từ chối sau thang của QĐ-4.
  - **Thuộc kế hoạch khung:** đếm nợ vào `FrameStats` (`pinned_over_quota_bytes`, QĐ-12) và hẹn lần cắt trả nợ (cuối khung, khi pin nhả, sau khi grant commit). Sổ tài nguyên chưa có lịch nào gọi `trim_cache`, nên chưa có cận thời gian cho nợ do grant mở; cận "đúng một khung" ở gạch trên chỉ nói về pin.
  - **Test pin:** N1 và N2: `trim_counts_open_grants_toward_the_quota`, `trim_reports_open_grants_and_pins_as_over_quota_debt`, `reference_model` (`resource/ledger/tests.rs`), `check_l2c_cache_held` và `check_trim` trong `ownership_model_with_fault_injection_and_reentrant_filters` (`graphics/texture/ownership_model.rs`). N3 khi cắt: hai test `trim_*` trên (grant mở còn nguyên sau khi cắt); khi trả hạn mức lúc `begin_release`: `releasing_an_open_grant_waits_for_the_owner_and_the_gpu`. `trim_cache`: `trim_evicts_lru_unpinned_entries_down_to_the_quota` cùng hai test `trim_*` trên. `try_reserve`: `one_request_fails_after_eviction_while_other_grants_stay_open` (grant mở tính vào phần thiếu, không bị đuổi; mục bị lọc không bị đuổi), `the_filter_is_asked_when_only_the_kind_limit_is_short` (trần loại, đuổi của chính cache). `set_budget`: `set_budget_is_deferred_until_applied`, và các bước `set_budget`/`apply_budget` của mô hình sở hữu (L2d (3), có grant mở).
- **Tài nguyên bị pin không bao giờ là ứng viên.** (Thay câu cũ "không bao giờ là ứng viên của bước 1..3".)
- **Bất biến PL1 (kiểm trong test):** mọi `TargetRef` trong kế hoạch được encode trỏ tới tài nguyên còn sống đúng thế hệ. `FramePlan::validate()` (thuần CPU, QĐ-7) kiểm PL1 một lần nữa ngay trước encode; vi phạm là lỗi lập trình, không phải đường chạy bình thường.
- **Thiếu chỗ khi mọi thứ ứng viên đều bị pin:** thang nhảy sang bước 5 và 6 cho **yêu cầu mới**: hạ chất lượng hoặc bỏ hiệu ứng (QĐ-10). Không thu hồi pin để lấy chỗ.
- **`R`:** khung đã chọn đường F, P hoặc C (dùng `R` làm đích hoặc nguồn chép) hoặc có pass đọc cảnh **pin `R` cho cả khung**; bước 3 không thả được. Yêu cầu bỏ `R` (trần giảm, `set_budget`) trong lúc đó **hoãn tới đầu khung kế** (cờ `scene_release_pending`); ngoại lệ duy nhất là mất device, khi cả khung bị huỷ (QĐ-5).
- **Phải bỏ thứ đã được kế hoạch dùng (vd. `R` chưa được pin vì kế hoạch còn nháp, hoặc bậc hạ chất lượng đổi cách dựng):** **huỷ kế hoạch và dựng lại một lần** trước encode, ở chế độ không có thứ đó (đường D, backdrop dùng nền tint, QĐ-9), rồi nhả pin của kế hoạch cũ. Tối đa **một** lần dựng lại mỗi khung; lần hai vẫn thiếu thì hạ/bỏ hiệu ứng theo QĐ-10, không lặp. Bộ đếm `plan_rebuilds` trong `FrameStats` (QĐ-12).
- **Sau encode:** không thu hồi gì mà khung đã encode còn dùng cho tới khi khung hoàn tất (thả qua giải phóng chờ, QĐ-5).
- **Kiểm:** T-pin (mục 7): quét cả bốn đường đuổi (trần cứng, hạn mức mềm, cắt pool, cắt theo sự kiện) và ca "nhận tài nguyên nhưng chưa thêm pass".

### QĐ-15 — Chất lượng thực tế trong bản ghi khung, thử lại và khoá cache

**Vấn đề.** Khung 1 thiếu ngân sách nên Glass hạ thành nền tint; khung 2 ngân sách đã đủ, `DisplayList` không đổi, `a = 0` ⇒ đường C giữ kết quả khung trước. Hiệu ứng không bao giờ phục hồi dù tài nguyên đã đủ. Cache lớp (QĐ-11) cũng có thể giữ kết quả hạ chất lượng dưới cùng khoá.

**Quyết định.**
- **Chất lượng thực tế được ghi.** Bản ghi khung (ADR 0017 QĐ-8, mở rộng như QĐ-13) lưu cho **mỗi segment/phần tử hiệu ứng** `quality_used ∈ { Full, Reduced(bậc), Fallback(loại), Skipped }` và `quality_wanted = Full`. Phần tử có `quality_used ≠ Full` là **thiếu chất lượng** (`deficient`).
  - Ô 3D bị hạ mẫu (`Reduced`) hoặc bị bỏ (`Skipped`) cũng được ghi như phần tử thiếu chất lượng, để được thử lại khi ngân sách đổi; nếu không, cảnh đứng yên giữ ảnh 1 mẫu mãi.
- **Bảng đường vẽ khi có phần tử `deficient`** (mọi tổ hợp đều xác định; "đến hạn" = điều kiện thử lại bên dưới):

| Damage (a) | Đến hạn thử lại hoặc ngân sách đổi phù hợp | Đường vẽ |
|---|---|---|
| `a = 0` | không | **C** khi cờ damage rendering bật (ADR 0017 QĐ-9.2) (không vẽ gì; `R` giữ nguyên; `effects_deficient` là đồng hồ đo, **không** đếm `effects_degraded`). Khung có sẵn vẫn xin chỗ lại cho mọi lớp; lớp nào được thì chất lượng của nó đổi ⇒ `a > 0` ⇒ đường P/F |
| `a = 0` | có | thử lại: đánh dấu bounds của các phần tử `deficient` đến hạn là hỏng ⇒ `a > 0` ⇒ đường P/F bình thường (backdrop: vẽ toàn khung, QĐ-9) |
| `a > 0` | không | đường P/F bình thường **với chất lượng theo ngân sách hiện tại**: mọi lớp được xin chỗ lại, kể cả lớp ngoài vùng hỏng; lớp có chất lượng đổi (lên hoặc xuống) được thêm vào vùng hỏng |
| `a > 0` | có | như hàng trên, cộng các phần tử đến hạn vào vùng hỏng |
Đường C **vẫn được phép** khi chưa đến hạn và không có damage; điều bị cấm chỉ là coi `deficient` như "đã đạt chất lượng" (chặn thử lại mãi mãi).
Hạn thử lại chỉ quyết định khi nào **đánh thức** cửa sổ; nó không cấm khung có sẵn thử lại. Lý do: mỗi khung dựng lại cả danh sách rồi mới biết vùng hỏng, nên lúc xin chỗ chưa biết lớp nào nằm ngoài. Đủ ngân sách thì câu trả lời luôn là "có" và không gì đổi.
- **Điều kiện thử lại (đến hạn).** (a) `budget_generation` đổi (`set_budget`, thả tài nguyên, `R` về/đi, kích thước cửa sổ đổi) **và** ước tính chi phí chất lượng `Full` của phần tử vừa `headroom`: thử lại **ngay trong khung do chính sự kiện đó gây ra** (sự kiện đã sinh khung, không thêm đánh thức); (b) quá hạn theo **thời gian**: lần thử `n` cách lần trước `T_RETRY(n) = min(0,5 s × 2^(n−1), 8 s)` (đề xuất, chưa đo), tính theo đồng hồ thật, không theo số khung. Thử lại thất bại (vẫn thiếu) **không** làm khung lỗi, tăng `n`, và đếm `effects_degraded` một lần cho khung có dựng (QĐ-10). **Ngoại lệ:** sau khi khung có `scene_reads` đã lùi khỏi `R`, lần cấp `R` lại chỉ theo hai điều kiện ở QĐ-4 bước 3, kể cả khi `a > 0`. **Ngoại lệ:** bản cơ bản của backdrop (`BackdropPanel`), sau OOM thật và tới khi có `B_eff`, theo luật thử lại của ADR 0019 mục 8.2: không hẹn đánh thức, không sinh khung `QualityRetry`.
- **Cửa sổ đứng yên (idle), không vẽ liên tục.** Khung không được sinh chỉ để thử lại trừ khi có hạn: engine giữ `next_retry_at = min` của mọi phần tử `deficient` và đưa nó vào **cùng hạn đánh thức** mà platform đã dùng (hợp với `next_deadline` của hẹn giờ app, `ControlFlow::WaitUntil`, `platform/mod.rs:418`), nên **không có vòng bận và không có khung giữa các hạn**. Tới hạn: đúng **một** khung `RedrawReason::QualityRetry`, vùng hỏng chỉ gồm các phần tử đến hạn (backdrop thì toàn khung, vì thế tần suất tối đa một khung mỗi `T_RETRY`). **Dừng thử theo hạn sau `N_RETRY_MAX = 6` lần thất bại liên tiếp** (tổng khoảng 23,5 s); sau đó chỉ thử khi `budget_generation` đổi (a). **Bảo trì trả VRAM mà không sinh khung:** lần bảo trì giải phóng chờ (ADR 0014 9.5, QĐ-5) không tự sinh khung. Khi nó làm `budget_generation` đổi và ước tính chi phí `Full` của một phần tử `deficient` nay vừa `headroom`, engine **yêu cầu đúng một khung `QualityRetry`** qua cùng đường đánh thức (không vòng bận), tối thiểu cách lần thử trước `T_RETRY(1) = 0,5 s`; nếu chưa đủ 0,5 s thì hẹn `next_retry_at` tại mốc đó. Thử lại do bảo trì **không** tăng `n` của lịch theo hạn nhưng mỗi lần thất bại đặt lại khoảng cách tối thiểu `0,5 s`, nên không có vòng "trả VRAM → thử lại thất bại → bảo trì" nhanh hơn 2 lần mỗi giây. Nếu bảo trì không đổi `budget_generation` hoặc vẫn không đủ chỗ thì không yêu cầu khung nào.
- **Khung thử không gửi được** (bề mặt mất, khung bị từ chối vì ngân sách): tính là một lần thử thất bại, dù khung không cho biết lớp có vừa hay không. Phần tử đến hạn tăng `n`; phần tử được thử vì ngân sách đổi (a) thì lịch chạy lại từ `n = 0`. Vì vậy hẹn thử lại không ngừng sau một khung hỏng, và khung cứ hỏng mãi cũng chỉ được xin thêm tối đa 6 lần theo lịch, không thành vòng bận.
- **Khoảng giữ mức thấp (chỉ cửa sổ).** Ngân sách sát mép và lớp trước đổi cỡ mỗi khung thì lớp sau lúc có chỗ lúc không, nên bị nháy dù đứng yên. Vì vậy lớp vừa xuống mức thấp hơn (từ đủ xuống thiếu, hay từ một nấc hiệu ứng xuống nấc thấp hơn) giữ mức đó ít nhất `T_RETRY(1) = 0,5 s`: trong lúc đó nó không xin mức cao hơn, nhưng vẫn có thể xuống thêm (khoảng giữ bắt đầu lại). Đổi lại, lớp đẹp lại chậm hơn tối đa 0,5 s, và khi lớp trước cứ đổi cỡ mãi thì lớp sau vẫn đổi mức, tối đa một lần lên mỗi 0,5 s.
  - Lịch của lớp chạy lại từ lượt đầu lúc nó xuống mức, nên hẹn thử đầu tiên rơi lúc hết khoảng giữ: cửa sổ đứng yên thức đúng một lần và lớp đẹp lại nếu có chỗ. Khung bắt đầu trước lúc đó mà gửi sau lúc đó chưa phải một lần thử.
  - Khoảng giữ chỉ chặn mức cao hơn, không đẩy lớp xuống thấp hơn: chuỗi hiệu ứng đổi sang thang ngắn hơn thì lớp vẫn xin target nội dung.
  - `budget_generation` đổi và chi phí `Full` vừa `headroom` (điều kiện (a), cách lần thử trước ít nhất 0,5 s) thì hết khoảng giữ ngay.
  - Lớp nhận theo thứ tự trong danh sách: chèn hay bỏ một lớp phía trước thì lớp khác có thể bị giữ, tối đa 0,5 s.
  - Ảnh của `OffscreenRenderer` không có khoảng giữ: nó chỉ tuỳ danh sách và ngân sách, không tuỳ ảnh vẽ trước đó.

**Cửa sổ ẩn/thu nhỏ:** không thử theo hạn (ADR 0017 Q8). Mọi phần tử hết `deficient` ⇒ xoá hạn.
- **Khoá cache phản ánh chất lượng THỰC TẾ đã sản xuất, không chỉ chất lượng dự kiến.** `LayerKey` (QĐ-11) thêm `quality` (độ phân giải xử lý, phương án lùi). Hai quy tắc: (1) **tra cứu** dùng chất lượng bộ lập kế hoạch định dùng theo ngân sách hiện tại; (2) **ghi** mục cache dùng chất lượng mà pass **thật sự đã chạy** (`quality_used` ở bản ghi khung), lấy sau khi kế hoạch được chốt, kể cả khi kế hoạch bị huỷ-dựng-lại hạ chất lượng giữa chừng (QĐ-14) hoặc một pass bị bỏ. Mục không bao giờ được ghi dưới khoá `Full` nếu pass tạo ra nó không chạy ở `Full`. Hệ quả: dự kiến `Full` nhưng thực tế `Reduced` ⇒ mục nằm dưới khoá `Reduced`, lần tra `Full` sau trượt. Bộ lập kế hoạch chọn chất lượng theo ngân sách **trước**, rồi mới tra cache: ngân sách đủ lại thì chọn `Full`, khoá khác khoá `Reduced`, nên tra trượt và dựng lại. Mục cache hạ chất lượng không bao giờ thoả yêu cầu `Full`. Cache kết quả backdrop cũng theo luật này.
- `FrameStats` (QĐ-12) thêm `effects_deficient` (số phần tử thiếu chất lượng cuối khung), `effects_retried`, `plan_rebuilds` (QĐ-14).
- **Kiểm:** T-degrade (mục 7).
- **Trạng thái:** đã nối cho lớp (`Primitive::Layer`) trên native: lịch theo từng lớp ở `gpu/retry/book.rs`, nối vào bộ vẽ ở `gpu/retry/frame.rs`, chất lượng thực tế của lớp ở `damage/quality.rs`, hẹn đánh thức ở `platform/maintenance.rs`. Test dùng ngân sách giả và đồng hồ ảo; chưa kiểm trên cửa sổ thật hay với OOM thật. Lớp không vừa kể cả khi bỏ `R` thì `R` ở lại (ngoại lệ ở ADR 0017 QĐ-9.1), nên khung `a = 0` còn lớp thiếu vẫn đi C. Lớp chỉ vừa khi bỏ `R` thì `R` bị thả và khung vẽ lại đủ. Chưa nối: ô 3D, Blur, Glass, cache lớp, bộ đếm `effects_deficient`/`effects_retried`, và web khi kết quả khung về trễ (ADR 0018 QĐ-9).

## 4. API Rust đề xuất — **ĐỀ XUẤT, CHƯA FREEZE**

### 4.1 Nội bộ (`pub(crate)`)

Phần `resource/` dưới đây theo cài đặt sổ tài nguyên; chưa có người gọi ngoài test; tầng 2 thêm ở
G2.5 nếu M-4 được duyệt.

```rust
// resource/table.rs — dữ liệu thuần
pub(crate) struct ResourceTable<T> { /* như ImageTable, không max_bytes */ }
impl<T> ResourceTable<T> {
    pub(crate) fn new(context: u64) -> Self;   // id bộ vẽ (`next_renderer_id`), hoặc id sổ cho bảng mục của sổ
    pub(crate) fn insert(&mut self, value: T) -> Result<RawHandle, Error>;   // Budget nếu hết index
    // Dành ô trước việc không đảo ngược; chỗ dành mang id của bảng, chỉ bảng đó nhận.
    pub(crate) fn reserve_slot(&mut self) -> Result<SlotReservation<T>, Error>;
    pub(crate) fn reserve_guarded(&mut self) -> Result<ReservedSlot<'_, T>, Error>; // trả ô khi bị thả
    pub(crate) fn insert_reserved(&mut self, slot: SlotReservation<T>, value: T) -> RawHandle;
    pub(crate) fn cancel_reservation(&mut self, slot: SlotReservation<T>);
    pub(crate) fn retire_reserved(&mut self, slot: SlotReservation<T>) -> RawHandle;
    pub(crate) fn get(&self, handle: RawHandle) -> Result<&T, Error>;         // InvalidHandle
    pub(crate) fn get_mut(&mut self, handle: RawHandle) -> Result<&mut T, Error>;
    pub(crate) fn remove(&mut self, handle: RawHandle) -> Result<Removed<T>, Error>; // giá trị + revision
    pub(crate) fn reserve_revision(&self) -> Result<(), Error>;               // QĐ-13, bão hoà
    pub(crate) fn bump_revision(&mut self, handle: RawHandle) -> Result<u64, Error>; // QĐ-13
    pub(crate) fn revision(&self, handle: RawHandle) -> Result<u64, Error>;
}

// resource/ledger.rs — dữ liệu thuần
pub(crate) enum ResourceKind { AppTexture, SceneTarget, LayerCache, ViewportTarget,
                               EffectTransient, MsaaAttachment, Readback, Atlas }
pub(crate) enum Retention { Frame, Explicit, Retained(EngineCache) } // QĐ-3: Khung / tường minh / Giữ lại
pub(crate) struct ReserveRequest { kind, retention, gpu, cpu_scratch }
pub(crate) trait Evictable { fn can_evict(&self, id: ResourceId) -> bool; } // QĐ-14; gọi ngoài khoá của sổ
pub(crate) struct ResourceLedger { /* held/reserved/pending theo kind, budget, bảng mục */ }
impl ResourceLedger {
    /// Tất cả hoặc không: tầng sau từ chối ⇒ tầng trước hoàn trả trong cùng lời gọi (QĐ-4).
    pub(crate) fn try_reserve(&mut self, request: ReserveRequest, pins: &dyn Evictable)
        -> Result<ResourceGrant, Refusal>;
    pub(crate) fn trim_cache(&mut self, cache: &EngineCache, pins: &dyn Evictable)
        -> TrimOutcome;                                         // { evicted, pinned_over_quota }
    pub(crate) fn held_cache(&self, cache: &EngineCache) -> u64; // `held` L2c của cache
    pub(crate) fn id(&self) -> LedgerId;                       // chủ gắn với sổ so trước mọi thao tác
    pub(crate) fn take_evictions(&mut self) -> Vec<Eviction>;  // mỗi mục mang phiếu
    // Vòng đời giải phóng có xác nhận của chủ (QĐ-5): huỷ trả phiếu; chủ thả đối tượng rồi nộp phiếu.
    pub(crate) fn begin_release(&mut self, id: ResourceId, last_submit: u64)
        -> Result<ReleaseTicket, Error>;
    pub(crate) fn confirm_released(&mut self, ticket: ReleaseTicket)
        -> Result<(), Rejected<ReleaseTicket>>;                // sai sổ: trả lại phiếu
    pub(crate) fn note_completed(&mut self, epoch: u64, submit: u64);
    pub(crate) fn complete_up_to(&mut self, epoch: u64, submit: u64) -> u64; // bảo trì; device cũ: bỏ
    pub(crate) fn maintain(&mut self) -> u64;
    pub(crate) fn device_lost(&mut self) -> u64;               // không xoá sổ mục chủ còn giữ
    pub(crate) fn epoch(&self) -> u64;
    pub(crate) fn held(&self, kind: ResourceKind) -> u64;
    pub(crate) fn reserved(&self) -> u64;
    pub(crate) fn pending_release(&self) -> u64;
    pub(crate) fn used(&self) -> u64;                           // held + reserved + pending_release
}
/// Đối tượng GPU chưa tồn tại. Bị thả (hoặc `abort_before_object`) ⇒ hoàn trả mọi tầng (QĐ-4 (L2b)).
#[must_use] pub(crate) struct ResourceGrant { /* tầng 1, CPU tạm, tầng 3, thế hệ device, ô đã dành */ }
impl ResourceGrant {
    pub(crate) fn object_created(self) -> HeldGrant;           // ngay khi đối tượng tồn tại
    pub(crate) fn abort_before_object(self);
}
/// Đối tượng GPU đã tồn tại: không `Drop`, không hoàn trả; cả hai lối ra không thể lỗi.
#[must_use] pub(crate) struct HeldGrant { /* như trên */ }
impl HeldGrant {
    pub(crate) fn commit(self) -> ResourceId;                  // mọi kết quả GPU của lần tạo
    pub(crate) fn begin_release(self, last_submit: u64) -> ReleaseTicket;
}
pub(crate) enum Refusal { RendererBudget, SoftQuota, TableFull } // DeviceBudget: G2.5, nếu M-4

// gpu/targets.rs — thay gpu/viewport.rs
pub(crate) struct TargetPool { /* mục theo (size, format, samples, usage) + mục bền theo owner */ }
// gpu/plan.rs — FramePlan, PassDesc, kiểm thuần CPU (QĐ-7)
```

### 4.2 Công khai (cộng thêm)

```rust
// resource/mod.rs — struct đã #[non_exhaustive]
// ResourceStats { …,
//     textures: u64, texture_bytes: u64,          // ADR 0013 QĐ-11
//     pending_release_bytes: u64,                 // QĐ-5
//     gpu_layer_bytes: u64,                       // đã có: byte của MỌI texture trong pool target (lớp, viewport, attachment, R), đang dùng hay rảnh
//     transient_peak_bytes: u64 }                 // đỉnh nhóm Khung của khung gần nhất
// Diagnostics { …, images_skipped: u64, effects_degraded: u64, effects_skipped: u64 }

// Không thêm biến thể CacheKind (QĐ-4).
```

- `viewport_textures` và `viewport_textures_created` của `ResourceStats` (`resource/mod.rs:141-144`) giữ nguyên nghĩa (đếm target loại `ViewportTarget`).

---

## 5. Phá API và di chuyển

**Không phá:** mọi thay đổi công khai là trường mới của struct `#[non_exhaustive]`.

**Đổi hành vi** (ghi `docs/RELEASE_NOTES.md`, thủ tục như ADR 0017 mục 5):
1. **Pixel viewport bán trong suốt** đổi (sửa lỗi `a²`, QĐ-8), sau khi T-α xác nhận.
2. **Byte chờ trả** tính vào ngân sách lâu hơn (QĐ-5; ADR 0014 6.3 (ii)) nếu M-3 được duyệt.
3. **Một submit mỗi khung** thay vì một submit mỗi lớp. Không đổi pixel; có thể đổi thời điểm và độ trễ (đo).
4. **Mục rảnh của pool sống tới `N_IDLE` khung hoặc `T_IDLE`** (trong hạn mức `GpuLayer`) thay vì thả cuối khung: `ResourceStats::gpu_bytes_held` có thể cao hơn trong khung ngay sau khi viewport biến mất.
5. **Khung có backdrop luôn vẽ toàn khung** khi có damage (QĐ-9), và đi qua `R` kể cả khi cờ damage rendering tắt (9.2 điểm 2).
6. **Surface không sRGB** được vẽ qua view sRGB hoặc pass mã hoá (QĐ-8): màu trên các surface đó đổi (sửa lỗi có sẵn, chưa kiểm). Alpha mode chọn theo thứ tự cố định thay vì "mode đầu tiên".

---

## 6. Bộ nhớ và hiệu năng

### 6.1 Bộ nhớ (số tính, 4 B/px trừ khi ghi khác; không phải số VRAM driver cấp)

| Target | 1920×1080 | 2560×1440 |
|---|---|---|
| `R` / texture cảnh | 7,91 MiB | 14,06 MiB |
| Attachment MSAA 4x cỡ cửa sổ | 31,64 MiB | 56,25 MiB |
| Cặp ping-pong blur toàn màn hình, độ phân giải đầy đủ | 15,82 MiB | 28,13 MiB |
| Cặp ping-pong blur toàn màn hình, 1/2 mỗi cạnh | 3,96 MiB | 7,03 MiB |
| Cặp ping-pong blur toàn màn hình, 1/4 mỗi cạnh | 0,99 MiB | 1,76 MiB |
| Như trên với `Rgba16Float` | gấp đôi | gấp đôi |

- Ví dụ "bảng kính" ở 1440p, profile `Balanced` (hạn mức `GpuLayer` 64 MiB, ADR 0017 QĐ-12):
  - Nhóm Giữ lại (chịu `GpuLayer`): `R` 14,06 + cache 4 bảng 600×400 dp ở 1,5x (mỗi bảng 900×600×4 = 2,06 MiB, cộng 8,24) = 22,30 MiB, cộng mục rảnh của pool nếu có. Vừa hạn mức. Hạn mức chia giữa các cache `GpuLayer` theo trọng số và sàn (ADR 0017 QĐ-12.2), nên phần của từng cache nhỏ hơn 64 MiB.
  - Nhóm Khung (chỉ trần cứng): tạm blur 1/4 ≤ 2 MiB; MSAA 4x cỡ cửa sổ 56,25 MiB nếu bật. Không vào `GpuLayer`. MSAA 4x **không** vừa nếu bị tính vào `GpuLayer`; đó là một lý do nữa để nhóm Khung chỉ chịu trần cứng.

### 6.2 Hiệu năng — mục tiêu đo được (chưa đo)

| Chỉ số | Mục tiêu | Ghi chú |
|---|---|---|
| Dựng `FramePlan` cho khung 1.000 primitive không hiệu ứng | ≤ 0,05 ms CPU p95 | máy dev; bộ đếm `passes = 1` (tất định) |
| Khung không hiệu ứng sau kế hoạch khung so với trước | p95 không xấu hơn 5% (ngưỡng nhiễu đề xuất của ADR 0017 mục 6) | máy dev, có giám sát |
| Số submit mỗi khung có `M` viewport | 1 (trước: `1 + M`) | tất định |
| Pool viewport, 60 khung, kích thước lặp theo chu kỳ `p` khung (`p` = 1, 2, 3, 5, 60), hạn mức `GpuLayer` đủ và hạn mức thiếu | `targets_created` **bằng** giá trị của mô hình tham chiếu CPU (cùng `N_IDLE`, `T_IDLE` với đồng hồ giả, cùng hạn mức). Với hạn mức đủ và `p ≤ N_IDLE + 1`: bằng số kích thước khác nhau. Với `p > N_IDLE + 1`, hoặc hạn mức thiếu: lớn hơn, đúng số mô hình tính, và `reserve_denied` của cache khớp mô hình (tất định) | CPU/lavapipe |

Ngân sách ms của từng hiệu ứng (blur, backdrop, glass, refraction) là mục tiêu của từng gói việc, không phải của hạ tầng.

---

## 7. Kiểm chứng

| # | Test | Loại |
|---|---|---|
| T-α | Offscreen, nền cha đục: (1) viewport nền trong suốt chứa hình `α = 0,5` (xác nhận `a²` hiện tại); (2) nền viewport `α = 0,5`; (3) glyph mặt nạ và glyph màu trong viewport và vẽ trực tiếp; (4) tint alpha của blit < 1; (5) `α = 0` ⇒ RGB = 0; (6) `Image` đọc về là alpha thẳng đúng `offscreen.rs:98`. So giá trị tính theo công thức; ngưỡng từ phân tích lượng tử hoá từng ca. Chạy **trước** khi sửa | GPU lavapipe |
| T-plan | Dựng kế hoạch từ display list mẫu: phát hiện đọc trước ghi, đọc-ghi cùng target, `Load` sau `Discard`, resolve sai, pipeline không khớp attachment; khoảng sống và đỉnh tạm đúng; khung không hiệu ứng cho đúng một pass lên `Surface` | CPU |
| T-ledger | **Mô hình tham chiếu (mô hình hoá cả đuổi, bảo trì và nhiều grant mở cùng lúc; KHÔNG so snapshot trước/sau lời gọi):** một cài đặt ngắn, hiển nhiên đúng, của ba tầng (số nguyên, không tối ưu) chạy song song với `ResourceLedger` trên chuỗi thao tác sinh bởi xorshift có seed (không thêm dependency, ADR 0017 9.1 Q7): `try_reserve` ở mọi nhóm và loại, `commit`, thả `ResourceGrant` không commit, tiêm lỗi cấp phát sau khi cấp, `begin_release`, `complete_up_to`, `set_budget` giảm/tăng (hoãn), đổi hạn mức `GpuLayer`, mất device. Sau **mỗi** thao tác: trạng thái hai bên bằng nhau từng byte; (L1) `used ≤ max_gpu_bytes` ngay sau mỗi lần cấp; (L2) kiểm **theo grant** và theo **đẳng thức sổ**: mô hình áp cùng chuỗi thao tác kể cả đuổi (cài đặt báo tập `E` đã đuổi, mô hình kiểm `E` hợp lệ: không bị pin, đúng thứ tự thang và LRU) và bảo trì, rồi so từng byte với cài đặt; kiểm L2a (yêu cầu thất bại: tổng reservation không tăng, không grant mở mới), L2b (thả grant đang mở: chỉ trừ phần của nó ở cả ba tầng, grant khác nguyên vẹn), L2c (đẳng thức sau mọi thao tác, `held` cache = tài nguyên sống + tier3 của grant mở), L2d (chỉ ba loại biến động), L2e (`used` không tăng); (L3) khi không còn grant mở: `reserved = 0`. Ca cố định: hai grant mở cùng lúc không cùng vượt trần; **bảo trì giải phóng `pending_release` ngay trong lúc cấp phát (bước 4) rồi yêu cầu vẫn thất bại**; **nhiều grant mở, một grant thất bại sau khi đuổi**; tầng 3 từ chối sau khi tầng 1 đã cấp ⇒ tầng 1 hoàn trả; thang từ chối đúng thứ tự (gồm thả `R` trước khi bỏ primitive); nhóm Khung không chạm `MemoryLedger`; B-1 của ADR 0014 9.5 (nếu M-4) | CPU |
| T-table | Chuyển toàn bộ test bảng của `graphics/image.rs:549-650` sang `ResourceTable`; `content_revision` tăng đơn điệu, không đổi khi thao tác thất bại | CPU |
| T-pool | Tái dùng theo khoá đầy đủ; mục bền không bị lấy làm mục tạm; `N_IDLE` và `T_IDLE` (đồng hồ giả), cắt theo hạn mức khi hạn mức giảm và khi về 0 (ADR 0017 Q8); byte theo định dạng và số mẫu; không đếm trùng; `targets_created` khớp mô hình tham chiếu (6.2) | CPU + GPU lavapipe |
| T-revision | **(Pending → Ready/Failed, `DisplayList` không đổi, V16 của ADR 0013)** `update_texture` hợp lệ: khung kế `a > 0` ngay lúc `Pending`, ảnh mới đúng oracle; `Ready` không đổi revision và không sinh `a > 0` hay khung; `Failed` ⇒ +1, `a > 0` cho vùng ảnh, một khung được yêu cầu khi cửa sổ đứng yên, mục cache có tập phụ thuộc chứa handle đó ⇒ miss; lỗi CPU ⇒ revision và `resource_damage_rects` không đổi. Cùng `TextureHandle`, cùng `Arc<DisplayList>`, chỉ `update_texture` giữa hai khung: offscreen `with_retained_target`, `R` Hợp lệ trước lần cập nhật ⇒ bộ chọn đường thấy `a > 0` và không chọn C; `resource_damage_rects > 0`; ép lần lượt đường F và P ⇒ ảnh bằng oracle vẽ toàn khung (`max_channel_diff == Some(0)`). Như trên với `destroy_texture` (pixel về nền, `images_skipped`) và ảnh trong viewport. Với cache hiệu ứng: mục cache có tập phụ thuộc đổi revision ⇒ miss | GPU lavapipe |
| T-backdrop | Khung có backdrop và `a > 0` ⇒ vẽ toàn khung lên `R` (`backdrop_full_redraws` tăng, không đi P); `a = 0` ⇒ C khi cờ damage rendering bật và `R` Hợp lệ, cờ tắt ⇒ F (ADR 0017 QĐ-9.2); không có `R` vì thiếu ngân sách ⇒ D, nền tint, `effects_skipped` tăng | CPU (bộ chọn đường) + GPU lavapipe |
| T-key | **Chất lượng thực tế trong khoá:** kế hoạch dự kiến `Full`, ép một lần huỷ-dựng-lại hạ xuống `Reduced`: mục ghi dưới khoá `Reduced`, tra `Full` ở khung sau trượt và dựng lại `Full` (kiểm bằng ảnh). Ép trùng hash `LayerKey` qua móc test ⇒ không trúng nhầm (so đủ trường); transform khác một phần pixel ⇒ miss | CPU |
| T-surface | Hàm chọn định dạng và alpha mode trên capabilities giả: có/không biến thể sRGB, mọi tổ hợp alpha mode; pass `PostMultiplied` chia alpha đúng công thức, `α = 0` ⇒ RGB = 0 | CPU + GPU lavapipe (pass) |
| T-viewport | Golden viewport hiện có giữ nguyên sau khi chuyển viewport sang `FramePlan` (trừ ca bán trong suốt, đổi có chủ đích sau hợp đồng alpha) | GPU lavapipe |
| T-pin | **Chèn lỗi** thiếu ngân sách ở mọi điểm của quá trình dựng `FramePlan` (lần cấp thứ k thất bại, k quét hết), với `LayerCache` và `R` đầy; chạy **riêng cho từng đường đuổi** (trần cứng, hạn mức mềm `Denied` ở tầng 3, cắt pool khi hạn mức giảm, cắt theo sự kiện) và với ca mục đã **nhận (acquire/lookup) nhưng chưa có pass**; thử cố đuổi mục pin ⇒ không chọn được (kiểm bằng cấu trúc), nợ `pinned_over_quota_bytes` trả ở cuối khung: kiểm PL1 sau mỗi khung; không pass nào đọc target đã thả; khung ra bằng ảnh tham chiếu CPU của phương án lùi; huỷ-và-dựng-lại tối đa một lần; bất biến L1..L3; mất device giữa chừng không panic. Thêm ca: `set_budget` giảm giữa dựng kế hoạch ⇒ thả `R` hoãn tới đầu khung kế | GPU lavapipe + CPU |
| T-degrade | **(a) `a = 0`, chưa đến hạn, ngân sách chưa đổi:** khung 1 thiếu ngân sách (Glass nền tint), các khung sau cùng `DisplayList`, `a = 0`, chưa tới `T_RETRY`: **đi đường C** (không pass nào dựng, `R` không đổi, `passes = 0`), `effects_deficient` giữ nguyên, `effects_degraded` **không** tăng ở khung C; **(b)** tới hạn (đồng hồ giả): đúng một khung `QualityRetry`, vùng hỏng chỉ gồm phần tử đến hạn; **(c)** cửa sổ idle: 60 s đồng hồ giả không sự kiện, tối đa `N_RETRY_MAX = 6` khung, hạn đánh thức đúng bằng `next_retry_at`, không khung nào ngoài hạn, 0 khung khi cửa sổ ẩn; **(e)** bảo trì trả VRAM giữa các khung (đồng hồ giả, không sự kiện): đúng một khung `QualityRetry` sau tối thiểu 0,5 s, không khung nào nếu chưa đủ chỗ; **(d)** khung 1 thiếu ngân sách, khung 2 `budget_generation` đổi và đủ chỗ, `a = 0`: khung 2 **phải** dựng lại `Full` (ảnh bằng tham chiếu `Full`, `effects_deficient = 0`). Quét mọi bậc (`1/2`, `1/4`, `1/8`, bỏ), kiểm lịch thử lại (T_RETRY, gấp đôi, đặt lại khi `budget_generation` đổi). **Mô hình tham chiếu ngẫu nhiên:** chuỗi khung với ngân sách ngẫu nhiên (PRNG tự viết, seed cố định): ảnh khung có cache bằng ảnh khung không cache; ảnh sau khi ngân sách đủ bằng ảnh dựng từ đầu | GPU lavapipe + CPU |
| T-oracle | Mỗi hiệu ứng có ảnh tham chiếu CPU và dung sai riêng | CPU + GPU lavapipe |
| T-lifecycle | 1.000 vòng tạo/thả target và texture: sổ về 0 sau bảo trì; mất device giữa chừng không panic | GPU lavapipe |

Mỗi tệp test GPU mới thêm đúng một dòng `GPU_TESTS`. Test GPU chạy tuần tự.

---

## 8. Rủi ro

- **R-1** Một submit mỗi khung đổi thời điểm GPU bắt đầu làm việc; độ trễ trình bày có thể tăng ở cảnh nhiều viewport. Giảm: đo trước/sau ở kế hoạch khung; cho phép chia nhóm submit nếu số đo đòi.
- **R-2** `PendingRelease` làm ngân sách "đầy" lâu hơn, ứng dụng đặt trần sát bị từ chối sớm hơn. Giảm: bảo trì có tiến độ (ADR 0014 9.5); `pending_release_bytes` công khai.
- **R-3** Hợp đồng alpha đổi mọi shader một lần; sai một shader làm lệch màu khó thấy. Giảm: T-α trước, oracle công thức, golden xem từng ảnh.
- **R-4** `R` + chép mỗi present tốn băng thông, nhất là 4K trên iGPU (ADR 0017 R-3). Giảm: `R` chỉ tồn tại theo quy tắc QĐ-9; đo.
- **R-5** Khung có backdrop luôn vẽ toàn khung khi có damage (QĐ-9), nên giao diện kính có con trỏ nhấp nháy hay hoạt ảnh nhỏ mất lợi ích của damage rendering. Giảm: bộ đếm `backdrop_full_redraws` cho biết mức thiệt; vẽ một phần chỉ làm sau khi đủ ba điều kiện của QĐ-9 (thuật toán chính xác đã duyệt, oracle, số đo).
- **R-6** Hạn mức mềm và trần cứng tương tác khó đoán khi cửa sổ ẩn (cache bị thu hồi, khung sau đắt). Giảm: `MemoryStats` đếm thu hồi; số đo khung đầu sau khi hiện lại.
- **R-7** Viết lại `ViewportPool` thành `TargetPool` chạm `gpu/draw.rs` cùng lúc với các gói việc của ADR 0017 (R0-PROFILE, E-D1, E-D3) và `gpu/viewport.rs` mà R0-MEM vừa sửa. Giảm: một làn mã tuần tự cho `gpu/draw.rs` (thứ tự ở 1.6); kế hoạch khung rebase sau R0-MEM và giữ nguyên hành vi sổ của pool viewport.

---

## 9. Đối chiếu và sửa đổi cho ADR khác

### 9.1 ADR 0014 (freeze phần G3, mục 5)

- 5.1 G3-1..G3-6 giữ nguyên; G3-6 được trả lời bằng danh sách trường ở 4.2 và ADR 0013 QĐ-11.
- 5.2 "`TextureHandle`, `ImageHandle` dùng chung bảng" sửa thành QĐ-2 (ImageHandle giữ chữ ký, không dùng trong API mới).
- 4.6 "Không có bộ đếm thứ hai": cài bằng QĐ-4 (bỏ `ImageTable.max_bytes`).
- 9.4 H1–H5 và 9.5 là cơ chế của QĐ-5 và tầng 2 của QĐ-4, **chỉ khi** M-3, M-4, M-9 được xác nhận (chưa quyết, mục 1.6). ADR này không đổi các điểm đó. Định nghĩa `used` của QĐ-4 cho cùng giá trị với `used = reserved + pending_release` của ADR 0014 9.5.

### 9.2 Sửa đổi ADR 0017

ADR 0015 là văn bản ghi nhận thay đổi; ADR 0017 chỉ thêm dòng trỏ ("QĐ-… được sửa bởi ADR 0015 mục 9.2, điểm …") (Q13). Điểm 1, 2, 3, 5 được chấp nhận (Q10); điểm 4 có thể để tới ADR con của E-C*; điểm 6 đi cùng QĐ-15.

| # | Chỗ trong ADR 0017 | Sửa đổi | Phần của ADR này phụ thuộc | Lý do |
|---|---|---|---|---|
| 1 | QĐ-8 (bản ghi khung trước, diff) | Bản ghi lưu thêm `(TextureHandle, content_revision, biên pixel)` cho mỗi quad ảnh; đầu khung, biên của mọi texture có revision đổi được cộng vào damage kể cả khi segment không đổi | QĐ-13, ADR 0013 QĐ-6 | `update_texture` giữ handle và `Arc<DisplayList>`, diff hiện tại giữ pixel cũ |
| 2 | QĐ-8 (bảng "vẽ toàn khung khi"), QĐ-9.1 (hàng "Tắt cờ damage rendering"), QĐ-9.2 (bộ chọn đường) | (a) Thêm hàng "khung có phần tử backdrop và `a > 0`". (b) `R` cũng tồn tại khi cờ tắt nhưng có pass đọc cảnh trong `K_SCENE` khung gần nhất; hàng "Tắt cờ" chỉ đưa `R` về Vắng khi không còn pass đọc cảnh. (c) Khung có backdrop không đi D (trừ phương án lùi khi không có `R`); cờ tắt + backdrop ⇒ F. (d) `R` là target `SceneTarget` của `TargetPool` | QĐ-9 | Q5: backdrop đọc cảnh, surface không đọc được |
| 3 | QĐ-12 (danh sách loại `GpuLayer`) | `GpuLayer` gồm **mọi** texture engine giữ qua khung: `R`, texture lớp và cache hiệu ứng, mục rảnh của pool **mọi** loại target (không chỉ viewport). Bộ nhớ làm việc của khung (target tạm, MSAA, đọc về) chỉ chịu trần cứng, như QĐ-12.3 bước 3 đã nói cho texture viewport. Không thêm `CacheKind` | QĐ-3, QĐ-4 | Điểm này chỉ làm rõ: "texture lớp E-C" và "texture viewport giữ qua khung" đã có trong QĐ-12; phần mới là mục rảnh của target hiệu ứng. Khớp cách R0-MEM xử lý pool viewport, không đòi R0-MEM sửa |
| 4 | 7.6 E-C1..E-C6 | Dùng `TargetPool`, `FramePlan`, `LayerKey` của ADR này; E-C2 "pool texture gắn danh tính" là `TargetOwner::Viewport/Layer`, không phải pool mới; FX15 (Effect Caching) và E-C1/E-C6 là **cùng** gói việc | QĐ-7, QĐ-11 | Một hạ tầng đích vẽ (Q2). 7.6 đã ghi "mỗi gói việc cần ADR con", nên điểm này có thể để tới ADR con thay vì sửa 0017 |
| 5 | QĐ-10 ("Không dùng MSAA", lập luận trùng khít) | Thêm: khi MSAA bật, **không** khẳng định trùng khít; MSAA bật ⇒ không đi đường P cho tới khi oracle của E-D3 chạy với MSAA qua | QĐ-10 | "Vẫn trùng khít vì resolve là trung bình theo pixel" là một khẳng định chưa kiểm |
| 6 | QĐ-8 (bản ghi khung trước) | Bản ghi lưu thêm `quality_used` cho mỗi phần tử hiệu ứng; đường C (damage 0) **vẫn dùng được khi chưa đến hạn thử lại và không có damage**; chỉ cấm coi phần tử thiếu chất lượng là đã đạt (chặn thử lại mãi); lịch thử lại theo `budget_generation` và `T_RETRY` (đồng hồ, không theo số khung) | QĐ-15 | Hiệu ứng hạ chất lượng không phục hồi khi ngân sách đã đủ |

**Đồng bộ với R0-MEM.** R0-MEM cài `MemoryLedger` đúng ADR 0017: pool viewport là cache `pavo.viewport_pool` loại `GpuLayer`, có test. Các điểm 1, 2, 4, 5 không chạm mã đó. Điểm 3 khớp hành vi của nó. R0-MEM không cần đổi vì ADR này; kế hoạch khung sau đó mở rộng cách gắn sổ cho mọi loại target.

---

## 10. Các câu hỏi đã quyết

| # | Câu hỏi | Quyết định |
|---|---|---|
| Q1 | Freeze nguyên tắc G3 (ADR 0014 mục 5) theo QĐ-1..QĐ-6 | Đồng ý |
| Q2 | Một hạ tầng đích vẽ dùng chung cho viewport, `R`, cache lớp E-C, FX1–FX15 (QĐ-7); cấm đường vẽ riêng cho từng hiệu ứng | Đồng ý |
| Q3 | Hợp đồng alpha premultiplied tuyến tính bên trong, đổi ở biên (QĐ-8, gồm surface không sRGB và alpha mode); áp sau T-α, trước shader mới | Đồng ý |
| Q4 | Định dạng trung gian: định dạng sRGB 8 bit của đích ở Beta; `Rgba16Float` cho chuỗi blur chỉ khi thấy dải màu | Đồng ý; xem QĐ-10 về việc bật cho `Backdrop` |
| Q5 | `R` của ADR 0017 là texture cảnh của backdrop; quy tắc tồn tại với `K_SCENE = 60`; khung có backdrop và damage vẽ toàn khung (QĐ-9) | Đồng ý; số 60 chốt bằng đo |
| Q6 | Một sổ ba tầng với `used = held + reserved + pending_release`, cấp tất cả hoặc không, hoàn trả mọi tầng (QĐ-4); nhóm Khung chỉ chịu trần cứng, nhóm Giữ lại chịu thêm `GpuLayer` | Đồng ý |
| Q7 | Không hiệu ứng nào làm khung lỗi; thang hạ chất lượng rồi phương án lùi, đếm `effects_degraded`/`effects_skipped` (QĐ-6, QĐ-10) | Đồng ý |
| Q8 | Mục rảnh của pool: hạn mức `GpuLayer`, `N_IDLE = 2` khung, `T_IDLE = 1 s` (QĐ-5; đổi hành vi nhỏ) | Đồng ý; chốt bằng bộ đếm và số đo |
| Q9 | Phương án lùi nếu bác M-3 (trả ngay khi thả, ghi "không có cận") | Chỉ dùng nếu M-3 bị bác |
| Q10 | Các sửa đổi ADR 0017 ở mục 9.2 (từng điểm) | Đồng ý điểm 1, 2, 3, 5; điểm 4 có thể để tới ADR con của E-C* |
| Q11 | Không compute shader cho hiệu ứng ở giai đoạn này (QĐ-10) | Đồng ý |
| Q12 | Chấp nhận 0013 và 0015 cùng một gói | Đồng ý |
| Q13 | Hình thức ghi nhận sửa ADR 0017 (mục 9.2): ADR 0015 ghi nhận và ADR 0017 thêm dòng trỏ, hay ADR riêng | ADR 0015 ghi nhận, ADR 0017 thêm dòng trỏ |
| Q14 | Thứ tự triển khai ở 1.6 (R0-MEM → R0-PROFILE → sổ tài nguyên song song → G2.5 → G3 → kế hoạch khung trước E-D3) | Đồng ý |
| Q15 | Pin tài nguyên theo khung, huỷ và dựng lại kế hoạch tối đa một lần, thả `R` hoãn tới khung sau (QĐ-14); ghi chất lượng thực tế; đường C vẫn dùng khi chưa đến hạn thử lại và không có damage, thử lại khi đến hạn hoặc ngân sách đổi; lịch thử lại, `quality` trong khoá cache (QĐ-15) | Đồng ý |

---

## Chưa kiểm chứng

- Lỗi `a²` ở blit viewport: suy từ mã (`gpu/blit.wgsl:37-38`, `gpu/pipeline.rs:121`), chưa có pixel.
- Golden hiện có giữ nguyên sau khi chuyển sang premultiplied: suy từ đại số blend trên nền đục; chưa chạy.
- Một submit mỗi khung không làm tăng độ trễ trình bày: chưa đo.
- `TRANSIENT_ATTACHMENT` có giảm bộ nhớ thật trên GPU desktop hay không: không biết; sổ vẫn tính đủ.
- `on_submitted_work_done` chạy khi cửa sổ đứng yên: theo tài liệu wgpu thì chỉ chạy khi có `submit`/`poll` sau đó (ADR 0014 9.5); bảo trì xử lý, chưa chạy.
- Alpha mode surface thật trên Windows/RTX 5060 và lavapipe: chưa kiểm.
- Mọi số MiB ở 6.1 là số tính theo kích thước và định dạng, không phải VRAM driver cấp.
- Các số `N_IDLE = 2`, `T_IDLE = 1 s`, `K_SCENE = 60`, `T_SCENE = 1 s` là đề xuất, chưa đo.
- Surface không sRGB cho màu tối hơn đúng trên mã hiện tại (QĐ-8): suy từ mã, chưa thấy trên máy thật; chưa biết nền tảng nào trong danh sách hỗ trợ trả về surface như vậy.
- `view_formats` với biến thể sRGB được chấp nhận trên Windows/RTX 5060 và lavapipe: chưa kiểm.
- Dùng lại cache lớp khi chỉ tịnh tiến nguyên pixel cho pixel trùng khít: chưa kiểm, bị chặn tới khi có oracle (QĐ-11).
- Vẽ một phần với MSAA bật cho pixel trùng khít: chưa kiểm, không khẳng định (QĐ-10).
- Thuật toán phụ thuộc chính xác cho backdrop khi vẽ một phần: chưa có (QĐ-9).
