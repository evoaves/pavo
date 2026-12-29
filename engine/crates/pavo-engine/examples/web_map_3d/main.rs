//! Bản đồ 3D trong trang web: mỗi lô là một ngôi nhà dựng bằng mã, màu theo tình trạng. Trang gửi cùng thứ JSON như ví dụ `web_map`; kéo
//! để dịch, cuộn để phóng, giữ chuột phải để xoay, bấm một nhà thì trang nhận mã của lô và nhà được tô nổi. API 3D: Experimental. Cách
//! dựng, giới hạn và danh sách kiểm tay: `README.md` cạnh tệp này.
//!
//! Native: `cargo run --release -p pavo-engine --example web_map_3d -- [--lots 2000]`. Thêm `--check [--software] [--out ảnh.png]` thì
//! không mở cửa sổ: chạy cùng ứng dụng bằng kịch bản chuột rồi kiểm từng khung.

mod town;

use pavo_engine::Error;
use pavo_engine::display_list::{DisplayList, Primitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::graphics::{
    Camera3d, Light3d, MeshHandle, MeshStatus, Object3d, Scene3dPrimitive,
};
use pavo_engine::platform::{App, Context, PlatformEvent};
use pavo_engine::text::FontFamily;

use town::camera::{Camera, FOV_Y};
use town::flat::{Connection, Inbox, Outcome};
use town::house::{LIGHT, Shape};
use town::{SELECTED, Town};

const SIZE: Size = Size::new(960.0, 540.0);
/// Cỏ quanh khu đất: màu nền của ô 3D.
const GRASS: Color = Color::rgb(0.70, 0.79, 0.62);

/// `clicked` nhận mã của lô vừa bấm, `None` khi bấm chỗ trống.
struct WebMap3d<F> {
    town: Town,
    inbox: Inbox,
    /// Có từ sự kiện đầu tiên, như ở `web_map`.
    connection: Option<Connection>,
    /// Lưới của `Town::parts` trên GPU.
    parts: Vec<(MeshHandle, Color)>,
    /// Lưới của `Town::highlight`.
    highlight: Option<MeshHandle>,
    /// Đã báo rằng engine hạ khử răng cưa.
    degraded: bool,
    clicked: F,
}

impl<F> WebMap3d<F> {
    /// Font của trang tới lúc nào cũng được; tới rồi thì nhãn hiện ra.
    fn load_font(&mut self, bytes: Vec<u8>, ctx: &mut Context) {
        // Trên web font nạp đầu tiên tự thành font mặc định; cửa sổ native có font hệ thống nên phải gán.
        let loaded = ctx
            .load_font(bytes)
            .and_then(|font| ctx.set_generic(FontFamily::SansSerif, font));
        match loaded {
            Ok(()) => {
                self.town.has_font = true;
                ctx.request_redraw();
            }
            // Bản đồ vẫn chạy, chỉ không có nhãn.
            Err(error) => report(&format!("không nạp được font: {error}")),
        }
    }

    /// Tạo lại các lưới đã cũ. Lưới bất biến: đổi dữ liệu là lưới mới, và lưới cũ phải tự huỷ.
    fn sync(&mut self, ctx: &mut Context) {
        if std::mem::take(&mut self.town.parts_stale) {
            for (mesh, _) in self.parts.drain(..) {
                destroy(mesh, ctx);
            }
            for (shape, color) in self.town.parts() {
                if let Some(mesh) = create(shape, ctx) {
                    self.parts.push((mesh, color));
                }
            }
        }
        if std::mem::take(&mut self.town.highlight_stale) {
            if let Some(mesh) = self.highlight.take() {
                destroy(mesh, ctx);
            }
            self.highlight = self.town.highlight().and_then(|shape| create(shape, ctx));
        }
    }

    fn scene(&self, camera: &Camera) -> Result<Primitive, Error> {
        let view = camera.view(self.town.origin());
        let up = [0.0, 1.0, 0.0];
        let camera = Camera3d::new(view.eye, view.target, up, FOV_Y as f32, view.near, view.far)?;
        // Nhà đang chọn đứng đầu: nó trùng khít với nhà trong lưới chung, và engine giữ vật đứng trước.
        let highlight = self.highlight.map(|mesh| Object3d::new(mesh, SELECTED));
        let parts = self
            .parts
            .iter()
            .map(|&(mesh, color)| Object3d::new(mesh, color));
        let objects: Vec<Object3d> = highlight.into_iter().chain(parts).collect();
        let cell = Rect::new(Point::new(0.0, 0.0), self.town.size());
        // Từ phía trước bên trái: hai mái, mặt trước và mặt bên của nhà sáng tối khác nhau.
        let light = Light3d::new(LIGHT, 0.72, 0.38);
        Ok(Primitive::Scene3d(
            Scene3dPrimitive::new(cell, camera, light, objects).with_background(GRASS),
        ))
    }

    fn draw(&self, ctx: &mut Context) {
        ctx.clear(GRASS);
        let mut list = DisplayList::new();
        match self.town.camera.map(|camera| self.scene(&camera)) {
            Some(Ok(scene)) => list.push(scene),
            Some(Err(error)) => report(&format!("không dựng được cảnh: {error}")),
            None => {}
        }
        for label in self
            .town
            .labels(|text, style| ctx.measure_text(text, style))
        {
            list.push_rect(label.back);
            list.push_text(label.text);
        }
        ctx.draw(list);
    }
}

fn create(shape: Shape, ctx: &mut Context) -> Option<MeshHandle> {
    let mesh = shape.data().and_then(|data| ctx.create_mesh(&data));
    match mesh {
        Ok(mesh) => {
            // Lưới hỏng chỉ làm vật bị bỏ khi vẽ, nên phải tự báo. Trên web lúc này trạng thái còn là `Pending`.
            if let Ok(MeshStatus::Failed(why)) = ctx.mesh_status(mesh) {
                report(&format!("GPU từ chối một lưới: {why:?}"));
            }
            Some(mesh)
        }
        // Mất GPU: `GpuRestored` sẽ tạo lại mọi lưới.
        Err(Error::DeviceLost(_)) => None,
        Err(error) => {
            report(&format!("không tạo được lưới: {error}"));
            None
        }
    }
}

fn destroy(mesh: MeshHandle, ctx: &mut Context) {
    match ctx.destroy_mesh(mesh) {
        // Lưới đã chết cùng GPU cũ.
        Ok(()) | Err(Error::DeviceLost(_) | Error::InvalidHandle(_)) => {}
        Err(error) => report(&format!("không huỷ được lưới: {error}")),
    }
}

impl<F: FnMut(Option<&str>)> App for WebMap3d<F> {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            // Sự kiện cuối khi trang gỡ bản đồ: thư trong hộp để dành cho lần mở sau.
            PlatformEvent::CloseRequested => {
                ctx.exit();
                return;
            }
            PlatformEvent::RedrawRequested => {
                self.draw(ctx);
                return;
            }
            // Sự kiện đầu tiên của ứng dụng luôn là `Resized`.
            PlatformEvent::Resized { .. } if self.connection.is_none() => {
                self.connection = Some(self.inbox.connect(ctx.proxy()));
            }
            PlatformEvent::GpuRestored => {
                self.town.stale();
                ctx.request_redraw();
            }
            _ => {}
        }
        match self.town.event(&event) {
            Outcome::Nothing => {}
            Outcome::Redraw => ctx.request_redraw(),
            Outcome::Clicked(id) => {
                ctx.request_redraw();
                (self.clicked)(id.as_deref());
            }
        }
        // `Inbox::send` đánh thức bằng `Woken`; gói gửi trước khi ứng dụng chạy được lấy ở `Resized`.
        if let Some(data) = self.inbox.take() {
            self.town.set_data(data);
            ctx.request_redraw();
        }
        if let Some(bytes) = self.inbox.take_font() {
            self.load_font(bytes, ctx);
        }
        self.sync(ctx);
        // Thiếu bộ nhớ thì engine lặng lẽ vẽ ô 3D ở 1 mẫu: báo một lần, để phân biệt với mép còn gợn ở 4 mẫu.
        if !self.degraded && ctx.resource_stats().diagnostics.effects_degraded > 0 {
            self.degraded = true;
            report("thiếu bộ nhớ GPU cho khử răng cưa: có khung vẽ ở 1 mẫu, mép nhà sẽ răng cưa");
        }
    }
}

fn app<F: FnMut(Option<&str>)>(inbox: Inbox, clicked: F) -> WebMap3d<F> {
    WebMap3d {
        town: Town::new(SIZE),
        inbox,
        connection: None,
        parts: Vec::new(),
        highlight: None,
        degraded: false,
        clicked,
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "native.rs"]
mod native;

#[cfg(not(target_arch = "wasm32"))]
use native::report;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Error> {
    native::main()
}

#[cfg(target_arch = "wasm32")]
use page::report;

/// `init()` của trang chạy hàm này đúng một lần cho mỗi module, nên nó không mở bản đồ: trang gọi `startMap` mỗi lần mở.
#[cfg(target_arch = "wasm32")]
fn main() {}

/// Các hàm mà trang gọi được, cùng tên và cùng nghĩa như ở `web_map`.
#[cfg(target_arch = "wasm32")]
mod page {
    use std::cell::RefCell;

    use wgpu::web_sys::console;
    use wgpu::web_sys::js_sys::{Error, Function};
    use wgpu::web_sys::wasm_bindgen::JsValue;
    use wgpu::web_sys::wasm_bindgen::prelude::wasm_bindgen;

    use pavo_engine::graphics::msaa::Msaa;
    use pavo_engine::platform::{WindowConfig, run_on_canvas, stop_on_canvas};

    use super::SIZE;
    use super::town::flat::Inbox;

    thread_local! {
        static INBOX: Inbox = Inbox::default();
        static ON_CLICK: RefCell<Option<Function>> = const { RefCell::new(None) };
    }

    fn inbox() -> Inbox {
        INBOX.with(Inbox::clone)
    }

    /// Mở bản đồ trên `<canvas id="canvas_id">`. Ném `Error` nếu không mở được, kể cả khi bản đồ trước chưa `stopped`.
    #[wasm_bindgen(js_name = startMap, wasm_bindgen = wgpu::web_sys::wasm_bindgen)]
    pub fn start_map(canvas_id: &str) -> Result<(), JsValue> {
        let config = WindowConfig::new("Bản đồ nhà", SIZE)
            .with_pinch(true)
            .with_msaa(Msaa::Auto);
        run_on_canvas(canvas_id, config, super::app(inbox(), clicked))
            .map_err(|error| Error::new(&error.to_string()).into())
    }

    /// Gỡ bản đồ và trả GPU. Trả về ngay; canvas mang `data-pavo-state="stopped"` khi đã gỡ xong. `false`: không có gì để gỡ.
    #[wasm_bindgen(js_name = stopMap, wasm_bindgen = wgpu::web_sys::wasm_bindgen)]
    pub fn stop_map(canvas_id: &str) -> bool {
        stop_on_canvas(canvas_id)
    }

    /// Đưa byte của một tệp TTF hoặc OTF cho nhãn; gọi lại sau mỗi `startMap`. Ném `Error` nếu đó không phải font dùng được.
    #[wasm_bindgen(js_name = setFont, wasm_bindgen = wgpu::web_sys::wasm_bindgen)]
    pub fn set_font(bytes: Vec<u8>) -> Result<(), JsValue> {
        inbox()
            .send_font(bytes)
            .map_err(|reason| Error::new(&reason).into())
    }

    pub fn report(message: &str) {
        console::error_1(&message.into());
    }

    /// Thay dữ liệu của bản đồ; gọi bao nhiêu lần cũng được. Trả số lô; JSON sai thì ném `Error` và giữ dữ liệu cũ.
    #[wasm_bindgen(js_name = setLots, wasm_bindgen = wgpu::web_sys::wasm_bindgen)]
    pub fn set_lots(json: &str) -> Result<usize, JsValue> {
        inbox()
            .send(json)
            .map_err(|reason| Error::new(&reason).into())
    }

    /// Đặt hàm nhận mã của lô vừa bấm (`null` khi bấm chỗ trống).
    #[wasm_bindgen(js_name = onLotClick, wasm_bindgen = wgpu::web_sys::wasm_bindgen)]
    pub fn on_lot_click(callback: Function) {
        ON_CLICK.set(Some(callback));
    }

    fn clicked(id: Option<&str>) {
        // Chép ra trước khi gọi: hàm của trang có thể gọi lại `onLotClick` hay `setLots`.
        let Some(callback) = ON_CLICK.with_borrow(Option::clone) else {
            return;
        };
        let id = id.map_or(JsValue::NULL, JsValue::from_str);
        if let Err(error) = callback.call1(&JsValue::NULL, &id) {
            console::error_1(&error);
        }
    }
}
