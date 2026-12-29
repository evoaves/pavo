//! Vật liệu nền cửa sổ (ADR 0025): hệ điều hành có vẽ được không, thuộc tính cửa sổ, và màu nền khi không có vật liệu.
//!
//! Phải biết hệ điều hành có vẽ được không TRƯỚC khi tạo cửa sổ: trên Windows cũ, thuộc tính "không có redirection bitmap" vẫn có
//! tác dụng còn vật liệu thì không, nên cửa sổ sẽ thủng.

use winit::window::WindowAttributes;

use crate::geometry::Color;
use crate::gpu::log_material;
use crate::runtime::window::WindowMaterial;

/// Bản dựng Windows đầu tiên có `DWMWA_SYSTEMBACKDROP_TYPE` (Windows 11 22H2).
const FIRST_BUILD: u64 = 22_621;

/// Vật liệu để gắn vào cửa sổ khi ứng dụng xin `wanted`: `None` nếu hệ điều hành không vẽ được. Chỉ hỏi hệ điều hành khi có xin.
pub(super) fn attachable(wanted: Option<WindowMaterial>) -> Option<WindowMaterial> {
    let wanted = wanted?;
    if system_has_materials() {
        return Some(wanted);
    }
    // Trên web `stderr` không đi đâu cả.
    log_material(&format!(
        "window material: needs Windows 11 build {FIRST_BUILD} or later, the window is opaque"
    ));
    None
}

/// Gắn vật liệu vào cửa sổ sắp tạo. Không gỡ sau đó, kể cả khi bề mặt không trong suốt được: cửa sổ này không có redirection bitmap,
/// nên lúc không có bề mặt nào (GPU mất), thứ che phía sau nó chỉ là vật liệu.
pub(super) fn attach(
    attributes: WindowAttributes,
    material: Option<WindowMaterial>,
) -> WindowAttributes {
    #[cfg(windows)]
    if let Some(material) = material {
        use winit::platform::windows::{BackdropType, WindowAttributesExtWindows};
        let backdrop = match material {
            WindowMaterial::Mica => BackdropType::MainWindow,
            WindowMaterial::Acrylic => BackdropType::TransientWindow,
        };
        return attributes
            .with_no_redirection_bitmap(true)
            .with_system_backdrop(backdrop);
    }
    #[cfg(not(windows))]
    let _ = material;
    attributes
}

/// Màu xoá của khung khi ứng dụng gọi `clear` với `color`. Ứng dụng có xin vật liệu (`asked`) mà nó không lộ ra được (`shown` là
/// `false`) thì nền là chính màu đó, đặc. Ứng dụng không xin thì không đổi gì.
pub(super) fn clear_color(color: Option<Color>, asked: bool, shown: bool) -> Color {
    let color = color.unwrap_or(Color::BLACK);
    if asked && !shown {
        Color { a: 1.0, ..color }
    } else {
        color
    }
}

/// Hệ điều hành này vẽ được vật liệu. Không hỏi được thì coi là không.
fn system_has_materials() -> bool {
    device_family_version().is_some_and(|version| build(&version) >= Some(FIRST_BUILD))
}

/// Số bản dựng trong `DeviceFamilyVersion`: một số 64 bit viết hệ mười, gồm bốn phần 16 bit (chính, phụ, bản dựng, bản vá).
fn build(version: &str) -> Option<u64> {
    let version: u64 = version.parse().ok()?;
    Some((version >> 16) & 0xffff)
}

#[cfg(windows)]
fn device_family_version() -> Option<String> {
    use windows::System::Profile::AnalyticsInfo;
    let version = AnalyticsInfo::VersionInfo().ok()?.DeviceFamilyVersion();
    Some(version.ok()?.to_string())
}

#[cfg(not(windows))]
fn device_family_version() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clear_color_is_opaque_only_when_an_asked_material_is_missing() {
        let clear = Color::new(0.9, 0.8, 0.7, 0.25);
        let opaque = Color::new(0.9, 0.8, 0.7, 1.0);
        for (asked, shown, want) in [
            (true, false, opaque),
            (true, true, clear),
            (false, false, clear),
        ] {
            assert_eq!(clear_color(Some(clear), asked, shown), want);
            assert_eq!(clear_color(None, asked, shown), Color::BLACK);
        }
    }

    #[test]
    fn a_window_without_a_request_gets_no_material() {
        assert_eq!(attachable(None), None);
    }

    /// Thuộc tính có mặt với cả hai kiểu khung, và vắng khi không gắn. winit không cho đọc lại, chỉ có `Debug`.
    #[cfg(windows)]
    #[test]
    fn the_material_reaches_the_window_with_both_frames() {
        use crate::geometry::Size;
        use crate::platform::{WindowConfig, WindowFrame, window_options};
        use winit::window::Window;
        for frame in [WindowFrame::System, WindowFrame::Custom] {
            let config = WindowConfig::new("t", Size::new(80.0, 60.0)).with_frame(frame);
            let open = |material| {
                let attributes = window_options::apply(Window::default_attributes(), &config);
                format!("{:?}", attach(attributes.unwrap(), material))
            };
            let plain = open(None);
            assert!(plain.contains("no_redirection_bitmap: false"), "{plain}");
            assert!(plain.contains("backdrop_type: Auto"), "{plain}");
            for (material, backdrop) in [
                (WindowMaterial::Mica, "backdrop_type: MainWindow"),
                (WindowMaterial::Acrylic, "backdrop_type: TransientWindow"),
            ] {
                let opened = open(Some(material));
                assert!(opened.contains("no_redirection_bitmap: true"), "{opened}");
                assert!(opened.contains(backdrop), "{opened}");
            }
        }
    }

    /// `10.0.build.revision` như Windows đóng gói.
    fn packed(build: u64) -> String {
        ((10_u64 << 48) | (build << 16) | 4_317).to_string()
    }

    #[test]
    fn materials_start_at_windows_11_22h2() {
        for (number, has) in [
            (19_045, false),
            (22_000, false),
            (22_620, false),
            (22_621, true),
            (26_300, true),
        ] {
            assert_eq!(build(&packed(number)), Some(number));
            assert_eq!(build(&packed(number)) >= Some(FIRST_BUILD), has, "{number}");
        }
    }

    #[test]
    fn an_unreadable_version_has_no_build() {
        for version in ["", "10.0.22621.1", "-1", "99999999999999999999999"] {
            assert_eq!(build(version), None, "{version:?}");
        }
        assert!(
            build("") < Some(FIRST_BUILD),
            "không đọc được là không hỗ trợ"
        );
    }

    /// Đối chiếu với `ver`, vì Microsoft không mô tả định dạng của `DeviceFamilyVersion`. Tệp chạy test không có manifest.
    #[cfg(windows)]
    #[test]
    fn the_build_is_the_one_windows_prints() {
        let build = build(&device_family_version().expect("version")).expect("a number");
        let ver = std::process::Command::new("cmd")
            .args(["/c", "ver"])
            .output()
            .expect("cmd /c ver");
        let ver = String::from_utf8_lossy(&ver.stdout);
        assert!(ver.contains(&format!("10.0.{build}.")), "{build}: {ver}");
        assert_eq!(system_has_materials(), build >= FIRST_BUILD);
    }

    #[cfg(not(windows))]
    #[test]
    fn other_systems_have_no_materials() {
        assert!(!system_has_materials());
    }
}
