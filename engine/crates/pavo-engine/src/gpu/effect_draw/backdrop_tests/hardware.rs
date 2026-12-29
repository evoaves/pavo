//! Phép đo của tấm kính trên card thật, theo ADR 0019 mục 12.6: cặp sai số đọc và ghi của chính card, độ lệch ảnh với hai định
//! dạng target mờ, khoảng của từng pass, và thời gian cả hiệu ứng (N-K1). Mọi test đo là `#[ignore]`: không thuộc cổng CI.
//!
//! Cách chạy và cách đọc kết quả: `docs/research/glass-error-measure.md`. Trên renderer phần mềm phép đo chỉ thử rằng nó chạy
//! được: thời gian chỉ in, không phán, và dòng cuối ghi rõ không phải kết quả của 12.6.

use super::*;
use crate::gpu::backend::wgpu_instance;
use crate::gpu::srgb_probe_tests::measure_errors;
use crate::graphics::backdrop_ref::{HalfErrors, SrgbErrors};
use crate::profile::Percentiles;

/// Trần Q4 của độ lệch so với ảnh lý tưởng (mã): `d = 1`, `d > 1`.
const Q4: [u8; 2] = [3, 8];
/// Khung và trần thời gian cả hiệu ứng (ns) ở đó.
const BUDGETS: [((u32, u32), u64); 2] = [((1920, 1080), 1_500_000), ((2560, 1440), 2_500_000)];
/// Khung bỏ lúc đầu và khung lấy mẫu (ADR 0019 mục 6).
const WARM_UP: usize = 5;
const FRAMES: usize = 200;
/// σ của bốn bảng (px).
const PANEL_SIGMA: f64 = 24.0;
const PANEL_RADIUS: f64 = 16.0;

/// Card đang đo.
struct Card {
    kit: Kit,
    /// Renderer phần mềm: chỉ thử phép đo.
    software: bool,
}

impl Card {
    /// Adapter mạnh nhất của backend trong `WGPU_BACKEND`. Không có adapter thì panic: phép đo không được "xanh" khi chưa đo.
    fn open() -> Self {
        let instance = wgpu_instance().unwrap_or_else(|e| panic!("{e}"));
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .unwrap_or_else(|e| panic!("không có adapter để đo: {e}"));
        let info = adapter.get_info();
        println!(
            "MEASURED adapter \"{}\" {:?} {:?}, driver \"{} {}\"",
            info.name, info.backend, info.device_type, info.driver, info.driver_info
        );
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
            ..Default::default()
        }))
        .expect("device");
        Self {
            kit: Kit::on(device, queue),
            software: info.device_type == wgpu::DeviceType::Cpu,
        }
    }
}

/// Các điều kiện đã xét. Phép đo chạy hết rồi mới phán, để một điều kiện trượt không giấu các số còn lại.
#[derive(Default)]
struct Verdict {
    failed: Vec<String>,
}

impl Verdict {
    fn check(&mut self, passed: bool, what: String) {
        println!("{}: {what}", if passed { "ĐẠT" } else { "KHÔNG ĐẠT" });
        if !passed {
            self.failed.push(what);
        }
    }

    fn finish(self, software: bool) {
        if software {
            println!("KẾT QUẢ: renderer phần mềm, chỉ thử phép đo; KHÔNG phải kết quả của 12.6");
        }
        assert!(
            self.failed.is_empty(),
            "{} điều kiện không đạt:\n{}",
            self.failed.len(),
            self.failed.join("\n")
        );
        if !software {
            println!("KẾT QUẢ: mọi điều kiện của phép đo này đạt");
        }
    }
}

/// Sai số ghi `Rgba16Float` `(xuống, lên)`, đơn vị `2^-10` của giá trị, qua chính `effect.wgsl`: `fs_down` bậc 1 chép từng
/// texel. Quét như `half_store_errors_of_the_software_adapter`: 14 quãng nhị phân từ `2^-14` tới 1, bốn điểm lệch nhau mỗi bước `f16`.
fn measure_half_store(kit: &Kit) -> (f64, f64) {
    let size = (1024, 14);
    let value = |x: u32, y: u32, c: usize| {
        let step = f64::from(x) + [0.002, 0.49, 0.51, 0.998][c];
        ((1.0 + step / 1024.0) * 2_f64.powi(-(y as i32) - 1)) as f32
    };
    let bytes: Vec<u8> = (0..size.1)
        .flat_map(|y| (0..size.0).flat_map(move |x| [0, 1, 2, 3].map(|c| value(x, y, c))))
        .flat_map(f32::to_le_bytes)
        .collect();
    let source = kit.target(size, wgpu::TextureFormat::Rgba32Float);
    kit.queue.write_texture(
        source.as_image_copy(),
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(16 * size.0),
            rows_per_image: None,
        },
        source.size(),
    );
    let copy = EffectPass {
        kind: EffectPassKind::Down,
        effect: StepPx::Blur { sigma: 4.0 },
        divisor: 1,
        uniform_slot: 0,
        root: None,
    };
    let pipelines = EffectPipelines::new(&kit.device, WIDE);
    let stored = kit.read(&kit.pass((&pipelines, WIDE), &source, size, &copy));
    let (mut down, mut up) = (0.0_f64, 0.0_f64);
    for (c, plane) in stored.iter().enumerate() {
        assert_eq!(plane.v.len(), (size.0 * size.1) as usize);
        for (i, got) in (0..).zip(&plane.v) {
            let error = (got / f64::from(value(i % size.0, i / size.0, c)) - 1.0) * 1024.0;
            (down, up) = (down.max(-error), up.max(error));
        }
    }
    (down, up)
}

/// Cặp sai số đọc và ghi của card đang đo, cộng độ phân giải của phép quét. Mỗi khoảng của phép đo dùng cặp này, không mượn số của
/// card khác.
fn measure_pair(card: &Card) -> (SrgbErrors, HalfErrors) {
    let kit = &card.kit;
    let gpu = (&kit.device, &kit.queue);
    // Chuỗi chỉ dùng `NARROW`; `Bgra8UnormSrgb` in thêm để biết đích cửa sổ có khác không.
    measure_errors(gpu, wgpu::TextureFormat::Bgra8UnormSrgb);
    let [decode, decode_alpha, store, store_alpha] = measure_errors(gpu, NARROW);
    // Mô hình coi alpha đọc ra là chính xác (tới `f32`).
    assert!(decode_alpha < 1e-4, "alpha đọc lệch {decode_alpha} mã");
    let (down, up) = measure_half_store(kit);
    println!(
        "MEASURED cặp sai số: đọc δ {decode:.5} mã; ghi 8 bit ε_q màu {store:.5}, alpha {store_alpha:.5} mã; ghi f16 xuống \
         {down:.5}, lên {up:.5} × 2^-10"
    );
    if card.software {
        // Adapter phần mềm có trần đã biết: cặp vừa đo phải khớp, nếu không thì chính phép đo sai.
        let info = kit.device.adapter_info();
        let known = adapter_errors(&info);
        assert!(known.backdrop.cover(decode, store.max(store_alpha)));
        assert!(half_errors(&info).cover(down, up));
    }
    let srgb = SrgbErrors {
        delta: decode + 1e-3,
        // Một bước quét của phép đo ghi.
        eps: store.max(store_alpha) + 1.0 / 1024.0,
    };
    // Cùng phần cộng cho tổng `f32` của shader như các bộ số trong `HalfErrors`.
    let half = HalfErrors {
        down: down + 0.02,
        up: up + 0.02,
    };
    println!("MEASURED cặp dùng cho khoảng: {srgb:?}, {half:?}");
    assert!(srgb.eps <= 0.5, "mô hình khoảng chỉ có nghĩa khi ε_q ≤ 0,5");
    (srgb, half)
}

/// Bước mà 12.6 đặt cổng: mọi pass mờ và lệnh ghép ở opacity 1.
fn gated(step: &Step) -> bool {
    match step {
        Step::Blur(_) => true,
        Step::Compose(o, _) => OPACITIES[*o] == 1.0,
    }
}

/// Sai số của card, rồi độ lệch và khoảng: ba điều kiện không phải thời gian của 12.6.
#[test]
#[ignore = "đo trên card thật: docs/research/glass-error-measure.md"]
fn glass_errors_on_this_card() {
    let _gpu = lock_gpu();
    let card = Card::open();
    let (srgb, half) = measure_pair(&card);
    let precision = srgb.wide(half);
    let mut verdict = Verdict::default();
    let scenes = scenes();
    let rows = chain_rows(&card.kit, precision, &scenes);
    assert_eq!(rows.len(), 6);
    for (scene, row) in scenes.iter().zip(rows) {
        for ((opacity, errors), range) in OPACITIES.iter().zip(row.errors).zip(row.range) {
            let [one, more] = errors[1][1].level;
            verdict.check(
                one <= Q4[0] && more <= Q4[1],
                format!(
                    "{}, opacity {opacity}, f16 so lý tưởng: d = 1 lệch {one} (trần {}), d > 1 lệch {more} (trần {})",
                    scene.name, Q4[0], Q4[1]
                ),
            );
            // Khoảng cộng dồn chỉ là cổng ở opacity 0,75; ở 1 nó chỉ được in.
            if *opacity < 1.0 {
                verdict.check(
                    range.width <= INTERVAL_LIMIT && range.missed == 0,
                    format!(
                        "{}, opacity {opacity}, khoảng cộng dồn: rộng {} mã (trần {INTERVAL_LIMIT}), {} kênh ngoài khoảng",
                        scene.name, range.width, range.missed
                    ),
                );
            }
        }
    }
    let failed = per_pass_failures(&card.kit, precision);
    assert_eq!(failed.len(), 6 * SIGMAS.len());
    for (scene, sigma, steps) in failed {
        let red: Vec<_> = steps.into_iter().filter(gated).collect();
        verdict.check(
            red.is_empty(),
            format!("{scene}, σ {sigma}, từng pass ở opacity 1: bước đỏ {red:?}"),
        );
    }
    verdict.finish(card.software);
}

/// Một bảng: target, nhóm bind và hộp của nó.
struct Panel {
    shape: IRect,
    copy: wgpu::Texture,
    /// `Down`, `H`, `V`: pipeline lấy theo pass, nhóm bind, đích.
    blur: Vec<(EffectPass, [wgpu::BindGroup; 2], wgpu::TextureView)>,
    compose: [wgpu::BindGroup; 2],
}

/// Khung có bốn bảng ở bốn góc phần tư, σ 24 px, bão hoà 1,8, phủ trắng 0,12, góc 16 px, opacity 1, không nội dung.
struct FourPanels<'a> {
    kit: &'a Kit,
    effects: EffectPipelines,
    /// Chép ảnh nền vào gốc: `fs_down` bậc 1 với đích 8 bit.
    fill: EffectPipelines,
    fill_pass: EffectPass,
    fill_groups: [wgpu::BindGroup; 2],
    background: Root,
    root: wgpu::Texture,
    output: wgpu::Texture,
    panels: Vec<Panel>,
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
}

fn panel_tone() -> Tone {
    Tone {
        saturation: 1.8,
        brightness: 1.0,
        tint: [0.12; 4],
    }
}

fn rounded(shape: &IRect) -> crate::graphics::layer_ref::RoundedBox {
    crate::graphics::layer_ref::RoundedBox {
        x0: shape.x0 as f64,
        y0: shape.y0 as f64,
        x1: shape.x1 as f64,
        y1: shape.y1 as f64,
        radius: PANEL_RADIUS,
    }
}

impl<'a> FourPanels<'a> {
    fn new(kit: &'a Kit, (width, height): (u32, u32)) -> Self {
        let frame = IRect::new(0, 0, i64::from(width), i64::from(height));
        // Lưới 20 × 10 ô nhiều màu, đục.
        let cells = Image::new((width, height), |x, y| {
            let cell = 20 * (y * 10 / height) + x * 20 / width;
            let [r, g, b, _] = cell.wrapping_mul(0x9E37_79B1).to_be_bytes();
            [r, g, b, 255]
        });
        let source = cells.upload(&kit.device, &kit.queue, NARROW);
        let background = Root {
            region: frame,
            target: frame,
            codes: cells.codes,
        };
        let fill = EffectPipelines::new(&kit.device, NARROW);
        let fill_pass = EffectPass {
            kind: EffectPassKind::Down,
            effect: StepPx::Blur { sigma: 4.0 },
            divisor: 1,
            uniform_slot: 0,
            root: None,
        };
        let effects = EffectPipelines::new(&kit.device, WIDE);
        let root = kit.target((width, height), NARROW);
        let (w, h) = (i64::from(width / 2), i64::from(height / 2));
        let panels = [(0, 0), (w, 0), (0, h), (w, h)]
            .map(|(x, y)| IRect::new(x, y, x + w, y + h))
            .map(|shape| Panel::new(kit, &effects, &root, &frame, shape))
            .into();
        let buffer = |usage| {
            kit.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glass time"),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        Self {
            kit,
            effects,
            fill_groups: kit.groups(&fill, &source, &fill_pass),
            fill,
            fill_pass,
            background,
            output: kit.target((width, height), NARROW),
            root,
            panels,
            queries: kit.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("glass time"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            readback: buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST),
        }
    }

    /// Byte target của bốn bảng, để so với số tính trong ADR 0019 mục 12.3.
    fn bytes(&self) -> u64 {
        let size = |t: &wgpu::Texture| {
            let texel = t.format().block_copy_size(None).expect("định dạng màu");
            u64::from(t.width()) * u64::from(t.height()) * u64::from(texel)
        };
        self.panels
            .iter()
            .map(|p| {
                // Ba pass, hai target: `Down` và `V` dùng chung một target.
                size(&p.copy) + size(p.blur[0].2.texture()) + size(p.blur[1].2.texture())
            })
            .sum()
    }

    /// Vẽ một khung, trả ns GPU từ cuối pass vẽ nền tới khi gốc đã chép lên đích: bốn lần chép `B̂`, mười hai pass mờ, bốn đoạn
    /// tiếp nối của pass gốc có lệnh ghép, và lần chép gốc sang đích.
    fn run(&self) -> u64 {
        let mut encoder = self
            .kit
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let (root, output) = (view(&self.root), view(&self.output));
        let stamp = |begin, end| wgpu::RenderPassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: begin,
            end_of_pass_write_index: end,
        };
        {
            let mut pass = begin(&mut encoder, &root, clear, Some(stamp(None, Some(0))));
            pass.set_pipeline(self.fill.of(&self.fill_pass));
            draw(&mut pass, &self.fill_groups);
        }
        for panel in &self.panels {
            let s = &panel.shape;
            let (width, height) = size_of(s);
            let mut from = self.root.as_image_copy();
            from.origin = wgpu::Origin3d {
                x: s.x0 as u32,
                y: s.y0 as u32,
                z: 0,
            };
            encoder.copy_texture_to_texture(from, panel.copy.as_image_copy(), panel.copy.size());
            for (step, groups, target) in &panel.blur {
                let mut pass = begin(&mut encoder, target, clear, None);
                pass.set_pipeline(self.effects.of(step));
                draw(&mut pass, groups);
            }
            let mut pass = begin(&mut encoder, &root, wgpu::LoadOp::Load, None);
            pass.set_scissor_rect(s.x0 as u32, s.y0 as u32, width, height);
            pass.set_pipeline(&self.kit.compose.run);
            draw(&mut pass, &panel.compose);
        }
        encoder.copy_texture_to_texture(
            self.root.as_image_copy(),
            self.output.as_image_copy(),
            self.root.size(),
        );
        // Pass rỗng trên đích: mốc cuối nằm sau lần chép.
        let last = Some(stamp(None, Some(1)));
        drop(begin(&mut encoder, &output, wgpu::LoadOp::Load, last));
        encoder.resolve_query_set(&self.queries, 0..2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.readback, 0, 16);
        self.kit.queue.submit([encoder.finish()]);
        self.readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        self.kit
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let ticks = {
            let bytes = self.readback.slice(..).get_mapped_range().expect("mapped");
            let [start, end] = [0, 1].map(|i| u64::from_le_bytes(bytes.as_chunks::<8>().0[i]));
            assert!(end > start, "timestamp lùi: {start} rồi {end}");
            end - start
        };
        self.readback.unmap();
        (ticks as f64 * f64::from(self.kit.queue.get_timestamp_period())) as u64
    }

    /// Ảnh vừa đo thời gian phải đúng: một ô 16 × 16 giữa mỗi bảng lệch thuật toán `f64` không quá trần Q4. Ô cách mép bảng hơn
    /// tầm mờ, nên bảng vẽ trước không ảnh hưởng.
    fn assert_drawn(&self) {
        let codes = self.read_output();
        let (d, tone) = (blur_ref::d_sigma(PANEL_SIGMA), panel_tone());
        for Panel { shape, .. } in &self.panels {
            let x = (shape.x0 + shape.x1) / 2;
            let y = (shape.y0 + shape.y1) / 2;
            let patch = IRect::new(x - 8, y - 8, x + 8, y + 8);
            let reach = blur_ref::reach(PANEL_SIGMA);
            assert!(shape.height().min(shape.width()) / 2 - 8 > reach);
            let n0 =
                backdrop_ref::blurred(&self.background, &patch, PANEL_SIGMA, d, Precision::Exact);
            let pane = Pane {
                shape: rounded(shape),
                opacity: 1.0,
                glass: tone.glass(),
                scale: 1.0,
                content: &|_| ([0.0; 4], [0.0; 4]),
            };
            let want =
                backdrop_ref::composite(&self.background, &pane, &patch, &n0, Precision::Exact);
            let got: Vec<Code> = (patch.y0..patch.y1)
                .flat_map(|y| (patch.x0..patch.x1).map(move |x| (x, y)))
                .map(|(x, y)| codes[(y * i64::from(self.output.width()) + x) as usize])
                .collect();
            let missed = outside(&got, &want, Q4[1]);
            assert_eq!(missed, 0, "bảng {shape:?}: ảnh của khung đo thời gian sai");
        }
    }

    /// Mã của đích, hàng trước.
    fn read_output(&self) -> Vec<Code> {
        let (width, height) = (self.output.width(), self.output.height());
        let row = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.kit.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass time output"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .kit
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            self.output.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            self.output.size(),
        );
        self.kit.queue.submit([encoder.finish()]);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        self.kit
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let bytes = buffer.slice(..).get_mapped_range().expect("mapped");
        bytes
            .chunks(row as usize)
            .flat_map(|line| line[..4 * width as usize].as_chunks::<4>().0)
            .copied()
            .collect()
    }
}

fn begin<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("glass time"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        timestamp_writes,
        ..Default::default()
    })
}

fn draw(pass: &mut wgpu::RenderPass<'_>, groups: &[wgpu::BindGroup; 2]) {
    pass.set_bind_group(0, &groups[0], &[0]);
    pass.set_bind_group(1, &groups[1], &[]);
    pass.draw(0..3, 0..1);
}

impl Panel {
    fn new(
        kit: &Kit,
        effects: &EffectPipelines,
        root: &wgpu::Texture,
        frame: &IRect,
        shape: IRect,
    ) -> Self {
        let area = backdrop_ref::capture(&shape, PANEL_SIGMA);
        let d = blur_ref::d_sigma(PANEL_SIGMA);
        assert!(d > 1, "chuỗi đo có đủ `Down`, `H`, `V`");
        let (w, h) = size_of(&area);
        let whole = PixelBox {
            x0: frame.x0,
            y0: frame.y0,
            x1: frame.x1,
            y1: frame.y1,
        };
        let rule = ReadRule {
            target: whole,
            region: whole,
        }
        .relative_to((area.x0, area.y0));
        let [first, second] = [(); 2].map(|()| kit.target((w / d, h / d), WIDE));
        let blur = [
            (EffectPassKind::Down, root, &first),
            (EffectPassKind::H, &first, &second),
            (EffectPassKind::V, &second, &first),
        ]
        .map(|(kind, source, target)| {
            let pass = EffectPass {
                kind,
                effect: StepPx::Blur {
                    sigma: PANEL_SIGMA as f32,
                },
                divisor: d,
                uniform_slot: 0,
                root: (kind == EffectPassKind::Down).then_some(rule),
            };
            (pass, kit.groups(effects, source, &pass), view(target))
        });
        let copy = kit.target(size_of(&shape), NARROW);
        let tone = panel_tone();
        let at = |b: &IRect| [b.x0 as i32, b.y0 as i32];
        let params = BackdropParams {
            filter: BackdropFilter::new(PANEL_SIGMA as f32)
                .with_saturation(tone.saturation as f32)
                .with_brightness(tone.brightness as f32)
                .with_tint(Color::new(1.0, 1.0, 1.0, tone.tint[3] as f32)),
            shape: [shape.x0, shape.y0, shape.width(), shape.height()].map(|v| v as f32),
            radius: PANEL_RADIUS as f32,
            copy_origin: at(&shape),
            blurred: Some((d, at(&area))),
            content: None,
            opacity: 1.0,
            tail: FilterTail::default(),
            anchor: at(&shape),
            scale: 1.0,
        };
        let uniform = kit.uniform(&params.encode());
        // Tấm trơn: shader không đọc ảnh nội dung, nhưng bố trí vẫn cần một texture.
        let views = [view(&copy), view(&first), view(&kit.target((1, 1), NARROW))];
        let images: Vec<_> = (0..)
            .zip(&views)
            .map(|(binding, view)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            })
            .collect();
        let numbers = [wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform.as_entire_binding(),
        }];
        let group = |i: usize, entries: &[wgpu::BindGroupEntry<'_>]| {
            kit.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &kit.compose.layouts[i],
                entries,
            })
        };
        Self {
            compose: [group(0, &numbers), group(1, &images)],
            shape,
            copy,
            blur: blur.into(),
        }
    }
}

/// Thời gian cả hiệu ứng (N-K1): bốn bảng 25 % màn hình ở 1080p và 1440p, p95 của 200 khung sau 5 khung khởi động.
#[test]
#[ignore = "đo trên card thật: docs/research/glass-error-measure.md"]
fn glass_time_on_this_card() {
    let _gpu = lock_gpu();
    let card = Card::open();
    if !card
        .kit
        .device
        .features()
        .contains(wgpu::Features::TIMESTAMP_QUERY)
    {
        assert!(
            card.software,
            "card không có TIMESTAMP_QUERY: không đo được"
        );
        println!("SKIPPED-CAPABILITY: adapter has no TIMESTAMP_QUERY");
        return;
    }
    let mut verdict = Verdict::default();
    for (size, budget) in BUDGETS {
        let scene = FourPanels::new(&card.kit, size);
        if size == (1920, 1080) {
            // Đúng cảnh của ADR: byte target bằng số tính ở mục 12.3.
            assert_eq!(scene.bytes(), 11_893_760);
        }
        // Renderer phần mềm vẽ chậm và số của nó không dùng: vài khung là đủ thử.
        let frames = if card.software { 3 } else { FRAMES };
        for _ in 0..WARM_UP {
            scene.run();
        }
        let times = Percentiles::of((0..frames).map(|_| scene.run()).collect()).expect("có mẫu");
        scene.assert_drawn();
        let ms = |ns: u64| ns as f64 / 1e6;
        let line = format!(
            "{} × {}, bốn bảng σ {PANEL_SIGMA} px: p50 {:.3} ms, p95 {:.3} ms, lớn nhất {:.3} ms, {} khung (trần p95 {:.1} ms)",
            size.0,
            size.1,
            ms(times.p50),
            ms(times.p95),
            ms(times.max),
            times.count,
            ms(budget)
        );
        if card.software {
            println!("THỬ (không phán): {line}");
        } else {
            verdict.check(times.p95 <= budget, line);
        }
    }
    verdict.finish(card.software);
}

/// Cổng ở opacity 1 không bỏ sót pass mờ nào, và không lấy lệnh ghép ở 0,75.
#[test]
fn the_gate_covers_every_blur_pass_and_the_opaque_compose() {
    let steps: Vec<_> = expected_steps(24.0).into_iter().filter(gated).collect();
    let mut want = [BlurPass::Down, BlurPass::H, BlurPass::V]
        .map(Step::Blur)
        .to_vec();
    want.extend([0, 1, 2, 3].map(|t| Step::Compose(1, t)));
    assert_eq!(steps, want);
}

/// Một điều kiện trượt làm phép đo đỏ, kể cả khi điều kiện sau đạt.
#[test]
#[should_panic(expected = "1 điều kiện không đạt:\nsai")]
fn a_failed_condition_fails_the_measurement() {
    let mut verdict = Verdict::default();
    verdict.check(false, "sai".into());
    verdict.check(true, "đúng".into());
    verdict.finish(false);
}
