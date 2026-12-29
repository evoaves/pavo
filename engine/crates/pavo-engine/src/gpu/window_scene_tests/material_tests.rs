//! Cửa sổ có vật liệu nền (ADR 0025 QĐ-4): khung nền đặc vẽ thẳng và giống cửa sổ thường, khung trong suốt qua pass cuối.

use super::*;

/// Cảnh có vùng trống, hình bán trong suốt, bo góc (mép khử răng cưa) và viewport.
fn scene() -> DisplayList {
    let mut inner = DisplayList::new();
    inner.push_rect(RectPrimitive::new(
        rect(0.0, 0.0, 9.0, 9.0),
        Color::new(1.0, 0.5, 0.0, 0.3),
    ));
    let mut list = DisplayList::new();
    list.push_rect(RectPrimitive::new(
        rect(4.0, 4.0, 20.0, 20.0),
        Color::new(1.0, 1.0, 1.0, 0.5),
    ));
    list.push_rect(
        RectPrimitive::new(rect(16.0, 10.0, 30.0, 30.0), Color::rgb(0.1, 0.4, 0.9)).rounded(9.0),
    );
    list.push_viewport(ViewportPrimitive::new(
        rect(40.0, 4.0, 16.0, 16.0),
        Color::new(0.0, 0.0, 0.0, 0.0),
        inner,
    ));
    list
}

/// Khung nền đặc trùng từng byte với cửa sổ thường: vẽ thẳng qua view sRGB (không giữ đích trung gian), và qua pass cuối khi card
/// không cho view đó.
#[test]
fn an_opaque_frame_is_the_frame_of_a_plain_window() {
    let _gpu = test_gpu();
    let Some(gpu) = software_device() else {
        return;
    };
    let list = scene();
    for format in [FORMATS[0], FORMATS[1]] {
        for msaa in [Msaa::Off, Msaa::X4] {
            for retained in [false, true] {
                let side = |kind| {
                    let mut side = Side::new(&gpu, retained, kind, format);
                    side.gpu.set_msaa(msaa);
                    side
                };
                let mut sides = [Kind::Blit, Kind::Material, Kind::Material].map(side);
                sides[2].views = false;
                for turn in 0..3 {
                    let at = format!("{format:?} {msaa:?} R {retained} khung {turn}");
                    let [plain, direct, passed] = sides
                        .each_mut()
                        .map(|s| s.frame(Turn::Draw, shot(&list), None));
                    assert_eq!((&direct.error, &passed.error), (&None, &None), "{at}");
                    assert!(plain.image.is_some() && direct.image == plain.image, "{at}");
                    assert!(passed.image == plain.image, "{at}: qua pass cuối");
                    let staging = [1, 2].map(|i| sides[i].gpu.acct.staging_bytes);
                    assert_eq!(staging, [0, sides[2].bytes(shot(&list).size)], "{at}");
                }
            }
        }
    }
}

/// Đổi giữa nền trong suốt và nền đặc: đích trung gian chỉ được giữ ở khung trong suốt, và sổ đúng byte của nó.
#[test]
fn the_staging_is_held_only_for_see_through_frames() {
    let _gpu = test_gpu();
    let Some(gpu) = software_device() else {
        return;
    };
    let mut side = Side::new(&gpu, false, Kind::Material, FORMATS[0]);
    let list = scene();
    for alpha in [0.0, 0.0, 1.0, 0.999, 1.0, 0.5] {
        let mut shot = shot(&list);
        shot.clear.a = alpha;
        let shown = side.frame(Turn::Draw, shot, None);
        assert_eq!(shown.error, None);
        let held = side.post.as_ref().expect("pass cuối").held_bytes();
        let want = if alpha < 1.0 {
            side.bytes(shot.size)
        } else {
            0
        };
        assert_eq!((held, side.gpu.acct.staging_bytes), (want, want), "{alpha}");
        let image = shown.image.expect("ảnh");
        // Góc trống của cảnh: nền trong suốt là (0, 0, 0, 0), để lộ vật liệu.
        if alpha == 0.0 {
            assert_eq!(image[..4], [0; 4]);
        }
        for pixel in image.as_chunks::<4>().0 {
            assert!(pixel[..3].iter().all(|c| *c <= pixel[3]), "{pixel:?}");
        }
    }
}
