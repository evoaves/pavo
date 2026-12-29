//! Cửa sổ thật có vật liệu nền (ADR 0025): cả ba lần thử mở được và present được khung có vùng trong suốt, kể cả sau khi mất GPU
//! hai lần. Không test nào thấy được chính vật liệu: Windows ghép nó sau engine. Hai test `look_at_*` để người nhìn
//! (`docs/CHECK-MATERIAL.md`).

use super::*;
use crate::display_list::{RectPrimitive, TextPrimitive};
use crate::gpu::OPAQUE_SURFACES;
use crate::platform::material;
use crate::text::TextStyle;

const MATERIAL: &str = "MATERIAL:";

/// Màu xoá để lộ vật liệu; không có vật liệu thì là nền xám nhạt.
const CLEAR: Color = Color::new(0.95, 0.95, 0.95, 0.0);

/// Mất GPU hai lần với cửa sổ xin Mica, khi `opaque` lần thử đầu bị ép hỏng.
fn lose_twice_with_a_material(opaque: u32, damage_rendering: bool) {
    OPAQUE_SURFACES.set(opaque);
    let mut config = config().with_material(WindowMaterial::Mica);
    config.damage_rendering = damage_rendering;
    if let Some(material) = lose_twice(config, Some(CLEAR)) {
        println!("{MATERIAL} {material:?}");
    }
}

/// Nửa con của các test ở dưới.
#[test]
#[ignore = "chỉ chạy trong tiến trình con có màn hình"]
fn child_first_attempt() {
    lose_twice_with_a_material(0, false);
}

#[test]
#[ignore = "chỉ chạy trong tiến trình con có màn hình"]
fn child_first_attempt_with_damage_rendering() {
    lose_twice_with_a_material(0, true);
}

#[test]
#[ignore = "chỉ chạy trong tiến trình con có màn hình"]
fn child_second_attempt() {
    lose_twice_with_a_material(1, false);
}

#[test]
#[ignore = "chỉ chạy trong tiến trình con có màn hình"]
fn child_third_attempt() {
    lose_twice_with_a_material(2, false);
}

/// Chạy `scenario` trên một luồng có ngăn xếp như luồng chính của Windows. Luồng của test lớn gấp đôi, nên không thấy được đường mở
/// cửa sổ dùng quá nhiều ngăn xếp.
#[cfg(windows)]
fn on_a_main_thread_stack(scenario: fn()) {
    const MAIN_THREAD_STACK: usize = 1 << 20;
    std::thread::Builder::new()
        .stack_size(MAIN_THREAD_STACK)
        .spawn(scenario)
        .expect("thread")
        .join()
        .expect("scenario");
}

#[cfg(windows)]
#[test]
#[ignore = "chỉ chạy trong tiến trình con có màn hình"]
fn child_material_on_a_main_thread_stack() {
    on_a_main_thread_stack(|| lose_twice_with_a_material(0, false));
}

#[cfg(windows)]
#[test]
#[ignore = "chỉ chạy trong tiến trình con có màn hình"]
fn child_third_attempt_on_a_main_thread_stack() {
    on_a_main_thread_stack(|| lose_twice_with_a_material(2, false));
}

#[cfg(windows)]
#[test]
#[ignore = "chỉ chạy trong tiến trình con có màn hình"]
fn child_no_material_on_a_main_thread_stack() {
    on_a_main_thread_stack(|| {
        lose_twice(config(), None);
    });
}

/// Chạy `child` với `backend`. Trả "có lộ được vật liệu không"; `None`: máy không chạy được kịch bản (đã in lý do).
fn shows(backend: &str, child: &str) -> Option<bool> {
    let seen = run_child_on(backend, &format!("material_tests::{child}"), MATERIAL)?;
    println!("MEASURED: cửa sổ thật xin Mica, {backend}, `{child}`: {seen}");
    Some(seen == "Some(Mica)")
}

/// Hệ điều hành này có vật liệu.
fn system_has_materials() -> bool {
    material::attachable(Some(WindowMaterial::Mica)).is_some()
}

/// DX12 đi qua visual nên luôn có alpha: vật liệu lộ được khi hệ điều hành có nó, và còn đó sau khi thay bộ vẽ.
#[test]
fn a_window_with_a_material_survives_a_lost_gpu() {
    for child in [
        "child_first_attempt",
        "child_first_attempt_with_damage_rendering",
    ] {
        if let Some(shown) = shows(BACKEND, child) {
            assert_eq!(shown, system_has_materials(), "{child}");
        }
    }
}

/// Bề mặt đục trên cửa sổ vẫn mang thuộc tính vật liệu: khung vẫn được present, và ứng dụng biết là không có vật liệu.
#[test]
fn a_material_that_cannot_show_leaves_a_working_window() {
    if let Some(shown) = shows(BACKEND, "child_third_attempt") {
        assert!(!shown);
    }
}

/// Mở cửa sổ và mở lại bộ vẽ sau khi mất GPU đều vừa ngăn xếp của luồng chính Windows, kể cả bản debug.
#[cfg(windows)]
#[test]
fn opening_a_window_fits_the_main_thread_stack() {
    for child in [
        "child_no_material_on_a_main_thread_stack",
        "child_material_on_a_main_thread_stack",
        "child_third_attempt_on_a_main_thread_stack",
    ] {
        run_child(&format!("material_tests::{child}"), "RESTORED TWICE on");
    }
}

/// Máy có card Vulkan. Windows có thể không có (CI chỉ có WARP, là D3D12).
#[cfg(windows)]
fn has_vulkan() -> bool {
    let _gpu = test_gpu();
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::VULKAN;
    let instance = wgpu::Instance::new(descriptor);
    !pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN)).is_empty()
}

/// Vulkan: cả ba lần thử, theo driver của máy. Lần hai là Vulkan qua visual.
#[cfg(windows)]
#[test]
fn a_window_with_a_material_works_on_vulkan() {
    if !has_vulkan() {
        println!("SKIPPED-CAPABILITY: máy không có card Vulkan, chưa kiểm vật liệu trên Vulkan");
        return;
    }
    for (child, opaque) in [
        ("child_first_attempt", false),
        ("child_second_attempt", false),
        ("child_third_attempt", true),
    ] {
        match shows("vulkan", child) {
            Some(true) => assert!(!opaque && system_has_materials(), "{child}"),
            Some(false) if !opaque && system_has_materials() => {
                println!("SKIPPED-CAPABILITY: driver Vulkan không cho `{child}` lộ vật liệu");
            }
            _ => {}
        }
    }
}

/// Cửa sổ để người nhìn: tự đóng sau `LOOK`.
#[derive(Default)]
struct Look {
    started: bool,
}

const LOOK: Duration = Duration::from_secs(60);

impl App for Look {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::CloseRequested | PlatformEvent::Timer(_) => ctx.exit(),
            PlatformEvent::Resized { .. } if !self.started => {
                self.started = true;
                ctx.set_timer_after(LOOK).expect("timer");
            }
            PlatformEvent::GpuRestored => println!("GpuRestored: {:?}", ctx.window_material()),
            PlatformEvent::RedrawRequested => {
                let at = |x, y| Point::new(x, y);
                let mut list = DisplayList::new();
                let card = Rect::new(at(24.0, 24.0), Size::new(320.0, 72.0));
                list.push_rect(RectPrimitive::new(card, Color::rgb(0.1, 0.3, 0.7)).rounded(8.0));
                let words = format!("window_material: {:?}", ctx.window_material());
                let style = TextStyle::new(16.0);
                let text = TextPrimitive::new(at(40.0, 48.0), words, Color::WHITE, style);
                list.push_text(text);
                let half = Rect::new(at(24.0, 120.0), Size::new(320.0, 72.0));
                list.push_rect(RectPrimitive::new(half, Color::new(1.0, 1.0, 1.0, 0.5)));
                ctx.clear(CLEAR);
                ctx.draw(list);
            }
            _ => {}
        }
    }
}

fn look(opaque: u32) {
    OPAQUE_SURFACES.set(opaque);
    let event_loop = event_loop().expect("a window");
    let config = WindowConfig::new("window material", Size::new(480.0, 320.0))
        .with_material(WindowMaterial::Mica);
    let text = TextSystem::new().expect("text system");
    let runner = Runner::new(
        &event_loop,
        Window::default_attributes(),
        config,
        Look::default(),
        text,
    );
    let mut runner = runner.expect("runner");
    event_loop.run_app(&mut runner).expect("event loop");
    assert_eq!(runner.error, None);
}

/// Để người nhìn: lần thử hai (cần card Vulkan).
#[test]
#[ignore = "mở cửa sổ một phút cho người nhìn"]
fn look_at_the_second_attempt() {
    look(1);
}

/// Để người nhìn: lần thử ba, nền đặc trên cửa sổ mang thuộc tính vật liệu.
#[test]
#[ignore = "mở cửa sổ một phút cho người nhìn"]
fn look_at_the_third_attempt() {
    look(2);
}
