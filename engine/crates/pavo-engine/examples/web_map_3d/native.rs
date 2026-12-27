//! Bản cửa sổ của `web_map_3d`, và `--check`: cùng ứng dụng chạy headless theo kịch bản chuột.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use pavo_engine::geometry::Point;
use pavo_engine::graphics::msaa::Msaa;
use pavo_engine::headless::{HeadlessConfig, HeadlessRunner, InputScript, TimeMode};
use pavo_engine::input::{ButtonState, PointerButton, ScrollDelta};
use pavo_engine::platform::{App, Context, PlatformEvent, WindowConfig};
use pavo_engine::{Diagnostics, Error};

use super::SIZE;
use super::town::camera::Camera;
use super::town::flat::{Inbox, parse_data};
use super::town::house::House;
use super::town::{Town, ZOOM_PER_DP};

#[path = "sample.rs"]
mod sample;

const FONT: &[u8] = include_bytes!("../../tests/fonts/BeVietnamPro-Regular.ttf");

pub fn report(message: &str) {
    eprintln!("{message}");
}

fn fail(why: &str) -> ! {
    eprintln!("FAIL: {why}");
    std::process::exit(1)
}

fn usage(problem: &str) -> ! {
    eprintln!(
        "{problem}\ncách dùng: web_map_3d [--lots <số lô>] [--check [--software] [--out ảnh.png]]"
    );
    std::process::exit(2)
}

pub fn main() -> Result<(), Error> {
    let (mut lots, mut run_check, mut software, mut out) = (60, false, false, None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--lots" => match args.next().and_then(|n| n.parse().ok()) {
                Some(n) if n > 0 => lots = n,
                _ => usage("--lots cần một số lớn hơn 0"),
            },
            "--check" => run_check = true,
            "--software" => software = true,
            "--out" => match args.next() {
                Some(path) => out = Some(PathBuf::from(path)),
                None => usage("--out cần tên tệp"),
            },
            other => usage(&format!("đối số lạ: {other}")),
        }
    }
    let json = sample::json(lots);
    let inbox = Inbox::default();
    for sent in [inbox.send(&json).map(drop), inbox.send_font(FONT.to_vec())] {
        if let Err(reason) = sent {
            report(&reason);
        }
    }
    if run_check {
        return match check(&json, inbox, software, out) {
            Err(Error::NoAdapter(reason)) if std::env::var_os("PAVO_REQUIRE_GPU").is_none() => {
                println!("SKIPPED: no GPU adapter ({reason})");
                Ok(())
            }
            other => other,
        };
    }
    let clicked = |id: Option<&str>| println!("bấm: {}", id.unwrap_or("(chỗ trống)"));
    let config = WindowConfig::new("Pavo web_map_3d", SIZE)
        .with_pinch(true)
        .with_msaa(Msaa::Auto);
    pavo_engine::platform::run(config, super::app(inbox, clicked))
}

/// Chép lại bộ đếm của engine sau mỗi sự kiện.
struct Watched<'a, A> {
    app: A,
    diagnostics: &'a mut Diagnostics,
}

impl<A: App> App for Watched<'_, A> {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        *self.diagnostics = ctx.resource_stats().diagnostics;
        self.app.event(event, ctx);
    }
}

/// Màu vàng của nhà đang chọn, dù ở mặt sáng hay tối: gần như không có lam, và lục gần bằng đỏ (mái cam thì lục chỉ bằng nửa).
fn is_selected([r, g, b, _]: [u8; 4]) -> bool {
    let [r, g, b] = [r, g, b].map(u16::from);
    r > 2 * b + 40 && r >= g && 4 * g > 3 * r
}

/// Các bước cách nhau 100 ms; bước nào đổi hình thì có đúng một khung mới.
fn check(json: &str, inbox: Inbox, software: bool, out: Option<PathBuf>) -> Result<(), Error> {
    // Cùng dữ liệu và cùng cỡ cửa sổ thì cùng khung nhìn, nên tính trước được chỗ của từng nhà.
    let mut town = Town::new(SIZE);
    town.set_data(parse_data(json).unwrap_or_else(|why| fail(&why)));
    let camera = town
        .camera
        .unwrap_or_else(|| fail("không đặt được khung nhìn"));
    let lot = &town.lots[town.lots.len() / 2];
    // Trên mái phía đèn, ngay cạnh nóc.
    let house = House::new(lot, (0.0, 0.0));
    let mut roof = house.top();
    roof.x -= lot.w * 0.1;
    roof.y -= house.height() * 0.1;
    let project = |camera: &Camera| match camera.project(roof, SIZE) {
        Some(((x, y), _)) => Point::new(x as f32, y as f32),
        None => fail("nhà nằm sau mắt"),
    };
    let on_roof = project(&camera);
    let lot_id = lot.id.clone();

    let at = Duration::from_millis;
    let button = PlatformEvent::pointer_button;
    let (down, up) = (ButtonState::Pressed, ButtonState::Released);
    let (left, right) = (PointerButton::Primary, PointerButton::Secondary);
    let aside = Point::new(on_roof.x + 80.0, on_roof.y + 30.0);
    let moved = PlatformEvent::pointer_moved;
    // Lại gần còn khoảng 60 m: cả khu 2.000 lô thì mỗi nhà chỉ chừng một pixel, không xét màu được.
    let closer = ((camera.distance / 60.0).ln() / ZOOM_PER_DP) as f32;
    let wheel = PlatformEvent::scroll(ScrollDelta::points(0.0, closer), on_roof);
    town.event(&wheel);
    let zoomed = town.camera.map_or(on_roof, |camera| project(&camera));
    let script = InputScript::new()
        // Khung 1 là lúc mở. Khung 2: bấm một nhà.
        .with(at(100), button(left, down, on_roof))?
        .with(at(110), button(left, up, on_roof))?
        // Khung 3: phóng quanh nhà đó.
        .with(at(200), wheel)?
        // Khung 4: xoay.
        .with(at(300), button(right, down, on_roof))?
        .with(at(310), moved(aside))?
        .with(at(320), button(right, up, aside))?
        // Khung 5: dịch.
        .with(at(400), button(left, down, aside))?
        .with(at(410), moved(on_roof))?
        .with(at(420), button(left, up, on_roof))?
        // Khung 6: mất GPU, lưới được tạo lại, hình như khung 5.
        .with_gpu_loss(at(500))?;
    let config = HeadlessConfig::new(SIZE)
        .with_time(TimeMode::Virtual)
        .with_duration(Some(Duration::from_secs(3)))
        .with_prefer_software(software)
        .with_msaa(Msaa::Auto);
    let (mut images, mut diagnostics) = (Vec::new(), Diagnostics::default());
    let clicks = RefCell::new(Vec::new());
    let clicked = |id: Option<&str>| clicks.borrow_mut().push(id.map(str::to_owned));
    let app = Watched {
        app: super::app(inbox, clicked),
        diagnostics: &mut diagnostics,
    };
    HeadlessRunner::new(config)
        .with_script(script)
        .run(app, |image| images.push(image.clone()))?;

    if let Some(path) = out {
        for (i, image) in images.iter().enumerate() {
            let path = path.with_extension(format!("{}.png", i + 1));
            image.write_png(&path)?;
            println!("đã ghi {}", path.display());
        }
    }
    if images.len() != 6 {
        fail(&format!("kỳ vọng 6 khung, được {}", images.len()));
    }
    for (i, pair) in images.windows(2).enumerate() {
        let same = pair[0] == pair[1];
        if same != (i == 4) {
            fail(&format!(
                "khung {} và {}: giống nhau = {same}",
                i + 1,
                i + 2
            ));
        }
    }
    if clicks.take() != [Some(lot_id.clone())] {
        fail(&format!("bấm nhà {} không báo đúng mã đó", lot_id));
    }
    let roof_color = images[2].pixel(zoomed.x as u32, zoomed.y as u32);
    if !is_selected(roof_color) {
        fail(&format!(
            "mái nhà vừa bấm có màu {roof_color:?}, không phải màu đang chọn"
        ));
    }
    let skipped = (diagnostics.mesh_draws_skipped, diagnostics.scenes_skipped);
    if skipped != (0, 0) {
        fail(&format!("bỏ {} vật và {} ô", skipped.0, skipped.1));
    }
    if diagnostics.effects_degraded != 0 {
        fail("có khung không được khử răng cưa ở 4 mẫu");
    }
    println!(
        "CHECK OK: {} lô, 6 khung (bấm, phóng, xoay, dịch, mất GPU)",
        town.lots.len()
    );
    Ok(())
}
