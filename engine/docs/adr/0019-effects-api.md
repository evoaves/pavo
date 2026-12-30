# ADR 0019 — API hiệu ứng công khai: paint, bóng, lớp và hiệu ứng lớp

- **Trạng thái:** Chấp nhận
- **Ngày:** 2026-12-14
- **Lưu ý:** **không** chữ ký nào được freeze cùng ADR này, mọi chữ ký Rust trong ADR này là **đề xuất**. Các tham số số (ms, MiB, `MAX_*`, preset `glass`, `α`, …) vẫn là **đề xuất, chưa đo** (mục 6, 8.1).
- **Phạm vi:**
  - API công khai để ứng dụng (và pavo-ui) yêu cầu: tô gradient cho hình chữ nhật, bóng ngoài/bóng trong giải tích của hình chữ nhật bo góc, lớp (`Primitive::Layer`) với độ mờ cả nhóm và danh sách hiệu ứng (`Blur`, `DropShadow`, `Backdrop`, `ColorMatrix`, `Noise`, `Refraction`), preset kính `BackdropFilter::glass(..)`.
  - Với mỗi kiểu: chữ ký đề xuất, ngữ nghĩa (đơn vị dp, quy ước σ), giới hạn, lỗi, **phương án lùi bắt buộc** (ADR 0015 QĐ-6, QĐ-10, QĐ-15), bộ đếm, nhóm API theo ADR 0018 QĐ-13, ví dụ dùng.
  - **Ngoài phạm vi:** cài đặt GPU (pass, shader, pool, kế hoạch pass: ADR 0015 QĐ-7..QĐ-15 và các gói việc tương ứng), `render_to_texture` (ADR 0013 4.3, xem Q21), bản đồ dịch chuyển bằng texture cho `Refraction` (`with_displacement`, hoãn: QĐ-7, Q23), clip bo góc/path cho `ClipGroup`, biến đổi hình học (transform), hiệu ứng tuỳ biến do ứng dụng viết shader, và `Primitive::Path`. Path (tô, nét, `Paint` trên path, lỗi lúc vẽ): `PathPrimitive` theo mẫu `RectPrimitive` (`color` là màu lùi khi có `paint`); path không vẽ được thì bị bỏ và đếm `Diagnostics::paths_dropped`, gradient lùi về `color` thì đếm `effects_skipped`; offscreen trả `Error::Budget` khi thiếu ngân sách hoặc lưới quá lớn.
- **Liên quan:** ADR 0013 (Texture API, **Chấp nhận**), ADR 0015 (hợp đồng tài nguyên GPU và hạ tầng đích vẽ dùng chung, **Chấp nhận**), ADR 0017 (Retained UI và Incremental Rendering, **Chấp nhận**), E-D1 (`Primitive::Segment`, `SegmentKey`, `MAX_SEGMENT_DEPTH`, kẹp độ sâu lúc dựng; QĐ-3 và QĐ-4 dựa trên nó), ADR 0018 (Web platform, **Chấp nhận**).
- Đường dẫn không ghi gốc nằm trong `crates/pavo-engine/src/`.
- Lúc soạn, mọi khẳng định về hành vi là đọc mã, chưa chạy. Mọi số ms/MiB ở đây là **ngân sách đề xuất** hoặc **số tính**, không phải số đo. Điều chưa kiểm ghi ở mục "Chưa kiểm".

---

## 1. Bối cảnh — hiện trạng khi soạn (đọc mã)

### 1.1 Display list

- `Primitive` là `#[non_exhaustive]` với bốn biến thể `Rect`, `Text`, `Viewport`, `Clip` (`display_list.rs:290-301`). Tài liệu mô-đun ghi rõ "CHƯA hỗ trợ: … gradient, đổ bóng, clip bo góc/path, blur, độ trong suốt cho cả nhóm" (`display_list.rs:9-10`).
- `RectPrimitive` derive `Clone, Copy, PartialEq` và `#[non_exhaustive]` (`display_list.rs:53-54`), trường công khai `rect`, `fill: Color`, `corner_radius`, `border: Option<Border>` (`:55-64`). Hàm dựng `new`, `rounded`, `bordered` nhận và trả `self` theo giá trị (`:66-89`). Giá trị hiệu dụng được **kẹp**, NaN thành 0, không lỗi (`effective_corner_radius`, `effective_border_width`, `:96-105`).
- Tài liệu `RectPrimitive` hứa: "để thêm trường sau này (vd. `Paint`) không phá mã người dùng" (`display_list.rs:38-40`). Lời hứa này **chỉ đúng khi trường mới là `Copy`** (mục 1.2).
- `ClipGroup` dựng bằng `ClipGroup::new(shape, content) -> Result<Self, Error>`, kiểm hình và độ sâu lồng ngay khi dựng (`display_list.rs:215-246`), trần `MAX_CLIP_DEPTH = 16` (`:24`). Trường riêng tư, đọc bằng getter (`:207-213`, `:248-256`). `ClipShape` chỉ có `Rect`, cạnh cứng bằng scissor (`:188-194`).
- `DisplayList` derive `Clone, Default, PartialEq` (`display_list.rs:308`). Toạ độ trong `ClipGroup` là toạ độ của cha; toạ độ trong `ViewportPrimitive::content` là cục bộ (`:173`).
- Trong crate có `match` đầy đủ trên `Primitive` (vd. `DisplayList::has_text`, `display_list.rs:358-365`; `Gpu::add_list`, `gpu/draw.rs:198-322`): thêm biến thể phải sửa các chỗ này. `max_clip_depth` chỉ nhìn `Primitive::Clip`, các biến thể khác cho 0 (`display_list.rs:346-355`).
- Không có transform trong display list: dp đổi sang pixel vật lý bằng cách nhân `scale` (`gpu/instance.rs:36-40`; `gpu/target.rs:5-7` làm tròn lên kích thước).
- `Primitive::Image` (ADR 0013 QĐ-7) **chưa** có lúc soạn. `Primitive::Segment` và `SegmentKey` (ADR 0017 QĐ-7, E-D1) đã có; QĐ-3 (độ sâu) và QĐ-4 (khoá cache) dựa trên chúng. Các ý khác của mục 1.1 và số dòng của chúng mô tả mã trước E-D1.

### 1.2 Paint và gradient

- `Paint` là enum công khai `#[non_exhaustive]` `{ Solid(Color), Linear(LinearGradient), Radial(RadialGradient) }`, derive `Clone, PartialEq`, **không `Copy`** (`graphics/gradient.rs:325-335`). Chưa primitive nào dùng.
- `LinearGradient`/`RadialGradient` derive `Clone, PartialEq` (`graphics/gradient.rs:174`, `:251`); bảng stop dùng `Arc<[..]>` (`:69-74`), nên `clone` rẻ (tăng bộ đếm tham chiếu, không cấp phát) nhưng **không** `Copy` được.
- Dựng gradient trả `Result<_, Error::InvalidGradient>` (`graphics/gradient.rs:184-209`, `:261-286`). Toạ độ gradient là dp (`:173`, `:250`). Trần `MAX_GRADIENT_STOPS = 32` (`:31`). Nội suy trong Linear RGB premultiplied (`:3-6`), có bộ nội suy chuẩn CPU `sample` (`:240-247`, `:317-322`).
- `Color` là sRGB, alpha thẳng, `Copy` (`geometry.rs:59-71`). `Point`, `Size`, `Rect` là `Copy` (`geometry.rs:4-23`).

### 1.3 Lỗi, chẩn đoán, số đo

- `Error` là `#[non_exhaustive]` (`error.rs:31-33`), có `InvalidClip` (`:53`), `InvalidGradient` (`:59`), `InvalidSize` (`:47`); **không** có biến thể cho hiệu ứng.
- `Diagnostics` là bộ đếm **cộng dồn từ khi tạo** (`resource.rs:84`), `Copy`, `#[non_exhaustive]` (`resource.rs:95-113`); hình bị bỏ vì ngân sách instance đếm `rects_dropped` và `over_budget` (`gpu/draw.rs:202-206`).
- `FrameStats` là số của **một** lần thử khung, `Copy`, `#[non_exhaustive]` (`profile.rs:157-168`), đã có `passes: u32` (`profile.rs:184`) và tiền lệ một bộ đếm có ở cả hai nơi với nghĩa "tính hiệu trong lần thử" (`buffers_created`, `profile.rs:189-191`). Đọc bằng `Context::frame_stats` (`runtime/context.rs:127`) và `OffscreenRenderer::last_frame_stats` (`offscreen.rs:227`).
- Đồng hồ: `runtime/time.rs` đã có trait `Clock` tách khỏi `Instant::now()` (`runtime/time.rs:4-17`); ADR 0018 QĐ-2 đặt `Instant` dùng chung ở đó.

### 1.4 Người dùng bên ngoài đang dựa vào `RectPrimitive: Copy`

- pavo-ui (lúc soạn):
  - `crates/pavo-ui/tests/engine_contract.rs:177-185`: gọi `plain.rounded(6.0)` (lấy `self` theo giá trị) rồi vẫn dùng `plain`, kèm chú thích "`RectPrimitive` là `Copy`: giá trị gốc không đổi"; `:190-211` dùng lại `base` nhiều lần.
  - Mã thư viện: `crates/pavo-ui/src/widgets/tabs.rs:1130` `Primitive::Rect(r) => painter.rect(*r)` (chép ra khỏi tham chiếu).
  - Test: `crates/pavo-ui/tests/canvas.rs:209`, `tests/scroll.rs:1351`, `tests/tabs.rs:348` (`Primitive::Rect(r) => … *r`).
- Trong engine: `tests/hardening_repro.rs:177-179`, `tests/hardening_repro2.rs:168-170`, `tests/multi_layer_budget.rs:167-169` đẩy cùng một `RectPrimitive` trong vòng lặp.
- Bỏ `Copy` làm các chỗ trên không biên dịch. Danh sách đầy đủ chỉ có khi biên dịch thử (**chưa kiểm**).

### 1.5 Ràng buộc kế thừa (không bàn lại)

| # | Ràng buộc | Nguồn |
|---|---|---|
| K1 | Một hạ tầng đích vẽ (`TargetPool` + `FramePlan`); mọi pass hiệu ứng đi qua nó, không đường vẽ riêng | ADR 0015 QĐ-7 |
| K2 | Bên trong engine: màu tuyến tính, alpha premultiplied, blend premultiplied | ADR 0015 QĐ-8 |
| K3 | Thiếu tài nguyên **mà sổ/pool biết trước khi cấp** thì hạ chất lượng, rồi phương án lùi, đếm `effects_degraded`/`effects_skipped`, khung không lỗi. Lỗi GPU **sau** cấp phát (OOM thật, validation, mất device) đi theo bảng lỗi khung của ADR 0015 QĐ-6 và ADR 0018 QĐ-9, **không** được hứa `Ok` (QĐ-9) | ADR 0015 nguyên tắc 4, QĐ-6, QĐ-10; ADR 0018 QĐ-9 |
| K4 | Phương án lùi tối thiểu: shadow ⇒ không bóng; blur lớp ⇒ nội dung không mờ; backdrop/glass ⇒ nền tint đặc cùng hình; refraction ⇒ glass không khúc xạ | ADR 0015 QĐ-6 |
| K5 | Bậc hạ chất lượng blur `1 → 1/2 → 1/4 → 1/8`; chất lượng thực tế ghi vào bản ghi khung và khoá cache; thử lại khi đến hạn | ADR 0015 QĐ-10, QĐ-15 |
| K6 | Backdrop đọc texture cảnh `R`; khung có backdrop và `a > 0` vẽ toàn khung | ADR 0015 QĐ-9 |
| K7 | Không compute shader cho hiệu ứng ở giai đoạn này | ADR 0015 QĐ-10, Q11 |
| K8 | Kiểu `wgpu`/`winit` không lộ ở API công khai; `runtime` không import `gpu` | CONTRIBUTING.md mục 3; `tools/check_boundaries.py` |
| K9 | Mọi API công khai mới được xếp vào một nhóm (đồng bộ / bất đồng bộ / chỉ native); thứ liên quan kết quả GPU có hình dạng bất đồng bộ ngay từ đầu | ADR 0018 QĐ-13 |
| K10 | Mã mới không thêm `Instant::now`, `SystemTime`, `std::thread`, `pollster`, `std::fs`, `std::env`, `std::process` ngoài seam tương ứng; thời gian lấy từ `runtime::time` | ADR 0018 mục 3, QĐ-2 |
| K11 | Cổng CI chỉ dùng bộ đếm tất định; thời gian chỉ đo trên máy dev có giám sát | ADR 0017 QĐ-16 |
| K12 | Struct/enum công khai mới là `#[non_exhaustive]`, dựng bằng `new`/`with_*`; thêm biến thể/trường là cộng thêm; phá API đi theo chuỗi G0 | CONTRIBUTING.md mục 3; ADR 0013 K12 |
| K13 | Texture của ứng dụng là `TextureHandle` với trạng thái `Pending/Ready/Failed`; `Failed` hay handle chết thì bỏ khi vẽ, không lỗi khung. **Hiện không hiệu ứng nào của ADR này dùng texture** (bản đồ dịch chuyển hoãn, QĐ-7); ràng buộc giữ cho lúc thêm lại | ADR 0013 QĐ-5, QĐ-6 |

---

## 2. Nguyên tắc

1. **Dữ liệu thuần, dựng đồng bộ.** Mọi kiểu ở đây là dữ liệu trong `DisplayList`; không có lời gọi nào chờ GPU. Lỗi chỉ ở bước dựng (dữ liệu sai về cấu trúc); giá trị số ngoài miền được **kẹp**, như `RectPrimitive` hôm nay.
2. **Một đơn vị: dp. Một quy ước độ mờ: σ.** Mọi khoảng cách là dp trong cùng hệ toạ độ của primitive; mọi độ mờ lưu bằng độ lệch chuẩn σ (dp). Quy đổi sang "bán kính blur" kiểu CSS chỉ ở hàm dựng có tên rõ (`css`).
3. **Mỗi hiệu ứng có phương án lùi xác định, có tài liệu, có test.** Phương án lùi là một phần của API, không phải chi tiết cài đặt.
4. **Không lộ cài đặt.** Không kiểu `wgpu`, không định dạng texture, không số pass, không tham số kernel trong API.
5. **Tất định.** Cùng display list, cùng scale, cùng ngân sách ⇒ cùng ảnh (trong dung sai của gói việc) và cùng bộ đếm. Nhiễu không dùng đồng hồ hay số ngẫu nhiên của hệ thống.

---

## 3. Quyết định

### QĐ-1 — Đơn vị, toạ độ, σ

- **Khoảng cách** (offset, spread, bevel, thickness, bán kính): dp, cùng hệ toạ độ với primitive chứa nó (toạ độ của cha với `RectPrimitive` và nội dung `Layer`; cục bộ trong viewport như hôm nay). Đổi sang pixel vật lý bằng `× scale`, **không làm tròn** (hình và bóng vẽ bằng SDF nên vị trí lẻ pixel hợp lệ, như `gpu/instance.rs:36-40`).
- **σ** (độ lệch chuẩn Gaussian): dp. `σ_px = σ_dp × scale`.
  - `σ_px < SIGMA_IDENTITY_PX` (đề xuất 0,25 px, chốt ở blur bằng golden) ⇒ **bước làm mờ** bị bỏ (không pass mờ, không đếm `effects_skipped`). Chỉ `Blur` khi đó là phép đồng nhất hoàn toàn. Các hiệu ứng khác giữ phần còn lại: `DropShadow` vẫn là bóng sắc dịch `offset`; `Backdrop` vẫn áp bão hoà, độ sáng, tint, hạt; `BoxShadow` vẽ như bóng sắc (cạnh SDF khử răng cưa như hình), và một bóng sắc có `offset`/`spread` khác 0 vẫn nhìn thấy. Điều kiện duy nhất để bỏ một `BoxShadow` ở mục 4.2. **Cách M, đã có trong mã của blur; chưa công khai.** Câu "`DropShadow` vẫn là bóng sắc dịch `offset`" đọc là "`DropShadow` vẫn là bóng sắc dịch `offset`, lấy mẫu song tuyến; khi `0 < σ_px < SIGMA_IDENTITY_PX`, trên mỗi trục phần lẻ pixel `r` của `offset` được thay bằng `m'(r, σ_px)` để ảnh không nhảy khi σ qua ngưỡng; σ = 0 hoặc `r = 0` thì không đổi".
  - σ kẹp vào `[0, MAX_EFFECT_SIGMA_DP]` (đề xuất 64 dp, Q17); NaN ⇒ 0.
  - **Trần pixel cho blur qua chuỗi hạ mẫu** (`Blur`, `DropShadow`, `Backdrop`): sau khi đổi sang pixel, `σ_px` kẹp tiếp vào `MAX_BLUR_SIGMA_PX` (hằng nội bộ, đề xuất 256 px = 64 dp ở scale 4, Q17), nên ở scale ≤ 4 không σ hợp lệ nào bị kẹp thêm. Kẹp là giới hạn, như kẹp σ theo dp: không lỗi, không đếm `effects_degraded`/`effects_skipped` (không phải thiếu tài nguyên, thử lại không đổi được gì), ghi vào rustdoc. `BoxShadow` tính giải tích, không qua chuỗi hạ mẫu, không chịu trần này. Cách chọn độ phân giải cho σ lớn ở QĐ-8.
  - Bán kính ảnh hưởng (để mở rộng biên) của một bước làm mờ là `3σ` ở dạng cơ sở; tầm thật ở pixel và cách cộng nhiều bước: QĐ-12.
- **Quy đổi CSS**, chỉ trong hàm dựng tên `css`: `box-shadow` và `drop-shadow()` dùng "blur radius" `b` với `σ = b / 2`; `filter: blur(r)` và `backdrop-filter: blur(r)` dùng `σ = r`. Hai quy ước khác nhau của CSS là lý do lưu σ thay vì "bán kính".
- **Gradient:** toạ độ `start`/`end`/`center`/`radius` là dp **cùng hệ toạ độ với `rect`** (tuyệt đối trong list), như `LinearGradient::sample` đang định nghĩa (`graphics/gradient.rs:236-247`), nên golden CPU hiện có dùng lại được. Phương án "tương đối với `rect`" để ở Q19.
- **Màu:** `Color` sRGB alpha thẳng ở API; bên trong tuyến tính premultiplied (K2).

### QĐ-2 — `RectPrimitive`: paint, bóng ngoài, bóng trong

**Vấn đề:** `Paint` không `Copy` (1.2) nhưng `RectPrimitive` là `Copy` và pavo-ui dựa vào đó (1.4). Thêm trường `Paint` là **phá API**, trái lời hứa ở `display_list.rs:38-40`.

| | **(A) `RectPrimitive` bỏ `Copy`, thêm `paint: Option<Paint>`** | (B) Giữ `RectPrimitive: Copy`; gradient ở biến thể mới `Primitive::Fill(FillPrimitive)` | (C) Paint "intern": `PaintId` `Copy` tham chiếu bảng paint của list |
|---|---|---|---|
| API | Một kiểu hình chữ nhật; `with_paint` đúng tên đã định | Hai cách vẽ cùng một hình; bóng/viền phải lặp lại ở kiểu mới | Thêm bảng paint, vòng đời id, lỗi id sai |
| Phá API | **Có**: mất `Copy` (sửa: thêm `.clone()`; test pavo-ui 1.4) | Không | Không |
| Chi phí | `clone` rẻ (`Arc`, 1.2); kích thước `Primitive` có thể tăng (**chưa kiểm** `size_of`) | Không | Phức tạp nhất |

**Chọn (A)** (Q12), đi theo chuỗi G0 (thêm → chuyển người gọi → phá → bump `rev`; ADR 0013 K12) **trước Beta**, khi số người dùng còn là hai repo. Lý do: một kiểu duy nhất cho hình chữ nhật, bóng và viền gắn với hình; `clone` không cấp phát. (B) là phương án lùi nếu không phá API trước Beta.

Ngữ nghĩa:
- **`fill` giữ nguyên tên và kiểu** (`Color`). Khi `paint` là `None`, hình tô `fill` như hôm nay. Khi có `paint`, `fill` **không** được vẽ mà là **màu lùi** của paint (QĐ-8). `with_paint(Paint::Solid(c))` chuẩn hoá thành `fill = c`, `paint = None`, nên chỉ có một cách biểu diễn màu đặc.
- **Paint chỉ áp cho nền**; viền vẫn là `Border { width, color }`.
- **Bóng ngoài** (`shadow`): ngữ nghĩa CSS `box-shadow` không `inset`. Hình bóng là rect bo góc dịch `offset`, nới `spread` mỗi cạnh (âm thì co), bán kính `max(0, r + spread)` (CSS có công thức riêng khi `r < |spread|`; khác biệt này **chưa so**, ghi vào tài liệu), mờ Gaussian σ, màu `color`. Bóng **bị cắt bỏ trong vùng của chính hình** (không vẽ dưới hình), như CSS, nên hình nền trong suốt vẫn không thấy bóng của chính nó. Vẽ ngay trước nền của hình, cùng vị trí trong thứ tự vẽ.
- **Bóng trong** (`inner_shadow`): ngữ nghĩa CSS `inset`. Vẽ ngay sau hình, cắt theo vùng bên trong viền (không viền: cả hình); hình "lỗ" là rect co `spread`, bán kính `max(0, r − spread)`, dịch `offset`.
- **Đúng tối đa MỘT bóng ngoài và MỘT bóng trong mỗi hình** (`Option`, Q14). Nhiều bóng: thêm hình trong suốt chỉ mang bóng (ví dụ ở mục 5). Danh sách bóng (`with_shadows`) **không** thuộc ADR này; muốn thêm thì cần quyết định mới.
- Tính **giải tích** trong shader, không texture; không cần `Layer`.

### QĐ-3 — `Primitive::Layer(LayerPrimitive)`

- **Lớp** là một nhóm lệnh được vẽ như **một ảnh**, rồi ghép vào cha **một lần** với `opacity` (FX2, FX3). Lớp mang hình (`shape`, tuỳ chọn), danh sách hiệu ứng và gợi ý cache.
- **Nội dung:** `Arc<DisplayList>` (như `SegmentPrimitive` của ADR 0017 QĐ-7: dùng lại giữa các khung không clone, nhận "không đổi" bằng `Arc::ptr_eq` rồi `PartialEq`). Toạ độ nội dung là toạ độ của cha (như `ClipGroup`, khác viewport).
- **Hình (`shape`):** `LayerShape::RoundedRect { rect, radius }` (`#[non_exhaustive]`, về sau thêm squircle/path). Có hình thì: (1) nội dung bị cắt theo hình **có khử răng cưa** (mặt nạ SDF, áp như ở thứ tự dựng ảnh bên dưới, khác `ClipShape::Rect` cạnh cứng); (2) hình là vùng của backdrop/refraction (QĐ-5, QĐ-7). Không có hình thì vùng của lớp là **biên nội dung** (engine tính, hình chữ nhật, không bo) và nội dung không bị cắt. **`Backdrop` và `Refraction` bắt buộc có hình** (lỗi khi dựng, QĐ-9): vùng nền của chúng không được phụ thuộc vào nội dung.
- **Mặt nạ `M` của hình** (nguồn duy nhất của `M` trong ADR này): `d(p)` là khoảng cách có dấu từ tâm pixel `p` vào tới mép hình (`d = −SDF(p)`, dp, dương bên trong), `d_px = d × scale`. Dạng tham chiếu: `M(p) = clamp(d_px(p) + 0,5, 0, 1)`, tức dải khử răng cưa là `d_px ∈ [−0,5 px, +0,5 px]`: `M = 1` khi `d_px ≥ 0,5`; `M = 0` khi `d_px ≤ −0,5`; ở giữa `M = d_px + 0,5`, nên tâm pixel nằm ngay **ngoài** mép (`−0,5 < d_px < 0`) vẫn có `0 < M < 0,5`. **Bất biến:** `M(p) = 0` khi và chỉ khi độ phủ của pixel bằng 0 (`d_px ≤ −0,5`); mọi phép theo hình (lấy mẫu tầng nền, khúc xạ QĐ-7, ghép QĐ-3 bước 4) xét theo `M`, **không** theo dấu của `d`. Lớp được thay dạng dải (vd. smoothstep) nếu golden cần, với điều kiện giữ dải `[−0,5 px, +0,5 px]`, đơn điệu và bất biến trên.
- **Thứ tự dựng ảnh của lớp** (cố định, không phụ thuộc thứ tự trong danh sách hiệu ứng ngoài bước 3). Tầng nền `N` và ảnh nội dung `C` được giữ **riêng** tới bước 4; nội dung **không bao giờ** vẽ lên tầng nền:
  1. **Tầng nền (backdrop)** `N`: nếu lớp có `Backdrop` (và tuỳ chọn `Refraction`): thu những gì đã vẽ **phía sau** lớp trong cùng gốc backdrop (QĐ-5) vào target tạm (pass đầu của chuỗi mờ đọc thẳng gốc; không chép vùng thu ở gốc nào, QĐ-5), hạ mẫu và làm mờ σ trên target tạm riêng của backdrop (độ phân giải `d` theo QĐ-8). Các phép theo từng pixel của `BackdropFilter` (bão hoà, độ sáng, tint, hạt, viền sáng) và độ lệch của `Refraction` được tính khi lấy mẫu `N` ở bước 4, không cần target riêng. Không có `Backdrop` ⇒ không có tầng nền lọc: công thức bước 4 đặt `N := B` (nền gốc, không đổi), không target. **Không** đặt `N` trong suốt: với công thức bước 4, `N = 0` sẽ xoá nền gốc trong hình.
  2. **Nội dung** `C`: vẽ vào **target nội dung** riêng của lớp, khởi đầu trong suốt, rồi cắt theo hình nếu có: `C = M × nội dung` với `M` là mặt nạ SDF của hình (không hình thì `M = 1`). Phép nhân `M` được làm khi `C` được đọc lần đầu (pass bộ lọc đầu tiên, hoặc pass ghép nếu không có bộ lọc), không cần pass riêng. Lớp không có nội dung (tấm kính trơn) ⇒ `C` trong suốt, không target.
  3. **Bộ lọc nội dung** (`Blur`, `ColorMatrix`, `DropShadow`, `Noise`) áp lần lượt **theo thứ tự danh sách** lên `C` (ping-pong giữa target nội dung và một target tạm cùng cỡ), cho `C'` (vd. `[Blur, DropShadow]` là bóng của nội dung đã mờ). `N` **không** là đầu vào của bước này, nên bộ lọc nội dung không bao giờ chạm tầng nền. `ColorMatrix`/`Noise` ở cuối danh sách được gộp vào bước 4 (QĐ-6) nhưng vẫn chỉ áp lên `C'`. Kết quả bộ lọc (mép mờ, bóng) được phép tràn ra ngoài hình, trong lề hiệu ứng; không cắt lại theo hình.
  4. **Ghép.** Không ghi `L = C' over (M × N)` rồi blend src-over `L × opacity` lên cha: vì `N` lấy từ chính nền `B` của cha, nền bị chồng hai lần khi alpha của nền < 1. Ký hiệu, mọi đại lượng là RGBA **tuyến tính premultiplied** tại cùng một pixel của target cha (K2):
     - `B`: **nền gốc**, pixel của target cha ngay trước khi ghép lớp (những gì đã vẽ phía sau trong cùng gốc backdrop, QĐ-5); alpha bất kỳ trong `[0, 1]` (target lớp/viewport lồng khởi đầu trong suốt; đích offscreen có alpha, ADR 0015).
     - `N`: tầng nền đã lọc (bước 1; với `Refraction` là `N_Δ` của QĐ-7). Không có `Backdrop` ⇒ `N := B`. `Backdrop` lùi ⇒ `N := F`, màu lùi đặc (QĐ-5, QĐ-8).
     - `M ∈ [0, 1]`: mặt nạ SDF có khử răng cưa của hình, định nghĩa ở "Mặt nạ `M` của hình" trên (không hình ⇒ `M = 1`). `o ∈ [0, 1]`: `opacity` đã kẹp. `C'`: ảnh nội dung sau bước 3, alpha `a_C'`.

     **Công thức duy nhất** (mọi lớp ghép qua target, mọi alpha của `B` và `N`, mọi `M`, `o`, `C'`):

     `out = (1 − o) · B + o · (C' + (1 − a_C') · (M · N + (1 − M) · B))`

     Đọc là: trong vùng hình, tầng nền đã lọc **thay** nền gốc theo tỷ lệ `M` (nội suy `M · N + (1 − M) · B`, **không** phải `N over B`); `C'` phủ src-over lên nền đó; `opacity` nội suy giữa nền gốc `B` và kết quả. `out` được **ghi** (thay) vào target cha; **không** blend thêm lên `B`. Ghép xong là cắt theo clip của tổ tiên (scissor).
     - **Bất biến "lọc đồng nhất không đổi pixel":** `N = B` ⇒ `M · N + (1 − M) · B = B` với mọi `M`, nên `out = (o · C') over B`; thêm `C' = 0` ⇒ `out = B` với mọi `M`, mọi `o`, mọi alpha của `B`. Ca tính tay: `B = N = (0, 0, 0, 0,5)`, `M = 1`, `o = 1`, `C' = 0` ⇒ `out = (0, 0, 0, 0,5)`; công thức src-over đó cho `N over B`, alpha `0,5 + (1 − 0,5) · 0,5 = 0,75`. Các ca số khác ở X19.
     - **Dạng tương đương cho cài đặt:** `out = S + (1 − A) · B` với `S = o · (C' + (1 − a_C') · M · N)` và `A = o · (a_C' + (1 − a_C') · M)`. Kênh alpha của `S` là `o · (a_C' + (1 − a_C') · M · a_N)`, **khác** `A` khi `a_N < 1` và `M > 0`. Blend src-over của pipeline dùng **cùng một** alpha nguồn cho hệ số nền và cho kênh alpha ghi ra, nên không biểu diễn được công thức này: đó là lý do pass ghép đọc `B` trong shader (dưới đây). (Dual-source blending làm được, nhưng theo hiểu biết của người viết là tính năng tuỳ chọn của WebGPU, chưa kiểm; không dựa vào.)
     - **Rút gọn khi `N` đục:** `a_N = 1` ở mọi pixel có `M > 0` ⇒ `M · N + (1 − M) · B = (M · N) over B` và `out = (o · (C' over (M · N))) over B`, trùng công thức src-over ở trên. Hai trường hợp dùng rút gọn này, blend src-over premultiplied thường, **không** cần bản chụp `B̂`: (i) lớp **không** có `Backdrop` (`N := B` ⇒ `out = (o · C') over B`, đúng ghép nhóm thường); (ii) `Backdrop` lùi (`N := F`, `F` đặc theo QĐ-5). Lớp có `Backdrop` **chạy thật** thì không dùng rút gọn: alpha của `N` chỉ biết trên GPU (nền trong suốt một phần ở target lồng, ở đích offscreen, ở mép vùng thu).
     - **Pass ghép của lớp có `Backdrop` chạy thật** (cách thực hiện bắt buộc; chi tiết pipeline do backdrop chọn): (1) **bản chụp `B̂`**: phần target cha trong hộp pixel của hình ∩ clip tổ tiên ∩ đích, độ phân giải đầy đủ, cùng định dạng, chép (`PassWork::Copy`, ADR 0015 QĐ-7) **trước** pass ghép. Target cha không đổi giữa lúc thu (bước 1) và lúc ghép (nội dung lớp vẽ vào target riêng), nên `B̂` đúng là `B`. Mọi gốc (`R`, lớp, viewport): thêm một pass chép và một target tạm cỡ hộp hình, vì không pass nào vừa đọc vừa ghi cùng target (ADR 0015 QĐ-7). `B̂` luôn là bản chép hộp hình. (2) **Trong hộp hình:** pipeline **tắt blend** (ghi thay), fragment đọc `B` từ `B̂` đúng texel (không lọc), đọc `N`, `C'`, `M`, tính `out`, ghi; scissor = hộp hình ∩ clip tổ tiên. Clip tổ tiên bo góc có độ phủ `c`: ghi `c · out + (1 − c) · B`, không nhân `c` vào `out`. (3) **Ngoài hộp hình** (phần `C'` tràn ra: bóng, mép mờ): `M = 0` nên `out = (o · C') over B`, vẽ bằng blend src-over thường, không cần `B̂`. Cài đặt được phép cho `B̂` phủ cả vùng ghi và dùng một pipeline tắt blend cho cả hai phần (cùng kết quả). **Cấm** blend src-over `N`, hay ảnh chứa `N`, lên chính `B` (đột biến bị X19 bắt).
     - **Gốc 4 mẫu (MSAA).** Backdrop đọc nền **đã resolve** và pass ghép ghi **cùng** `out` lên mọi mẫu của pixel trong vùng ghép (hộp hình ∩ clip tổ tiên ∩ đích). **Giới hạn (ghi vào rustdoc và SDK):** trong vùng ghép, độ phủ theo từng mẫu của nền bị mất, nên primitive vẽ **sau** backdrop có biên cắt qua pixel đã có biên khử răng cưa thì trộn với giá trị đã resolve. Ca tính tay: nền 4 mẫu `[0, 0, 1, 1]`, backdrop đồng nhất, primitive sau phủ hai mẫu đầu bằng 1 ⇒ resolve 0,75, không có backdrop ⇒ 1 (lệch 0,25). Ca này có oracle riêng; ngoài vùng ghép ảnh vẫn đúng từng byte so với ảnh không có lớp (phần `C'` tràn ra ngoài hình so theo oracle riêng của nó, I-K17). Ảnh của ca này được xem ở M-V3 **trước** khi công khai (bản cơ bản `BackdropPanel`: xem ảnh trước khi công khai nó); viền không đạt thì dừng và thử riêng phương án ghép bằng hai lần blend, so cùng oracle; không nới golden. Không làm `B̂` 4 mẫu theo mặc định.
  - Hệ quả: `DropShadow` của nội dung đổ **lên** tầng nền (nằm trong `C'`, dưới nội dung, trên nền đã thay); `Blur` làm mờ nội dung mà không làm mờ thêm tầng nền (tầng nền chỉ mờ theo σ của `Backdrop`). Không có bộ lọc nội dung thì `C' = M × nội dung`; so với "vẽ nội dung lên tầng nền đã lọc rồi nội suy với `B` theo `M` một lần" chỉ khác ở dải khử răng cưa của mép hình (`0 < M < 1`): ở `M = 1` cả hai là `nội dung over N`, ở `M = 0` cả hai là `B` (trước `opacity`).
  - Số target của lớp (tất định, góp vào `targets_created`): target nội dung khi có nội dung; thêm một target tạm khi có bộ lọc nội dung chạy thành pass riêng; các target thu/mờ của backdrop khi có `Backdrop`; thêm target `B̂` khi lớp có `Backdrop` chạy thật, ở mọi gốc (bước 4). Cỡ chính xác và việc dùng lại target giữa các bước do `FramePlan` quyết (ADR 0015 QĐ-7), test đặt giá trị cho cảnh mẫu (X7, X12).
- **Clip của tổ tiên** chỉ áp ở bước 4 (như CSS: nội dung ngoài clip vẫn góp vào blur ở mép). Vùng target của lớp = biên `paint` của lớp (QĐ-12) **giao** với (clip tổ tiên ∩ đích) nới bằng lề **đối xứng** của cùng chuỗi (QĐ-12); nên một danh sách cuộn dài trong lớp mờ không tạo target lớn hơn vùng thấy cộng lề.
- **Lề hiệu ứng** (biên, damage, culling, cỡ cache và vùng thu): **chỉ** tính bằng hàm chung `effect_chain_bounds` của QĐ-12, **cộng dồn** tuần tự theo thứ tự danh sách (không lấy lề lớn nhất). Không chỗ nào khác được tự cộng `3σ` hay `offset`.
- **Lớp không cần target** (vẽ thẳng vào cha, kết quả như vẽ nội dung trực tiếp) khi và chỉ khi `opacity == 1`, không hiệu ứng, và không có hình hoặc hình là chữ nhật bán kính 0 trùng lưới pixel (đổi thành scissor). Quy tắc tất định, nên `targets_created` dự đoán được.
- **`opacity == 0`** ⇒ lớp không vẽ, không pass, không đếm `effects_skipped` (không phải lùi). Lớp **rỗng** (không nội dung **và** không hình) hoặc có vùng (sau lề hiệu ứng) nằm ngoài đích ⇒ không target (bộ đếm `layers_culled`). Lớp có hình mà không có nội dung (tấm kính trơn) **không** rỗng.
- **Lồng và độ sâu.** Trần lớp phải đi xuyên `Clip` và `Segment`, nếu không `Layer → Segment → Layer` lồng gián tiếp vượt được `MAX_LAYER_DEPTH`.
  - **Hiện trạng (E-D1)**:
    - **Một trần lồng chung, kẹp lúc dựng.** `MAX_SEGMENT_DEPTH = 64` (`display_list.rs:67`, tài liệu `:30-66`) là trần độ sâu của **mọi** "lệnh lồng": `Segment`, `Clip` và `Viewport` **tính chung** một độ sâu; lệnh lồng nằm thẳng trong list có độ sâu 1, trong nội dung một lệnh lồng độ sâu `d` có độ sâu `d + 1`; nội dung viewport **không** tính lại từ 0. Điểm duy nhất định nghĩa quy tắc là `Primitive::nesting` (`:460-474`). Mỗi `DisplayList` lưu `depth` (luôn `<= MAX_SEGMENT_DEPTH`) và `too_deep`.
    - **Kẹp ở `DisplayList::push`**, đường **duy nhất** thêm lệnh (mọi `push_*` gọi nó, `:597-613`): lệnh vừa thêm làm list sâu hơn trần thì **chính lệnh đó được giữ**: `push` gọi `primitive.limit_content(MAX_SEGMENT_DEPTH - 1)` rồi vẫn thêm nó vào list (`:608-612`). Bên trong nó, mọi lệnh lồng ở độ sâu `MAX_SEGMENT_DEPTH + 1` (tính từ list đang dựng) bị bỏ cùng toàn bộ nội dung (`Primitive::limit_content`, `:476-496`; `DisplayList::limit_depth`, `:658-682`; segment dùng `Arc::make_mut`), không lỗi, không panic. Mỗi lệnh bị bỏ ở độ sâu đó cộng 1 vào `too_deep` của list trực tiếp chứa nó; các tầng sâu hơn bên trong nó bị bỏ theo, không đếm. Tài liệu của `MAX_SEGMENT_DEPTH` (`:40`) gọi lệnh bị đếm là "lệnh ngoài cùng vượt trần", nghĩa là ngoài cùng **trong số các lệnh vượt trần**, không phải lệnh vừa thêm. Trong một chuỗi lồng, phần bị bỏ là đầu **trong** (sâu) của chuỗi. Bộ vẽ **không** kiểm độ sâu: `add_list` cộng `too_deep` của mỗi list nó duyệt vào `Diagnostics::nested_too_deep` mỗi lần vẽ (`gpu/draw.rs:246-251`, `resource.rs:117`). `ViewportPrimitive::content` vẫn công khai (`display_list.rs:220`) nhưng bất biến vẫn giữ: nội dung là một `DisplayList` (tự giữ bất biến) và độ sâu của viewport được đọc từ `content.depth` **lúc `push`**; sau khi vào list, lệnh không sửa được từ ngoài.
    - **Trần clip riêng, lỗi lúc dựng, giữ nguyên:** `MAX_CLIP_DEPTH = 16` (`:28`), `ClipGroup::new` trả `Error::InvalidClip` (`:282-284`); `max_clip_depth` đi xuyên segment qua `clip_depth` lưu sẵn (`:368`, `:687-697`) và **không** đi vào viewport (viewport đặt lại độ sâu clip).
    - Hệ quả của bất biến: `Clone`, `Debug`, bộ vẽ, damage đệ quy không quá `MAX_SEGMENT_DEPTH + 1` tầng; huỷ (`Drop`, `:517`) và `==` (`:541`) không đệ quy; `has_text` (`:703`) và `iter_flat` (`:763`, trả nhóm clip và viewport nguyên khối) không đệ quy, đi qua `Primitive::nested` (`:451`).
  - **`Layer` gia nhập quy tắc đó, không thêm cơ chế riêng:**

    | Trần | Tăng ở | Đi xuyên (không tăng) | Đặt lại về 0 ở | Kiểm lúc | Vượt trần |
    |---|---|---|---|---|---|
    | lồng chung (`MAX_SEGMENT_DEPTH = 64`, E-D1) | `Segment`, `Clip`, `Viewport`, **`Layer`** | — | không ở đâu | dựng, **kẹp** trong `DisplayList::push` | lệnh vừa thêm được giữ; lệnh lồng ở độ sâu `MAX_SEGMENT_DEPTH + 1` bên trong nó bị bỏ cùng nội dung; `nested_too_deep` +1 mỗi lần vẽ cho mỗi lệnh bị bỏ ở độ sâu đó, tầng sâu hơn không đếm (như E-D1) |
    | clip (`MAX_CLIP_DEPTH = 16`) | `Clip` | `Segment`, **`Layer`** | `Viewport` (như hiện nay) | dựng (`ClipGroup::new`) | `Error::InvalidClip` (như nay) |
    | lớp (`MAX_LAYER_DEPTH`, đề xuất 8, Q17) | `Layer` | `Clip`, `Segment`, **`Viewport`** | không ở đâu | dựng (`LayerPrimitive::new`) | `Error::InvalidEffect` |

    - **Lồng chung:** `Primitive::nesting` của `Layer` là `1 + content.depth` như mọi lệnh lồng, và `limit_content` của `Layer` kẹp nội dung như segment (`Arc::make_mut`: chỗ khác dùng cùng `Arc` không đổi). `Primitive::nested` trả nội dung lớp, nên `has_text`, `Drop`, `==` đi qua lớp mà không đệ quy, và độ sâu đệ quy của `Clone`/`Debug`/bộ vẽ/damage vẫn `<= MAX_SEGMENT_DEPTH + 1` tầng (không cộng `MAX_CLIP_DEPTH + MAX_LAYER_DEPTH + MAX_SEGMENT_DEPTH`). Một tầng `add_list` vẽ lớp (lập target, pass hiệu ứng) có thể dùng nhiều stack hơn một tầng segment: số đo stack của E-D1 (khoảng 2,8 KiB mỗi tầng ở debug, `display_list.rs:50-53`) phải **đo lại** ở lớp với lớp xen giữa segment; nếu `MAX_SEGMENT_DEPTH` tầng segment có xen tối đa `MAX_LAYER_DEPTH` lớp (nhiều lớp hơn thì `LayerPrimitive::new` đã trả lỗi) không vừa stack 1 MiB thì lớp báo số, không tự hạ trần (trần là của E-D1).
    - **Clip:** lớp lưu `clip_depth` của nội dung lúc dựng (như segment, `:368`); `max_clip_depth` đọc nó, nên `Clip → Layer → Segment → Clip` có độ sâu clip 2.
    - **Lớp:** mỗi `DisplayList` lưu thêm `layer_depth` (số lớp lồng lớn nhất trên một đường, kể cả xuyên clip, segment và viewport), cập nhật trong `DisplayList::push` cùng chỗ với `depth` (và tính lại khi kẹp bỏ lệnh); clip và segment lưu sẵn giá trị của nội dung, viewport đọc `content.layer_depth` lúc `push` (cùng lý lẽ bất biến với `depth` của E-D1). `LayerPrimitive::new(content)` trả `Error::InvalidEffect` khi `1 + content.layer_depth > MAX_LAYER_DEPTH`. `SegmentPrimitive::new` vẫn không trả lỗi (giữ chữ ký hiện có). Hệ quả: `Layer → Segment → Layer` có độ sâu lớp 2; `Layer → Viewport → Layer` cũng 2.
  - **Viewport không đặt lại độ sâu lớp** (Q24). E-D1 đã cho thấy độ sâu lưu trong `DisplayList` và đọc lúc `push` vẫn đúng dù `content` công khai, nên không cần phá API viewport. Đếm xuyên viewport cũng chặt hơn (tối đa `MAX_LAYER_DEPTH` lớp trên mọi đường, thay vì `2 × MAX_LAYER_DEPTH`). Trần clip vẫn đặt lại ở viewport như hiện nay (ADR này không đổi hành vi clip).
  - Lớp trong nội dung viewport được. Lớp sâu hơn trần lồng chung bị kẹp như mọi lệnh lồng (không lỗi), khác vượt `MAX_LAYER_DEPTH` (lỗi lúc dựng lớp): hai trần đo hai thứ khác nhau, như `MAX_CLIP_DEPTH` cạnh `MAX_SEGMENT_DEPTH` hôm nay.
- **Damage (ADR 0017 QĐ-8):** lớp là **khối nguyên** như viewport (ADR 0017 QĐ-10, ADR 0015 QĐ-13): mọi thay đổi trong nội dung, tham số hiệu ứng hay `opacity` làm hỏng **cả** biên `paint` của lớp (QĐ-12), cũ ∪ mới. Bổ sung này đã ghi vào ADR 0017 QĐ-8 (mục "Lớp và hiệu ứng"; mục 11, M-9).

### QĐ-4 — Gợi ý cache: `CacheHint`

- `CacheHint::None` (mặc định): engine không giữ kết quả lớp sang khung sau.
- `CacheHint::Retain(SegmentKey)`: ứng dụng báo lớp này ổn định và có định danh **`SegmentKey`** (kiểu của ADR 0017 QĐ-7) do lớp UI cấp. **Không** có kiểu `LayerId` riêng (Q18). Engine **có thể** giữ kết quả theo `LayerKey` của ADR 0015 QĐ-11 (id + so đủ trường: nội dung, tham số hiệu ứng, scale, chất lượng thực tế QĐ-15, tập phụ thuộc texture), **chỉ** phần không phụ thuộc nền (dưới). Chỉ là gợi ý: hết hạn mức `GpuLayer` thì không cache, không lỗi.
- **Kết quả phụ thuộc nền KHÔNG được cache.** Các trường của `LayerKey` chỉ mô tả **chính** lớp. Tầng nền `N` (QĐ-3 bước 1), `N_Δ` của `Refraction` (QĐ-7), bản chụp `B̂` và ảnh ghép `out` (bước 4) còn phụ thuộc **những gì đã vẽ phía sau** lớp trong gốc backdrop (QĐ-5). Nền có thể đổi trong khi mọi trường của khoá giữ nguyên (vd. danh sách cuộn phía sau một bảng kính đứng yên); một mục cache chứa các ảnh đó sẽ trả nền cũ, và việc vẽ toàn khung của QĐ-5 ("Damage") không làm mục cache mất hiệu lực. Quyết định:
  - Mục cache của lớp chỉ chứa **`C'`**, ảnh nội dung sau bộ lọc nội dung (bước 2–3). `N` không là đầu vào của bước 3, nên `C'` chỉ phụ thuộc các trường của khoá. Mục cache **không bao giờ** chứa `N`, `N_Δ`, `B̂` hay `out`.
  - Lớp có `Backdrop` (có hay không `Refraction`) trúng cache thì chỉ bỏ bước 2–3. Bước 1 (thu, làm mờ nền) và bước 4 (ghép với `B` của khung đang vẽ) vẫn chạy ở **mỗi** khung vẽ lớp đó. Lớp không `Backdrop` ghép `(o · C') over B` với `B` của khung đang vẽ, như mọi lớp.
  - **Lý do không thêm "phụ thuộc nền" vào khoá** (phương án đã cân nhắc: coi mục cache hợp lệ khi segment hay cờ damage của ADR 0017 QĐ-8 / E-D1 không chạm vùng thu `backdrop_read`). (i) Damage của một khung so với khung **ngay trước**, còn mục cache có thể ghi từ nhiều khung trước, nên phải cộng dồn damage theo từng mục. (ii) Pixel nền có thể đổi mà display list không đổi, qua các đường damage riêng: revision texture (ADR 0015 QĐ-13), thử lại chất lượng phần tử `deficient`, lùi theo ngân sách, đổi `B_eff` (8.2), backdrop khác nằm phía dưới. Thiếu một đường là trả ảnh cũ mà không báo. (iii) Lợi ích nhỏ: khung có backdrop và `a > 0` đã vẽ toàn khung (QĐ-5), bước 4 vẫn phải đọc `B` mới, nên khoá theo nền chỉ tiết kiệm bước 1 ở khung mà nền không đổi.
  - Quan hệ với ADR 0015 QĐ-11 ("cache kết quả backdrop chỉ hợp lệ khi vùng thu không bị damage"): câu đó là điều kiện **cần**. ADR này chặt hơn (không cache) nên không trái 0015 (M-26). Cache tầng nền theo damage là phần cộng thêm về sau, cần ADR hoặc gói việc riêng có test oracle.
  - Test: X20.
- Lớp chỉ lưu trường; cache hiệu ứng mới dùng.
- **Một kiểu khoá cho segment và lớp** (Q18): `SegmentKey` dùng chung, nên một widget có thể dùng cùng giá trị khoá cho segment và lớp của nó. Hai không gian khoá vẫn tách nhau trong engine: khoá lớp chỉ so với khoá lớp (cache), khoá segment chỉ so với khoá segment (damage); trùng giá trị giữa một segment và một lớp không phải lỗi. `SegmentKey` đã có, nên không cần `LayerId` tạm. Lưu ý: E-D1 coi khoá segment **trùng trong một mức** là lỗi hợp đồng nhẹ (khung đó vẽ toàn khung, đếm `duplicate_segment_keys`); quy tắc đó chỉ xét segment với segment, khoá của lớp không tham gia.

### QĐ-5 — Backdrop và gốc backdrop

- **`Effect::Backdrop(BackdropFilter)`**: tầng nền của lớp là ảnh **những gì đã vẽ phía sau** lớp, mờ σ, áp ma trận màu (bão hoà, độ sáng), phủ `tint`, cộng nhiễu hạt, viền sáng trong (tuỳ chọn); trong hình, nó **thay** nền gốc theo mặt nạ (nội suy theo `M`, không chồng lên nền gốc), theo công thức duy nhất của QĐ-3 bước 4.
- **Gốc backdrop** (theo ngữ nghĩa "Backdrop Root" của CSS Filter Effects 2): backdrop chỉ thấy nội dung đã vẽ trước nó **trong gốc gần nhất**. Gốc là: danh sách cấp cao nhất của khung (đọc `R`, ADR 0015 QĐ-9); **mỗi lớp tổ tiên cần target** (QĐ-3); **mỗi viewport** (đọc target của viewport). Hệ quả có tài liệu: một bảng kính nằm trong lớp có `opacity < 1` chỉ thấy nội dung của lớp đó, không thấy nền trang (như CSS). Muốn làm mờ dần một bảng kính, đặt `opacity` lên **chính** lớp có `Backdrop`.
- **Màu lùi `fallback` luôn đặc:** alpha của `fallback` được **ép về 1** (mọi giá trị, kể cả NaN), ở **hai nơi đọc trường**: `with_fallback` lúc dựng (mặc định của `new`/`glass` là dẫn xuất từ `tint`, `fallback = None`, 4.4 "Trạng thái màu lùi"), và bộ vẽ lúc lập kế hoạch lùi qua `effective_fallback()` (trường công khai có thể bị gán thẳng; cùng quy tắc kẹp lúc dựng và lúc vẽ ở mục 4). `with_effects` cũng lưu bản đã ép, nên danh sách không bao giờ giữ alpha NaN (QĐ-9 bảng 1). Không dùng `Error::InvalidEffect`: `with_*` trả `Self`, không trả `Result`, và lúc vẽ không thêm loại lỗi khung (QĐ-9); lỗi dữ liệu chỉ ở bước dựng cấu trúc, còn giá trị số ngoài miền thì kẹp. Lý do ép thay vì cho alpha tuỳ ý: phương án lùi là "nền đặc" (K4), alpha < 1 làm lộ nội dung phía sau mà lúc lùi không được thu, nên ảnh phụ thuộc thứ không có. Ghi vào rustdoc. Test: X1 (dựng), X4 (vẽ).
- **Backdrop chồng backdrop** thấy bảng phía dưới (đã vẽ trước trong cùng gốc), như CSS.
- **Đọc gốc** (`R`, lớp, viewport): pass đầu của chuỗi mờ đọc **thẳng** target của gốc, không chép vùng thu. Pass vẽ của gốc được cắt tại mỗi backdrop chạy thật, nên lúc đọc không pass nào đang ghi gốc (vẫn giữ luật "không pass nào vừa đọc vừa ghi cùng target", ADR 0015 QĐ-7). Bản chép duy nhất còn lại là `B̂` cỡ hộp hình (QĐ-3 bước 4). Backdrop lồng **không đọc** `R`.
- **Biên đọc của gốc.** Gọi `T_P` là hộp target của gốc, `G_P` là vùng có thể có nội dung của gốc (`R`: đích; lớp: hình ∩ clip ∩ đích; viewport: hộp clip của viewport ∩ clip ∩ đích), `T_P ⊆ G_P`. Điểm đọc ngoài `G_P` được **kẹp cạnh** vào `G_P`; điểm (đã kẹp) trong `G_P` mà ngoài `T_P` đọc **0** (trong suốt), vì gốc không có nội dung ở đó. Gốc `R` có `T_P = G_P` nên luôn là kẹp cạnh.
- **Chọn đường và `R` (giữ nguyên ADR 0015 QĐ-9):** mọi backdrop, ở gốc hay lồng, được tính là "pass đọc cảnh" cho quy tắc tồn tại `R` và cho bộ chọn đường. Khung có backdrop vì vậy đi F (hoặc C khi `a = 0`), không đi D, trừ khi `R` không có vì ngân sách. Làm thế để không thêm ngoại lệ vào QĐ-9 (cái giá: `R` có thể được cấp dù chỉ có backdrop lồng; đếm được qua `backdrops` và `ResourceStats`). Khi `R` không có (đường D, phương án lùi của QĐ-9): backdrop ở **gốc cấp cao nhất** lùi; backdrop **lồng** vẫn chạy được vì gốc của nó là target lớp/viewport. Bản cơ bản (`BackdropPanel`) chưa chạy backdrop trong viewport: nó dùng phương án lùi, không tính là pass đọc cảnh và không chiếm hạng của `MAX_BACKDROPS`, tới khi backdrop xong.
- **Gốc bị lùi:** nếu lớp tổ tiên là gốc của một backdrop lồng mà chính lớp đó lùi (không có target, QĐ-8), backdrop lồng lùi theo (màu đặc), vì không còn gốc để đọc.
- **Trần:** `MAX_BACKDROPS` (đề xuất 8 mỗi khung, Q9), mọi gốc. Trần xếp hạng theo thứ tự vẽ **tiền tố** của display list (lớp được đếm trước nội dung của nó), chỉ đếm backdrop **đủ điều kiện** (hộp ghép không rỗng, lớp không bị cull, gốc có target), và xếp **trước** khi xét ngân sách. 8 hạng đầu có quyền thử; từ hạng 9 dùng phương án lùi, đếm `effects_skipped`. Backdrop trong 8 hạng đầu lùi vì ngân sách thì **không** nhường chỗ cho hạng 9. Thứ tự vẽ là tất định nên tập bị lùi vì hạng tất định và không phụ thuộc kết quả thang ngân sách của các backdrop đã xếp hạng.
- **Damage:** ADR 0015 QĐ-9 áp nguyên: khung có ít nhất một backdrop và `a > 0` vẽ toàn khung (kể cả backdrop lồng, để thận trọng).

### QĐ-6 — Bộ lọc nội dung: `Blur`, `DropShadow`, `ColorMatrix`, `Noise`

- **`Blur`**: Gaussian σ trên ảnh nội dung (premultiplied, kẹp cạnh trong vùng target). Biên mở rộng theo QĐ-12. Cài đặt: tách hai pass, hạ độ phân giải `d` theo σ; API không lộ `d`.
- **`DropShadow`**: lấy kênh alpha của ảnh hiện tại, mờ σ, dịch `offset`, nhân `color` (cả alpha), ghép **dưới** ảnh. Không có `spread` (nới alpha của nội dung bất kỳ cần phép giãn hình thái, ngoài phạm vi; bóng có spread của hình chữ nhật dùng QĐ-2).
- **`ColorMatrix`**: ma trận 4×5 hàng chính (như `feColorMatrix`), áp lên **RGBA không nhân alpha, tuyến tính**, rồi kẹp `[0, 1]` và nhân alpha lại. **Pixel có alpha 0 giữ nguyên trong suốt** (khác `feColorMatrix`, nơi cột hằng số của hàng alpha tô được cả vùng lọc): nhờ vậy `ColorMatrix` không nở biên (QĐ-12) và ảnh không phụ thuộc cỡ target. Hàm dựng: `identity`, `saturate(s)`, `brightness(b)`, `contrast(c)`, `grayscale(g)`, `then(other)` (ghép). Phần tử không hữu hạn ⇒ ma trận đồng nhất.
  - **Định nghĩa chính xác** (Q22): với mỗi pixel premultiplied tuyến tính `(R, G, B, A)`: (1) `A = 0` ⇒ ra `(0, 0, 0, 0)`, dừng; (2) bỏ nhân alpha: `c = (R/A, G/A, B/A, A)`; (3) nhân ma trận 4×5 hàng chính (20 phần tử, cột thứ 5 là hằng số): `c'ᵢ = Σⱼ m[5i + j] · cⱼ + m[5i + 4]`; (4) kẹp từng kênh của `c'` vào `[0, 1]`; (5) nhân alpha lại: `(c'₀ · c'₃, c'₁ · c'₃, c'₂ · c'₃, c'₃)`. Tính bằng `f32` trong shader; tham chiếu CPU dùng `f64` cùng các bước.
  - **Miền hệ số.** Hệ số hữu hạn lớn làm bước (3) tràn `f32`. Mọi phần tử hữu hạn kẹp vào `[−2^64, 2^64]`; kẹp, không lỗi. Phần tử trong miền giữ nguyên bit (trừ `−0`). `−0 => +0`, để `then` với `IDENTITY` giữ bit. Một hàm chuẩn hoá dùng chung cho hàm dựng và `with_effects`, kể cả khi gán thẳng trường `pub m`; có phần tử không hữu hạn thì cả ma trận về `IDENTITY`. Hợp đồng `then`: chuẩn hoá cả hai ma trận đầu vào trước khi nhân; nhân và cộng trung gian bằng `f64`, rồi kẹp vào cùng miền, ép `f32`, sau đó mới đổi `−0` thành `+0` (phép ép có thể sinh `−0`).
  - **Nhiều `ColorMatrix` liên tiếp trong danh sách: KHÔNG gộp.** Mỗi phần tử là một lượt đủ năm bước trên, có kẹp và nhân alpha riêng. Lý do: nhân hai ma trận trước bỏ mất phép kẹp ở giữa, nên ảnh khác khi kết quả trung gian ra ngoài `[0, 1]` (vd. `brightness(2)` rồi `brightness(0,5)` trên kênh 0,8: lần lượt cho 0,5; tích ma trận cho 0,8). Không gộp vẫn không thêm pass: các `ColorMatrix` cuối danh sách cùng chạy trong pass ghép, shader áp lần lượt (tối đa `MAX_EFFECTS_PER_LAYER` ma trận trong uniform).
  - **`then(next)`** là phép nhân ma trận **do ứng dụng chọn**: cho **một** `ColorMatrix` (một lần kẹp). Rustdoc ghi rõ `a.then(b)` khác `[a, b]` khi trung gian ra ngoài `[0, 1]`. Bão hoà và độ sáng của `BackdropFilter` (QĐ-5) là một ma trận tích như vậy (một lần kẹp).
  - Test: X16 (mục 8).
- **`Noise`**: hạt đơn sắc trung bình 0, biên độ `amount ∈ [0, 1]`, cộng vào RGB premultiplied theo tỷ lệ alpha (không đổi alpha, không tô vùng trong suốt). Giá trị hạt là hàm băm của `(toạ độ pixel vật lý tương đối với một gốc neo, seed)`. **Gốc neo** là góc trên-trái của hình lớp (nếu có) hoặc của biên nội dung **chưa cắt** theo clip tổ tiên, làm tròn về pixel nguyên; không phải góc của vùng target (vùng target bị clip tổ tiên cắt, nên hạt sẽ trượt khi bảng cuộn qua mép clip). Tất định, không đồng hồ, không RNG hệ thống (K10); hạt đi cùng lớp khi lớp di chuyển nguyên pixel, đứng yên khi nội dung phía sau cuộn (Q16).
- **Gộp pass:** `ColorMatrix` và `Noise` nằm **cuối** danh sách (sau mọi `Blur`/`DropShadow`) được gộp vào pass ghép, không thêm pass. Đứng trước một `Blur`/`DropShadow` thì chạy thành pass riêng (đếm `effect_passes`), để thứ tự danh sách luôn đúng nghĩa; khi đó chúng có phương án lùi riêng (QĐ-8).
- Tối đa `MAX_EFFECTS_PER_LAYER` bộ lọc nội dung (đề xuất 4, Q17); vượt ⇒ lỗi khi dựng (QĐ-9).

### QĐ-7 — `Refraction` (khúc xạ)

- **Tên công khai:** `Refraction` (Q6). Tài liệu công khai **không** dùng cụm "Liquid Glass".
- **Mô hình** (chốt ở đây): nguồn dịch chuyển **chỉ là hình lớp** (SDF), không texture. Tấm kính lồi phẳng ở giữa, cong trong dải viền rộng `bevel`; tia nhìn vuông góc màn hình khúc xạ một lần qua lớp dày `thickness`, chiết suất `ior` (Snell, xấp xỉ góc nhỏ); độ lệch `Δ` dùng để lấy mẫu **tầng nền đã mờ** của `Backdrop` cùng lớp tại `p + Δ(p)`. `specular` = cường độ phản xạ gương (Fresnel Schlick + đèn hướng cố định).
- **Công thức `Δ`** (dp, cùng hệ toạ độ với hình; đổi sang pixel bằng `× scale`). Với điểm `p`:
  - `d(p)` = khoảng cách từ `p` vào tới mép hình (`d = −SDF(p)`, dương bên trong; cùng `d` với mặt nạ `M` của QĐ-3); `d⁺(p) = max(d(p), 0)`; `n̂(p)` = pháp tuyến hướng ra ngoài của mép gần nhất (`∇SDF` chuẩn hoá, xác định cả ở hai phía mép); `b` = `bevel` đã kẹp vào `[0, min(w, h)/2]`.
  - Độ dốc của hồ sơ: `g(d) = 2 · (1 − d/b)` khi `0 ≤ d < b`; `g(d) = 0` khi `d ≥ b`; `b = 0` ⇒ `g ≡ 0`. (Hồ sơ độ cao chuẩn hoá `s(t) = 1 − (1 − t)²`, `t = d/b`, có `s'(t) = 2(1 − t)`: dốc nhất ở mép, phẳng từ `d = b` vào trong.)
  - Độ lệch **cơ sở** (chưa kẹp): `Δ₀(p) = −thickness · (1 − 1/ior) · g(d⁺(p)) · n̂(p)` (hướng vào trong: kính lồi phóng to nền). Định nghĩa cho **mọi** `p` có `M(p) > 0`, kể cả phần dải khử răng cưa ngoài mép (`−0,5 < d_px < 0`): ở đó `d⁺ = 0` nên độ lệch bằng độ lệch tại mép (khúc xạ liên tục qua mép, không có đường nối giữa pixel mép trong và pixel phủ một phần ngoài mép).
  - **Độ lệch theo kênh:** với mỗi kênh `c ∈ {R, G, B}`, `Δ_c(p) = s_c · Δ₀(p)`, rồi kẹp độ dài `|Δ_c(p)| ≤ MAX_REFRACTION_OFFSET_DP` (kẹp **sau** khi nhân hệ số kênh, giữ hướng). Hệ số kênh `s_c = 1 + k_c · dispersion`, `(k_R, k_G, k_B) = (−K_DISP, 0, +K_DISP)`, `dispersion ∈ [0, 1]` (đã kẹp), `K_DISP ∈ (0, 1]` là hằng **nội bộ** chốt ở khúc xạ (giá trị dùng trong ví dụ: 0,5; chưa xem bằng mắt). Vì `K_DISP · dispersion ≤ 1` nên `s_c ≥ 0`: không kênh nào đổi hướng. `dispersion = 0` ⇒ `s_c = 1`, ba kênh cùng `Δ`. Đây là mô hình tuyến tính quanh `ior` (không phải ba `ior` riêng): độ lệch của kênh tỷ lệ với độ lệch cơ sở, nên biên tính được chính xác. Mặt nạ `M` của hình không lệch; alpha của mẫu `N` lấy tại điểm của kênh G (mục "Lấy mẫu").
  - **Biên `Δmax`** = max theo kênh `c ∈ {R, G, B}` của `sup |Δ_c(p)|` trên **mọi** điểm `p` được lấy mẫu, tức `M(p) > 0`. Vì `Δ₀` dùng `d⁺`, phần dải ngoài mép cho đúng giá trị tại mép, nên supremum không đổi so với tính trên `d ≥ 0`. Khi `b > 0`: `|g| ≤ 2`, đạt ở mép (`d = 0`, `g(0) = 2`), và `|n̂| = 1`, nên `sup_p |Δ₀(p)| = 2 · thickness · (1 − 1/ior)`. Khi `b = 0`: `g ≡ 0` nên `Δ₀ ≡ 0` (không xét `b` thì công thức cho số dương khi độ lệch thật bằng 0 và thu vùng nền thừa). `max_c s_c = 1 + K_DISP · dispersion` (kênh B). Do đó (dp; `thickness`, `ior`, `dispersion` đã kẹp, `b` là `bevel` đã kẹp như trên):
    `Δmax = 0` khi `b = 0`;
    `Δmax = min(MAX_REFRACTION_OFFSET_DP, (1 + K_DISP · dispersion) · 2 · thickness · (1 − 1/ior))` khi `b > 0`.
    Cả hai nhánh là supremum **chính xác**, không phải cận trên bảo thủ. `b = 0` gồm cả `bevel = 0` và hình suy biến (`min(w, h) = 0`).
    Trần `MAX_REFRACTION_OFFSET_DP` áp cho `Δmax` **đã gồm dispersion**, không cho `Δ₀`: kẹp `Δ₀` trước rồi nhân `s_B` có thể cho `|Δ_B|` tới `(1 + K_DISP) · MAX_REFRACTION_OFFSET_DP`, vượt trần và vượt vùng thu. `Δmax` là số **duy nhất** mà QĐ-12 cộng vào vùng đọc của `Backdrop` (không chỗ nào tính lại theo `ior` cơ sở).
  - **Giá trị dịch chuyển 0:** `Δ_c = 0` ở mọi kênh khi (i) `p` ở vùng phẳng giữa (`d ≥ bevel`); (ii) `thickness = 0`; (iii) `ior = 1`; (iv) `bevel = 0`. Lớn nhất ở mép (`d⁺ = 0`), gồm cả dải khử răng cưa ngoài mép.
  - **Lấy mẫu theo `M`, không theo dấu `d`** (lấy theo dấu `d` thì trái với mặt nạ có khử răng cưa: tâm pixel ngay ngoài mép có `d < 0` mà độ phủ `> 0`). `M(p) > 0` ⇒ lấy mẫu `N_Δ(p)` với `Δ_c` ở trên, kể cả khi `d(p) < 0`; `M(p) = 0` (chỉ khi `d_px ≤ −0,5`) ⇒ không lấy mẫu, và số hạng `M · N_Δ` của QĐ-3 bước 4 bằng 0 nên giá trị của `N_Δ` ở đó không ảnh hưởng ảnh. Ở dải `d_px ∈ (−0,5, 0,5)` ảnh là `M · N_Δ + (1 − M) · B` (QĐ-3 bước 4) với `N_Δ` lấy ở độ lệch mép: nội suy liên tục từ nền gốc tới tầng nền khúc xạ. Mọi điểm lấy mẫu vẫn nằm trong vùng thu: pixel có `M > 0` có tâm cách hình dưới 0,5 px nên thuộc hộp pixel của hình (làm tròn ra ngoài, QĐ-12), và `|Δ_c| ≤ Δmax`.
  - **Lấy mẫu:** `dispersion > 0` ⇒ ba lần lấy mẫu `N` (tại `p + Δ_R`, `p + Δ_G`, `p + Δ_B`, lấy kênh tương ứng); `dispersion = 0` ⇒ một lần (ba kênh cùng điểm). Chi phí ở mục 6.
  - **Ghép:** khúc xạ chỉ đổi **chỗ lấy mẫu** của `N`, không có phép ghép riêng. Tầng nền khúc xạ `N_Δ(p) = (N(p + Δ_R).r, N(p + Δ_G).g, N(p + Δ_B).b, N(p + Δ_G).a)` (premultiplied), rồi kẹp từng kênh màu vào `[0, N_Δ.a]` để giữ premultiplied hợp lệ (ba điểm có alpha khác nhau chỉ khi nền không đục; nền đục thì phép kẹp không đổi gì; `dispersion = 0` thì ba điểm trùng nhau, `N_Δ(p) = N(p + Δ₀)`, không kẹp). Số hạng `specular`, như viền sáng của `BackdropFilter`, là một phần của tầng nền đã lọc (QĐ-3 bước 1). `N_Δ` thay `N` trong công thức duy nhất của QĐ-3 bước 4; `B` vẫn là nền gốc **tại `p`** (không lệch). Hệ quả: `Δ = 0` (vd. `thickness = 0`) ⇒ `N_Δ = N`, nên thêm `specular = 0` thì ảnh bằng backdrop trần (4.4); `Δ = 0`, bộ lọc đồng nhất, `specular = 0` ⇒ bất biến `out = B` của QĐ-3 giữ nguyên.
  - Ở góc bo có `bevel` lớn hơn bán kính góc, `n̂` đổi hướng đột ngột trên đường phân giác của góc nên có thể thấy đường nối; chấp nhận ở bản đầu, chốt bằng mắt ở M-V4 ("Chưa kiểm").
- **Bắt buộc có `Backdrop` trong cùng lớp** (khúc xạ là cách lấy mẫu tầng nền); thiếu ⇒ lỗi khi dựng (QĐ-9). Tối đa một `Refraction` mỗi lớp.
- **Bản đồ dịch chuyển bằng texture (`with_displacement`, FX12): HOÃN khỏi ADR này**. Lý do: texture của ADR 0013 lưu **màu** `Rgba8UnormSrgb` **premultiplied** (ADR 0013 QĐ-3 (b)): khi lấy mẫu, phần cứng giải mã sRGB (phi tuyến) và kênh màu đã nhân alpha, nên R/G không phải số tuyến tính dùng làm vectơ được. Chờ ADR mở rộng Texture API có định dạng **dữ liệu tuyến tính** (vd. `Rgba8Unorm` không sRGB, không nhân alpha; ADR 0013 QĐ-3 đã để dành `create_texture_with` cho "RGBA8 tuyến tính"), với mã hoá đề xuất: **giữa thang là dịch chuyển 0**. Lưu ý cho ADR đó: ở 8 bit, `128/255 = 0,50196 ≠ 0,5`, nên công thức `(kênh − 0,5) × 2 × MAX_REFRACTION_OFFSET_DP` cho mã 128 một độ lệch khoảng 0,5 dp chứ không phải 0; phải giải mã theo mã nguyên, vd. `Δ = (mã − 128) / 127 × MAX_REFRACTION_OFFSET_DP` (mã 128 ⇒ đúng 0, kẹp mã 0 về 1). ADR mở rộng chốt. Cùng hoãn: damage theo revision của bản đồ và phụ thuộc cache (M-21), lùi khi handle chết (M-8). Khi thêm lại là cộng thêm (`Refraction` `#[non_exhaustive]`). Q23.
- **Giới hạn (ghi vào rustdoc):** chỉ khúc xạ nội dung **đã vẽ phía sau** trong cùng gốc backdrop, cùng khung; không thấy nội dung vẽ sau, không thấy ngoài đích; `|Δ_c| ≤ MAX_REFRACTION_OFFSET_DP` (đề xuất 64 dp) ở **mọi** kênh, kể cả khi có `dispersion`; ngoài vùng thu (do gốc backdrop hay đích cắt) thì kẹp cạnh (kéo màu; theo "Biên đọc của gốc" ở QĐ-5); một lần khúc xạ, không phản xạ trong, không bóng đổ thật, không phải dò tia 3D; hoạt ảnh do ứng dụng đổi tham số mỗi khung, mỗi khung có refraction tốn như một khung có backdrop.

### QĐ-8 — Phương án lùi bắt buộc

| Hiệu ứng | Phương án lùi (ảnh khi không chạy được) | Khi nào lùi | Đếm |
|---|---|---|---|
| `RectPrimitive` paint gradient | Tô `fill` (màu lùi) cùng hình, cùng viền | Buffer paint của khung vượt trần (`MAX_FRAME_PAINT_STOPS`, đề xuất 65.536 stop, chưa đo) hoặc ngân sách. Quad của chính hình không vừa thì bỏ hình như hôm nay (`rects_dropped`, `gpu/draw.rs:202-206`) | `effects_skipped` (Q20: đếm paint chung với hiệu ứng) |
| Bóng ngoài/trong của hình | Không bóng; hình vẫn vẽ | Ngân sách instance cho quad bóng | `effects_skipped` |
| Cả `Layer` (không cấp được target lớp) | Vẽ nội dung thẳng vào cha; `opacity` nhân vào **từng** primitive (sai ở chỗ chồng nhau, có tài liệu); hình bo góc ⇒ cắt bằng scissor theo hình bao. Mọi bộ lọc nội dung của lớp bị bỏ (như hàng của chúng); `Backdrop` ⇒ màu lùi đặc trong hình (không cần target); `Refraction` lùi cùng | Không cấp được target lớp sau thang hạ (ADR 0015 QĐ-4) | 1 cho lớp **cộng** 1 cho mỗi hiệu ứng của lớp không chạy đủ (quy tắc đếm bên dưới) |
| `Blur` | Nội dung không mờ | Sau bậc `1/8` vẫn thiếu (ADR 0015 QĐ-10) | `effects_degraded` mỗi bậc; `effects_skipped` khi lùi |
| `DropShadow` | Không bóng | Như `Blur` | như `Blur` |
| `ColorMatrix` | Nội dung không đổi màu | Gộp trong pass ghép: chỉ khi cả lớp lùi. Pass riêng (QĐ-6): không cấp được target của pass đó | `effects_skipped` |
| `Noise` | Không hạt | Như `ColorMatrix` | `effects_skipped` |
| `Backdrop` (gồm preset `glass`) | Hình tô **màu lùi đặc** (`effective_fallback()`: dẫn xuất `tint` với alpha 1 khi `fallback = None`, hoặc màu đặt riêng; alpha luôn bị ép về 1, QĐ-5, 4.4), cùng hình, cùng mặt nạ SDF; nội dung lớp vẫn vẽ. Cùng công thức QĐ-3 bước 4 với `N := F`; `F` đặc nên rút về blend src-over thường, không cần `B̂` | **Ở gốc cấp cao nhất:** không có `R` (đường D, ADR 0015 QĐ-9). **Lồng:** lớp/viewport gốc của nó lùi hoặc không có target (QĐ-5). **Mọi backdrop:** vượt `MAX_BACKDROPS`; thiếu tài nguyên sau bậc `1/8`; đang chờ thử lại sau OOM thật (8.2). **Trong viewport, tới khi có backdrop trong viewport:** luôn lùi | `effects_skipped`; bậc hạ: `effects_degraded` |
| `Refraction` | Backdrop không khúc xạ (glass thường) | Thiếu tài nguyên cho vùng thu mở rộng; backdrop của lớp đã lùi (khi đó cả hai lùi về màu đặc) | `effects_skipped` |

- **Quy tắc đếm `effects_skipped`** (để test đặt giá trị chính xác): +1 cho **mỗi** hiệu ứng (phần tử của danh sách, bóng của hình, paint gradient) không chạy ở dạng đầy đủ hay hạ mà dùng phương án lùi, **và** +1 cho lớp khi chính lớp lùi. Ví dụ: lớp có `Backdrop` + `Refraction` mà backdrop lùi ⇒ +2; lớp có `Blur` không cấp được target ⇒ +2 (lớp và `Blur`). Hiệu ứng bị bỏ vì là phép đồng nhất (QĐ-1), bóng bị bỏ theo điều kiện của 4.2, hoặc `opacity == 0` không đếm.

- Mỗi hàng có test "sổ/pool từ chối ⇒ ảnh phương án lùi, khung `Ok`": so với ảnh tham chiếu CPU của phương án lùi. "Khung `Ok`" chỉ áp cho từ chối **trước** cấp phát (QĐ-9 trường hợp (a)); lỗi GPU sau cấp phát không thuộc bảng này.
- Thứ tự hạ cho một lớp: hạ độ phân giải blur/backdrop trước (ADR 0015 QĐ-10), rồi lùi **từng hiệu ứng** theo thứ tự ngược độ tốn (Refraction → Backdrop → bộ lọc nội dung), cuối cùng mới lùi cả lớp.
- **Chất lượng `Full` của blur** là độ phân giải `d_σ` mà bộ lập kế hoạch chọn theo σ (`d ∈ {1,2,4,8}`, `σ/d ≤ 8 px`), **không** phải luôn `d = 1`. `Reduced(k)` = `d_σ × 2^k`, trần `1/8`. Khi `d_σ = 8` thì không còn bậc hạ: thiếu nữa là lùi. Đây là cách đọc ADR 0015 QĐ-10/QĐ-15 cho blur (mục 11, M-5). `Full` = `d_σ`, chất lượng giảm tính từ mức `Full`, không vượt bậc `1/8`.
- **σ lớn hơn khả năng của `d ∈ {1,2,4,8}`:** `d_σ` = `d` nhỏ nhất trong `{1,2,4,8}` có `σ_px/d ≤ 8 px`; **không** `d` nào thoả (`σ_px > 64 px`, vd. σ = 64 dp ở scale 2 cho 128 px) ⇒ `d_σ = 8` và nhân Gaussian ở độ phân giải hạ có σ = `σ_px/8` lớn hơn 8 px (tối đa `MAX_BLUR_SIGMA_PX/8` = 32 px): thêm mẫu mỗi pass, không thêm pass, không thêm bậc `d`, không đổi trần `1/8` của ADR 0015 QĐ-10. Đó vẫn là `Full` (không đếm `effects_degraded`); như mọi `d_σ = 8`, không còn bậc hạ, thiếu tài nguyên thì lùi. Không chọn: (a) kẹp `σ_px` ở 64 px (bảng kính σ 20 dp đã bị kẹp ở scale 4, ảnh đổi theo scale ngay ở giá trị thường dùng); (b) thêm bậc `d = 16` (trái trần `1/8` của ADR 0015 QĐ-10); (c) lỗi khi dựng (σ hợp lệ theo dp, scale chỉ biết lúc vẽ, trái K3) (mục 11, M-24).
- **Định dạng trung gian (Q10):** 8 bit sRGB của đích như ADR 0015 QĐ-10. `Rgba16Float` cho target của chuỗi blur/backdrop **chỉ khi thực sự cần**, tức có **cả hai**: (1) bằng chứng dải màu: golden của cảnh mẫu (gradient tối, σ lớn, backdrop trên nền trơn) lệch tham chiếu CPU `f64` quá dung sai blur (Q4), **hoặc** kiểm tay (MC-GLASS) thấy dải; (2) bằng chứng nguyên nhân là lượng tử 8 bit: chạy lại cùng cảnh với `Rgba16Float` (bản thử, không merge) thì sai số về trong dung sai. Khi bật: byte gấp đôi tính vào sổ (ADR 0015 QĐ-4), biến thể pipeline theo định dạng; API không đổi.
  - **Đã quyết:** bật cho chuỗi mờ của `Backdrop`: target của `Down`, `H`, `V` là `Rgba16Float` ở mọi σ và mọi bậc; `B̂`, `Cap`, target gốc và target nội dung giữ sRGB 8 bit của đích. `Blur`/`DropShadow` của nội dung giữ 8 bit cho tới khi có bằng chứng riêng. Trần 24 mã và Q4 không đổi. Bằng chứng, giá, điều chưa chứng minh và điều kiện trước khi merge mã: mục 12.
- Phần tử đã lùi hoặc hạ được ghi `quality_used` và thử lại theo ADR 0015 QĐ-15. Hạn thử lại dùng đồng hồ của `runtime::time` (K10).

### QĐ-9 — Lỗi

Một biến thể mới, cộng thêm: **`Error::InvalidEffect(String)`** (Q13). Lỗi **dữ liệu** chỉ ở bước dựng. Lúc vẽ, ADR này **không** thêm loại lỗi khung mới, nhưng cũng **không** hứa mọi khung có hiệu ứng đều `Ok`: lỗi GPU sau cấp phát đi theo bảng thứ hai dưới đây.

**Bảng 1 — lỗi dựng và giới hạn dữ liệu:**

| Tình huống | Kết quả |
|---|---|
| Số thực không hữu hạn hoặc ngoài miền trong tham số (σ, offset, spread, opacity, amount, ior, …) | **Kẹp**, NaN ⇒ giá trị trung tính (σ 0, opacity 0, ior 1, amount 0); **không lỗi** (như `RectPrimitive::effective_*`, `display_list.rs:96-105`, và `ImagePrimitive::with_opacity` của ADR 0013) |
| Phần tử ma trận màu không hữu hạn | Ma trận đồng nhất; không lỗi |
| **Màu của `DropShadow`** có kênh `r`, `g`, `b` hoặc `a` là NaN hoặc `±∞` | `Error::InvalidEffect` từ `LayerPrimitive::with_effects`; **không kẹp**. Hàm dựng `DropShadow::new`/`css` (trả `Self`) giữ màu; kênh hữu hạn giữ nguyên, kể cả ngoài `[0, 1]`. Lý do: màu không có giá trị trung tính để kẹp (NaN ⇒ 0 đổi màu bóng tuỳ tiện); `Color` so `==` theo `f32`, nên màu NaN làm lớp khác chính bản sao của nó: lớp "đổi" mỗi khung và damage tính lại mỗi khung; `±∞` không hỏng `==` nhưng cho NaN khi nhân premultiplied lúc vẽ. Chặn ở `with_effects` (cửa duy nhất vào danh sách hiệu ứng) giữ `==` ổn định. Tiền lệ: màu stop không hữu hạn ⇒ `InvalidGradient`. Đây là ngoại lệ của hàng đầu bảng này và của câu "kẹp như mọi `Color` của mục 4" (4.4, `effective_fallback`); màu `tint`/`fallback` của `BackdropFilter`: hàng dưới |
| **Màu của `BackdropFilter`**: `tint` có kênh `r`, `g`, `b` hoặc `a` không hữu hạn, hoặc `fallback = Some(c)` có `r`, `g` hoặc `b` không hữu hạn | `Error::InvalidEffect` từ `LayerPrimitive::with_effects`; **không kẹp**. Alpha của `fallback` không gây lỗi: luôn chuẩn hoá về 1, kể cả NaN (QĐ-5) |
| σ hợp lệ theo dp nhưng `σ_dp × scale` vượt khả năng của `d ∈ {1,2,4,8}` hoặc vượt `MAX_BLUR_SIGMA_PX` (scale chỉ biết lúc vẽ) | **Không lỗi**, không lùi, không đếm: `d_σ = 8` với nhân rộng hơn; trên `MAX_BLUR_SIGMA_PX` thì kẹp `σ_px` (QĐ-1, QĐ-8) |
| Hơn `MAX_EFFECTS_PER_LAYER` bộ lọc nội dung; hơn một `Backdrop` hoặc một `Refraction`; `Refraction` không có `Backdrop`; `Backdrop`/`Refraction` trên lớp không có hình | `Error::InvalidEffect` từ `LayerPrimitive::with_effects` (hình phải đặt bằng `with_shape` **trước**; `with_shape` không bỏ được hình, nên bất biến giữ được) |
| Lồng lớp vượt `MAX_LAYER_DEPTH`, kể cả lồng gián tiếp qua `Clip`/`Segment`/`Viewport` (QĐ-3) | `Error::InvalidEffect` từ `LayerPrimitive::new` |
| Lồng chung (segment, clip, viewport, lớp tính chung) sâu hơn `MAX_SEGMENT_DEPTH` (E-D1) | **Không lỗi**: kẹp lúc `DisplayList::push`, phần sâu hơn bị bỏ, `Diagnostics::nested_too_deep` mỗi lần vẽ (như hiện nay, QĐ-3) |
| Hình lớp không hữu hạn, rộng/cao `<= 0` | `Error::InvalidEffect` từ `LayerShape::rounded_rect` |
| `BackdropPanel::new`: `rect` không hữu hạn hoặc rộng/cao `<= 0`; màu không hữu hạn (như hàng `BackdropFilter`); nội dung có viewport hoặc tấm khác, kể cả qua `Clip`/`Segment` | `Error::InvalidEffect`. Hai ca nội dung được nới thành `Ok` khi engine vẽ được lớp lồng |
| Gradient sai | `Error::InvalidGradient` (đã có, `error.rs:59`) |
| Vượt ngân sách lúc vẽ **do sổ/pool từ chối trước cấp phát**, thiếu `R`, vượt `MAX_BACKDROPS` | **Không lỗi**: phương án lùi + đếm (QĐ-8); chi tiết ở bảng 2 trường hợp (a). Offscreen cũng **không** trả `Error::Budget` vì hiệu ứng lùi (khác primitive bị bỏ vì ngân sách hôm nay: `over_budget` tăng thì `render` trả lỗi, `offscreen.rs:417-419`): hiệu ứng lùi vẫn cho ảnh hợp lệ, nên **không** cộng `Diagnostics::over_budget`. Đây là ngoại lệ có chủ đích của ADR 0015 QĐ-4 bước 6 ("tài nguyên nhóm Khung ⇒ … `Error::Budget` (offscreen)"), áp riêng cho target hiệu ứng có phương án lùi (mục 11, M-7; thiếu ngân sách mà có phương án lùi hợp lệ thì offscreen trả `Ok`, GPU OOM thật vẫn trả lỗi, bảng 2 (c)). Tài liệu `over_budget` (`resource.rs:111`, "Trong các mục bị bỏ ở trên") sửa thành "trong `glyphs_dropped`…`rects_dropped`", và hai trường mới đặt **sau** nó |

- Vì sao không dùng `InvalidClip`/`InvalidGradient` cho lớp: thông điệp và nhánh `match` của ứng dụng nên phân biệt được nguồn lỗi; thêm biến thể vào enum `#[non_exhaustive]` là cộng thêm.

**Bảng 2 — tài nguyên hiệu ứng lúc vẽ: khung hiện tại (k) và trạng thái cho khung sau.** Chỉ trường hợp (a) cho khung `Ok`. Các dòng mã trích là lúc soạn (đọc mã, chưa chạy).

| # | Trường hợp | Phát hiện khi nào | Khung k | Sự kiện, chẩn đoán | Trạng thái cho khung sau |
|---|---|---|---|---|---|
| (a) | `MemoryLedger`/`TargetPool` **từ chối** (thang ADR 0015 QĐ-4), trước khi tạo tài nguyên GPU | CPU, lúc lập kế hoạch khung k | Hạ hoặc lùi theo QĐ-8; ảnh hợp lệ. Cửa sổ: `FrameOutcome::Success`. Offscreen: `Ok(ảnh)`, **không** cộng `over_budget` (M-7) | `effects_degraded`/`effects_skipped` trong `Diagnostics` và `FrameStats` của chính khung k; không sự kiện riêng | Phần tử ghi `quality_used ≠ Full` (`deficient`); thử lại theo ADR 0015 QĐ-15 (`budget_generation` đổi hoặc tới `T_RETRY`) |
| (b) | **Native, cửa sổ:** GPU báo OOM thật trong error scope của khung (tạo target hiệu ứng hay pass dùng nó) | Cuối khung k, đồng bộ (`with_frame_scopes`) | `present` đã gọi trước khi xét lỗi (`runtime/frame.rs:24-26`): khung k **có thể đã hiện**, phần hiệu ứng không xác định. Kết quả `FrameOutcome::ResourceExhausted`, `FrameAttemptOutcome::PresentedWithError` (`gpu/frame.rs:59-65`). **Không `Ok`** | `PlatformEvent::Frame` (`should_report`, `runtime/frame.rs:58-61`); `FrameStats` của lần thử mang kết quả lỗi. Bộ đếm `effects_*` của khung k là số **lúc lập kế hoạch**, không phản ánh lỗi GPU | Grant của tài nguyên tạo hỏng hoàn trả (ADR 0015 QĐ-4). Scope là của **khung** nên không biết hiệu ứng nào hỏng (như ADR 0018 QĐ-9 mục 7) ⇒ mọi phần tử hiệu ứng của khung k ghi `deficient`; khung kế tiếp vẽ toàn khung (ảnh đã hiện không tin được). Engine **không** vẽ lại ngay (`ResourceExhausted` không yêu cầu vẽ lại, `runtime/frame.rs:48-50`): yêu cầu một khung `QualityRetry` theo lịch QĐ-15, để không tạo vòng OOM (bản cơ bản `BackdropPanel` trước khi có `B_eff`: không yêu cầu khung nào, theo luật riêng ở 8.2). Ngân sách hiệu dụng `EffectTransient` của các khung sau bị hạ theo 8.2 (hạng mục bắt buộc của lớp/blur) |
| (c) | **Offscreen:** OOM thật | Trong `render`, đồng bộ | `Err(Error::Budget("GPU out of memory: …"))` (`offscreen.rs:317`), không ảnh | Lỗi trả về | Như (b): phần tử `deficient`; lần `render` sau **lập kế hoạch lại theo tài nguyên còn lại** của sổ và ngân sách hiệu dụng đã hạ (8.2). **Không hứa `Ok`**: OOM có thể do loại tài nguyên khác, hoặc bộ nhớ vẫn thiếu ở mức đã hạ (8.2 có sàn), nên lần sau có thể lại `Err(Error::Budget)`; engine không tự thử lại trong một lệnh `render` |
| (d) | **Web:** OOM thật | **Bất đồng bộ**: khung k ở `Unconfirmed` tới khi scope trả (ADR 0018 QĐ-9 mục 2); tối đa N = 2 khung chưa xác nhận (mục 3) | Khung k đã submit, có thể đã hiện. Khung k+1 có thể **đã mã hoá** với cùng kế hoạch trước khi kết quả của k tới, và hỏng theo. `FrameAttemptOutcome::Failed(OutOfMemory)` (ADR 0018 QĐ-9 mục 6) của khung k tới **muộn** | `FrameStats` của khung k hoàn tất ở lượt vòng lặp sau, mang kết quả lỗi; bộ đếm `effects_*` vẫn là số lúc lập kế hoạch | Hạ/lùi (gồm hạ ngân sách hiệu dụng, 8.2) áp từ khung **đầu tiên được mã hoá sau khi** kết quả tới (muộn nhất k+2 với N = 2), không phải từ khung k: hiệu ứng bị bỏ ở khung **sau**. Khung k+1 lỗi thì báo riêng (và không hạ thêm, 8.2). Còn lại như (b) |
| (e) | **Validation** từ pass hay target hiệu ứng | Native: cuối khung, đồng bộ. Web: như (d) | Cửa sổ: `FrameOutcome::GpuError`, `PresentedWithError`. Offscreen: `Err(Error::Device("GPU validation error: …"))` (`offscreen.rs:318`). **Không `Ok`** | `PlatformEvent::Frame` | Là **lỗi cài đặt** (kế hoạch pass hay shader sai), không phải thiếu tài nguyên: **không** hạ chất lượng, **không** thử lại theo QĐ-15 (hạ không chữa được lỗi). Lỗi kế hoạch mà CPU tự phát hiện vẫn theo ADR 0015 QĐ-6 (`debug_assert`, bỏ nhóm, `effects_skipped`) |
| (f) | **Mất device** | Callback (`GpuHealth`, `runtime/frame.rs:27-29`); web: ADR 0018 QĐ-9 mục 5 | Như hôm nay: khung có thể vẫn báo `Success` nếu callback chưa chạy, khung sau báo lỗi. Offscreen: `Error::DeviceLost` | Như hôm nay; web: `PlatformEvent::GpuLost`. **[Chưa có mã; ADR 0014 9.13]** Bỏ `GpuLost`, web dùng cùng tên với native: `Frame(GpuError(DeviceLost))`, `GpuRestored`, `GpuUnavailable` (ADR 0014 9.13, ADR 0018 QĐ-9 mục 5) | Target pool, cache lớp và `R` thành `Dead` (ADR 0015 QĐ-5). Hiệu ứng không có trạng thái riêng cần khôi phục: dựng lại từ `DisplayList` sau khi device được tạo lại |

- **Khung hiện tại và trạng thái cho khung sau là hai thứ khác nhau.** Bộ đếm `effects_*` của `FrameStats` (QĐ-10) là kết quả **lập kế hoạch** của lần thử; kết quả GPU của lần thử là `FrameAttemptOutcome`. Test không suy cái này từ cái kia. Một khung có thể vừa `effects_skipped = 0` vừa `PresentedWithError`.
- Mọi câu "khung `Ok`" khác trong ADR này (K3, QĐ-8, X4) chỉ áp cho trường hợp (a).
- **Kiểm chứng:** X15 (mục 8).

### QĐ-10 — Bộ đếm

- **`Diagnostics`** (cộng dồn, `resource.rs:84`): `effects_degraded`, `effects_skipped` như ADR 0015 QĐ-6/4.2; **không** thêm trường nào khác, trừ bốn bộ đếm của cơ chế hạ ngân sách hiệu dụng sau OOM thật (8.2): `effect_budget_lowerings`, `effect_budget_restores`, `effect_budget_probe_failures`, `effect_budget_floor_hits`.
- **`FrameStats`** (một lần thử): các trường của ADR 0015 QĐ-12/QĐ-15 (`passes` đã có, `targets_created`, `transient_peak_bytes`, `effect_passes`, `effects_cached`, `backdrop_full_redraws`, `effects_deficient`, `effects_retried`, `plan_rebuilds`, `resource_damage_rects`), cộng đề xuất của ADR này (Q20):
  - `effects_degraded`, `effects_skipped`: cùng nghĩa với `Diagnostics`, **tính trong lần thử** (tiền lệ `buffers_created`, `profile.rs:189-191`), để test đặt kỳ vọng mỗi khung mà không trừ hai ảnh chụp;
  - `layers` (lớp được ghép qua target), `layers_flattened` (lớp vẽ thẳng theo QĐ-3), `layers_culled` (rỗng/ngoài đích/`opacity == 0`);
  - `backdrops` (backdrop chạy thật), `shadows` (bóng giải tích đã vẽ, ngoài + trong);
  - `effect_budget_bytes: Option<u64>`, `effect_budget_probe: bool` (ngân sách hiệu dụng dùng cho lần thử và cờ khung thử nâng, 8.2).
- Mọi bộ đếm là tất định khi **mọi** đầu vào sau giống nhau: cảnh, scale, ngân sách và hạn mức `GpuLayer`, trạng thái pool/sổ/cache lớp từ các khung trước (như `FrameStats` đã ghi "cùng trạng thái cache", `profile.rs:160`), và đồng hồ dùng cho lịch thử lại (ADR 0015 QĐ-15). Test dùng đồng hồ giả và chuỗi khung cố định; dùng làm cổng CI (K11).
- `pinned_over_quota_bytes` (ADR 0015 QĐ-14) cũng ở `FrameStats`; ADR này không đổi nó.

### QĐ-11 — Nhóm API (ADR 0018 QĐ-13) và quy tắc web

- **Mọi kiểu và hàm của ADR này thuộc nhóm Đồng bộ** ("dựng `DisplayList`"): dữ liệu thuần, không chờ GPU, như nhau trên native và web.
- **Không có API nào trả kết quả GPU.** Kết quả của hiệu ứng (chạy đủ, hạ, lùi) chỉ thấy qua bộ đếm. Bộ đếm của QĐ-10 sinh ở bước lập kế hoạch trên CPU nên có cùng lúc với các bộ đếm khác của `FrameStats`; lỗi GPU của khung (OOM thật, validation, mất device) đi theo `FrameAttemptOutcome` như mọi khung, và trên web tới bất đồng bộ (ADR 0018 QĐ-9); hệ quả cho khung hiện tại và khung sau ở QĐ-9 bảng 2. Không có bản `*_blocking` nào.
- Không hiệu ứng nào của ADR này đọc texture của ứng dụng (bản đồ dịch chuyển đã hoãn, QĐ-7), nên không dùng hợp đồng `Pending/Ready/Failed` của ADR 0013.
- **Không thêm API Native-only.**
- Mã cài đặt tuân K10: không `Instant::now` (hạn thử lại lấy từ `Clock` của `runtime::time`), nhiễu không dùng RNG hệ thống, không luồng, không đọc tệp.
- Shader WGSL phải hợp lệ trên WebGPU (ADR 0018 QĐ-7). Gradient đọc stop từ storage buffer chỉ đọc trong fragment: giới hạn storage buffer mỗi stage của WebGPU **chưa kiểm** so với `Limits::default()` của wgpu; phải kiểm **trước** gradient (mục 8.1, ĐO-WEBGPU).

### QĐ-12 — Biên cộng dồn của chuỗi hiệu ứng: một hàm `effect_chain_bounds`

**Vấn đề:** chỉ liệt kê lề của từng hiệu ứng thì không nói cách cộng khi lớp có nhiều hiệu ứng. Đọc "lấy lề lớn nhất" thì `[Blur(σ 10), DropShadow(offset (0, 4), σ 8)]` có lề 30 mọi cạnh thay vì 54/50/54/58 (ví dụ dưới), nên bóng bị cắt, damage thiếu (ADR 0017), target và mục cache sai cỡ.

**Một hàm nội bộ** (`pub(crate)`, không công khai), là nguồn duy nhất của mọi biên liên quan hiệu ứng:

```rust
// Phác thảo nội bộ, đơn vị pixel vật lý; không phải API công khai.
pub(crate) struct Insets { left: u32, top: u32, right: u32, bottom: u32 }
pub(crate) struct EffectBounds {
    paint: PixelBox,                  // vùng mà lớp (hoặc hình có bóng) có thể đổi pixel của cha, trước clip tổ tiên
    insets: Insets,                   // tổng lề của chuỗi, đã cộng dồn
    backdrop_read: Option<PixelBox>,  // vùng thu tầng nền (có Backdrop), trước khi kẹp vào gốc backdrop
}
pub(crate) fn effect_chain_bounds(base: PixelBox, shape: Option<PixelBox>, chain: &[EffectStep], scale: f32) -> EffectBounds;
```

`EffectStep` là một bước đã kẹp tham số: phần tử của `LayerPrimitive::effects` **hoặc** bóng của `RectPrimitive` (bóng của hình gọi cùng hàm với chuỗi một bước).

**Định nghĩa tuần tự.** `R₀ = base`; `Rᵢ = fᵢ(Rᵢ₋₁)`; vùng ra của bước `i` là vùng vào của bước `i + 1`; mỗi bước nở theo lề **riêng của nó trên vùng đã nở**. `R ⊕ e` là nới mỗi cạnh `e`; `R + v` là dịch `v`. `reach(σ)` là tầm ảnh hưởng ở pixel của một bước làm mờ (định nghĩa dưới bảng).

| Bước | `f(R)` | Lề (trái, trên, phải, dưới), pixel |
|---|---|---|
| `Blur` σ | `R ⊕ reach(σ)` | `(r, r, r, r)`, `r = reach(σ)` |
| `DropShadow` offset `(dx, dy)`, σ | `R ∪ ((R + (dx, dy)) ⊕ reach(σ))` | `(⌈r − dx⌉⁺, ⌈r − dy⌉⁺, ⌈r + dx⌉⁺, ⌈r + dy⌉⁺)` |
| Bóng ngoài của `RectPrimitive` offset `(dx, dy)`, σ, spread `s` | `R ∪ ((R + (dx, dy)) ⊕ e)`, `e = s + reach(σ)`; hình bóng rỗng (4.2 trường hợp 2) ⇒ `R` | như dòng trên với `e` thay `r` (`e` âm được khi hình bóng chưa rỗng) |
| Bóng trong của `RectPrimitive` | `R` (chỉ vẽ trong hình) | `(0, 0, 0, 0)` |
| `ColorMatrix`, `Noise` | `R` (pixel alpha 0 giữ trong suốt, QĐ-6) | `(0, 0, 0, 0)` |
| `Backdrop` σ_b | vùng ghi: không nở chuỗi nội dung; `paint` cộng thêm hình (bước cuối, dưới bảng). Vùng **đọc**: `hình ⊕ (reach(σ_b) + Δmax)` | `(0, 0, 0, 0)` cho chuỗi nội dung |
| `Refraction` | vùng ghi trong hình; cộng `Δmax` của QĐ-7 (max theo kênh R/G/B, **đã gồm** `dispersion`, đã kẹp trần) vào vùng **đọc** của `Backdrop`; không có `Refraction` ⇒ `Δmax = 0` | `(0, 0, 0, 0)` |

(`⌈x⌉⁺ = max(0, ⌈x⌉)`; `dx`, `dy` là pixel vật lý, `offset × scale`, không làm tròn trước.)

- **Cộng dồn.** Mỗi `f` có dạng `R ⊕ K` với `K` là một hình hộp chứa gốc toạ độ (hoặc hợp của gốc với một hộp), nên biên của chuỗi bằng `base` nới bằng **tổng** lề từng cạnh: `lề_cạnh = Σᵢ lề_cạnh(fᵢ)`. **Không** lấy max. Hệ quả (tính chất toán, không phải lựa chọn): biên **không** phụ thuộc thứ tự các bộ lọc nội dung (tổng giao hoán), dù **ảnh** phụ thuộc thứ tự (QĐ-3 bước 3). Cài đặt tính tuần tự theo bảng; test so với tổng.
- **`reach(σ)`**: `σ_px` là σ đã kẹp theo dp (QĐ-1) × scale, rồi kẹp `MAX_BLUR_SIGMA_PX`; `σ_px < SIGMA_IDENTITY_PX` ⇒ `reach = 0` (bước làm mờ bị bỏ, QĐ-1; bóng vẫn còn phần dịch). Ngược lại `reach(σ) ≥ ⌈3 σ_px⌉`, và bằng **tầm thật** của cài đặt blur (cắt nhân, hạ mẫu, lọc khi phóng lại) **ở bậc thô nhất cho phép** (`d = 8`), hàm nội bộ chốt ở blur. Lấy bậc thô nhất để biên, damage và khoá cache **không đổi** khi chất lượng hạ hay thử lại (QĐ-8, ADR 0015 QĐ-15). Bóng giải tích của `RectPrimitive` dùng `⌈3 σ_px⌉` (không hạ mẫu).
- **Vùng vào `base` của lớp:** biên quad thật của nội dung (như ADR 0017 QĐ-8, đi xuyên `Clip`/`Segment` và cắt theo clip **bên trong** nội dung), giao với hình nếu có hình (vì `C = M × nội dung`, QĐ-3 bước 2), đổi sang pixel bằng làm tròn **ra ngoài** (floor trái/trên, ceil phải/dưới). Lớp có hình mà không nội dung: `base` rỗng. Bóng của `RectPrimitive`: `base` là biên pixel của `rect`.
- **Kết quả:**
  - `paint = R_n ∪ (hình nếu lớp có Backdrop)`. Mọi pixel lớp có thể đổi ở cha nằm trong `paint` (trước clip tổ tiên).
  - `backdrop_read = hình ⊕ (reach(σ_b) + ⌈Δmax × scale⌉)` khi có `Backdrop`, sau đó kẹp vào gốc backdrop (QĐ-5). `Δmax` là hợp theo kênh (QĐ-7): mọi điểm lấy mẫu `p + Δ_c(p)` của **cả ba** kênh nằm trong `hình ⊕ ⌈Δmax × scale⌉`, nên vùng thu đủ cho kênh lệch xa nhất. Nếu vết lấy mẫu thật của cài đặt (lọc song tuyến của `N` ở độ phân giải hạ `d`) đọc ra ngoài phần đó, khúc xạ cộng phần thiếu **trong hàm này** (một chỗ), không ở nơi gọi; X17 (b) bắt trường hợp đó.
  - **Vùng cần làm nguồn** cho một vùng thấy `V` (dùng cho target khi có clip tổ tiên, QĐ-3): `V` nới bằng `insets` **đối xứng** (trái ↔ phải, trên ↔ dưới), vì nội dung ngoài `V` góp vào `V` qua mờ và bóng. Mọi vùng trung gian `Rᵢ ⊆ R_n` (mỗi `K` chứa gốc), nên target cỡ `R_n ∩ (V ⊕ insets đối xứng)` đủ cho mọi bước.
- **Dùng chung, không chỗ nào tự tính lại:** (1) biên lớp và vùng target (QĐ-3); (2) quad bóng ngoài của `RectPrimitive` (QĐ-2, 4.2); (3) damage của lớp và của hình có bóng: cũ ∪ mới của `paint` (ADR 0017 QĐ-8, M-9); (4) culling: `paint ∩ (clip tổ tiên ∩ đích)` rỗng ⇒ `layers_culled`, bóng không quad; (5) cỡ mục cache lớp (ADR 0015 QĐ-11; khoá đã gồm tham số hiệu ứng và scale nên không cần thêm biên vào khoá); (6) vùng thu của backdrop (QĐ-5).
- **Đơn vị:** tính ở pixel vật lý lúc lập kế hoạch (scale đã biết), tất định trên CPU. Không có bản dp riêng (tránh hai nguồn sự thật).

**Ví dụ số** (`reach = 3σ_px`, scale 1, giá trị chỉ để minh hoạ; số thật theo `reach` của blur): `base` `[0, 0, 100, 100]`, chuỗi `[Blur(σ 10), DropShadow(offset (0, 4), σ 8)]`. Bước 1: lề `(30, 30, 30, 30)`, `R₁ = [−30, −30, 130, 130]`. Bước 2: `r = 24`, lề `(24, 20, 24, 28)`, `R₂ = R₁ ∪ ([−30, −26, 130, 134] ⊕ 24) = [−54, −50, 154, 158]`. Tổng lề `(54, 50, 54, 58)`. "Lấy max" cho `(30, 30, 30, 30)` và cắt mất 24–28 px bóng. Đảo thứ tự `[DropShadow, Blur]`: cùng `[−54, −50, 154, 158]` (tính chất cộng dồn ở trên), ảnh khác.

**Kiểm chứng:** X14 (mục 8).

---

## 4. API Rust đề xuất — **ĐỀ XUẤT, CHƯA FREEZE**

Vị trí: `graphics/effect.rs` mới (`pub mod effect;` trong `graphics/mod.rs`, cạnh `gradient`, `path`) cho tham số hiệu ứng và bóng; `display_list.rs` cho `RectPrimitive`, `LayerPrimitive`, `LayerShape`, `CacheHint` (dùng `SegmentKey` có sẵn, Q18). Không kiểu nào chứa hay nhắc kiểu `wgpu`/`winit`. Mọi struct tham số là `Copy` (trừ khi ghi khác), `#[non_exhaustive]`, trường công khai chỉ để đọc; dựng bằng `new`/`css`/`with_*`. Giá trị được kẹp ở hàm dựng **và** lại ở lúc vẽ (vì trường công khai có thể bị gán thẳng), như `effective_*` của `RectPrimitive`.

### 4.1 Hằng

Mọi hằng `MAX_*` dưới đây là **ĐỀ XUẤT**: chốt bằng benchmark ở gói việc tương ứng (mục 8.1), **không freeze** cùng ADR này. Đổi số trước khi freeze không cần sửa ADR, chỉ cần số đo.

```rust
// graphics/effect.rs
pub const MAX_EFFECT_SIGMA_DP: f32 = 64.0;        // đề xuất, Q17
pub const MAX_EFFECTS_PER_LAYER: usize = 4;       // bộ lọc nội dung; đề xuất, Q17
pub const MAX_BACKDROPS: usize = 8;               // mỗi khung, mọi gốc; đề xuất, Q9
pub const MAX_REFRACTION_OFFSET_DP: f32 = 64.0;   // trần |Δ|; đề xuất, Q17
// display_list.rs
pub const MAX_LAYER_DEPTH: usize = 8;             // đề xuất, Q17
```
`SIGMA_IDENTITY_PX`, `MAX_BLUR_SIGMA_PX` (QĐ-1, đề xuất 256 px), `MAX_FRAME_PAINT_STOPS` và `K_DISP` (hệ số tán sắc theo kênh, QĐ-7, chốt ở khúc xạ) là hằng **nội bộ** (chốt ở blur/gradient/khúc xạ), không công khai. Thêm hằng nội bộ `MAX_BACKDROP_GAIN = 4` (tạm, chốt sau M-V3; 4.4).

### 4.2 `RectPrimitive` (mở rộng; phá `Copy`, Q12)

```rust
#[derive(Debug, Clone, PartialEq)]          // bỏ Copy (QĐ-2 (A))
#[non_exhaustive]
pub struct RectPrimitive {
    pub rect: Rect,
    /// Màu nền khi `paint` là `None`; khi có `paint`, là màu lùi (QĐ-8).
    pub fill: Color,
    pub corner_radius: f32,
    pub border: Option<Border>,
    /// Gradient của nền. `None`: tô `fill`. `with_paint` không bao giờ đặt `Paint::Solid` (chuẩn hoá
    /// vào `fill`); trường công khai vẫn gán thẳng được, nên lúc vẽ `Some(Paint::Solid(c))` được xử lý
    /// như `fill = c` (chuẩn hoá lại, không lỗi).
    pub paint: Option<Arc<Paint>>,              // `Arc`: clone của hình không cấp phát
    pub shadow: Option<Arc<BoxShadow>>,
    pub inner_shadow: Option<Arc<BoxShadow>>,
}
impl RectPrimitive {
    // new, rounded, bordered, effective_* giữ nguyên chữ ký.
    /// Tô nền bằng `paint`. `Paint::Solid(c)` ⇒ `fill = c`, `paint = None`.
    #[must_use] pub fn with_paint(self, paint: impl Into<Paint>) -> Self;
    /// Bóng ngoài (ngữ nghĩa CSS box-shadow, QĐ-2).
    #[must_use] pub fn with_shadow(self, shadow: BoxShadow) -> Self;
    /// Bóng trong (ngữ nghĩa CSS inset, QĐ-2).
    #[must_use] pub fn with_inner_shadow(self, shadow: BoxShadow) -> Self;
}

// graphics/effect.rs
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct BoxShadow {
    // Lúc vẽ, sau khi nhân scale, offset, spread và sigma còn bị kẹp vào ±2^14 px vật lý.
    // (±2^14 px là giới hạn của implementation hiện tại, không phải hợp đồng bền vững của API: có thể đổi mà không đổi API.)
    pub offset: Point,   // vectơ dịch (dx, dy), dp; không hữu hạn ⇒ 0
    pub sigma: f32,      // dp, kẹp [0, MAX_EFFECT_SIGMA_DP]
    pub spread: f32,     // dp, âm được; không hữu hạn ⇒ 0
    pub color: Color,
}
impl BoxShadow {
    pub fn new(offset: Point, sigma: f32, color: Color) -> Self;            // spread 0
    /// Tham số như CSS: `blur` là "blur radius", σ = blur / 2.
    pub fn css(offset_x: f32, offset_y: f32, blur: f32, spread: f32, color: Color) -> Self;
    #[must_use] pub fn with_spread(self, spread: f32) -> Self;
}
```
- Giới hạn: một bóng ngoài, một bóng trong mỗi hình (Q14).
- **Bỏ bóng** (không vẽ, không đếm `shadows`, không đếm `effects_skipped`) khi và chỉ khi vùng bóng nhìn thấy chắc chắn rỗng, xét bằng tham số đã kẹp, tính trên CPU lúc lập kế hoạch (tất định):
  1. alpha của `color` bằng 0; hoặc
  2. bóng ngoài: hình bóng sau `spread` rỗng (rộng hoặc cao `<= 0`); hoặc
  3. `σ_px < SIGMA_IDENTITY_PX` (bóng sắc, QĐ-1) **và** `offset == 0` **và** `spread <= 0`. Bóng ngoài khi đó nằm trọn trong hình nên bị cắt hết (QĐ-2); bóng trong khi đó có lỗ chứa trọn hình nên không còn gì.
  - Ngoài ba trường hợp trên và hai trường hợp ở gạch "Không thuộc quy tắc bỏ" dưới đây, bóng được vẽ và đếm, **kể cả σ = 0**: bóng sắc có `offset` hoặc `spread > 0` lộ ra ngoài hình (bóng ngoài) hoặc trong hình (bóng trong). Quy tắc là bảo thủ: vài cấu hình σ = 0 vẫn bị che hết (vd. bóng ngoài có mỗi thành phần của `offset` nhỏ hơn `-spread` về trị tuyệt đối) nhưng vẫn vẽ và đếm, để điều kiện bỏ đơn giản và test đặt được giá trị chính xác (X11).
  - Với σ > 0, `offset == 0` và `spread == 0` **không** bỏ: phần mờ tràn ra ngoài mép hình vẫn nhìn thấy.
  - **Không thuộc quy tắc bỏ:** (a) hình ngoài miền số (sau khi nhân `scale`: có số không hữu hạn, biên vượt `±2^15` px, hoặc rộng/cao quá `2^15` px; miền ±2^15 px cũng là giới hạn của implementation hiện tại, không phải hợp đồng bền vững của API) ⇒ không vẽ bóng nhưng **có đếm** `effects_skipped`, vì bóng có thể nhìn thấy; (b) quad của bóng nằm ngoài clip ⇒ không vẽ, không đếm (culling, QĐ-12).
- Lỗi: không (kẹp). Gradient sai đã bị chặn ở `LinearGradient::new`/`RadialGradient::new`.

### 4.3 `LayerPrimitive`, `LayerShape`, `CacheHint`

```rust
// display_list.rs
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum LayerShape {
    /// Hình chữ nhật bo góc (dp); bán kính kẹp [0, min(w, h)/2]. Mặt nạ SDF có khử răng cưa.
    /// Biến thể `#[non_exhaustive]`: ngoài crate không dựng bằng literal, phải qua `rounded_rect`
    /// (nơi kiểm lỗi). `#[non_exhaustive]` trên enum không chặn việc dựng biến thể.
    #[non_exhaustive]
    RoundedRect { rect: Rect, radius: f32 },
}
impl LayerShape {
    /// Lỗi `InvalidEffect`: rect không hữu hạn hoặc rộng/cao <= 0.
    pub fn rounded_rect(rect: Rect, radius: f32) -> Result<Self, Error>;
}

// Không có `LayerId`: khoá lớp là `SegmentKey` (ADR 0017 QĐ-7, đã có), Q18.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CacheHint { #[default] None, Retain(SegmentKey) }

/// Nhóm lệnh vẽ thành một ảnh rồi ghép một lần (QĐ-3). Trường riêng tư, đọc bằng getter
/// (bất biến đã kiểm khi dựng, như `ClipGroup`).
#[derive(Debug, Clone, PartialEq)]
pub struct LayerPrimitive { /* content: Arc<DisplayList>, shape: Option<LayerShape>, opacity: f32,
                               effects: SmallVec/Vec<Effect>, cache_hint: CacheHint, depth: usize */ }
impl LayerPrimitive {
    /// Lỗi `InvalidEffect`: độ sâu lồng lớp vượt `MAX_LAYER_DEPTH`.
    pub fn new(content: impl Into<Arc<DisplayList>>) -> Result<Self, Error>;
    #[must_use] pub fn with_shape(self, shape: LayerShape) -> Self;
    /// Kẹp [0, 1]; NaN ⇒ 0.
    #[must_use] pub fn with_opacity(self, opacity: f32) -> Self;
    /// Thay danh sách hiệu ứng. Lỗi `InvalidEffect` theo QĐ-9.
    pub fn with_effects(self, effects: impl IntoIterator<Item = Effect>) -> Result<Self, Error>;
    #[must_use] pub fn with_cache_hint(self, hint: CacheHint) -> Self;
    pub fn content(&self) -> &Arc<DisplayList>;
    pub fn shape(&self) -> Option<&LayerShape>;
    pub fn opacity(&self) -> f32;
    pub fn effects(&self) -> &[Effect];
    pub fn cache_hint(&self) -> CacheHint;
}
// enum Primitive { …, Layer(LayerPrimitive) }
impl DisplayList { pub fn push_layer(&mut self, layer: LayerPrimitive); }
```
- Kiểu phần tử của `effects` bên trong (`Vec` hay `SmallVec`) là chi tiết cài đặt; API chỉ lộ `&[Effect]`. `SmallVec` cần phụ thuộc mới (ADR 0017 Q7 "chưa thêm dependency") nên mặc định là `Vec` hoặc mảng cố định `MAX_EFFECTS_PER_LAYER + 2`.
- Lớp **không** `Copy` (chứa `Arc`), như `ClipGroup`.

### 4.4 `Effect` và tham số

```rust
// graphics/effect.rs
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Effect {
    Blur(Blur),
    DropShadow(DropShadow),
    Backdrop(BackdropFilter),
    ColorMatrix(ColorMatrix),
    Noise(Noise),
    Refraction(Refraction),
}
// From<Blur> for Effect, From<DropShadow> for Effect, … (mỗi kiểu một impl)

#[derive(Debug, Clone, Copy, PartialEq)] #[non_exhaustive]
pub struct Blur { pub sigma: f32 }
impl Blur {
    pub fn new(sigma: f32) -> Self;          // dp
    pub fn css(radius: f32) -> Self;         // filter: blur(r): σ = r
}

#[derive(Debug, Clone, Copy, PartialEq)] #[non_exhaustive]
pub struct DropShadow { pub offset: Point, pub sigma: f32, pub color: Color }
impl DropShadow {
    pub fn new(offset: Point, sigma: f32, color: Color) -> Self;
    pub fn css(offset_x: f32, offset_y: f32, blur: f32, color: Color) -> Self; // σ = blur / 2
}

#[derive(Debug, Clone, Copy, PartialEq)] #[non_exhaustive]
pub struct ColorMatrix { pub m: [f32; 20] }  // 4×5 hàng chính, áp lên RGBA thẳng tuyến tính
impl ColorMatrix {
    pub const IDENTITY: Self;
    pub fn new(m: [f32; 20]) -> Self;        // phần tử không hữu hạn ⇒ IDENTITY
    pub fn saturate(s: f32) -> Self;         // 1 = không đổi, 0 = xám
    pub fn brightness(b: f32) -> Self;       // 1 = không đổi
    pub fn contrast(c: f32) -> Self;         // 1 = không đổi
    pub fn grayscale(g: f32) -> Self;        // [0, 1]
    #[must_use] pub fn then(self, next: Self) -> Self; // áp self rồi next
}

#[derive(Debug, Clone, Copy, PartialEq)] #[non_exhaustive]
pub struct Noise { pub amount: f32, pub seed: u32 }
impl Noise { pub fn new(amount: f32) -> Self; #[must_use] pub fn with_seed(self, seed: u32) -> Self; }

#[derive(Debug, Clone, Copy, PartialEq)] #[non_exhaustive]
pub struct BackdropFilter {
    pub sigma: f32,          // dp
    pub saturation: f32,     // 1 = không đổi
    pub brightness: f32,     // 1 = không đổi
    pub tint: Color,         // phủ lên nền đã mờ (premultiplied over)
    pub(crate) noise: f32,   // biên độ hạt [0, 1]; công khai khi kính vẽ được
    pub(crate) highlight: f32, // độ sáng viền trong [0, 1]; 0 = không viền; công khai khi kính vẽ được
    pub fallback: Option<Color>, // màu lùi đặc (QĐ-8): None = dẫn xuất từ `tint` (alpha 1); Some = đặt riêng; alpha luôn ép về 1 (QĐ-5)
}
impl BackdropFilter {
    pub fn new(sigma: f32) -> Self;          // saturation 1, brightness 1, tint trong suốt, noise 0, highlight 0
    pub fn css(radius: f32) -> Self;         // backdrop-filter: blur(r): σ = r
    /// Preset kính (FX9 + FX10): blur + bão hoà + tint + hạt + viền sáng. Giá trị mặc định
    /// là ĐỀ XUẤT, chốt ở mốc M-V3.
    pub fn glass(tint: Color) -> Self;
    #[must_use] pub fn with_saturation(self, s: f32) -> Self;
    #[must_use] pub fn with_brightness(self, b: f32) -> Self;
    #[must_use] pub fn with_tint(self, tint: Color) -> Self;        // chỉ đổi `tint`; không chạm `fallback`
    #[must_use] pub fn with_noise(self, amount: f32) -> Self;
    #[must_use] pub fn with_highlight(self, amount: f32) -> Self;
    #[must_use] pub fn with_fallback(self, color: Color) -> Self;   // `fallback = Some(color)`, alpha ép về 1
    pub fn effective_fallback(&self) -> Color;                      // màu lùi bộ vẽ dùng (quy tắc dưới)
}

#[derive(Debug, Clone, Copy, PartialEq)] #[non_exhaustive]
pub struct Refraction {
    pub thickness: f32,      // dp, >= 0; 0 ⇒ không khúc xạ (khớp backdrop trần)
    pub ior: f32,            // chiết suất, kẹp [1, 3]; 1 ⇒ không khúc xạ
    pub bevel: f32,          // dp, độ rộng dải viền cong
    pub dispersion: f32,     // [0, 1]; 0 ⇒ ba kênh cùng Δ; > 0 ⇒ Δ_c = (1 + k_c·dispersion)·Δ₀ (QĐ-7), nới vùng thu
    pub specular: f32,       // [0, 1]
}
impl Refraction {
    pub fn new(thickness: f32, ior: f32, bevel: f32) -> Self;      // dispersion 0, specular 0
    #[must_use] pub fn with_dispersion(self, d: f32) -> Self;
    #[must_use] pub fn with_specular(self, s: f32) -> Self;
    // with_displacement(TextureHandle): HOÃN (QĐ-7, Q23), chờ ADR mở rộng Texture API.
}
```
- **Phần chưa công khai của `BackdropFilter`:** `glass`, `with_noise`, `with_highlight` cũng `pub(crate)` tới khi kính vẽ được `noise` và `highlight`. Trước khi `LayerPrimitive` công khai, đường công khai duy nhất là `DisplayList::push_backdrop(BackdropPanel)`.
- **Giá trị đề xuất của `glass(tint)`** (chưa xem bằng mắt, chốt ở M-V3): `sigma` 20 dp, `saturation` 1,8, `brightness` 1,0, `noise` 0,03, `highlight` 0,35, `fallback` = `None` (dẫn xuất: `tint` với alpha 1). Bóng ngoài của bảng kính **không** nằm trong preset: dùng `RectPrimitive::with_shadow` (ví dụ 5.3), vì bóng ngoài nằm ngoài hình và không là một phần của tầng nền. Preset (và mọi `BackdropFilter`, có hay không `Refraction`) ghép bằng công thức duy nhất của QĐ-3 bước 4: `tint` phủ lên nền đã mờ **bên trong** `N`, rồi `N` thay nền gốc trong hình; không có đường ghép riêng cho kính.
- **Miền của `saturation`, `brightness`:** NaN ⇒ 1; âm ⇒ 0; lớn hơn `MAX_BACKDROP_GAIN` (gồm `+∞`) ⇒ `MAX_BACKDROP_GAIN` = 4, trần **tạm**, chốt sau M-V3. Kẹp, không lỗi (QĐ-9 bảng 1, hàng đầu).
- **Trạng thái màu lùi** (lưu `fallback: Color` thì không cài được hứa `with_tint` "không đổi `fallback` nếu đã đặt riêng": `new(σ)` và `new(σ).with_fallback(mặc định)` cho cùng trường nhưng cần hành vi khác). Trường `fallback: Option<Color>` mang hai trạng thái rõ: `None` = **dẫn xuất**, `Some(c)` = **đặt riêng**. Quy tắc:
  - `new`, `css`, `glass` đặt `None`. `with_fallback(c)` đặt `Some(c)` với alpha ép về 1, **kể cả** khi `c` bằng màu dẫn xuất hiện tại (không chuẩn hoá về `None`).
  - `with_tint(t)` chỉ đổi `tint`. Dẫn xuất (`None`) ⇒ màu lùi theo `tint` mới; đặt riêng (`Some`) ⇒ giữ nguyên. Không có bước "dẫn xuất lại": `None` được tính lúc đọc, nên gán thẳng trường `tint` cũng cho cùng kết quả.
  - `effective_fallback()` (bộ vẽ dùng đúng hàm này lúc lập kế hoạch lùi): `None` ⇒ `tint` với alpha 1; `Some(c)` ⇒ `c` với alpha 1 (ép lại lúc vẽ vì trường công khai có thể bị gán thẳng, QĐ-5). Thành phần RGB không hữu hạn: `with_effects` trả `InvalidEffect` (QĐ-9 bảng 1).
  - Hệ quả cho `==`: `new(σ)` và `new(σ).with_fallback(new(σ).effective_fallback())` **khác nhau** (`None` ≠ `Some`) dù ảnh lùi lúc đó bằng nhau; đó là chủ ý, vì hai giá trị cư xử khác nhau sau `with_tint`. Test: X1.
- `Refraction` **không** phụ thuộc `TextureHandle` (bản đồ dịch chuyển hoãn, QĐ-7). Khúc xạ không chờ sổ tài nguyên.
- Bất biến số dùng làm test: `thickness = 0` **và** `specular = 0` ⇒ ảnh khớp backdrop trần ≤ 1/255 (với `specular > 0` số hạng Fresnel vẫn cộng sáng, nên không khớp); `specular = 0` ⇒ pixel ở vùng phẳng giữa (`d ≥ bevel` cộng dải khử răng cưa) khớp backdrop trần ≤ 1/255 (vì `Δ = 0` ở đó); `bevel = 0` và `specular = 0` ⇒ cả lớp khớp backdrop trần; hình đối xứng ⇒ trường dịch chuyển đối xứng; `dispersion = 0` ⇒ ba kênh cùng `Δ`; trường `Δ_c` CPU (công thức QĐ-7) có `|Δ_c| ≤ Δmax` ở **mọi kênh** và mọi điểm, và `|Δ_c| ≤ MAX_REFRACTION_OFFSET_DP` (X17). `ior = 1` cho `Δ = 0` theo mô hình nhưng không là bất biến test (Fresnel ở `ior = 1` phụ thuộc cách cài).

### 4.5 Thống kê (cộng thêm, struct đã `#[non_exhaustive]`)

```rust
// resource.rs — như ADR 0015 4.2, cộng bốn bộ đếm của 8.2
// Diagnostics { …, effects_degraded: u64, effects_skipped: u64,
//     effect_budget_lowerings: u64, effect_budget_restores: u64,
//     effect_budget_probe_failures: u64, effect_budget_floor_hits: u64 }
// profile.rs — FrameStats { …(ADR 0015 QĐ-12, QĐ-15)…,
//     effects_degraded: u64, effects_skipped: u64,              // trong lần thử
//     layers: u32, layers_flattened: u32, layers_culled: u32,
//     backdrops: u32, shadows: u32,
//     effect_budget_bytes: Option<u64>, effect_budget_probe: bool }  // 8.2
// error.rs — Error::InvalidEffect(String)
```

---

## 5. Ví dụ dùng (đề xuất; chưa biên dịch)

### 5.1 Thẻ có gradient và bóng

```rust
use pavo_engine::display_list::{DisplayList, RectPrimitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::graphics::effect::BoxShadow;
use pavo_engine::graphics::gradient::{GradientStop, LinearGradient, Spread};

let card = Rect::new(Point::new(24.0, 24.0), Size::new(300.0, 200.0));
let top = Color::rgb(0.20, 0.40, 0.95);
let bottom = Color::rgb(0.10, 0.20, 0.60);
let gradient = LinearGradient::new(
    Point::new(0.0, 24.0), Point::new(0.0, 224.0),     // dp, cùng hệ toạ độ với `card`
    vec![GradientStop::new(0.0, top), GradientStop::new(1.0, bottom)],
    Spread::Clamp,
)?;
let mut list = DisplayList::new();
list.push_rect(
    RectPrimitive::new(card, top)                       // `top` là màu lùi của gradient
        .rounded(12.0)
        .with_paint(gradient)
        .with_shadow(BoxShadow::css(0.0, 8.0, 24.0, 0.0, Color::new(0.0, 0.0, 0.0, 0.30)))
        .with_inner_shadow(BoxShadow::new(Point::new(0.0, 1.0), 0.5, Color::new(1.0, 1.0, 1.0, 0.25))),
);
```

### 5.2 Nhóm mờ dần và bóng cho icon

```rust
use std::sync::Arc;
use pavo_engine::display_list::LayerPrimitive;
use pavo_engine::graphics::effect::{DropShadow, Effect};

let icon: Arc<DisplayList> = Arc::new(icon_list);       // dùng lại giữa các khung
let faded = LayerPrimitive::new(Arc::clone(&icon))?
    .with_opacity(0.5)                                  // một lần cho cả nhóm, không cộng dồn ở chỗ chồng
    .with_effects([Effect::from(DropShadow::css(0.0, 2.0, 6.0, Color::new(0.0, 0.0, 0.0, 0.4)))])?;
list.push_layer(faded);
```

### 5.3 Bảng kính (backdrop + glass) và khúc xạ

```rust
use pavo_engine::display_list::{LayerPrimitive, LayerShape};
use pavo_engine::graphics::effect::{BackdropFilter, Effect, Refraction};

let panel = Rect::new(Point::new(40.0, 40.0), Size::new(320.0, 200.0));
// Bóng ngoài: hình trong suốt chỉ mang bóng (bóng bị cắt trong vùng hình, nên kính không thấy nó).
list.push_rect(
    RectPrimitive::new(panel, Color::new(0.0, 0.0, 0.0, 0.0))
        .rounded(16.0)
        .with_shadow(BoxShadow::css(0.0, 12.0, 32.0, 0.0, Color::new(0.0, 0.0, 0.0, 0.25))),
);
let glass = LayerPrimitive::new(panel_content)?
    .with_shape(LayerShape::rounded_rect(panel, 16.0)?)
    .with_effects([
        Effect::from(BackdropFilter::glass(Color::new(1.0, 1.0, 1.0, 0.12))),
        Effect::from(Refraction::new(12.0, 1.5, 18.0).with_specular(0.3)), // bỏ dòng này: glass thường
    ])?;
list.push_layer(glass);
// Đọc kết quả sau khung: ctx.frame_stats().effects_skipped / .backdrops (QĐ-10).
```

---

## 6. Ngân sách (ĐỀ XUẤT; **chưa đo**)

Thời gian GPU timestamp trên RTX 5060, p95 của 200 khung sau 5 khung khởi động. Số MiB là số tính, không phải VRAM driver cấp. Thiếu số đo thì gói việc merge với nhãn "ngân sách chưa nghiệm thu". iGPU: ước đoán, chờ Q8.

| Hiệu ứng | Kịch bản | GPU 1080p / 1440p | Bộ nhớ | Gói việc |
|---|---|---|---|---|
| Gradient | 1 gradient toàn màn hình | ≤ 0,05 / ≤ 0,08 ms | buffer paint ≤ 20 B/stop + 16 B/gradient (1.000 × 8 stop ≈ 0,17 MiB/khung) | gradient |
| Gradient | 1.000 rect, 8 stop | ≤ 0,25 / ≤ 0,4 ms | như trên | gradient |
| Bóng | 100 thẻ 300×200 dp, σ = 16 dp | ≤ 0,3 / ≤ 0,5 ms | 0 texture, +1 instance/bóng | bóng |
| Bóng | 1 bóng toàn màn hình | ≤ 0,1 / ≤ 0,15 ms | như trên | bóng |
| Lớp | 20 lớp 400×300 dp ở 1,5x | ≤ 0,3 ms (1080p) | **V1:** đỉnh tạm = Σ target lớp sống cùng lúc theo mô hình (`transient_peak_bytes` bằng mô hình CPU của cây target, một pass mỗi lớp). So với tiêu chí "Σ biên lớp lồng sâu nhất": với 20 lớp anh em 600 × 450 px (không lồng) V1 dùng 20 × 1.080.000 = 21.600.000 B ≈ 20,6 MiB, **gấp 20 lần** 1.080.000 B của tiêu chí cũ (số tính). Chênh lệch được ghi nhận, không coi là đạt tiêu chí cũ; tối ưu tái sử dụng target để sau V1. Tiêu chí **sau khi tái sử dụng target** là **byte vật lý** (Σ byte danh nghĩa của các ô pool khác nhau mà lần thử dùng) bằng mô hình cấp ô trên kế hoạch SP (tách pass cha 1 mẫu, chỉ khi mỗi pass thêm bớt được ít nhất 512 KiB byte vật lý và đúng thứ tự vẽ). Cảnh trên: 21.600.000 → 1.080.000 B. **Đã cài** (`gpu/draw/share.rs`); số đếm trong test `s20_uses_one_target` (lavapipe): 1 target thay 20, byte đỉnh và byte pool 1.080.000 thay 21.600.000, đổi lại 40 pass thay 21. Ngưỡng 512 KiB mỗi pass thêm là số đề xuất, chưa đo: mỗi đoạn thêm bắt GPU kiểu tile lưu rồi nạp lại cả đích (2 × 8.294.400 B ở 1920 × 1080), còn byte bớt được chỉ là bộ nhớ; cảnh trên bớt 1.080.000 B mỗi pass. Nhiều lớp nhỏ không tách (20 lớp 40 × 40 px: 21 pass, 20 target). Gốc nhiều mẫu không tách. Quyết định ngân sách lúc dựng vẫn tính đủ một target mỗi lớp. Chi phí nạp và lưu lại đích giữa các đoạn trên GPU thật chưa đo. Số vật lý (`transient_physical_bytes`) là `pub(crate)`, không thêm API công khai; `transient_peak_bytes` giữ nghĩa đỉnh khoảng sống. V1 của lớp giữ tiêu chí V1 | lớp; sau V1: pool của lớp |
| Blur | toàn màn hình, σ ≤ 8 px | ≤ 0,6 / ≤ 1,0 ms | `d=1`: 15,82 / 28,13 MiB | blur |
| Blur | toàn màn hình, 8 < σ ≤ 64 px | ≤ 0,5 / ≤ 0,9 ms | `d=2`: 3,96 / 7,03; `d=4`: 0,99 / 1,76 MiB | blur |
| Blur | toàn màn hình, 64 < σ ≤ 256 px (`d = 8`, nhân rộng, QĐ-8) | chưa đặt | `d=8`: 0,25 / 0,44 MiB (số tính, cùng cách tính hai hàng trên) | blur |
| DropShadow | chữ 1 dòng, σ = 4 dp | ≤ 0,1 ms | — | blur |
| Backdrop | 4 bảng × 25% màn hình, σ = 24 px, gồm chép `R` | ≤ 1,5 / ≤ 2,5 ms (hai số gồm cả pass chép `B̂`, chỉ nghiệm thu bằng số đo RTX) | **V1:** tổng byte target backdrop cấp trong khung, gồm `B̂`, bằng đúng mô hình P-K; cảnh S-BD4 (bốn ô góc phần tư) 1080p: 11.893.760 B = 11,34 MiB ngoài `R` (số tính; target mờ `Rgba16Float`, mục 12; target 8 bit: 10.094.080 B = 9,63 MiB). Không là trần mới cho mọi cảnh; `ResourceBudget` cứng giữ nguyên; giảm `B̂`/tái sử dụng theo khoảng sống là nợ, không nới ngầm. Mốc của riêng phần blur: tạm ≤ 2 MiB (1080p, `d = 4`) ngoài `R` (7,91 / 14,06 MiB). **Thêm:** `B̂` của bảng (QĐ-3 bước 4; ở mọi gốc), hộp hình × 4 B ở độ phân giải đầy đủ: 1,98 / 3,52 MiB mỗi bảng 25% màn hình (số tính); `FramePlan` dùng lại giữa các bảng thì đỉnh thêm một bản, không thì tới 4 bản | target `R`, backdrop |
| Glass | thêm so với backdrop trần | ≤ 0,1 / ≤ 0,15 ms | — (suy ra từ "một pass `Composite`", chưa kiểm) | kính |
| Glass | scene "Glass Dashboard" 1440p | ≤ 1,7 ms | — | kính (M-V3) |
| Refraction | thêm mỗi phần tử 25% màn hình so với glass (1080p), `dispersion = 0` (một mẫu `N` mỗi pixel) | ≤ 0,3 ms | như backdrop, vùng thu nới thêm `Δmax` (QĐ-12); không texture (bản đồ dịch chuyển hoãn) | khúc xạ |
| Refraction | như trên, `dispersion > 0` (ba mẫu `N` mỗi pixel trong hình, QĐ-7: số lần đọc texture của phần khúc xạ **× 3**) | chưa đặt (ước lượng thô: phần đọc texture của pass ghép × 3, chưa đo) | vùng thu nới theo `Δmax` **đã gồm** `dispersion` (tới `1 + K_DISP` lần `Δmax` của `dispersion = 0`, dưới trần): byte bản chép/mờ tăng theo `(w + 2Δmax)(h + 2Δmax)` | khúc xạ (đo cả `dispersion` 0 và 1) |
| Refraction | 3 điều khiển 1440p | ≤ 2 ms tổng | — | khúc xạ (M-V4) |
| Cache | khung trúng cache, 4 bảng | ≤ 0,1 ms. Chỉ đúng cho lớp **không** `Backdrop`. Lớp có `Backdrop` trúng cache chỉ bỏ bước 2–3 (QĐ-4), vẫn tốn bước 1 và 4 như hàng Backdrop | mỗi bảng = biên × 4 B (`C'`) | cache hiệu ứng |

- Dung sai golden (theo Q3, Q4): gradient ≤ 3/255; bóng rect sắc ≤ 3/255, rect bo góc ≤ 6/255; blur `d = 1` ≤ 3/255, `d > 1` max ≤ 8/255 và trung bình ≤ 1/255; glass/refraction: golden khoá hồi quy GPU-vs-GPU ≤ 3/255 + bất biến số.
- **Lớp (X5):** oracle là **khoảng độc lập**. Tham chiếu CPU mô hình hoá target lớp sRGB 8 bit theo từng lần ghi: mỗi lần ghi trung gian có tập mã có thể (lệch một mã khi giá trị trước làm tròn nằm trong `ε_q` của điểm hoà), cho khoảng `[lo, hi]` mỗi kênh; GPU phải nằm trong `[lo − 1, hi + 1]` ở mọi pixel có oracle CPU. Golden dùng cảnh có `lo = hi` (và bằng lý tưởng `f64`) ở mọi pixel ngoài dải mặt nạ; ở đó **giữ** `|GPU − ref| ≤ 3/255`. So với lý tưởng `f64` (không lượng tử hoá trung gian, làm tròn một lần ở đầu ra) ngoài golden chỉ là **số đo** (ĐO-L3), không phải cổng: target 8 bit lưu mã đã làm tròn nên lệch là hành vi đúng. Ba phản ví dụ (suy ra từ mô hình bằng số hữu tỉ chính xác, `ε_q = 0,4`, chưa đo GPU): (1) một lá đen alpha `254,91/255`, opacity `1 − 0,035/255`, nền trắng: RGB khoảng `[0, 0]`, lý tưởng 2; (2) 20 lá đen alpha `0,09/255`, opacity 0,99, nền trong suốt: alpha khoảng `[0, 0]`, lý tưởng 2; (3) như (2) với 50 lá: alpha khoảng `[0, 0]`, lý tưởng 4 (> 3).
- Giới hạn của ADR này (`MAX_*`) cũng là **đề xuất chưa đo**, **không freeze** cùng ADR; số chốt bằng benchmark và sau mốc thị giác (Q9, Q17, mục 8.1).
- **Blur (Q4):** hai oracle độc lập; con số của Q4 không đổi. (1) **Oracle CPU lý tưởng:** Q4 (`d = 1` ≤ 3/255; `d > 1` max ≤ 8/255 và trung bình ≤ 1/255) là cổng của **thuật toán** blur tính bằng `f64` trên CPU (cùng chuỗi pass hạ/chập/phóng, không lượng tử trung gian) so với Gaussian lý tưởng `f64`. (2) **Oracle khoảng GPU:** ảnh GPU phải nằm trong khoảng `[lo, hi]` mỗi kênh của mô hình target 8 bit theo từng lần ghi (như oracle khoảng của lớp). (3) Lệch ảnh GPU so với lý tưởng **chỉ đo** (báo số, không phải cổng). Lý do: với target 8 bit, ảnh GPU hợp lệ có thể rộng tới 22 mã ở rect đen trên nền trắng `d = 1` (mô hình CPU, chưa đo GPU), nên "ảnh GPU ≤ 3/255 so lý tưởng" không chứng minh được trước khi đo, test có thể đỏ dù cài đặt đúng. Dòng "Dung sai golden" ở trên, phần blur, đọc theo đoạn này.
- **Bộ nhớ display list khi `RectPrimitive` bỏ `Copy`** (QĐ-2 (A), Q12): chưa có số, nên **không** đặt ngân sách "không tăng quá X" (không có cơ sở). Gradient **báo số** trước và sau: `size_of::<RectPrimitive>()`, `size_of::<Primitive>()`, và RAM của một display list lớn (mục 8.1, ĐO-RAM). Quyết định `Option<Box<Paint>>` (R-2) dựa trên số đó.
- **σ lớn ở `d = 8` với nhân rộng** (hàng "64 < σ ≤ 256 px"): chưa có ngân sách ms. Đo trên RTX 5060 (mục 8.1, ĐO-SIGMA), ưu tiên thấp.

---

## 7. Phá API và di chuyển

**Phá (chỉ nếu Q12 chọn (A)):** `RectPrimitive` mất `Copy`. Thủ tục: G0 (ADR 0013 K12; ADR 0017 mục 5), theo thứ tự gói việc (gradient rồi bóng): (1) **trước** gradient: pavo-ui và test của engine bỏ dựa vào `Copy` (các chỗ ở mục 1.4 và chỗ trình biên dịch báo; thêm `.clone()` là đủ), không đổi API engine; (2) gradient đo và báo số bộ nhớ (ĐO-RAM, mục 8.1) **trước**, rồi thêm trường `paint` **cùng** `with_paint`, bỏ `Copy`, cùng lúc vẽ được gradient (không công khai `with_paint` trước khi vẽ được, mục 9), ghi `docs/RELEASE_NOTES.md`; (3) bóng thêm `shadow`/`inner_shadow` và `with_shadow`/`with_inner_shadow` (cộng thêm, `BoxShadow` là `Copy`). Cách sắp này là đề xuất.

**Cộng thêm:** `Primitive::Layer`, `LayerPrimitive`, `LayerShape`, `CacheHint`, `DisplayList::push_layer`, mô-đun `graphics::effect`, `Error::InvalidEffect`, trường mới của `RectPrimitive`, `Diagnostics`, `FrameStats`.

**Đổi hành vi:**
1. Mã ngoài crate duyệt `DisplayList` (dump golden của pavo-ui) gặp `Primitive::Layer` qua nhánh `_` và bỏ qua nội dung, như với `Segment` (ADR 0017 QĐ-7). `iter_flat` của ADR 0017 (Q5: bảo toàn ngữ nghĩa clip) **không thể** trải phẳng một lớp mà giữ được opacity/hiệu ứng; đề xuất: `iter_flat` trả chính `Primitive::Layer` như một nút đục, không đi vào nội dung (mục 11, M-10).
2. Tài liệu mô-đun `display_list.rs:5-11` và `RectPrimitive` (`:36-40`) sửa theo tính năng mới.

---

## 8. Kiểm chứng (tối thiểu cho từng gói việc; gói việc có thể thêm)

| # | Test | Loại | Gói việc |
|---|---|---|---|
| X1 | Hàm dựng kẹp: σ/opacity/amount/ior NaN, âm, vô cực, quá trần ⇒ giá trị trung tính hoặc trần; `with_paint(Solid)` chuẩn hoá; `BackdropFilter::with_fallback(c)` với alpha 0, 0,3, NaN ⇒ `fallback == Some(c')` với `c'.a == 1` (RGB giữ nguyên). **Trạng thái màu lùi** (4.4): (i) `new(σ)` ⇒ `fallback == None`; `new(σ).with_tint(t₂).effective_fallback()` = `t₂` alpha 1 (dẫn xuất theo `tint` mới); `glass(t₁).with_tint(t₂)` cũng vậy; (ii) `new(σ).with_fallback(c).with_tint(t₂)` ⇒ `effective_fallback()` = `c` alpha 1 (giữ); (iii) **ca màu dẫn xuất**: `f₀ = new(σ).effective_fallback()`; `x = new(σ).with_fallback(f₀)` ⇒ `x.fallback == Some(f₀)`, `x != new(σ)`; `x.with_tint(t₂).effective_fallback() == f₀`, còn `new(σ).with_tint(t₂).effective_fallback()` = `t₂` alpha 1 (`t₂ ≠ f₀`); (iv) gán thẳng `tint` trên giá trị `None` ⇒ `effective_fallback()` theo `tint` mới. **Đột biến**: `with_tint` ghi đè màu lùi kể cả khi đặt riêng ⇒ (ii), (iii) đỏ; lưu màu dẫn xuất lúc `new` (không theo `tint` mới) ⇒ (i), (iv) đỏ; `with_fallback` chuẩn hoá về `None` khi màu bằng màu dẫn xuất ⇒ (iii) đỏ | CPU | gradient, bóng, lớp |
| X2 | `with_effects` lỗi đúng: 5 bộ lọc nội dung; 2 `Backdrop`; 2 `Refraction`; `Refraction` không `Backdrop`; `Backdrop` trên lớp không hình; lồng `MAX_LAYER_DEPTH + 1` (xuyên `Clip`); độ sâu clip vượt `MAX_CLIP_DEPTH` xuyên `Layer`. **Lồng gián tiếp qua `Segment`** (QĐ-3, bảng độ sâu): `Layer → Segment → Layer …` đúng `MAX_LAYER_DEPTH` ⇒ `Ok`, thêm một mức ⇒ `InvalidEffect`; `Clip → Layer → Segment → Clip …` vượt `MAX_CLIP_DEPTH` ⇒ `InvalidClip`; segment lồng nhiều tầng giữa hai lớp không tăng độ sâu lớp; **`Layer → Viewport → Layer …` cũng đếm** (viewport không đặt lại độ sâu lớp, Q24), gồm ca gán thẳng `ViewportPrimitive::content` trước `push_viewport`. **Trần lồng chung (E-D1, kẹp lúc dựng):** chuỗi `Segment`/`Layer`/`Clip`/`Viewport` xen kẽ đúng `MAX_SEGMENT_DEPTH` tầng (trên mọi đường **tối đa `MAX_LAYER_DEPTH` lớp** và độ sâu clip tối đa `MAX_CLIP_DEPTH`, để mọi `LayerPrimitive::new`/`ClipGroup::new` trả `Ok`; còn lại là `Segment`/`Viewport`) ⇒ giữ nguyên; thêm một tầng `Segment` **ở ngoài cùng** ⇒ `depth() == MAX_SEGMENT_DEPTH`, **lệnh vừa thêm được giữ**, lệnh ở độ sâu `MAX_SEGMENT_DEPTH + 1` (đầu **trong** của chuỗi cũ) bị bỏ cùng nội dung (lá có chữ ⇒ `has_text() == false`), `too_deep` bằng 1 ở đúng list trực tiếp chứa nó (nội dung của lệnh ở độ sâu `MAX_SEGMENT_DEPTH`) và 0 ở mọi list khác; vẽ thì `nested_too_deep` đúng số mô hình (lớp tính chung như segment, không đặt lại). `DisplayList::push` giữ lệnh vừa thêm và chỉ bỏ phần sâu bên trong nó. Chuỗi dựng **có định danh** để phân biệt hai đầu: mỗi `Segment` mang `SegmentKey` bằng độ sâu dự kiến của nó, mỗi `Layer` mang `CacheHint::Retain` với khoá riêng; test duyệt từ ngoài vào và so dãy khoá còn lại với mô hình (khoá của lệnh vừa thêm có, khoá của đầu trong cũ không). Biến thể: lệnh ở độ sâu `MAX_SEGMENT_DEPTH + 1` là `Layer` ⇒ lớp đó bị bỏ, `layer_depth()` tính lại. **Ca stack** (không dựng 10.000 tầng segment xen lớp tuỳ ý được, vì lớp thứ `MAX_LAYER_DEPTH + 1` trên một đường làm `LayerPrimitive::new` trả lỗi): 10.000 tầng lồng, trong đó **đúng `MAX_LAYER_DEPTH` tầng là `Layer`**, đặt trong `MAX_SEGMENT_DEPTH` tầng ngoài cùng (còn lại sau kẹp, nên phép đo stack có lớp trên đường vẽ), **mọi tầng còn lại là `Segment`** ⇒ mọi `LayerPrimitive::new` trả `Ok`, kẹp còn `MAX_SEGMENT_DEPTH`, `layer_depth() == MAX_LAYER_DEPTH`, `Clone`, `Debug`, `==`, huỷ, `has_text`, `iter_flat` và vẽ không tràn stack 1 MiB (cách `offscreen_segment_depth_fits_a_one_mib_stack` của E-D1, `offscreen.rs:1158`). **Ca vượt trần lớp, riêng:** cùng chuỗi nhưng dựng thêm lớp thứ `MAX_LAYER_DEPTH + 1` trên cùng đường (xuyên `Segment`, và một biến thể xuyên `Viewport`) ⇒ `LayerPrimitive::new` trả `Error::InvalidEffect`, không panic, list đã dựng trước đó không đổi (`depth()`, `layer_depth()`, `==` với bản chụp trước lời gọi); mô hình tham chiếu không kẹp của E-D1 mở rộng thêm nút lớp. **Đột biến** (hook `DEPTH_MUTATION` của E-D1 thêm biến thể): `Primitive::nesting` không đếm `Layer`; `limit_content` không kẹp nội dung lớp; `layer_depth` bỏ qua `Segment` hoặc đặt lại ở `Viewport`; `max_clip_depth` bỏ qua `Layer`; `push` bỏ chính lệnh vừa thêm thay vì kẹp nội dung của nó ⇒ ca tương ứng phải đỏ | CPU (+ GPU lavapipe cho ca vẽ) | lớp |
| X3 | `css` ⇔ `new`: `BoxShadow::css(.., blur, ..)` có σ = blur/2; `Blur::css(r)` có σ = r | CPU | bóng, blur |
| X4 | Mỗi hàng của bảng QĐ-8: ép **sổ từ chối** / không `R` / vượt `MAX_BACKDROPS` ⇒ ảnh bằng tham chiếu CPU của phương án lùi, khung `Ok` (QĐ-9 bảng 2 (a)), offscreen **không** `Err`, `effects_skipped` đúng giá trị. Hàng `Backdrop`: thêm ca gán thẳng `fallback = Some(c)` với `c` alpha 0,3 (không qua `with_fallback`) ⇒ ảnh bằng ca alpha 1 (`max_channel_diff == Some(0)`), không lộ nội dung phía sau | GPU lavapipe + CPU | mỗi gói việc |
| X5 | Group opacity: hai hình chồng nhau trong lớp opacity 0,5 khác hẳn opacity từng hình ở điểm chồng; khớp tham chiếu CPU: golden ≤ 3/255 (cảnh có khoảng `lo = hi`), mọi pixel khác GPU ∈ `[lo − 1, hi + 1]` của oracle khoảng; lệch so với lý tưởng `f64` chỉ là số đo (mục 6) | GPU lavapipe | lớp |
| X6 | Gốc backdrop: bảng kính trong lớp opacity < 1 chỉ thấy nội dung lớp; bảng chồng bảng thấy bảng dưới; khung chỉ có backdrop lồng vẫn đi F (không D); ép thiếu `R` ⇒ backdrop ở gốc lùi, backdrop lồng vẫn chạy; lớp gốc lùi ⇒ backdrop lồng lùi | GPU lavapipe + bộ đếm | backdrop |
| X7 | Bộ đếm `FrameStats` của QĐ-10 có giá trị kỳ vọng chính xác cho cảnh mẫu (lớp phẳng hoá, lớp rỗng, 9 backdrop) | GPU lavapipe | lớp, backdrop |
| X8 | Nhiễu tất định: hai lần chạy bằng tuyệt đối; dịch lớp nguyên pixel ⇒ hạt đi theo | GPU lavapipe | kính |
| X9 | Bất biến refraction (4.4), gồm vùng phẳng giữa và `bevel = 0` khớp backdrop trần (`Δ = 0`); trường `Δ` tính trên CPU theo công thức QĐ-7 khớp bản shader (đọc ra qua ảnh của nền kẻ ô) trong dung sai của khúc xạ; hình đối xứng ⇒ ảnh đối xứng | GPU lavapipe + CPU | khúc xạ |
| X10 | Damage: đổi tham số hiệu ứng ⇒ vùng hỏng = `paint` (QĐ-12) cũ ∪ mới; ảnh có `R` (P) bằng vẽ toàn khung (`max_channel_diff == Some(0)`) | GPU lavapipe | lớp sau E-D3 |
| X11 | Bóng σ = 0 (4.2): bóng ngoài σ = 0 với `offset` (8, 8) dp; bóng ngoài σ = 0 với `offset` 0, `spread` 4 dp; bóng trong σ = 0 với `offset` (4, 0) dp ⇒ bóng sắc nhìn thấy, khớp tham chiếu CPU (bóng rect sắc ≤ 3/255, bo góc ≤ 6/255), `shadows` = 1 mỗi cảnh. Ba trường hợp bỏ (alpha 0; `spread` làm hình bóng rỗng; σ = 0, `offset` 0, `spread` ≤ 0) ⇒ ảnh bằng hình không bóng (`max_channel_diff == Some(0)`), `shadows` = 0, `effects_skipped` = 0. σ > 0, `offset` 0, `spread` 0 ⇒ vẽ, `shadows` = 1 | GPU lavapipe + CPU | bóng |
| X12 | Backdrop + bộ lọc nội dung (QĐ-3 bước 1–4): lớp có hình, `Backdrop` σ = 8 dp và `Blur` σ = 4 dp, nội dung là một hình nhỏ giữa lớp; nền phía sau là bàn cờ. (a) Pixel trong hình, cách nội dung hơn `3σ` của `Blur`: bằng ảnh cùng lớp **không** `Blur` (`max_channel_diff == Some(0)`): tầng nền không bị `Blur` làm mờ thêm. (b) Toàn lớp khớp tham chiếu CPU của công thức duy nhất QĐ-3 bước 4 với `C' = blur(M × nội dung)` (bàn cờ đục nên ca này không phân biệt công thức src-over, X19 phân biệt). (c) Thay `Blur` bằng `ColorMatrix::grayscale(1)` (gộp vào pass ghép): nội dung xám, tầng nền giữ màu. (d) Thêm `DropShadow`: bóng nằm trên tầng nền, dưới nội dung. `targets_created` và `effect_passes` có giá trị kỳ vọng chính xác cho từng cảnh | GPU lavapipe + CPU | backdrop |
| X13 | σ lớn ở scale > 1 (QĐ-1, QĐ-8): `Blur` và `Backdrop` σ = 64 dp ở scale 2 (128 px) ⇒ chạy ở `d = 8`, khớp tham chiếu CPU Gaussian σ = 128 px trong dung sai `d > 1` (phần `Blur`: theo hai oracle của mục 6 "Blur (Q4)": thuật toán `f64` trong dung sai `d > 1`, ảnh GPU trong khoảng 8 bit), `effects_degraded` = 0, `effects_skipped` = 0, `passes` bằng cảnh σ = 32 dp ở scale 2 (64 px, `d = 8`). Scale 5, σ = 64 dp (320 px, bị kẹp) ⇒ ảnh bằng cảnh σ = 51,2 dp ở scale 5 (256 px) (`max_channel_diff == Some(0)`), bộ đếm bằng nhau. Ép thiếu tài nguyên ở σ = 128 px ⇒ lùi ngay (không bậc hạ), `effects_skipped` đúng giá trị | GPU lavapipe + CPU | blur, backdrop |
| X14 | Biên cộng dồn (QĐ-12). **(a) Công thức tay:** `base` `[0, 0, 100, 100]`, scale 1, `[Blur(σ 10), DropShadow(offset (0, 4), σ 8)]` ⇒ `insets` = `(r₁₀ + r₈, r₁₀ + r₈ − 4, r₁₀ + r₈, r₁₀ + r₈ + 4)` với `rσ = reach(σ)` (bằng `(54, 50, 54, 58)` khi `reach = 3σ`); thêm ca `offset` âm, `offset` lẻ pixel, scale 1,5 và 2, bóng ngoài `RectPrimitive` có `spread` âm/dương, bóng trong (lề 0), `ColorMatrix`/`Noise` (lề 0), `Backdrop` + `Refraction` (`backdrop_read` = hình ⊕ (`reach(σ_b)` + `⌈Δmax × scale⌉`), `dispersion` 0 và > 0: ca số ở X17). **(b) Ngẫu nhiên** (PRNG tự viết, seed cố định, không thêm dependency): chuỗi 1..`MAX_EFFECTS_PER_LAYER` bộ lọc nội dung với σ, offset, scale và nội dung ngẫu nhiên; mô hình CPU tham chiếu (CPU-REF-BLUR, CPU-REF-SHADOW: Gaussian `f64`, cắt nhân đúng như cài đặt, không lượng tử) ⇒ mọi pixel có giá trị khác 0 nằm trong `paint`; với GPU lavapipe, mọi pixel đổi so với ảnh không có lớp nằm trong `paint`. **(c) Thứ tự:** đảo thứ tự hai bộ lọc ⇒ `insets` bằng nhau (cộng dồn giao hoán) **và** ảnh khác nhau; tính tuần tự bằng tính tổng. **(d) Đột biến:** thay tổng bằng max, chỉ lấy bước cuối, bỏ phần dịch `offset`, đổi dấu `dx`/`dy`, quên `spread` ⇒ (a) hoặc (b) phải đỏ (ghi kết quả từng đột biến). **(e) Dùng chung:** quad bóng của `RectPrimitive`, damage khi đổi tham số (cũ ∪ mới), culling và vùng target đều lấy từ `effect_chain_bounds` (test đặt giá trị cho từng nơi trên cùng cảnh) | CPU + GPU lavapipe | bóng (bóng), lớp, blur |
| X15 | Lỗi GPU sau cấp phát (QĐ-9 bảng 2), dùng điểm tiêm lỗi sau cấp phát của ADR 0015 (T-ledger, T-pin): **(b)** đường khung native (không cần cửa sổ: ở mức hàm kết quả khung như test của `gpu/frame.rs`, và runtime headless) tiêm OOM vào scope của khung có lớp `Blur` ⇒ `ResourceExhausted`, `PresentedWithError`, có `PlatformEvent::Frame`; `effects_skipped` của khung đó bằng số lúc lập kế hoạch (0); khung kế (đồng hồ giả, tới `QualityRetry`) vẽ toàn khung, phần tử từng `deficient` được thử lại; không vòng OOM (đếm số khung trong 60 s đồng hồ giả ≤ `N_RETRY_MAX + 1`). **(c)** offscreen (hợp đồng chỉ là bảng 2 (c), không nhắc lại ở đây): tiêm OOM ⇒ `Err(Error::Budget)`, không ảnh. Lỗi tiêm **một lần** rồi hết: lần `render` kế lập kế hoạch lại và `Ok` vì điều kiện tiêm đã hết; X15 không kiểm ngân sách hiệu dụng đã hạ (X18 kiểm, 8.2); test không khẳng định điều gì về tài nguyên thật. Lỗi tiêm **kéo dài** (điều kiện tiêm không phụ thuộc kế hoạch): mỗi lần `render` trả `Err(Error::Budget)`, đúng một lần thử mỗi lệnh gọi (đếm số lần cấp phát/submit), không vòng thử lại trong `render`. **(e)** tiêm validation ⇒ `GpuError`/`Err(Error::Device)`, **không** thử lại theo QĐ-15, `effects_degraded` không tăng. **(d)** web: mô phỏng kết quả scope tới trễ 1 và 2 lượt (bộ giả `FrameCheck` của E-W1b) ⇒ hạ/lùi áp từ khung đầu tiên mã hoá sau khi kết quả tới, không sớm hơn; chạy khi E-W1b có | GPU lavapipe + CPU | lớp, blur; (d) sau E-W1b |
| X16 | `ColorMatrix` (QĐ-6): **(a)** kênh tuyến tính 0,8, alpha 0,5: danh sách `[brightness(2), brightness(0,5)]` ⇒ 0,5; một phần tử `brightness(2).then(brightness(0,5))` ⇒ 0,8 (tham chiếu CPU `f64`, ≤ 1/255 sau lượng tử); **(b)** ma trận có hằng số ở hàng alpha (`m[19] = 1`) trên pixel trong suốt ⇒ vẫn `(0, 0, 0, 0)`, biên lớp không đổi; **(c)** `IDENTITY` trên ảnh premultiplied alpha bất kỳ ⇒ khớp ảnh gốc ≤ 1/255; **(d)** hai `ColorMatrix` cuối danh sách ⇒ `effect_passes` không tăng so với một; **(f)** alpha một phần, có hằng số: pixel premultiplied tuyến tính `(0,2, 0, 0, 0,5)` (đỏ thẳng 0,4, alpha 0,5), ma trận = `IDENTITY` với `m[4] = 0,2` (cộng 0,2 vào kênh đỏ) ⇒ đúng `(0,3, 0, 0, 0,5)` (bỏ nhân alpha ⇒ 0,4; +0,2 ⇒ 0,6; nhân lại ⇒ 0,3), ≤ 1/255; áp thẳng lên premultiplied cho `(0,4, 0, 0, 0,5)`, lệch 0,1; **(e)** đột biến: cài đặt gộp ma trận của danh sách ⇒ (a) đỏ; bỏ kẹp ⇒ (a) đỏ; áp lên premultiplied ⇒ **(f) đỏ** ((c) không bắt được vì `IDENTITY` giữ pixel cả hai cách; ma trận chỉ nhân hay hoán kênh, không hằng số, cũng giao hoán với nhân alpha nên không bắt được) | CPU + GPU lavapipe | kính (gộp pass), lớp |
| X17 | Vùng đọc của `Refraction` khi có `dispersion` (QĐ-7, QĐ-12). **(a) Ca số tính tay** (`Δ₀max = 2 · thickness · (1 − 1/ior)`; số dưới dùng `K_DISP = 0,5` để minh hoạ, test viết kỳ vọng theo hằng thật): (1) `thickness` 12 dp, `ior` 1,5, `bevel` 18 dp (ví dụ 5.3), scale 2, `dispersion` 0 ⇒ `Δ₀max = 24 × (1/3) = 8` dp, `Δmax = 8` dp, lề đọc `⌈8 × 2⌉ = 16` px; (2) như (1), `dispersion` 1 ⇒ `Δmax = 1,5 × 8 = 12` dp, lề 24 px; (3) `dispersion` 0,5 ⇒ `Δmax = 1,25 × 8 = 10` dp, lề 20 px; (4) **trần sau tán sắc**: `thickness` 60 dp, `ior` 2, scale 1, `dispersion` 1 ⇒ `Δ₀max = 60` dp (dưới trần 64), `1,5 × 60 = 90` ⇒ `Δmax = 64` dp, lề 64 px; (5) `thickness` 100 dp, `ior` 3, `dispersion` 0 ⇒ `200 × 2/3 ≈ 133,3` ⇒ `Δmax = 64` dp; (6) **`bevel` 0**: như (2) (`thickness` 12 dp, `ior` 1,5, scale 2, `dispersion` 1) nhưng `bevel` 0 ⇒ `Δmax = 0`, lề 0 px, `backdrop_read = hình ⊕ reach(σ_b)`, bằng `backdrop_read` của cùng lớp không có `Refraction`. Mỗi ca kiểm `backdrop_read = hình ⊕ (reach(σ_b) + lề)` từ `effect_chain_bounds`. **(b) Mô hình CPU tham chiếu lấy mẫu từng kênh** (PRNG tự viết, seed cố định, không thêm dependency): hình bo góc, `thickness`, `ior`, `bevel`, `dispersion`, σ_b và scale (1; 1,5; 2) ngẫu nhiên; với mọi pixel có `M > 0` và **mỗi** kênh R, G, B: tính điểm lấy mẫu `p + Δ_c(p)` theo QĐ-7, vết lọc của `N` ở độ phân giải `d` của cài đặt, và tầm `reach(σ_b)` quanh vết đó ⇒ **mọi pixel nguồn thực sự được đọc của cả ba kênh** nằm trong `backdrop_read` (trước khi kẹp vào gốc); và `|Δ_c| ≤ MAX_REFRACTION_OFFSET_DP` mọi kênh. **(c) GPU lavapipe:** nền phía sau có dải màu đánh dấu nằm ngay trong mép `backdrop_read`; lớp `Backdrop` + `Refraction` với `dispersion` 0 và 1 ⇒ ảnh khớp tham chiếu CPU lấy mẫu từng kênh (không có kẹp cạnh nào xảy ra) trong dung sai của khúc xạ; `effect_passes` và `targets_created` bằng nhau giữa `dispersion` 0 và 1 (ba mẫu cùng pass ghép, QĐ-3 bước 4). **(d) Đột biến**: biên chỉ tính kênh G (`s = 1`, tức bỏ tán sắc) ⇒ (a) ca (2), (3) đỏ **và** (b) đỏ (kênh B đọc ngoài biên); biên lấy kênh R (`1 − K_DISP`) ⇒ (a), (b) đỏ; kẹp `Δ₀` trước rồi nhân `s_c` ⇒ (b) đỏ, kể cả khi chạy mô hình của (b) trên tham số của ca (4) (`|Δ_B|` tới 90 dp > 64); trần áp cho `Δ₀` trong biên (`1,5 × min(64, 60) = 90`) ⇒ (a) ca (4) đỏ; bỏ nhánh `b = 0` (dùng công thức `b > 0` cho mọi `b`) ⇒ (a) ca (6) đỏ | CPU + GPU lavapipe | khúc xạ (kính nếu `effect_chain_bounds` có trước) |
| X18 | **Hạ ngân sách hiệu dụng sau OOM thật** (8.2). Hạ tầng: điểm tiêm lỗi sau cấp phát của ADR 0015 (T-ledger, T-pin) như X15; đồng hồ giả. Cảnh: hai lớp `Blur`, mỗi lớp ở `Full` cần `F` byte `EffectTransient` (số trong ngoặc: ví dụ `F = 4 MiB`, lớp hạ một bậc tốn `F/4`); khung 0 chỉ có lớp 1, sạch ⇒ `P_sạch = F`; khung 1 thêm lớp 2 (`U_1 = 2F`). Các số ví dụ (`U_1 = 2F`, `U_2` = 5 MiB) theo byte ô vật lý (8.2), nên chỉ đúng khi hai lớp không dùng chung ô nào; cảnh test phải bảo đảm điều đó (vd. hai lớp có mô tả target khác nhau nhưng cùng số byte). Nếu dùng chung ô thì `U_1 < 2F` và kỳ vọng ở (1)–(2) không còn áp. Kỳ vọng tính từ `U_k` của bản ghi khung theo mô hình (8), không viết cứng byte. Các khung "do damage" dưới đây được sinh **trước** hạn thử nâng (khung `QualityRetry` đến hạn là khung thử). **(1) Tiêm một lần** vào scope khung 1: khung 1 như X15 (b); sau kết quả: `effect_budget_lowerings = 1`, `B_eff = max(F, ⌊0,75 · 2F⌋)` (6 MiB); khung 2 (damage) có `effect_budget_bytes == Some(B_eff)`, lớp 2 hạ hoặc lùi theo QĐ-8 với `effects_degraded`/`effects_skipped` đúng mô hình, khung `Ok`; khung thử đầu tiên không sớm hơn 0,5 s sau lần hạ, `effect_budget_probe = true`, `effect_budget_bytes == None`, sạch ⇒ `effect_budget_restores = 1`, Bình thường, ảnh bằng tham chiếu `Full`. **(2) Tiêm kéo dài** (mọi khung có `U > 0`): khung 1 ⇒ `B_eff` như (1); khung 2 (damage, `U_2 ≤ B_eff`) OOM ⇒ `B_eff = max(P_sạch, ⌊0,75 · min(B_eff, U_2)⌋)` (`U_2` = 5 MiB ⇒ 4 MiB = sàn); khung 3 (damage) OOM ở sàn ⇒ `B_eff` không đổi, `effect_budget_floor_hits = 1`, `effect_budget_lowerings` không tăng; mỗi khung vẫn `ResourceExhausted`. Thử nâng: lần 1 sau 0,5 s, thất bại ⇒ `B_eff` giữ, `effect_budget_probe_failures = 1`; lần kế sau `T_RETRY(2) = 1 s`, rồi 2 s, 4 s, 8 s, 8 s; sau 6 lần thất bại liên tiếp: 0 khung thử trong 60 s đồng hồ giả; `set_budget` (đổi `budget_generation`) ⇒ thử lại, cách lần trước `≥ 0,5 s`. Không vòng OOM: cửa sổ đứng yên 60 s đồng hồ giả ⇒ số khung `QualityRetry` ≤ `N_RETRY_MAX + 1`, không khung nào ngoài hạn. **(3) Phục hồi từng bậc:** hạ 3 bậc (sàn `P_sạch = 0`: khung 0 không có lớp) rồi thôi tiêm ⇒ đúng 3 khung thử sạch, cách nhau `≥ 0,5 s`, mỗi khung lên đúng một bậc theo `S`, cuối cùng `effect_budget_restores = effect_budget_lowerings = 3`, `effect_budget_bytes == None`. **(4) Không kích hoạt:** từ chối của sổ (bảng 2 (a)), validation (e), mất device (f), OOM tiêm ở khung `U = 0`, `held_over_budget` (`gpu/frame.rs:112`) ⇒ `effect_budget_lowerings` không đổi; validation ở khung thử ⇒ `B_eff`, `n` không đổi; mất device khi đang Hạ ⇒ Bình thường, `P_sạch = 0`. **Kết quả muộn của device cũ**: khung `j` lập trên device cũ (`U_j > 0`), mất device, device mới tạo, rồi kết quả sạch của `j` tới (trước mọi khung sạch của device mới) ⇒ `P_sạch` vẫn 0; sau đó OOM ở khung đầu của device mới ⇒ `B_eff = ⌊α · U⌋` (không sàn từ `U_j`). Cùng ca với kết quả OOM và validation muộn của `j` ⇒ `B_eff`, `S`, `n`, `p` và mọi `effect_budget_*` không đổi; trên web, kết quả muộn của khung mang nhãn lần thử bị huỷ vì mất device không chốt lần thử nào. **Đối chứng cùng device:** khung lập trước một lần hạ (`h_k < h_B`, `e_k = e_D`) có kết quả sạch tới sau lần hạ, lập muộn hơn nguồn `P_sạch` hiện tại ⇒ `P_sạch = U_k` (không bị bỏ). **(5) Không thu hồi:** hạ khi khung trước còn pin target ⇒ không target nào bị thả trước khi khung đó xong (PL1 của T-pin); khung lập sau chỉ cấp tới `B_eff`. **(6) Web** (bộ giả `FrameCheck` của E-W1b): kết quả trễ 1 và 2 lượt ⇒ hạ áp từ khung mã hoá đầu tiên sau khi kết quả tới; OOM của khung k+1 lập trước lần hạ (`h_{k+1} < h_B`) không hạ thêm; `U_k` lấy từ bản ghi khung k, không từ sổ lúc kết quả tới. **Thứ tự tới đảo**: mỗi ca T1–T9 của 8.2 ("Nhãn khung và thứ tự kết quả") là một test, kiểm `B_eff`, `S`, `n`, `h_B`, `effect_budget_lowerings`, `effect_budget_restores`, `effect_budget_probe_failures` đúng cột kết quả. **(7) Offscreen:** `render` tiêm OOM ⇒ `Err(Error::Budget)`; `render` kế có `effect_budget_bytes` theo công thức; `Err(Error::Budget)` vì primitive bị bỏ (`gpu/frame.rs:127`) không hạ. **(8) Mô hình CPU tham chiếu** của máy trạng thái 8.2 (chuỗi ngẫu nhiên OOM/sạch/validation/mất device/`set_budget`/damage/thời gian, PRNG tự viết, seed cố định, không thêm dependency; chế độ web: thứ tự tới của kết quả là một **hoán vị ngẫu nhiên** của kết quả các khung đang bay) ⇒ `B_eff`, `S`, `n`, `P_sạch`, `g_B`, `h_B`, `e_D`, `p` và bộ đếm bằng cài đặt sau mọi sự kiện; chuỗi sinh cả kết quả tới **sau** mất device của khung lập trên device cũ. **(9) Đột biến**: hạ theo `B_eff` thay `min(B_eff, U_k)`; bỏ sàn `P_sạch`; hạ khi validation; hạ lại vì khung lập trước lần hạ (`h_k < h_B`); phục hồi nhiều bậc một lần; bỏ khoảng 0,5 s; thu hồi ngay lúc hạ; lấy `U` từ sổ lúc kết quả tới ⇒ mỗi đột biến làm ít nhất một ca trên đỏ. Thêm: xét OOM cũ theo `g_B` (thay cho quy tắc nhãn) ⇒ T1, T4, T7 đỏ; kết quả sạch tới sau khi lần thử đã thất bại vẫn nâng ⇒ T2, T3 đỏ; OOM của khung thuộc lần thử đã thất bại tính thất bại lần nữa ⇒ T5 đỏ; không huỷ lần thử khi khung `a` OOM ⇒ T6, T9 đỏ; `P_sạch` theo thứ tự tới thay thứ tự lập kế hoạch ⇒ mô hình (8) đỏ. Thêm: không lọc kết quả của device cũ ⇒ ca "kết quả muộn của device cũ" của (4) đỏ (`P_sạch = U_j`); lọc theo `h_B` thay `e_D` ⇒ ca đối chứng cùng device của (4) đỏ | CPU (máy trạng thái, mô hình) + GPU lavapipe (tiêm lỗi) | lớp, blur (cổng nghiệm thu, 8.2); backdrop, khúc xạ thêm ca của mình; (6) sau E-W1b |
| X19 | **Ghép tầng nền thay nền gốc** (QĐ-3 bước 4). **(a) Ca số tính tay** (mô hình CPU tham chiếu `f64` của công thức duy nhất; mọi bộ RGBA tuyến tính premultiplied; số đã kiểm bằng tính tay và một script `f64`): (1) ca tính tay: `B = N = (0, 0, 0, 0,5)`, `M = 1`, `o = 1`, `C' = 0` ⇒ `(0, 0, 0, 0,5)` (công thức src-over: `(0, 0, 0, 0,75)`); (2) **lồng trong target trong suốt**: target của lớp cha khởi đầu `(0, 0, 0, 0)`, đã vẽ một hình đỏ thẳng 0,5, alpha 0,5 ⇒ `B = (0,25, 0, 0, 0,5)`; lớp con có `Backdrop` đồng nhất (`BackdropFilter::new(0)`: σ 0, bão hoà 1, độ sáng 1, `tint` trong suốt, hạt 0, viền sáng 0, nên `N = B`), `M = 1`, `C' = 0` ⇒ `out = B` với `o = 1` và `o = 0,5` (công thức src-over: `(0,375, 0, 0, 0,75)` và `(0,3125, 0, 0, 0,625)`); (3) đủ mọi số hạng: `B = (0,2, 0,2, 0,2, 0,4)`, `N = (0,1, 0,1, 0,1, 0,2)`, `M = 0,5`, `o = 0,5`, `C' = (0,3, 0, 0, 0,5)` ⇒ `(0,2875, 0,1375, 0,1375, 0,525)` (công thức src-over: `(0,3075, 0,1575, 0,1575, 0,565)`); (4) `N` đục: `B = (0,5, 0,5, 0,5, 1)`, `N = (0,2, 0,2, 0,2, 1)`, `M = 1`, `o = 0,5`, `C' = 0` ⇒ `(0,35, 0,35, 0,35, 1)`, **bằng** công thức src-over (rút gọn của QĐ-3 bước 4). **(b) Bất biến** (mô hình CPU, PRNG tự viết, seed cố định, không thêm dependency): `B` ngẫu nhiên (gồm alpha 0; 0,5; 1), `M`, `o` ngẫu nhiên: `N = B`, `C' = 0` ⇒ `out = B`; lớp **không** `Backdrop` (mô hình tự đặt `N := B`, không nhận `N` từ ngoài) và lớp có `N = B`, `C'` bất kỳ ⇒ `out = (o · C') over B`; `N` đục ⇒ `out` bằng rút gọn src-over; dạng `S + (1 − A) · B` bằng dạng nội suy (sai số ≤ 1e-12). **(c) GPU lavapipe, offscreen** (đích có alpha, ADR 0015): nền gốc là hình chữ nhật đen alpha 0,5 trên đích trong suốt; lớp có hình bo góc, `Backdrop` đồng nhất, không nội dung, `o` 1 và 0,5 ⇒ ảnh bằng ảnh cùng cảnh không có lớp (≤ 1/255; ca này đi gốc cấp cao nhất nên có `B̂`); cùng cảnh **lồng** trong một lớp cha có target (lớp cha có hình bo góc chứa trọn cảnh, để cần target theo QĐ-3 mà mặt nạ không cắt gì) ⇒ ảnh bằng ảnh cùng cảnh không có lớp con (≤ 1/255); `targets_created` và `passes` có giá trị kỳ vọng chính xác ở cả hai ca (ca lồng cũng có một pass chép `B̂`, không có bản chép vùng thu). **(d) Đột biến**: pass ghép blend src-over `o · (C' over (M · N))` lên `B` (công thức src-over) ⇒ (a)(1), (a)(2), (a)(3), (b), (c) đỏ; quên phần `(1 − M) · B` của nội suy (`M · N` thay `M · N + (1 − M) · B`) ⇒ (a)(3) đỏ; `opacity` chỉ nhân `C'` (`(o · C') over (M · N + (1 − M) · B)`) ⇒ (a)(3), (a)(4) đỏ; lớp không `Backdrop` đặt `N = 0` thay `N := B` ⇒ (b) đỏ | CPU + GPU lavapipe | backdrop (mô hình CPU và (a), (b) ở lớp nếu có trước), khúc xạ thêm ca `N_Δ` |
| X20 | **Cache không giữ kết quả phụ thuộc nền** (QĐ-4). Cảnh: lớp có hình, `Backdrop` σ 8 dp, nội dung là một hình nhỏ, `CacheHint::Retain(k)`. Phía sau lớp là một hình chữ nhật màu đặc **không** thuộc nội dung lớp. **(a)** Khung 0: nền đỏ. Khung 1: chỉ đổi màu nền sang xanh; lớp giữ cùng `Arc` nội dung, cùng tham số, cùng scale, chất lượng `Full`, nên mọi trường của `LayerKey` bằng nhau. Kỳ vọng: ảnh khung 1 bằng ảnh cùng cảnh nền xanh vẽ với `CacheHint::None` trên device mới (`max_channel_diff == Some(0)`); `effects_cached` của khung 1 có giá trị kỳ vọng chính xác (trúng phần `C'`); số pass thu/mờ backdrop của khung 1 bằng khung 0. **(b)** Biến thể của (a): thêm `Refraction`; backdrop lồng trong lớp cha có target, nền đổi bên trong lớp cha; nền là ảnh đổi bằng `update_texture` trên cùng handle. Mỗi biến thể có cùng kỳ vọng như (a). **(c)** Lớp không `Backdrop`, nền đổi ⇒ ảnh bằng vẽ lại từ đầu, vẫn trúng cache. **(d) Đột biến**: mục cache chứa `out` hoặc `N` (trúng cache thì bỏ bước 1 hoặc 4) ⇒ (a) đỏ; trúng cache thì bỏ bước 1 nhưng vẫn ghép với `B` mới (dùng `N` cũ) ⇒ (a) đỏ | GPU lavapipe + bộ đếm | cache hiệu ứng (backdrop thêm ca nếu cache hiệu ứng có trước) |
| X21 | **Mặt nạ và khúc xạ ở dải khử răng cưa** (QĐ-3 "Mặt nạ `M`", QĐ-7). **(a) Mặt nạ, CPU:** hình chữ nhật, scale 1, xét cạnh trái: cạnh ở `x = 10,3` px, tâm pixel `9,5` (`d_px = −0,8`) ⇒ `M = 0`, tâm `10,5` (`d_px = 0,2`) ⇒ `M = 0,7`; cạnh ở `9,8`, tâm `9,5` (`d_px = −0,3`, tâm **ngoài** mép) ⇒ `M = 0,2`; cạnh ở `10,0`, tâm `9,5` (`d_px = −0,5`) ⇒ `M = 0`; cạnh ở `9,0`, tâm `9,5` (`d_px = +0,5`) ⇒ `M = 1`. Ngẫu nhiên (PRNG tự viết, seed cố định): `M = 0` ⇔ `d_px ≤ −0,5`, `M` đơn điệu theo `d_px`. **(b) Trường `Δ`, CPU:** hình bo góc, `thickness` 12 dp, `ior` 1,5, `bevel` 18 dp, scale 1; 1,5; 2: mọi pixel có `−0,5 < d_px < 0` có `M > 0` và `Δ_c` bằng `Δ_c` tại mép (`d⁺ = 0`, `g = 2`) theo cùng `n̂`; `|Δ_c| ≤ Δmax`; điểm lấy mẫu nằm trong `backdrop_read`. **(c) GPU lavapipe:** nền sọc đen/trắng tương phản cao vuông góc với mép, lớp `Backdrop` σ 0 + `Refraction` như (b), hình đặt lệch nửa pixel (cạnh ở `x.3` và `x.7`): pixel trong dải khử răng cưa khớp tham chiếu CPU `M · N_Δ + (1 − M) · B` trong dung sai của khúc xạ; không có pixel nào trong dải cho `B` thuần khi `M > 0`. **(d) Đột biến**: lấy mẫu theo dấu `d` (`d < 0` ⇒ `M = 0`, mép cứng) ⇒ (a) và (c) đỏ; `M` theo dải nhưng `Δ = 0` khi `d < 0` (lấy `N` không lệch ở phần dải ngoài mép) ⇒ (b) và (c) đỏ; `d` thay `d⁺` trong `g` (`g(d) > 2` khi `d < 0`) ⇒ (b) đỏ (`|Δ_c| > Δmax`) | CPU + GPU lavapipe | lớp ((a)), khúc xạ ((b)–(d)) |

Mỗi tệp test GPU mới thêm đúng một dòng `GPU_TESTS`. Test GPU chạy tuần tự.

X15 (khung lỗi, lịch thử lại) không thay X18 (kế hoạch của các khung sau nhỏ đi): lớp và blur cần cả hai (điều kiện nghiệm thu ở 8.2).

### 8.1 Đo và kiểm ngoài CI

Không mục nào dưới đây là cổng CI (K11: CI chỉ dùng bộ đếm tất định). Kết quả ghi vào `docs/research/`.

| # | Việc | Khi nào | Cách làm | Kết quả phải có | Ưu tiên |
|---|---|---|---|---|---|
| ĐO-RAM | Bộ nhớ khi `RectPrimitive` bỏ `Copy` và mang `paint`, `shadow`, `inner_shadow` | gradient, **trước** bước phá API (mục 7 bước 2) | Test CPU in `size_of::<RectPrimitive>()`, `size_of::<Primitive>()`, `size_of::<Option<Paint>>()` trước/sau; display list 10.000 và 100.000 hình (một nửa có gradient 8 stop dùng chung `Arc`) đo RAM = `len × size_of::<Primitive>()` + heap của bảng stop (đếm theo `Arc` duy nhất) | Bảng số trước/sau; **chỉ báo số**, không trần (không có cơ sở); đề xuất có/không `Box` | Cao (chặn bước phá API) |
| ĐO-WEBGPU | Giới hạn storage buffer cho stop gradient đọc trong fragment | **Trước** gradient | Native: in `adapter.limits()` và `device.limits()` (trường `max_storage_buffer_binding_size`, `max_storage_buffers_per_shader_stage`) trên lavapipe, WARP, RTX 5060. Lưu ý: engine xin device với `..Default::default()` (`gpu/surface.rs:65-68`, `offscreen.rs:183`, `gpu/context.rs:285`), nên giới hạn **hiệu lực** là `Limits::default()` của wgpu, không phải của adapter. Web: trong devtools của Chrome/Edge/Firefox, `(await navigator.gpu.requestAdapter()).limits.maxStorageBufferBindingSize` và `.maxStorageBuffersPerShaderStage`; kiểm thêm chế độ tương thích (compatibility mode) nếu trình duyệt có, vì chế độ đó có thể không cho storage buffer ở fragment | Bảng giới hạn theo nền tảng; xác nhận buffer paint của một khung (`MAX_FRAME_PAINT_STOPS` × 20 B, QĐ-8) và số binding của pipeline gradient nằm trong `Limits::default()`; nếu không, gradient đổi thiết kế (uniform/texture stop) **trước** khi viết shader | Cao (chặn gradient) |
| ĐO-SIGMA | Chi phí nhân Gaussian rộng ở `d = 8` (σ_px 64..256, nhân tới σ 32 px ở độ phân giải hạ, QĐ-8) | Sau blur | Chạy trên RTX 5060 theo lịch Q7, timestamp GPU p95 200 khung sau 5 khung khởi động, 1080p/1440p, σ_px 64, 128, 192, 256 | Bảng ms; nếu đắt thì hạ `MAX_BLUR_SIGMA_PX` (Q17) | Thấp |
| ĐO-MAX | Chốt các `MAX_*` (4.1) và `MAX_BLUR_SIGMA_PX`, `MAX_FRAME_PAINT_STOPS` | gói việc tương ứng | Benchmark ở gói việc (cảnh mục 6) và test biên | Số chốt theo số đo; ADR không freeze số | Trung bình |
| MC-GLASS | Kiểm trực quan preset `glass` trên nền **sáng** và **tối** (light/dark) | M-V3 | Mục mới trong ma trận kiểm tay; ảnh chụp cảnh mẫu trên nền sáng, tối và nền ảnh nhiều chi tiết; **cần người nhìn**, không tự động được | Ghi đạt/không đạt và giá trị preset chốt (4.4) | Trung bình |
| ĐO-OOM | Hạ ngân sách hiệu dụng sau OOM **thật** (8.2) trên GPU thật; chốt `α` | lớp (lần đầu, báo số), blur (chốt `α`) | RTX 5060 (lịch Q7); lavapipe/WARP nếu tạo được OOM. Chiếm VRAM bằng `AppTexture` tới sát giới hạn (đo, không đoán), rồi chạy cảnh lớp + `Blur` có nhu cầu `EffectTransient` tăng dần; ghi chuỗi `effect_budget_bytes`, số khung lỗi tới khi ổn định, `effect_budget_floor_hits`, thời gian từ lúc thả phần chiếm tới Bình thường; chạy với `α` = 0,5; 0,75; 0,9 | Bảng số; `α` chốt theo số đo. Không tạo được OOM thật trên máy nào (driver có thể đẩy sang RAM hệ thống) thì ghi rõ, cách xử lý chưa quyết; **không** coi là đạt | Cao (điều kiện nghiệm thu lớp/blur) |

### 8.2 Hạng mục bắt buộc của lớp và blur: hạ ngân sách hiệu dụng sau OOM thật (M-25)

Cơ chế dưới đây là **phạm vi** và **điều kiện nghiệm thu** của lớp và blur, không phải đề xuất sửa ADR 0015 (lý do: "Quan hệ với ADR 0015" bên dưới). Mọi số là **đề xuất chưa đo**; gói việc đo và chốt (ĐO-OOM, 8.1).

**Đã quyết:** chấp nhận cơ chế `B_eff` tại `FramePlan`, không thay đổi trần cứng `ResourceLedger`, không vi phạm pin tài nguyên. Các hệ số hạ ngân sách phải được nghiệm thu thực tế. Hệ quả cho mục này:
- Cơ chế (`B_eff` ở bộ lập kế hoạch khung, bảng trạng thái, sàn, phục hồi) có hiệu lực như viết dưới đây. Trần cứng của `ResourceLedger` (ADR 0015 QĐ-4; `max_gpu_bytes` do ứng dụng đặt) **không** đổi vì `B_eff`, và hạ không thả tài nguyên đang pin (ADR 0015 QĐ-14); các cách cài bị cấm ở "Quan hệ với ADR 0015" (i)–(iii) giữ nguyên.
- **Hệ số hạ** (`α = 0,75` và mọi hệ số hạ khác gói việc đưa vào) **chỉ có hiệu lực sau khi được nghiệm thu thực tế**: ĐO-OOM (8.1) đo trên GPU thật và số được chốt. Tới lúc đó, `0,75` chỉ là giá trị để viết test (X18 tính kỳ vọng theo hằng của mã, không viết cứng byte) và để chạy ĐO-OOM; lớp/blur không được nghiệm thu (điều kiện (3) cuối mục). Không tạo được OOM thật trên máy nào thì không coi là đạt, cách xử lý chưa quyết (hàng ĐO-OOM).

**Phân công gói việc:**

| Gói việc | Phạm vi | Điều kiện nghiệm thu |
|---|---|---|
| Lớp | Cài cơ chế (nếu merge trước khi có blur); target lớp (`EffectTransient`) đi qua nó | Cơ chế có trong mã; X18 xanh với target lớp; ĐO-OOM có số |
| Blur | Cài cơ chế nếu chưa có; target ping-pong của `Blur`/`DropShadow` đi qua cùng `B_eff` | X18 thêm ca `Blur`, xanh; ĐO-OOM có số cho blur; `α` chốt |
| Backdrop, khúc xạ (kính nếu thêm target) | Không cài lại; target mới (bản chép/mờ backdrop, vùng thu nới) đi qua cùng `B_eff`. Riêng bản cơ bản công khai trước `B_eff`: sau OOM thật ở khung có backdrop chạy, mọi backdrop lùi màu đặc; lần thử `n` cách lần OOM trước `T_RETRY(n) = min(0,5 s × 2^(n−1), 8 s)` theo đồng hồ, ở khung kế tiếp được xin sau hạn (không hẹn đánh thức, khác ADR 0015 QĐ-15); sau `N_RETRY_MAX = 6` lần hỏng liên tiếp chỉ thử khi ngân sách, cỡ cửa sổ hoặc device đổi; `n` về 0 khi backdrop đã chạy thật ít nhất 8 s không OOM, tính từ khung thử sạch đầu tiên (thời gian chờ ở màu lùi không tính). `B_eff` thay luật này trước khi `LayerPrimitive` công khai | X18 thêm ca của hiệu ứng đó, vẫn xanh |
| target `R`, cache hiệu ứng | Ngoài phạm vi: `R` (`SceneTarget`) và cache lớp (`LayerCache`) không phải `EffectTransient` nhóm Khung | X18 vẫn xanh |

**Đại lượng:**
- `B_eff`: ngân sách hiệu dụng cho byte `EffectTransient` **nhóm Khung** (ADR 0015 QĐ-3: target hiệu ứng đang dùng trong khung). Mục rảnh của pool thuộc nhóm Giữ lại, vẫn theo `MemoryLedger` và chính sách mục rảnh (ADR 0015 QĐ-5), không tính vào đây. `B_eff = ∞` ở trạng thái Bình thường.
- `U_k` ("byte đang dùng lúc lỗi"): tổng byte các **ô vật lý khác nhau** của pool mà khung k giữ lúc submit cho target `EffectTransient` nhóm Khung, lấy từ **bản ghi khung k**. Ô được giữ tới cuối khung (pin, ADR 0015 QĐ-14), kể cả khi khoảng sống của target đã hết, nên đây **không** phải `transient_peak_bytes` (đỉnh khoảng sống, ADR 0015 QĐ-12). Ô được dùng lại trong khung chỉ tính một lần. Ô dùng chung giữa target viewport và target hiệu ứng được tính khi có ít nhất một target hiệu ứng của khung dùng nó. Không đọc sổ lúc kết quả tới: trên web lúc đó sổ đã mang khung k+1.
- `P_sạch` ("nhu cầu của khung đã trình bày"): `U` (cùng thước đo với `U_k`: mỗi ô vật lý một lần) của khung gần nhất có kết quả GPU sạch (native: error scope sạch; web: `Confirmed`; offscreen: `render` trả `Ok`). "Gần nhất" tính theo **thứ tự lập kế hoạch**, không theo thứ tự kết quả tới (trên web kết quả có thể tới đảo thứ tự; kết quả sạch của một khung lập trước khung đang làm nguồn `P_sạch` không đổi `P_sạch`). Bằng 0 khi chưa có khung sạch nào từ lúc tạo device. Chỉ kết quả của khung lập trên **device hiện hành** (`e_k = e_D`, dưới) được xét.
- `α = 0,75`: hệ số hạ, đề xuất chưa đo, gói việc đo và chốt (ĐO-OOM); chỉ có hiệu lực sau khi nghiệm thu thực tế (trên).
- `S`: ngăn xếp giá trị `B_eff` trước mỗi lần hạ (để phục hồi đúng từng bậc). `g_B`: thế hệ của `B_eff`, tăng mỗi lần đổi; mỗi khung ghi `g_B` mà nó được lập kế hoạch với. `n`: số lần thử nâng thất bại liên tiếp (là `n` của lịch ADR 0015 QĐ-15 cho lần thử này).
- `h_B`: **thế hệ hạ**, tăng ở mỗi lần hạ và khi mất device, **không** tăng khi nâng. `p`: số thứ tự lần thử nâng, tăng khi một lần thử bắt đầu. Mỗi khung k ghi **nhãn ngân sách** `(h_k, p_k, B_k)` lúc lập kế hoạch: `h_k` = `h_B` lúc đó; `p_k` = `p` nếu khung được lập khi lần thử `p` chưa chốt (trạng thái Phục hồi), không có nếu không; `B_k` = ngân sách hiệu dụng khung đã dùng (`B_eff`, hoặc `B_eff'` của lần thử). Dùng nhãn này (không dùng `g_B`) để xét OOM "cũ" và chốt lần thử: xem "Nhãn khung và thứ tự kết quả" dưới bảng trạng thái.
- `e_D`: **thế hệ device**, tăng **chỉ** khi mất device (device mới mang thế hệ mới). Mỗi khung k ghi thêm `e_k` = `e_D` lúc lập kế hoạch (cùng nhãn ngân sách). Không dùng `h_B` cho việc này: `h_B` còn tăng ở mỗi lần hạ, nên lọc theo `h_B` sẽ bỏ cả kết quả sạch hợp lệ của khung cùng device lập trước một lần hạ (vd. T6), đổi nghĩa `P_sạch`.

**Áp ở đâu:** ở **bộ lập kế hoạch khung** (`FramePlan`, ADR 0015 QĐ-7), không ở sổ. Bộ lập kế hoạch đã chọn chất lượng theo ngân sách trước khi cấp (ADR 0015 QĐ-10; QĐ-15 "chọn chất lượng theo ngân sách trước"); với yêu cầu `EffectTransient` nhóm Khung, ngân sách đó là `min(headroom của sổ, B_eff − byte EffectTransient nhóm Khung đã cấp cho khung này)`. "Đã cấp cho khung này" dùng cùng thước đo với `U_k`: tổng byte các ô vật lý khác nhau đã gán cho target hiệu ứng của khung. Đối với `B_eff`, yêu cầu dùng lại ô đã tính tốn 0; yêu cầu đưa thêm một ô vào tập đó (ô mới, ô rảnh từ khung trước, hoặc ô tới lúc đó chỉ viewport dùng) tốn byte của ô. Vế `headroom của sổ` không đổi. Yêu cầu vượt `B_eff` **không** gửi tới `try_reserve`: bộ lập kế hoạch hạ chất lượng rồi lùi theo QĐ-8, như khi sổ từ chối, tức **bảng 2 trường hợp (a)** (khung `Ok`, `effects_degraded`/`effects_skipped`, phần tử `deficient`). Bước 1–4 của thang từ chối (thả mục rảnh, thu hồi cache lớp, thả `R`, bảo trì) không chạy vì `B_eff`: chúng không nới `B_eff`.

**Sự kiện kích hoạt: chỉ OOM thật sau cấp phát.**
- Native, cửa sổ: OOM trong error scope của khung khi submit (`gpu/scope.rs:22`; `DrawReport::out_of_memory`, `gpu/frame.rs:112`), bảng 2 (b). **Không** phải `held_over_budget`: cùng dòng đó cũng cho `ResourceExhausted` nhưng là vượt ngân sách giữ cố định, không phải OOM.
- Offscreen: OOM của scope trong `render` (`offscreen.rs:317`, `Error::Budget("GPU out of memory: …")`), bảng 2 (c). **Không** phải `Error::Budget` vì primitive bị bỏ do ngân sách (`gpu/frame.rs:127`).
- Web: kết quả scope tới bất đồng bộ theo ADR 0018 QĐ-9 (mục 2, 3, 6): `FrameAttemptOutcome::Failed(OutOfMemory)` của khung k, bảng 2 (d).
- Thêm hai điều kiện: `U_k > 0`; OOM của khung k **không cũ** theo quy tắc nhãn (dưới bảng trạng thái). Không xét theo `g_B`, vì khi khung thử báo sạch trước, lần nâng tăng `g_B` và OOM tới sau của một khung khác dùng **đúng** ngân sách vừa nâng sẽ bị bỏ qua. Ý của quy tắc: OOM của khung lập trước một lần hạ (vd. khung k+1 trên web đã mã hoá trước khi kết quả của k tới) **không** hạ thêm, vì một đợt thiếu bộ nhớ chỉ hạ một bậc.
- **Không** kích hoạt: từ chối của sổ/pool trước cấp phát (bảng 2 (a)); validation (e); mất device (f); OOM của cặp scope theo thao tác texture (ADR 0018 QĐ-9 mục 7, thuộc `AppTexture`); khung có `U_k = 0`.
- Scope của khung không cho biết tài nguyên nào hỏng (bảng 2 (b)), nên khung có `EffectTransient` bị hạ cả khi OOM do loại khác gây ra: bảo thủ, ghi trong rustdoc.

**Bảng trạng thái** (Bình thường → Hạ sau OOM thật → Phục hồi):

| Trạng thái | Sự kiện | Hành động | Sang | Áp từ |
|---|---|---|---|---|
| Bình thường (`B_eff = ∞`, `S` rỗng) | OOM thật ở khung k (đủ điều kiện) | `B' = max(P_sạch, ⌊α · U_k⌋)`; đẩy `∞` vào `S`; `B_eff = B'`; `g_B += 1`; `h_B += 1`; `n = 0`; `effect_budget_lowerings += 1` | Hạ sau OOM thật | lần lập kế hoạch đầu tiên sau khi kết quả của k được biết (native: khung kế; web: khung mã hoá đầu tiên sau khi kết quả tới; offscreen: `render` kế) |
| Hạ sau OOM thật | OOM thật ở khung k (đủ điều kiện, không mang nhãn của lần thử **chưa chốt**) | `B' = min(B_eff, max(P_sạch, ⌊α · min(B_eff, U_k)⌋))`. `B' < B_eff`: đẩy `B_eff` vào `S`, `B_eff = B'`, `g_B += 1`, `h_B += 1`, `n = 0`, `effect_budget_lowerings += 1`. `B' = B_eff` (đã ở sàn): không đổi, `effect_budget_floor_hits += 1` | Hạ sau OOM thật | như trên |
| Hạ sau OOM thật | đến hạn thử nâng (dưới) **và** có phần tử `deficient` | `p += 1`; khung đến hạn được lập với `B_eff' =` đỉnh `S` (không lấy ra), nhãn `p`; `effect_budget_probe = true`. Trên web, mọi khung lập khi lần thử `p` chưa chốt cũng dùng `B_eff'` và mang nhãn `p` (native, offscreen: kết quả biết trước lần lập kế hoạch kế, nên lần thử chỉ có một khung) | Phục hồi (khung thử) | khung thử |
| Phục hồi (khung thử) | kết quả GPU sạch **tới đầu tiên** của một khung nhãn `p` (lần thử chốt thành công) | lấy đỉnh `S` ra làm `B_eff`; `g_B += 1` (`h_B` không đổi); `n = 0`; `effect_budget_restores += 1` | `S` rỗng ⇒ Bình thường; còn ⇒ Hạ sau OOM thật | lần lập kế hoạch kế |
| Phục hồi (khung thử) | OOM thật **tới đầu tiên** của một khung nhãn `p` (khung thử, hoặc trên web khung khác đã lập với `B_eff'` trước khi kết quả tới; lần thử chốt thất bại) | giữ `B_eff` trước khi thử (không hạ thêm vì lần thử); `n += 1`; `effect_budget_probe_failures += 1` | Hạ sau OOM thật | lần lập kế hoạch kế |
| Phục hồi (khung thử) | validation **tới đầu tiên** của một khung nhãn `p` (lần thử chốt, không thành công) | giữ `B_eff`, `n` không đổi (lỗi cài đặt, bảng 2 (e)) | Hạ sau OOM thật | lần lập kế hoạch kế |
| Phục hồi (khung thử) | OOM thật đủ điều kiện ở khung **không** mang nhãn `p` (web: lập trước lần thử với `B_eff`, kết quả tới khi `p` chưa chốt) | lần thử `p` **huỷ** (coi như đã chốt, không thành công, không tính `effect_budget_probe_failures`); hạ như hàng "Hạ sau OOM thật" ở trên, tính từ `B_eff` (trước khi thử) | Hạ sau OOM thật | lần lập kế hoạch kế |
| mọi trạng thái | mất device (`Dead`, ADR 0015 QĐ-5) | `B_eff = ∞`, `S` rỗng, `n = 0`, `P_sạch = 0`, `h_B += 1`, `e_D += 1`; lần thử đang chờ (nếu có) huỷ | Bình thường | device mới |

**Nhãn khung và thứ tự kết quả.** Trên web, kết quả của các khung đang bay có thể tới theo thứ tự bất kỳ so với thứ tự lập kế hoạch. Quy tắc dưới đây cho cùng một kết quả với mọi thứ tự trên native và offscreen (ở đó mỗi kết quả tới trước lần lập kế hoạch kế), và định nghĩa đủ mọi thứ tự trên web.
- **Chốt lần thử:** lần thử `p` chốt bởi kết quả **tới đầu tiên** (theo thứ tự tới) của một khung mang nhãn `p`: sạch ⇒ thành công; OOM thật ⇒ thất bại; validation ⇒ không thành công. Lần thử cũng chốt (huỷ) khi có lần hạ hoặc mất device trước đó. Kết quả tới sau của khung mang nhãn `p` **không** chốt lại. Lý do: một lần thử cho đúng một kết quả, tất định, không lật qua lại giữa nâng và thất bại.
- **OOM không cũ** (đủ điều kiện hạ) khi và chỉ khi khung k **không** mang nhãn của lần thử chưa chốt **và** cả hai điều sau đúng: (1) `h_k = h_B`: chưa có lần hạ nào (và chưa mất device) kể từ lúc lập khung k; (2) `B_k ≤ B_eff` hiện hành: khung k đã dùng ngân sách không lớn hơn ngân sách hiện hành. Ngoài ra OOM là **cũ**: không hạ, không tính `effect_budget_probe_failures` lần nữa. Lý do: (1) giữ ý "một đợt thiếu bộ nhớ hạ một bậc"; (2) OOM ở ngân sách không lớn hơn ngân sách hiện hành là bằng chứng ngân sách hiện hành vẫn quá cao, kể cả khi `g_B` đã tăng vì một lần nâng. Ngược lại, OOM ở `B_eff'` của một lần thử đã thất bại hay đã huỷ (`B_k > B_eff`) không nói gì thêm về `B_eff`.
- **Kết quả của device cũ.** Kết quả (sạch, OOM, validation) của khung có `e_k < e_D` bị **bỏ hoàn toàn**, xét **trước** mọi quy tắc khác: không cập nhật `P_sạch`, không hạ, không chốt lần thử, không đổi `n` hay bộ đếm `effect_budget_*`. Lý do: nhu cầu và lỗi của device cũ không nói gì về bộ nhớ của device mới. Callback của device cũ có thực sự tới sau khi khôi phục hay không **chưa xác minh** (wgpu, trình duyệt); quy tắc làm kết quả đó vô hại trong cả hai trường hợp. OOM của device cũ vốn đã là "cũ" theo `h` (mất device tăng `h_B`); quy tắc `e` cần cho kết quả **sạch**, vốn không xét `h`.
- **Kết quả sạch** (của device hiện hành) chỉ nâng khi nó chốt một lần thử chưa chốt. Mọi kết quả sạch của device hiện hành cập nhật `P_sạch` theo định nghĩa (khung lập muộn nhất).
- **Đủ các trường hợp** (web; `a` là khung lập trước lần thử với `B_eff`; `k` là khung thử và `k+1` là khung lập khi lần thử chưa chốt, cả hai dùng `B_eff'`, nhãn `p`; cột trái là thứ tự tới):

  | # | Thứ tự tới | Kết quả |
  |---|---|---|
  | T1 | `k` sạch, rồi `k+1` OOM | `k` chốt thành công: nâng, `B_eff = B_eff'`. `k+1`: `h` không đổi, `B_{k+1} = B_eff'` = ngân sách hiện hành ⇒ không cũ ⇒ hạ một bậc từ `B_eff` vừa nâng (hàng Bình thường nếu `S` rỗng, hàng Hạ nếu còn). `restores = 1`, `lowerings` +1, `probe_failures` không đổi |
  | T2 | `k+1` OOM, rồi `k` sạch | `k+1` chốt thất bại: giữ `B_eff`, `n += 1`, `probe_failures` +1. `k` sạch: lần thử đã chốt, không nâng; `P_sạch` cập nhật nếu `k` lập muộn hơn nguồn hiện tại |
  | T3 | `k` OOM, rồi `k+1` sạch | như T2 (vai đổi chỗ): thất bại, không nâng |
  | T4 | `k+1` sạch, rồi `k` OOM | như T1: `k+1` chốt thành công, `k` OOM ở ngân sách hiện hành ⇒ hạ một bậc |
  | T5 | `k` OOM, rồi `k+1` OOM | `k` chốt thất bại; `k+1` cũ (`B_{k+1} = B_eff' > B_eff`) ⇒ `n` và `probe_failures` chỉ tăng một lần |
  | T6 | `a` OOM khi `p` chưa chốt, rồi `k`, `k+1` (sạch hay OOM) | `a` không cũ (`h_a = h_B`, `B_a = B_eff`) ⇒ huỷ `p`, hạ từ `B_eff`, `h_B += 1`. `k`, `k+1` tới sau: lần thử đã chốt, `h` cũ ⇒ sạch không nâng, OOM không hạ |
  | T7 | `k` sạch, rồi `a` OOM | `k` chốt thành công (nâng). `a`: `h_a = h_B` (nâng không tăng `h_B`), `B_a ≤ B_eff` ⇒ không cũ ⇒ hạ một bậc từ `B_eff` vừa nâng |
  | T8 | `k` OOM, rồi `a` OOM | `k` chốt thất bại (giữ `B_eff`). `a`: `B_a = B_eff`, `h` không đổi ⇒ không cũ ⇒ hạ một bậc (hàng Hạ) |
  | T9 | `a` OOM, rồi `k` OOM | như T6: một lần hạ; `k` cũ, `probe_failures` không tăng |

  Native và offscreen: kết quả của mỗi khung biết trước lần lập kế hoạch kế, nên lần thử chỉ có một khung, không khung nào khác mang nhãn `p`, không có thứ tự đảo; quy tắc rút về bảng trạng thái.

**Sàn:** `B_eff` không xuống dưới `P_sạch` (không thấp hơn nhu cầu của khung đã trình bày). Hệ quả: cơ chế chữa OOM do nhu cầu hiệu ứng **tăng** (khung k cần hơn khung sạch trước: hạ về gần mức đã chạy được); OOM do áp lực từ ngoài với cảnh không đổi (`U_k ≈ P_sạch`) thì `B_eff` dừng ở `P_sạch` và OOM có thể lặp lại ở mỗi khung có damage. Engine không sinh khung nào vì OOM (khung `QualityRetry` theo lịch QĐ-15), nên không có vòng OOM do engine; `effect_budget_floor_hits` đếm số lần chạm sàn. Hạ dưới sàn **ngoài phạm vi**; chưa quyết, xét lại nếu ĐO-OOM thấy cần. `P_sạch = 0` thì không có sàn: hạ dừng tự nhiên khi `B_eff` nhỏ tới mức khung không cấp `EffectTransient` nào (`U_k = 0` không kích hoạt). `S` dài tối đa bằng số lần hạ, mỗi lần nhân ít nhất `α`, nên `≤ ⌈log_{1/α}(max_gpu_bytes)⌉ + 1` mục.

**Phục hồi** (dùng lịch của ADR 0015 QĐ-15, không thêm lịch):
- Khung thử là khung đến hạn theo QĐ-15 của phần tử `deficient` (khung `RedrawReason::QualityRetry`, hoặc khung có damage khi đã đến hạn); **không** sinh khung riêng. Phần tử bị hạ/lùi vì `B_eff` là `deficient` nên lịch QĐ-15 tự hẹn. Không có phần tử `deficient` thì không thử: ngân sách thấp không làm hỏng gì đang hiện.
- Đến hạn: (a) `budget_generation` đổi vì nguyên nhân **khác** `B_eff` (`set_budget`, thả tài nguyên, `R` về/đi, đổi cỡ; QĐ-15 (a)); hoặc (b) qua `T_RETRY(n + 1) = min(0,5 s × 2^n, 8 s)` từ lần đổi `B_eff` hoặc lần thử thất bại gần nhất. Mọi lần thử cách lần đổi/thử trước `≥ T_RETRY(1) = 0,5 s`, kể cả (a).
- **Một bậc mỗi lần thử thành công**; bậc kế cần một hạn mới (`≥ 0,5 s` sau lần phục hồi trước).
- **Trần:** dừng thử theo hạn sau `N_RETRY_MAX = 6` lần thất bại liên tiếp; sau đó chỉ thử theo (a). Không bao giờ nâng quá giá trị trước lần hạ đầu (đáy `S` là `∞` = Bình thường); `max_gpu_bytes` của ứng dụng vẫn là trần cứng.
- Thời gian lấy từ `Clock` của `runtime::time` (K10); cửa sổ ẩn không thử theo hạn (QĐ-15, ADR 0017 Q8). Offscreen không có hạn đánh thức: thử ở `render` đầu tiên sau khi đến hạn theo `Clock` mà gói việc truyền vào bộ vẽ offscreen (đồng hồ giả trong test; cách truyền do gói việc chọn).

**Quan hệ với QĐ-9 bảng 2 (khung hiện tại và trạng thái cho khung sau):** hạ là **trạng thái cho khung sau**. Kết quả của khung k không đổi (`ResourceExhausted`/`PresentedWithError`; offscreen `Err(Error::Budget)`; web `Failed(OutOfMemory)` tới muộn), bộ đếm `effects_*` của khung k vẫn là số lúc lập kế hoạch. Khung lập với `B_eff` mới thuộc trường hợp (a). **Không hứa** khung sau `Ok`: OOM có thể do loại khác, hoặc bộ nhớ vẫn thiếu ở `B_eff` mới (hạ tiếp tới sàn). Việc đánh dấu `deficient` và không vẽ lại ngay của bảng 2 (b) giữ nguyên.

**Quan hệ với ADR 0015: không cần ADR 0015 đổi.**
- Hạ `B_eff` thực chất là **`set_budget` hoãn tự động**, thu hẹp cho riêng `EffectTransient` nhóm Khung: áp ở cùng điểm với `set_budget` hoãn (giữa hai khung, trước lập kế hoạch; ADR 0014 5.3, M-8), ngoài mọi lời gọi của sổ; và như `set_budget` giảm, **không thu hồi**, chỉ giới hạn yêu cầu mới (ADR 0014 9.5). Nâng khi phục hồi cũng vậy. Nó thuộc loại (3) trong ba biến động hợp lệ của L2d (ADR 0015 QĐ-4). Hơn nữa, sổ không đổi trạng thái khi `B_eff` đổi (không đuổi, không thả, `max_gpu_bytes` giữ nguyên), nên L1, L2a–L2e, L3 giữ nguyên.
- Không thu hồi: grant đang mở và tài nguyên pin của khung đã submit (ADR 0015 QĐ-14: khung k, và k+1 trên web) giữ tới khi khung đó xong. Byte `EffectTransient` của khung đang bay có thể lớn hơn `B_eff` mới; chỉ khung lập sau bị giới hạn.
- `budget_generation` (QĐ-15): đổi `B_eff` làm `budget_generation` đổi, như `set_budget`. Khi hạ, phép kiểm "chi phí `Full` vừa `headroom`" của QĐ-15 (a) tính theo `B_eff` mới nên không thử lại ngay; khi phục hồi, phần tử vừa chỗ được thử lại ngay. Đổi do chính `B_eff` không tính là (a) cho lịch thử nâng (không tự kích).
- QĐ-6 (hàng "OOM thật bắt qua error scope"): kết quả khung giữ nguyên; cơ chế chỉ thêm trạng thái cho khung sau.
- **Cách cài sẽ vi phạm chữ ADR 0015 (gói việc không được làm):** (i) kiểm `B_eff` **bên trong** `try_reserve` như điều kiện mới của tầng 1: QĐ-4 liệt kê đúng ba tầng kiểm, tầng 1 chỉ có `used + bytes ≤ max_gpu_bytes`; (ii) hạ `max_gpu_bytes`: số đó do ứng dụng đặt, L1 chỉ cho trần giảm qua `set_budget` (M-8), và nó chạm cả `AppTexture`; (iii) đuổi/thả ngay lúc hạ: ngoài các biến động của L2d nếu không đi qua thang, và trái pin của QĐ-14. Đối chiếu cách cài ở mục này với chữ của QĐ-3, QĐ-4 (L1–L3), QĐ-6, QĐ-14, QĐ-15: không thấy chỗ vi phạm.

**Quan hệ với ADR 0018 QĐ-9 mục 6** ("kích hoạt hạ cấp của `MemoryLedger` như đường native"): với target hiệu ứng, việc hạ cấp đó là cơ chế này (`B_eff` ở bộ lập kế hoạch), không phải hạn mức `MemoryLedger`, vì nhóm Khung không vào `MemoryLedger` (ADR 0015 QĐ-4). ADR 0018 không sửa; chỗ lệch chữ ghi ở M-25. (ADR 0018 QĐ-9 mục 6 đã được sửa chữ trỏ về mục này.)

**Bộ đếm, chẩn đoán** (cộng thêm; struct đã `#[non_exhaustive]`; QĐ-10, 4.5):
- `Diagnostics` (cộng dồn): `effect_budget_lowerings`, `effect_budget_restores`, `effect_budget_probe_failures`, `effect_budget_floor_hits`.
- `FrameStats` (một lần thử): `effect_budget_bytes: Option<u64>` (ngân sách hiệu dụng dùng cho lần thử; `None` = `∞`; khung thử ghi giá trị thử), `effect_budget_probe: bool`.
- Không sự kiện platform mới: khung k báo qua `PlatformEvent::Frame` như bảng 2.
- Tất định: cùng chuỗi kết quả GPU (tiêm) và cùng đồng hồ giả ⇒ cùng chuỗi `B_eff` và cùng bộ đếm (K11).

**Kiểm chứng:** X18 (test tiêm OOM giả, cả hai chế độ tiêm một lần và kéo dài; mục 8), ĐO-OOM (OOM thật, 8.1).

**Điều kiện nghiệm thu** (mỗi gói việc trong hai lớp): (1) cơ chế có trong mã theo mục này (hoặc đã có từ gói việc kia, và target của gói việc đi qua nó); (2) X18 có và xanh, gồm ca cho loại target gói việc thêm; (3) ĐO-OOM có số, `α` được chốt (blur chốt nếu lớp chỉ báo số). Thiếu một điều ⇒ không nghiệm thu. X15 không thay X18. Merge mã trước khi nghiệm thu hay không: chưa quyết.

---

## 9. Hệ quả

- **API:** như mục 7. Không kiểu `wgpu`/`winit` nào lộ ra; `check_boundaries` không cần luật mới (kiểu mới ở `graphics/` và `display_list.rs`, dữ liệu thuần).
- **Điều kiện nghiệm thu lớp, blur** (M-25): hạ ngân sách hiệu dụng sau OOM thật là hạng mục **bắt buộc** của hai gói việc này (8.2): có trong mã, X18 xanh, ĐO-OOM có số. Hai gói việc này tạo target hiệu ứng thật đầu tiên nên là nơi OOM thật bắt đầu có thể xảy ra vì hiệu ứng. Gói việc sau có target hiệu ứng (khúc xạ) không cài lại, chỉ mở rộng X18.
- **Làn mã:** phần API (`display_list.rs`, `graphics/effect.rs`, `error.rs`) chạm cùng tệp với gradient/bóng (làn L-DRAW). Đề xuất: mỗi gói việc thêm đúng phần API nó vẽ được (`paint`; bóng: `BoxShadow`; lớp: `Layer`, `Blur`/`DropShadow` khai báo nhưng chưa có thì lùi …). **Không** công khai kiểu mà engine chưa vẽ được, trừ khi phương án lùi của nó đã cài và có test (để API không hứa điều chưa làm).
- **Thứ tự trên làn L-DRAW** (Q1): không làm trễ Beta vì Blur, ưu tiên MSAA/PATH trước khi có lớp/blur. Đây là **ưu tiên lập lịch**.
  - Chuỗi ưu tiên: **hợp đồng alpha → gradient → bóng** (gradient và bóng, thuộc Beta theo Q2) → **MSAA/PATH** (Beta) → **kế hoạch khung** → **lớp** → **blur** → **backdrop** → các gói việc sau (khúc xạ; target `R` theo `R`).
  - **Beta không trễ vì Blur:** Beta gồm gradient, bóng (Q2) và MSAA/PATH; lớp, blur và mọi gói việc sau chúng thuộc 0.2.x (Q2), không chặn Beta. Hạng mục bắt buộc 8.2 vẫn nằm ở lớp/blur, nên cũng đi sau MSAA/PATH.
  - **Phụ thuộc kỹ thuật không đổi** (quyết định chỉ đổi ưu tiên, không bỏ phụ thuộc nào): (1) hợp đồng alpha trước mọi shader mới, gồm gradient và bóng (ADR 0015 QĐ-8, "Thứ tự"); (2) gradient, bóng không dùng target trung gian (bóng giải tích, QĐ-2) nên không chờ kế hoạch khung; (3) lớp cần kế hoạch khung: mọi pass hiệu ứng đi qua `TargetPool` + `FramePlan` (K1, ADR 0015 QĐ-7); (4) blur cũng chạy trên target của `FramePlan` (K1) nên cần kế hoạch khung; lớp → blur là thứ tự đã định, còn 8.2 vẫn cho cơ chế cài ở gói việc nào merge trước; (5) backdrop cần chuỗi mờ và `R` cho backdrop ở gốc cấp cao nhất (K6; E-D3/target `R`); bản cơ bản (tấm ở gốc, `BackdropPanel`) được công khai trước phần còn lại của lớp, blur và trước khi có kính; (6) khúc xạ cần `Backdrop` (QĐ-7).
  - **Vị trí của kế hoạch khung:** nó có trong chuỗi vì là điểm chặn kỹ thuật của lớp. ADR 0015 mục 1.6 (bước 6) đề xuất kế hoạch khung **trước** E-D3, tức có thể xong trước MSAA/PATH; khi đó chuỗi không chờ thêm. Quyết định Q1 không đẩy lùi kế hoạch khung. Quan hệ giữa MSAA/PATH và kế hoạch khung (attachment MSAA là tài nguyên `MsaaAttachment` của ADR 0015 QĐ-3, số mẫu của target ở QĐ-10) không thuộc ADR này; chưa kiểm.
- **Rủi ro:**
  - R-1 Bỏ `Copy` của `RectPrimitive` làm vỡ mã pavo-ui (gồm mã thư viện `widgets/tabs.rs:1130`) và test của engine (mục 1.4), có thể cả chỗ chưa thấy (chưa biên dịch thử).
  - R-2 Kích thước `Primitive` tăng khi `RectPrimitive` mang `Option<Paint>` và hai bóng; list lớn tốn bộ nhớ hơn (chưa đo `size_of`). Giảm: đo và báo số ở gradient (ĐO-RAM, mục 8.1), trước khi bỏ `Copy`; nếu đáng kể, đổi `paint` (và bóng) sang `Option<Box<..>>` trước khi freeze. "Đáng kể" được quyết trên số đo, ADR không đặt trần trước.
  - R-3 Ngữ nghĩa gốc backdrop (QĐ-5) làm người dùng ngạc nhiên khi bọc kính trong lớp mờ dần. Giảm: rustdoc, ví dụ 5.3, test X6.
  - R-4 Hiệu ứng thẩm mỹ (glass, refraction) cần vài vòng chỉnh; tham số preset đổi sau khi đã công khai. Giảm: preset ghi rõ "giá trị có thể đổi giữa các bản"; tham số tường minh (`new` + `with_*`) là hợp đồng, preset thì không.
  - R-5 `MAX_*` chọn trước khi có số đo. Giảm: ghi là đề xuất, không freeze cùng ADR (4.1); chốt bằng benchmark (mục 8.1); số trong hằng, có test biên, đổi là cộng thêm/nới (nới trần không phá mã).
  - R-6 Sàn `P_sạch` của 8.2 không chữa OOM do áp lực từ ngoài khi cảnh không đổi: OOM có thể lặp ở mỗi khung có damage. Giảm: `effect_budget_floor_hits` và ĐO-OOM cho số; hạ dưới sàn chưa quyết, xét trên số đo.
  - R-7 Theo quyết định Q1, lớp, blur và các hiệu ứng dựa trên lớp (backdrop, glass, refraction) bắt đầu sau MSAA/PATH, nên tới muộn hơn khuyến nghị ban đầu "bắt đầu ngay" (Q2); mốc thị giác M-V3, M-V4 và hạng mục 8.2 (ĐO-OOM) lùi theo. Không có biện pháp giảm: đây là đánh đổi được chọn để Beta không trễ; API và phụ thuộc kỹ thuật không đổi.

---

## 10. Câu hỏi và quyết định

Mọi câu dưới đây đã quyết. Các tham số số (`MAX_*`, dung sai, ngân sách) vẫn là đề xuất chưa đo, chốt bằng số đo ở gói việc tương ứng.

| # | Câu hỏi | Quyết định |
|---|---|---|
| Q1 | Thứ tự trên làn L-DRAW: MSAA + Path (Beta) trước chuỗi blur/backdrop, hay chuỗi hiệu ứng trước? | Gradient và bóng trước. MSAA/PATH đi trước khi có lớp/blur; Beta không trễ vì Blur. Thứ tự ưu tiên và phụ thuộc kỹ thuật ở mục 9 ("Thứ tự trên làn L-DRAW"). API của ADR này không phụ thuộc thứ tự lập lịch |
| Q2 | Hiệu ứng thuộc Beta hay 0.2.x? | Beta gồm gradient và bóng giải tích; lớp/blur/backdrop/glass/refraction 0.2.x, bắt đầu **sau** MSAA/PATH (mục 9). Công khai kiểu theo nhịp gói việc (mục 9) |
| Q3 | Dung sai bóng góc bo ≤ 6/255 (xấp xỉ giải tích) thay vì 3/255 | Chấp nhận; tích phân số trong shader đắt hơn khoảng 4–8 lần (ước tính, chưa đo) |
| Q4 | Dung sai blur hạ độ phân giải: max ≤ 8/255, trung bình ≤ 1/255 | Chấp nhận cho `d > 1`; `d = 1` giữ 3/255 |
| Q5 | ADR API hiệu ứng riêng chặn phần API của gradient/bóng và lớp trở đi | ADR này (số 0019) là cổng đó |
| Q6 | Tên công khai cho khúc xạ | `Refraction` (QĐ-7); không "Liquid Glass" ở API/tài liệu công khai. `LensMaterial` để dành nếu sau này có kiểu vật liệu gộp nhiều hiệu ứng |
| Q7 | Lịch dùng RTX 5060 cho số ms | Gom đo theo đợt sau mỗi mốc M-V* |
| Q8 | Ngân sách iGPU "ước đoán ×6" tới khi có máy Intel/AMD | Chấp nhận có ghi rõ; Hardware Acceptance vẫn là điều kiện Beta |
| Q9 | `MAX_BACKDROPS = 8` mỗi khung (mọi gốc), vượt thì màu lùi đặc | Chấp nhận; số chốt sau M-V3 |
| Q10 | `Rgba16Float` cho chuỗi blur | Chỉ dùng khi thực sự cần; điều kiện ở QĐ-8 (bằng chứng dải màu **và** bằng chứng nguyên nhân là 8 bit). Không ảnh hưởng API |
| Q11 | Demo M-V3 dùng bố cục demo glass của một ứng dụng khác | Đồng ý; chỉ chép bố cục/tham số, không chép mã |
| Q12 | `RectPrimitive` bỏ `Copy` để mang `Paint` (QĐ-2 (A), phá API theo G0) hay giữ `Copy` và thêm biến thể `Primitive::Fill` (B)? | (A): bỏ `Copy` trước Beta, có kiểm tra bộ nhớ (ĐO-RAM, mục 7 bước 2) |
| Q13 | Thêm `Error::InvalidEffect(String)` | Đồng ý (cộng thêm) |
| Q14 | Một bóng ngoài + một bóng trong mỗi hình ở bản đầu | Đúng một bóng ngoài và một bóng trong (QĐ-2); `with_shadows` không thuộc ADR này |
| Q15 | Ngữ nghĩa gốc backdrop như CSS (lớp cần target và viewport là gốc; QĐ-5) | Đồng ý; phương án "luôn đọc `R` + ghép lớp tổ tiên" tốn hơn và khác trình duyệt |
| Q16 | Toạ độ hạt nhiễu: tương đối với góc vùng lớp (QĐ-6) hay pixel màn hình? | Tương đối với góc lớp (hạt không trượt trên bảng khi bảng di chuyển); chốt bằng mắt ở M-V3 |
| Q17 | Trần: `MAX_EFFECT_SIGMA_DP = 64`, `MAX_EFFECTS_PER_LAYER = 4`, `MAX_LAYER_DEPTH = 8`, `MAX_REFRACTION_OFFSET_DP = 64` | Chấp nhận làm số đầu; chốt bằng số đo ở gói việc tương ứng. Cùng chốt hằng nội bộ `MAX_BLUR_SIGMA_PX = 256` px (QĐ-1, M-24): hạ trần này nếu nhân rộng ở `d = 8` đo thấy đắt |
| Q18 | `LayerId` riêng hay dùng `SegmentKey` (ADR 0017 QĐ-7) | Dùng chung `SegmentKey`, bỏ `LayerId` (QĐ-4, 4.3) |
| Q19 | Toạ độ gradient tuyệt đối (hệ của list, khớp `sample` và golden CPU) hay tương đối với `rect` | Tuyệt đối; thêm hàm dựng tương đối (`LinearGradient::vertical_in(rect, ..)`) là cộng thêm |
| Q20 | Danh sách bộ đếm `FrameStats` của QĐ-10 (gồm đếm paint gradient lùi vào `effects_skipped`) | Đồng ý |
| Q21 | ADR 0013 4.3 ghi `render_to_texture` "chốt khi có ADR hiệu ứng công khai". ADR này **không** chốt nó | ADR riêng sau Beta, khi có người dùng render texture; ADR này chỉ xác nhận nó sẽ đi qua `FramePlan` như mọi target |
| Q22 | `ColorMatrix` áp lên RGBA thẳng tuyến tính (như `feColorMatrix` với `linearRGB`) | Linear RGBA (QĐ-6, không nhân alpha, kẹp, nhân alpha lại); áp lên premultiplied cho kết quả khác ở alpha < 1 |
| Q23 | Bản đồ dịch chuyển bằng texture cho `Refraction` (`with_displacement`, FX12) | **Hoãn** khỏi ADR này (QĐ-7): texture của ADR 0013 là màu sRGB premultiplied, không phải dữ liệu tuyến tính. Chờ ADR mở rộng Texture API (định dạng dữ liệu tuyến tính, vd. `Rgba8Unorm` không sRGB; giữa thang là dịch chuyển 0) |
| Q24 | Độ sâu lớp khi đi qua viewport (QĐ-3) | Đếm **xuyên** viewport (không đặt lại), cùng cách E-D1 đếm độ sâu lồng chung xuyên viewport: độ sâu lưu trong `DisplayList` và đọc lúc `push`, nên `content` công khai không làm sai số, không cần phá API viewport (QĐ-3). Trần clip vẫn đặt lại ở viewport |

---

## 11. Mâu thuẫn và chỗ lệch với ADR 0013, 0015, 0017, 0018 (và phác thảo ban đầu)

Mỗi mục: chỗ, nội dung lệch, cách ADR này xử lý. Chỉ M-9 sửa văn bản ADR khác (đã ghi vào ADR 0017 QĐ-8). M-5, M-7 là cách đọc, không sửa ADR 0015.

| # | ADR | Chỗ | Lệch | Xử lý |
|---|---|---|---|---|
| M-1 | 0015, 0013 | 0015 phạm vi và 0013 mục 4.3 gọi ADR hiệu ứng là ADR 0018 | Số ADR hiệu ứng là 0019; 0018 là Web platform | Ghi nhận ở đây |
| M-2 | 0013 | 4.3 "chốt khi có ADR hiệu ứng công khai" cho cơ chế `render_to_texture` ở cửa sổ | ADR này không chốt `render_to_texture` | Q21; ghi rõ ngoài phạm vi |
| M-3 | 0015 | QĐ-7 `LayerDesc { bounds, clip: ClipShape, opacity, effects: SmallVec<[Effect; 2]>, cache: Option<LayerKey> }` | (a) ADR này dùng `LayerShape` (mặt nạ SDF) chứ không `ClipShape` (scissor); (b) `Effect` công khai có 6 biến thể, có `Noise`; (c) `SmallVec` cần phụ thuộc mới (ADR 0017 Q7); (d) `cache: Option<LayerKey>` là khoá nội bộ, `CacheHint::Retain(SegmentKey)` là gợi ý công khai | `LayerDesc` là dạng nội bộ dựng từ `LayerPrimitive`; lớp cập nhật chữ ký nội bộ (QĐ-7 của 0015 là `pub(crate)`, chưa freeze). Không mâu thuẫn hợp đồng |
| M-4 | 0015 | QĐ-6 danh sách phương án lùi (shadow, blur lớp, backdrop/glass, refraction) | ADR này thêm phương án lùi cho `DropShadow`, `ColorMatrix`, `Noise`, lớp không hiệu ứng, và paint gradient; đếm paint lùi vào `effects_skipped` mở rộng nghĩa "hiệu ứng bị bỏ" của QĐ-6 | Cộng thêm, cùng nguyên tắc; nghĩa mở rộng nêu ở Q20 |
| M-5 | 0015 | QĐ-10 "độ phân giải xử lý blur `1 → 1/2 → 1/4 → 1/8`" là bậc hạ; QĐ-15 `Reduced(bậc)` so với `Full` | blur chọn `d` theo σ ngay ở chất lượng đầy đủ, nên `Full` của σ lớn đã là `1/4` hay `1/8`; đọc QĐ-10 theo chữ thì đó đã là "hạ" | QĐ-8: `Full` = `d_σ`; `Reduced(k)` = `d_σ × 2^k`, trần `1/8`. Đã chấp nhận: `Full` = `d_σ`, chất lượng giảm tính từ mức `Full`, không vượt bậc `1/8`. Không sửa văn bản ADR 0015 (đây là cách đọc QĐ-10/QĐ-15 cho blur, nay có hiệu lực) |
| M-6 | 0015 | QĐ-9: `R` muốn có khi "khung có pass đọc cảnh"; "khung có backdrop không đi đường D … trường hợp duy nhất là phương án lùi khi không có `R`" | ADR này: backdrop lồng trong lớp/viewport đọc target của gốc, không đọc `R`. Nếu coi backdrop lồng không phải "pass đọc cảnh" thì khung chỉ có backdrop lồng sẽ đi D, trái câu trích | QĐ-5 giữ nguyên 0015: **mọi** backdrop là "pass đọc cảnh" cho tồn tại `R` và chọn đường (F/C, không D trừ khi thiếu `R`). Khác biệt duy nhất: khi đi D vì thiếu `R`, backdrop lồng vẫn chạy (không cần `R`), chỉ backdrop ở gốc lùi. Đây là chi tiết thêm vào QĐ-9, không đổi quy tắc chọn đường |
| M-7 | 0015 | QĐ-6 bảng lỗi ("Hiệu ứng bị bỏ … khung `Ok`") **và** QĐ-4 bước 6 ("tài nguyên nhóm Khung ⇒ bỏ phần đó, đếm `Diagnostics` (cửa sổ) hoặc `Error::Budget` (offscreen, như nay)"); target lớp là `EffectTransient`, nhóm Khung (QĐ-3). Hôm nay primitive bị bỏ vì ngân sách làm offscreen trả lỗi (`offscreen.rs:417-419`) | Hai câu của 0015 cho hai kết quả khác nhau ở offscreen khi target hiệu ứng bị từ chối. ADR này chọn: hiệu ứng lùi **không** làm offscreen trả `Err` | Theo QĐ-6 (cụ thể hơn cho hiệu ứng) và nguyên tắc 4 của 0015; QĐ-4 bước 6 hiểu là áp cho tài nguyên nhóm Khung **không có** phương án lùi (đọc về, MSAA đã hạ hết). Hiệu ứng lùi **không** cộng `Diagnostics::over_budget`; sửa tài liệu `over_budget` (`resource.rs:111`) như QĐ-9. Đã chấp nhận: "Thiếu ngân sách có fallback hợp lệ thì offscreen trả `Ok`; GPU OOM thật vẫn trả lỗi." (QĐ-9 bảng 1 và bảng 2 (a), (c)). Không sửa văn bản ADR 0015 |
| M-8 | 0013 | QĐ-5/QĐ-6: texture `Failed` hay handle chết ⇒ **bỏ primitive**, đếm `images_skipped` (H4) | Texture dịch chuyển chết: ADR này **không** bỏ lớp, chỉ lùi refraction, đếm `effects_skipped` (không `images_skipped`, vì không có primitive ảnh bị bỏ) | **Hoãn** cùng `with_displacement` (QĐ-7, Q23): ADR này hiện không đọc texture nên không có ca handle chết. Giữ dòng để ADR mở rộng xử lý: cùng tinh thần H4 (không lỗi khung), lùi refraction, đếm `effects_skipped` thay `images_skipped` |
| M-9 | 0017 | QĐ-8 "biên là biên của quad thật"; danh sách "vẽ toàn khung khi" | 0017 không biết `Primitive::Layer`: lớp cần biên mở rộng theo lề hiệu ứng và là khối nguyên (QĐ-3 ở trên) | Bổ sung QĐ-8 của 0017 (như ADR 0015 mục 9.2) **đã ghi vào ADR 0017 QĐ-8** (mục "Lớp và hiệu ứng", dòng trỏ "sửa bởi ADR 0019, M-9"). Quyết định: "Chấp nhận bổ sung ADR 0017 QĐ-8. Damage bounds phải bao gồm toàn bộ vùng ảnh hưởng của chuỗi hiệu ứng." |
| M-10 | 0017 | Q5 (9.1): `iter_flat` phải bảo toàn ngữ nghĩa clip | Lớp không trải phẳng được mà giữ opacity/hiệu ứng | Đề xuất `iter_flat` trả `Primitive::Layer` như nút đục (mục 7). Khớp `iter_flat` của E-D1 (`display_list.rs:763`): nó đã trả nhóm clip và viewport nguyên khối, chỉ trải segment; lớp theo cùng quy tắc với clip/viewport |
| M-11 | 0017 | QĐ-7: nội dung segment `Arc<DisplayList>`; QĐ-11 của 0015: `LayerKey` dùng "SegmentKey hoặc id lớp do UI cấp" | Phương án thêm `LayerId` riêng | Q18: dùng chung `SegmentKey`, bỏ `LayerId` (khớp "SegmentKey" của 0015 QĐ-11) |
| M-12 | 0017 | QĐ-14: `FrameStats` là `Copy`, bộ đếm tất định | Thêm 7 trường `u32`/`u64`, vẫn `Copy` | Không mâu thuẫn |
| M-13 | 0018 | QĐ-13: mọi API mới xếp nhóm; kết quả GPU có hình dạng bất đồng bộ | Không API nào của ADR này trả kết quả GPU; nhóm Đồng bộ (QĐ-11) | Không mâu thuẫn |
| M-14 | 0018 | Mục 3 quy tắc 1, QĐ-2 (`Instant` từ `runtime::time`) | ADR 0015 QĐ-15 ghi `T_RETRY` "theo đồng hồ thật" mà không nói nguồn; ADR 0018 tới sau | ADR này buộc lấy từ `Clock` của `runtime::time` (QĐ-8, QĐ-11). Không sửa 0015 |
| M-15 | 0018 | QĐ-7 chỉ WebGPU; shader dùng chung | Gradient dùng storage buffer trong fragment; giới hạn WebGPU so với `Limits::default()` chưa kiểm | Ghi "chưa kiểm" (QĐ-11); gradient kiểm khi E-W1 có |
| M-16 | 0018 | QĐ-9 mục 7: mỗi thao tác tài nguyên có cặp scope riêng, trần `MAX_OP_SCOPES_PER_FRAME = 64` | Hiệu ứng không tạo tài nguyên của ứng dụng; target hiệu ứng là bộ nhớ khung, lỗi của chúng là lỗi khung | Không mâu thuẫn; không dùng scope theo thao tác cho target hiệu ứng |
| M-17 | Mã | `display_list.rs:38-40` hứa thêm `Paint` không phá mã người dùng | Sai nếu `Paint` vào `RectPrimitive` (mất `Copy`) | Q12; sửa tài liệu cùng thay đổi phá API |
| M-18 | Phác thảo | 4.5 `Effect::Backdrop{σ, tint, saturation}`; 4.6 "nhiễu" là phần của glass; 4.0 liệt kê `Effect::Noise` riêng | ADR này: `BackdropFilter` struct (có `brightness`, `noise`, `highlight`, `fallback`) + `Effect::Noise` là bộ lọc nội dung | Chữ ký ở ADR này thay chữ ký phác ban đầu |
| M-19 | Phác thảo | 4.6 "hạt cố định theo toạ độ pixel vật lý" | ADR này: tương đối với góc lớp | Q16 |
| M-20 | Phác thảo | 4.1 gradient "tính vào ngân sách instance", không nêu phương án lùi | ADR này: lùi về `fill`, đếm `effects_skipped` | Q20 |
| M-21 | 0015, 0013 | 0015 QĐ-13: damage do tài nguyên chỉ ghi "mỗi quad ảnh đã phát"; 0013 QĐ-6 và bảng 4.1: nội dung mới hiện ở khung kế trên mọi đường, `Failed` yêu cầu một khung | Bản đồ dịch chuyển (`Refraction::with_displacement`) không phải quad ảnh: chỉ theo QĐ-13 thì `update_texture` trên bản đồ với `Arc<DisplayList>` không đổi cho `a = 0`, đường C, khúc xạ cũ | **Hoãn** cùng `with_displacement` (QĐ-7, Q23). ADR này không còn đề xuất bổ sung ADR 0015 QĐ-13; ADR mở rộng Texture API phải xử lý damage theo revision của bản đồ (bản ghi khung lưu `(handle, revision, biên lớp)`, chỉ mục ngược, `Failed`/huỷ yêu cầu một khung) và đưa `(handle, revision)` vào phụ thuộc cache |
| M-22 | Phác thảo | 4.6 kính: "glass" gồm cả bóng ngoài | ADR này: `BackdropFilter::glass` **không** gồm bóng ngoài; bóng ngoài là `RectPrimitive::with_shadow` | Lý do ở 4.4 (bóng nằm ngoài hình, không thuộc tầng nền); ví dụ 5.3 |
| M-23 | Phác thảo | 4.5 `MAX_BACKDROPS` "vượt ⇒ phương án lùi (tint đặc)" | ADR này đếm mọi backdrop (gốc và lồng) vào trần | Q9 |
| M-24 | Phác thảo, 0015 | blur: `d ∈ {1,2,4,8}` với `σ/d ≤ 8 px`; ADR 0015 QĐ-10: trần `1/8` | σ tối đa 64 dp × scale vượt 64 px khi scale > 1: không `d` nào thoả `σ/d ≤ 8 px` | QĐ-8: `d_σ = 8`, nhân ở độ phân giải hạ được vượt 8 px (tới 32 px); QĐ-1: kẹp `σ_px` ở `MAX_BLUR_SIGMA_PX`. Nới điều kiện `σ/d ≤ 8 px` của phác thảo chỉ ở `d = 8`; không đổi trần `1/8` của 0015. Chi phí nhân rộng chưa đo (mục 6) |
| M-25 | 0018, 0015 | 0018 QĐ-9 mục 6: OOM "kích hoạt hạ cấp của `MemoryLedger` như đường native"; 0015 QĐ-4/QĐ-6 chỉ nói OOM thật ⇒ `ResourceExhausted`/`Error::Budget` và hoàn trả grant (0015 dòng "Bị thả mà chưa `commit`"), **không** định nghĩa sổ hạ trần sau OOM thật | Không ADR nào nói sổ hạ bao nhiêu, phục hồi khi nào sau OOM thật. Thiếu điều đó, khung sau có thể lập lại đúng kế hoạch vừa OOM | **Ghi vào lớp/blur.** Cơ chế (ngân sách hiệu dụng `B_eff` của `EffectTransient` nhóm Khung, đặt ở bộ lập kế hoạch, hạ sau OOM thật, phục hồi theo lịch QĐ-15 của 0015) là phạm vi và điều kiện nghiệm thu của hai gói việc đó (8.2, X18, ĐO-OOM); QĐ-9 bảng 2 (b)–(d) trỏ tới nó. **Không** sửa ADR 0015: hạ là `set_budget` hoãn tự động, loại (3) của L2d, sổ không đổi trạng thái (8.2). **ADR 0018 không sửa;** ghi chú: chữ "hạ cấp của `MemoryLedger`" ở QĐ-9 mục 6 không khớp từng chữ với target hiệu ứng (nhóm Khung không vào `MemoryLedger`, ADR 0015 QĐ-4); với hiệu ứng, ADR này đọc câu đó là cơ chế 8.2. |
| M-26 | 0015 | QĐ-11: "Cache kết quả backdrop chỉ hợp lệ khi vùng thu không bị damage (QĐ-9)" | ADR này **không** cache kết quả phụ thuộc nền (`N`, `N_Δ`, `B̂`, `out`), kể cả khi vùng thu không bị damage; mục cache chỉ chứa `C'` (QĐ-4) | Không mâu thuẫn: câu của 0015 là điều kiện cần, ADR này chặt hơn. Lý do ở QĐ-4; test X20. Không sửa 0015 |

Không thấy mâu thuẫn nào khác khi đối chiếu các QĐ của ADR 0013 (QĐ-1..QĐ-12), ADR 0015 (QĐ-1..QĐ-15), ADR 0017 (QĐ-7..QĐ-12, QĐ-14..QĐ-16) và ADR 0018 (QĐ-2, QĐ-3, QĐ-7, QĐ-9, QĐ-13, mục 3) mà ADR này chạm tới. Các QĐ còn lại của bốn ADR đó (UI retained, clipboard, IME, vòng đời web, kế toán chữ) không giao với API hiệu ứng.

---

## 12. Target mờ của `Backdrop` dùng `Rgba16Float`

**Tóm tắt**

1. Nền kính mờ có thể lệch màu nhẹ: 5 trên 255 mức ở một cảnh thử, mức cho phép là 3 ở cảnh đó.
2. Nguyên nhân là ảnh mờ trung gian được lưu quá thô. Lưu chính xác hơn thì cảnh đó còn lệch 2 mức, và không cảnh thử nào lệch quá 3 mức.
3. Đổi lại, hiệu ứng tốn thêm bộ nhớ: khoảng 18 % ở cảnh mẫu Full HD, khoảng 70 % khi độ mờ nhỏ, tới khoảng 93 % với tấm kính rất nhỏ.
4. Tốc độ phần làm mờ, đo trên một card đồ họa thật, gần như không đổi: từ nhanh hơn khoảng 9 % tới chậm hơn khoảng 4 %.
5. Độ lệch màu mới đo bằng phần mềm giả lập card đồ họa, với tấm kính hiện ở mức 75 %; chưa đo với tấm kính hiện 100 %, chưa đo trên card thật và chưa ai xem bằng mắt. Tốc độ của cả hiệu ứng cũng chưa đo.

**Quyết định:** lưu ảnh mờ của kính ở độ chính xác cao hơn và nhận phần bộ nhớ tăng thêm. Cách dùng thư viện không đổi. Phần mã đưa vào bộ vẽ làm sau bản Beta, và chỉ được nhận khi đo đạt trên card thật (12.6); không đạt thì xem lại quyết định này.

### 12.1 Nội dung

- Target của ba pass mờ `Down`, `H`, `V` thuộc `Backdrop` là `Rgba16Float`, ở mọi σ và mọi bậc.
- Giữ sRGB 8 bit của đích: bản chép nền `B̂`, target của `Cap` (khúc xạ ở σ 0), target gốc và target nội dung. `Cap` chỉ chép; đọc rồi ghi lại 8 bit không đổi mã nào (đo trên llvmpipe).
- `Blur` và `DropShadow` của nội dung giữ 8 bit cho tới khi có bằng chứng riêng.
- **Không đổi** trần khoảng 24 mã (G-K2) và trần Q4 (3 mã khi `d = 1`). Không thêm pass, không đổi shader, không đổi API.
- ADR 0015 QĐ-10 sửa theo.

### 12.2 Vì sao: hai điều kiện của Q10

- **(1) Lệch quá mốc bằng chứng của Q10.** Mốc lấy theo con số của Q4 (3 mã khi `d = 1`, 8 mã khi `d > 1`), đo ở ảnh cuối trên GPU so với lý tưởng `f64` — khác với cổng Q4 của thuật toán `f64` trên CPU (mục 6, "Blur (Q4)"): lệch ảnh GPU so với lý tưởng vẫn chỉ đo, không phải cổng tự động. Cảnh (e) (gốc lớp có nội dung lệch), `d = 1`, lọc "không đổi": target 8 bit lệch lý tưởng `f64` 5 mã trên cả llvmpipe và WARP, vượt mốc 3 mã. Q10 nêu ví dụ gradient tối, nhưng cảnh đó (b) chỉ lệch 2 mã; quyết định này nhận cảnh (e) làm bằng chứng.
- **(2) Nguyên nhân là lượng tử 8 bit.** Cùng cảnh, chỉ đổi định dạng target mờ: còn 2 mã trên llvmpipe, 1 mã trên WARP. WARP giải mã sRGB gần đúng tuyệt đối (`δ` 0,001 mã) mà vẫn lệch 5 mã ở 8 bit, nên lỗi không do giải mã.
- **Cảnh (c) chỉ là số phụ.** Ở cảnh (c) (bảng sát mép đích), target 8 bit lệch lý tưởng tới 10 mã trên llvmpipe, phần lớn do bộ vẽ này giải mã sRGB lệch (không đại diện cho GPU khác), và 6 mã trên WARP. Với `Rgba16Float` còn 3 mã trên llvmpipe (lớn nhất trong sáu cảnh), 1 mã trên WARP.
- **Cổng khoảng.** Ở cảnh (c) (bảng sát mép đích), bề rộng khoảng của mô hình trên llvmpipe từ 53 mã về đúng trần 24 ở opacity 0,75; ở opacity 1 là 28 (llvmpipe) và 29 (WARP, giả định ghi ±1 ulp lúc quyết định; 17 với trần theo số đo, 12.4), vượt trần. Năm cảnh còn lại rộng nhất 6 mã (opacity 1: 15). Đây là bề rộng khoảng kiểm cộng dồn qua mọi pass, không phải độ lệch ảnh; vì vậy cổng ở opacity 1 kiểm từng pass (12.6).

### 12.3 Giá phải trả

**Bộ nhớ** (số tính, byte target của `Backdrop` trong khung):

| Cảnh | 8 bit (B) | `Rgba16Float` (B) | Tăng |
|---|---|---|---|
| Bốn bảng 1080p, σ 24 px | 10.094.080 | 11.893.760 | 17,8 % |
| Bốn bảng 1080p, σ 4 px (`d = 1`) | 27.955.200 | 47.616.000 | 70,3 % |
| Một bảng 64 × 64 px, σ 8 px | 221.184 | 425.984 | 92,6 % |

Tỉ lệ luôn dưới 100 % vì `B̂` không đổi. Dưới cùng ngân sách, thang hạ bậc sẽ hạ sớm hơn.

**Thời gian GPU** của riêng chuỗi `Down`/`H`/`V`, bốn bảng, mỗi ô là trung vị [khoảng tin cậy 95 %]:

| Khung | σ px | Pass | 8 bit (ms) | `Rgba16Float` (ms) | Tỉ số f16 / 8 bit |
|---|---|---|---|---|---|
| 1920 × 1080 | 4 | 8 | 0,495 [0,490; 0,495] | 0,458 [0,455; 0,458] | 0,927 [0,926; 0,927] |
| 1920 × 1080 | 24 | 12 | 0,197 [0,197; 0,198] | 0,198 [0,197; 0,198] | 1,000 [0,998; 1,002] |
| 2560 × 1440 | 4 | 8 | 0,830 [0,830; 0,830] | 0,757 [0,756; 0,757] | 0,912 [0,911; 0,912] |
| 2560 × 1440 | 24 | 12 | 0,292 [0,292; 0,293] | 0,304 [0,304; 0,305] | 1,042 [1,040; 1,043] |

- Điều kiện: NVIDIA GeForce RTX 5060, Vulkan, driver 621.47, Windows, bản release, 2026-12-25. Một lần chạy; mỗi hàng 48 vòng ABBA/BAAB sau 4 vòng bỏ, tức 96 mẫu mỗi định dạng. Đối chứng A/A đều bao 1.
- Tỉ số là trung vị của tỉ số từng vòng, nên có thể lệch nhẹ so với chia hai trung vị. Chưa tìm nguyên nhân f16 nhanh hơn ở σ 4.

### 12.4 Chưa chứng minh

- **Thời gian cả hiệu ứng.** Phép đo chưa gồm chép nền `B̂`, đoạn cắt pass và pass ghép. Nó không thay N-K1 (≤ 1,5 ms ở 1080p, ≤ 2,5 ms ở 1440p).
- **Card và backend khác.** Thời gian mới có một card và Vulkan; chưa có DX12, Metal, GPU tích hợp hay di động. Băng thông target mờ gấp đôi nên máy yếu băng thông có thể chậm hơn.
- **Opacity 1.** Mọi độ lệch ảnh ở 12.2 đo ở opacity 0,75. Đo thêm 2026-12-26, llvmpipe, opacity 1, `Rgba16Float`: lệch thuật toán `f64` nhiều nhất 3 mã (cảnh (e), `d = 1`), lệch lý tưởng nhiều nhất 4 mã (cảnh (c), `d > 1`; 3 mã khi `d = 1`), trong Q4. Kiểm từng pass (12.6) đã chạy trên llvmpipe với texture dựng sẵn: khoảng rộng nhất 2 mã, không pixel nào ngoài. WARP và GPU thật: chưa có số.
- **Không dư ở cảnh (c):** khoảng cộng dồn là 24 trên trần 24 ở opacity 0,75, vượt trần ở opacity 1 (12.2). Các số còn lại của gạch này và gạch WARP dưới đây tính ở opacity 0,75. Adapter vừa giải mã sRGB lệch như llvmpipe vừa ghi f16 lệch ±1 ulp hai phía sẽ ra 27, vượt trần.
- **Cập nhật số đo 2026-12-27** (không đổi quyết định): phép khoảng của lọc màu hết nới thừa ở alpha, nên bề rộng khoảng cộng dồn của cảnh (c) trên llvmpipe giảm: 24 còn 18 (opacity 0,75), 28 còn 23 (opacity 1). Mọi cảnh trong trần 24; cổng ở 12.6 không đổi.
- **Đọc gốc trong shader (2026-12-28).** Pass đầu của chuỗi mờ đọc thẳng target của gốc và kẹp theo QĐ-5 ngay trong `effect.wgsl`; luật kế hoạch khung nhận target `Rgba16Float` của pass hiệu ứng. Hai phần này chưa nối vào bộ vẽ: tấm kính vẫn dùng nền đặc cho tới khi đạt 12.6.
- **WARP.** Mô hình của WARP giả định sai số ghi f16 ±1 ulp và cũng ra đúng 24; ±1,03 ulp đã ra 25. CI Windows đo được cắt về 0 (−0,997 tới −0,001 ulp), nằm trong giả định; với cắt về 0 mô hình ra 14. Đó là một bản WARP. Từ 2026-12-26 trần trong mã theo số đo (−1,02/+0,02 ulp); bản WARP ghi khác thì phép đo sai số ghi đỏ.
- **Mắt người.** Độ lệch là số đo trên adapter phần mềm; chưa có kiểm tay (MC-GLASS).

### 12.5 Phương án đã bỏ

| Phương án | Vì sao bỏ |
|---|---|
| Giữ 8 bit như nay | Cảnh (e) lệch 5 mã, cảnh (c) rộng 53 mã |
| `Rgba16Float` chỉ một hoặc hai pass | Cảnh (c) vẫn rộng 35–48 mã trên llvmpipe, 27–35 trên WARP |
| 8 bit, thêm nhiễu trước lượng tử | Cảnh (c) rộng 49 mã; mô phỏng lệch cảnh (e) tăng lên 7,7 mã |
| 8 bit, chỉ đọc nền chính xác | Cảnh (c) rộng 44 mã |
| 8 bit, shader tự giải mã và mã hoá | Khoảng chỉ rộng 7 mã nhưng ảnh vẫn lệch 4–5 mã: sửa cổng, không sửa ảnh. Là phương án dự phòng nếu 12.6 không đạt |
| Nới trần 24 hoặc Q4 | Che lỗi có thật |

### 12.6 Điều kiện trước khi merge mã của backdrop

- **Thời điểm:** mã nối vào bộ vẽ chỉ merge sau tag Beta.
- **Độ lệch trên card thật:** đo cả hai định dạng target mờ (8 bit và `Rgba16Float`) trên RTX 5060. `Rgba16Float` phải nằm trong Q4 (3 mã khi `d = 1`, 8 mã khi `d > 1`) ở opacity 0,75 và 1.
- **Cổng khoảng, trần 24 mã:** ở opacity 1, kiểm khoảng của từng pass (`Down`, `H`, `V`, ghép) cho cả sáu cảnh, mỗi khoảng tính từ đầu vào đọc lại từ GPU. Khoảng cộng dồn cả chuỗi chỉ là cổng ở opacity 0,75. Khoảng cần cặp sai số đọc và ghi của chính card đó, nên phải đo cặp này trước.
- **Thời gian cả hiệu ứng:** đo N-K1 trên RTX 5060, gồm chép nền, đoạn cắt pass và pass ghép: ≤ 1,5 ms ở 1080p, ≤ 2,5 ms ở 1440p.
- **Không đạt một trong các điều kiện đo trên:** không merge, mở lại ADR này. Không nới trần, không nới ngân sách.
- **Cách đo:** hai test `#[ignore]` và lệnh chạy ở [`docs/research/glass-error-measure.md`](../research/glass-error-measure.md). Chưa có số từ card thật.

---

## Chưa kiểm

- Mọi số ms/MiB ở mục 6 và mọi `MAX_*`, `SIGMA_IDENTITY_PX`, `MAX_FRAME_PAINT_STOPS`, giá trị preset `glass`: đề xuất, chưa đo, chưa xem bằng mắt.
- Chi phí và chất lượng của nhân Gaussian rộng (σ tới 32 px) ở `d = 8` cho σ > 64 px (QĐ-8, M-24): chưa đo, chưa so golden (ĐO-SIGMA).
- `size_of::<Primitive>()` và RAM display list trước và sau khi `RectPrimitive` mang `Option<Paint>` và hai `Option<BoxShadow>`: chưa đo (ĐO-RAM).
- pavo-ui ngoài `tests/engine_contract.rs:177-185` có dựa vào `RectPrimitive: Copy` hay không: chưa biên dịch thử.
- Bán kính bóng khi `spread ≠ 0` khác công thức CSS ở `r < |spread|`: chưa so với trình duyệt.
- Lớp vẽ thẳng (QĐ-3) cho ảnh bằng lớp qua target trong dung sai 8 bit: suy từ đại số blend premultiplied, chưa chạy.
- Ngữ nghĩa gốc backdrop của CSS Filter Effects 2 được mô tả theo hiểu biết của người viết, chưa đối chiếu từng chữ với đặc tả.
- Giới hạn storage buffer trong fragment trên WebGPU so với `Limits::default()` của wgpu 31: chưa kiểm (ĐO-WEBGPU, trước khi có gradient).
- Preset `glass` trên nền sáng và tối: chưa xem bằng mắt (MC-GLASS).
- `reach(σ)` thật của cài đặt blur (cắt nhân, hạ mẫu, lọc khi phóng lại) ở `d = 8` (QĐ-12): chưa có cài đặt; X14 (b) kiểm.
- Đường nối của trường `Δ` trên phân giác góc bo khi `bevel` lớn hơn bán kính góc (QĐ-7): chưa xem.
- Dạng dải khử răng cưa tham chiếu `M = clamp(d_px + 0,5, 0, 1)` (QĐ-3) có khớp golden và cảm nhận thị giác của mép hiện có (`RectPrimitive` bo góc) hay không: chưa so; lớp chốt (X21).
- Mô hình tán sắc tuyến tính `Δ_c = (1 + k_c · dispersion) · Δ₀` và `K_DISP` (QĐ-7): chưa xem bằng mắt (M-V4), chưa so với mô hình ba `ior`; vết lọc song tuyến của `N` có nằm trong `⌈Δmax × scale⌉ + reach(σ_b)` hay không: chưa có cài đặt, X17 (b) kiểm. Chi phí ba lần lấy mẫu khi `dispersion > 0`: chưa đo (mục 6).
- Hành vi thật của các đường lỗi GPU ở QĐ-9 bảng 2 (vị trí `present` so với xét lỗi, kết quả khung): đọc mã, chưa chạy; phần web dựa trên ADR 0018 QĐ-9, chưa có mã.
- Quy tắc độ sâu của QĐ-3 đọc từ mã E-D1 (không chạy). Việc `Layer` gia nhập `Primitive::nesting`, `limit_content` và `layer_depth` lưu trong `DisplayList` là thiết kế, chưa có mã; stack của một tầng vẽ lớp chưa đo (lớp đo lại).
- Mọi ví dụ ở mục 5 chưa biên dịch (chữ ký là đề xuất).
- Thứ tự trên làn L-DRAW theo quyết định Q1 (mục 9): phụ thuộc kỹ thuật kê ở đó đọc từ ADR 0015 và ADR này; phụ thuộc của MSAA/PATH với kế hoạch khung, và kế hoạch khung thực tế xong trước hay sau MSAA/PATH, chưa kiểm (không thuộc ADR này). Lịch cụ thể và mức lùi của M-V3, M-V4 chưa có.
- Công thức ghép QĐ-3 bước 4: ca số X19 (a) kiểm bằng tính tay và script `f64` lúc soạn, chưa có mã. Chưa đối chiếu từng chữ với cách CSS Filter Effects 2 ghép backdrop có `opacity` (ADR này tự định nghĩa, không dựa vào đặc tả). Ghi lại `B` qua `B̂` (đọc rồi ghi cùng định dạng sRGB 8 bit) có khớp tuyệt đối hay chỉ ≤ 1/255: chưa chạy, X19 (c) đặt dung sai 1/255. Chi phí pass chép và bộ nhớ `B̂` ở gốc `R`: số tính ở mục 6, chưa đo; ngân sách backdrop ở mục 6 của phác thảo chưa gồm phần này.
- Cơ chế hạ ngân sách sau OOM thật (8.2): `α = 0,75` và tác dụng của sàn `P_sạch` chưa đo; OOM thật có tạo được trên máy thử hay không (driver có thể đẩy sang RAM hệ thống) chưa kiểm (ĐO-OOM). Kết luận "không vi phạm chữ ADR 0015" là đọc văn bản QĐ-3, QĐ-4, QĐ-6, QĐ-14, QĐ-15 và ADR 0014 5.3, 9.5, chưa có mã; cơ chế đã quyết (8.2), còn việc mã thật đúng như vậy thì lớp/blur kiểm. Hệ số hạ chỉ có hiệu lực sau nghiệm thu thực tế (ĐO-OOM). Nguồn `Clock` của offscreen chưa có trong mã (gói việc chọn).
