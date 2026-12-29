//! Bề mặt của cửa sổ có vật liệu nền (ADR 0025 QĐ-3, QĐ-4): định dạng và alpha mode của nó, và chuỗi ba lần thử mở bộ vẽ. Thuần CPU.

use std::io::Write;

use super::surface::{Card, CreateError};
use crate::error::Error;

/// Một lần thử mở bộ vẽ cho cửa sổ có vật liệu nền. Cửa sổ thường chỉ có [`Attempt::Opaque`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Attempt {
    /// Bề mặt trong suốt bằng đường Vulkan thường, hoặc DX12 qua visual nếu wgpu chọn DX12.
    SeeThrough,
    /// Như trên, và Vulkan cũng đi qua visual: driver Vulkan này không cho cửa sổ trong suốt.
    SeeThroughVisual,
    /// Bề mặt như cửa sổ thường.
    Opaque,
}

impl Attempt {
    pub(super) fn see_through(self) -> bool {
        self != Self::Opaque
    }
}

/// Định dạng của một bề mặt trong suốt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SeeThroughFormats {
    /// Để cấu hình bề mặt: 8 bit, không sRGB, vì pass cuối tự mã hoá.
    pub(super) surface: wgpu::TextureFormat,
    /// Của pipeline và đích trung gian: bản sRGB của `surface`.
    pub(super) draw: wgpu::TextureFormat,
    /// View để vẽ thẳng khung nền đặc lên bề mặt; `None`: card không cho view khác định dạng, khung nào cũng qua pass cuối.
    pub(super) view: Option<wgpu::TextureFormat>,
}

/// Định dạng để bề mặt có `formats` và `alpha_modes` (capabilities) lộ được vật liệu; `view_formats`: card cho bề mặt có view khác
/// định dạng. `Err` là lý do không được. Chỉ `PreMultiplied`: trên Windows, `PostMultiplied` được báo là có mà tạo swapchain hỏng,
/// `Inherit` và `Auto` ra nền đen.
pub(super) fn see_through_formats(
    formats: &[wgpu::TextureFormat],
    alpha_modes: &[wgpu::CompositeAlphaMode],
    view_formats: bool,
) -> Result<SeeThroughFormats, String> {
    use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm};
    if !alpha_modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
        return Err(format!(
            "the surface has no premultiplied alpha, only {alpha_modes:?}"
        ));
    }
    let surface = formats
        .iter()
        .copied()
        .find(|format| matches!(format, Bgra8Unorm | Rgba8Unorm))
        .ok_or_else(|| format!("the surface has no plain 8-bit format, only {formats:?}"))?;
    let draw = surface.add_srgb_suffix();
    Ok(SeeThroughFormats {
        surface,
        draw,
        view: view_formats.then_some(draw),
    })
}

/// Mở bộ vẽ bằng `open(lần thử, nhận card phần mềm)`, nhiều nhất ba lần; `open` hỏng phải đã thả hết những gì nó tạo, vì một cửa sổ
/// không nhận hai swapchain. Trả kèm lần thử thành công. `log` nhận lý do của từng lần hỏng.
///
/// Lần hai chỉ có ích khi lần một đã chọn một card Vulkan, và không được đổi card thật lấy card phần mềm. Card phần mềm bị từ
/// chối (đang chờ card thật trở lại) thì lần nào cũng vậy: trả lỗi ngay.
///
/// `accept_software` là `false` khi GPU vừa mất và người gọi còn thử lại sau. Khi đó lỗi của card hay device (driver chưa sẵn sàng)
/// cũng trả ngay: đi tiếp thì driver có thể vừa kịp trở lại ở lần ba, và cửa sổ mất vật liệu dù card có nó.
pub(super) async fn open_see_through<T>(
    accept_software: bool,
    mut open: impl AsyncFnMut(Attempt, bool) -> Result<T, CreateError>,
    mut log: impl FnMut(&str),
) -> Result<(T, Attempt), CreateError> {
    let first = match open(Attempt::SeeThrough, accept_software).await {
        Ok(renderer) => return Ok((renderer, Attempt::SeeThrough)),
        Err(error) => error,
    };
    let refused = first.card.as_ref().is_some_and(|c| c.software);
    let not_ready = !matches!(first.error, Error::Surface(_) | Error::Unsupported(_));
    if !accept_software && (refused || not_ready) {
        return Err(first);
    }
    log(&failure("first", &first));
    if let Some(card) = first.card.filter(is_vulkan) {
        match open(Attempt::SeeThroughVisual, accept_software && card.software).await {
            Ok(renderer) => return Ok((renderer, Attempt::SeeThroughVisual)),
            // `NoAdapter` thì không: có thể driver không có đường visual.
            Err(error) if !accept_software && matches!(error.error, Error::Device(_)) => {
                return Err(error);
            }
            Err(error) => log(&failure("second", &error)),
        }
    }
    let renderer = open(Attempt::Opaque, accept_software).await?;
    Ok((renderer, Attempt::Opaque))
}

fn is_vulkan(card: &Card) -> bool {
    card.backend == wgpu::Backend::Vulkan.to_string()
}

fn failure(which: &str, CreateError { error, card }: &CreateError) -> String {
    let card = card.as_ref().map_or("no card".into(), Card::to_string);
    format!("window material: the {which} attempt failed on {card} ({error})")
}

/// Một dòng nhật ký về vật liệu nền. Không `eprintln!`: nó panic khi stderr đã đóng.
pub(crate) fn log_material(message: &str) {
    let _ = writeln!(std::io::stderr(), "pavo-engine: {message}");
}

#[cfg(test)]
thread_local! {
    /// Móc test: số lần thử đầu coi như bề mặt không cho trong suốt.
    pub(crate) static OPAQUE_SURFACES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Móc test: lần thử này bị ép là không cho trong suốt.
#[cfg(test)]
pub(super) fn forced_opaque(attempt: Attempt) -> bool {
    let forced = OPAQUE_SURFACES.get();
    match attempt {
        Attempt::SeeThrough => forced >= 1,
        Attempt::SeeThroughVisual => forced >= 2,
        Attempt::Opaque => false,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;
    use wgpu::CompositeAlphaMode::{Auto, Inherit, Opaque, PostMultiplied, PreMultiplied};
    use wgpu::TextureFormat::{
        Bgra8Unorm, Bgra8UnormSrgb, Rgb10a2Unorm, Rgba8Unorm, Rgba8UnormSrgb, Rgba16Float,
    };

    /// Mọi tập con của các alpha mode: chỉ tập có `PreMultiplied` dùng được.
    #[test]
    fn only_premultiplied_surfaces_show_a_material() {
        let all = [Auto, Inherit, Opaque, PostMultiplied, PreMultiplied];
        for mask in 0..32_u32 {
            let modes: Vec<_> = (0..5)
                .filter(|bit| mask & (1 << bit) != 0)
                .map(|bit| all[bit])
                .collect();
            let formats = see_through_formats(&[Bgra8UnormSrgb, Bgra8Unorm], &modes, true);
            assert_eq!(formats.is_ok(), mask & 16 != 0, "{modes:?}: {formats:?}");
        }
    }

    #[test]
    fn the_surface_is_plain_8_bit_and_drawn_as_srgb() {
        let pick = |formats: &[_], views| see_through_formats(formats, &[PreMultiplied], views);
        for (formats, surface, draw) in [
            (
                &[Bgra8UnormSrgb, Bgra8Unorm][..],
                Bgra8Unorm,
                Bgra8UnormSrgb,
            ),
            (
                &[Rgba16Float, Rgba8Unorm, Bgra8Unorm],
                Rgba8Unorm,
                Rgba8UnormSrgb,
            ),
        ] {
            for views in [false, true] {
                let view = views.then_some(draw);
                let want = SeeThroughFormats {
                    surface,
                    draw,
                    view,
                };
                assert_eq!(pick(formats, views), Ok(want));
            }
        }
        for formats in [&[][..], &[Bgra8UnormSrgb, Rgba16Float, Rgb10a2Unorm]] {
            assert!(pick(formats, true).is_err(), "{formats:?}");
        }
    }

    fn card(backend: wgpu::Backend, software: bool) -> Card {
        let device = if software {
            wgpu::DeviceType::Cpu
        } else {
            wgpu::DeviceType::DiscreteGpu
        };
        Card::of(&wgpu::AdapterInfo::new(device, backend))
    }

    fn fails(card: Option<Card>) -> CreateError {
        let error = Error::Surface("no".into());
        CreateError { error, card }
    }

    /// Bộ vẽ giả: báo khi bị thả.
    struct Fake<'a>(&'a Cell<u32>);

    impl Drop for Fake<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }

    /// Chạy chuỗi thử với kết quả `answers` của từng lần (`Some(lỗi)`: hỏng). Trả lần thắng hoặc lỗi, và các lần đã gọi. Mỗi lần tạo
    /// một bộ vẽ, kể cả lần hỏng; cái cũ phải đã bị thả.
    fn run(
        accept_software: bool,
        answers: &[Option<CreateError>],
    ) -> (Result<Attempt, CreateError>, Vec<(Attempt, bool)>) {
        let alive = Cell::new(0);
        let calls = RefCell::new(Vec::new());
        let opened = pollster::block_on(open_see_through(
            accept_software,
            async |attempt, software| {
                assert_eq!(alive.get(), 0, "hai bộ vẽ trên một cửa sổ");
                alive.set(1);
                let renderer = Fake(&alive);
                let answer = answers[calls.borrow().len()].clone();
                calls.borrow_mut().push((attempt, software));
                answer.map_or(Ok(renderer), Err)
            },
            |_| {},
        ));
        let result = opened.map(|(_, attempt)| attempt);
        (result, calls.into_inner())
    }

    use Attempt::{Opaque as Third, SeeThrough as First, SeeThroughVisual as Second};

    #[test]
    fn the_first_attempt_that_works_is_kept() {
        let vulkan = Some(fails(Some(card(wgpu::Backend::Vulkan, false))));
        assert_eq!(run(true, &[None]), (Ok(First), vec![(First, true)]));
        // Card thật ở lần một: lần hai không được nhận card phần mềm.
        let calls = vec![(First, true), (Second, false)];
        assert_eq!(run(true, &[vulkan.clone(), None]), (Ok(Second), calls));
        let calls = vec![(First, true), (Second, false), (Third, true)];
        let both = [vulkan.clone(), vulkan, None];
        assert_eq!(run(true, &both), (Ok(Third), calls));
    }

    /// Vulkan qua visual chỉ khác lần một khi wgpu chọn Vulkan.
    #[test]
    fn the_second_attempt_needs_a_vulkan_card() {
        let dx12 = Some(card(wgpu::Backend::Dx12, false));
        let gl = Some(card(wgpu::Backend::Gl, false));
        for card in [None, dx12, gl] {
            let calls = vec![(First, true), (Third, true)];
            let answers = [Some(fails(card.clone())), None];
            assert_eq!(run(true, &answers), (Ok(Third), calls), "{card:?}");
        }
    }

    #[test]
    fn software_cards_are_kept_or_refused_as_a_whole() {
        let software = fails(Some(card(wgpu::Backend::Vulkan, true)));
        let calls = vec![(First, true), (Second, true)];
        let answers = [Some(software.clone()), None];
        assert_eq!(run(true, &answers), (Ok(Second), calls));
        // Đang chờ card thật trở lại: không thử tiếp.
        let refused = run(false, &[Some(software.clone())]);
        assert_eq!(refused, (Err(software), vec![(First, false)]));
    }

    /// GPU vừa mất, driver chưa sẵn sàng: lỗi của nó để lịch phục hồi thử lại, không đổi lấy nền đặc. Lỗi của chính bề mặt thì
    /// thử lại cũng vậy, nên đi tiếp.
    #[test]
    fn a_driver_that_is_not_ready_does_not_cost_the_material() {
        let vulkan = Some(card(wgpu::Backend::Vulkan, false));
        let device = CreateError {
            error: Error::Device("not ready".into()),
            card: vulkan.clone(),
        };
        let no_card = CreateError::from(Error::NoAdapter("not ready".into()));
        let surface = fails(vulkan);
        for early in [&device, &no_card] {
            let refused = run(false, &[Some(early.clone())]);
            assert_eq!(refused, (Err(early.clone()), vec![(First, false)]));
        }
        let calls = vec![(First, false), (Second, false)];
        let answers = [Some(surface.clone()), Some(device.clone())];
        assert_eq!(run(false, &answers), (Err(device.clone()), calls));
        // Lần hai không tìm được card là driver không có đường visual.
        let calls = vec![(First, false), (Second, false), (Third, false)];
        let answers = [Some(surface), Some(no_card), None];
        assert_eq!(run(false, &answers), (Ok(Third), calls));
        // Lúc mở và ở lần phục hồi cuối: cửa sổ nền đặc hơn là không có cửa sổ.
        let answers = [Some(device.clone()), Some(device), None];
        assert_eq!(run(true, &answers).0, Ok(Third));
    }

    #[test]
    fn the_error_of_the_last_attempt_is_reported() {
        let last = fails(Some(card(wgpu::Backend::Dx12, false)));
        let answers = [Some(fails(None)), Some(last.clone())];
        assert_eq!(run(true, &answers).0, Err(last));
    }
}
