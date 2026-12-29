//! Cửa sổ có nhãn, nút và ô chữ mà trình đọc màn hình đọc và điều khiển được (ADR 0021), chỉ dùng engine.
//!
//! `cargo run -p pavo-engine --example accessibility_window -- [cờ]`
//!
//! - `--stress`: đổi cây 60 lần mỗi giây, có node lúc có lúc không.
//! - `--close-after=<giây>`: tự đóng.
//!
//! Tab chuyển focus, Space và Enter bấm nút, mũi tên trái và phải đưa con trỏ trong ô chữ (ô này không nhận gõ chữ).
//! `tools/accessibility/uia_check.ps1` và `uia_stress.ps1` điều khiển nó qua UI Automation của Windows.

use std::time::Duration;

use pavo_engine::accessibility::{
    AccessAction, AccessActionKind, AccessNode, AccessNodeId, AccessRole, AccessTextPosition,
    AccessTextRun, AccessTextSelection, AccessTree,
};
use pavo_engine::display_list::{DisplayList, RectPrimitive, TextPrimitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::input::{ButtonState, Key, NamedKey};
use pavo_engine::platform::{self, App, Context, PlatformEvent, WindowConfig};
use pavo_engine::scheduler::TimerId;
use pavo_engine::text::TextStyle;

const TITLE: &str = "Pavo accessibility_window";
const ROOT: AccessNodeId = AccessNodeId(1);
const LABEL: AccessNodeId = AccessNodeId(2);
const BUTTON: AccessNodeId = AccessNodeId(3);
const FIELD: AccessNodeId = AccessNodeId(4);
const RUN: AccessNodeId = AccessNodeId(5);
const SOMETIMES: AccessNodeId = AccessNodeId(6);
const NOTES: AccessNodeId = AccessNodeId(7);
const NOTES_RUNS: [AccessNodeId; 2] = [AccessNodeId(8), AccessNodeId(9)];
/// Ghi chú chỉ đọc, kết thúc bằng ngắt dòng nên có dòng cuối trống.
const NOTES_TEXT: &str = "ab cd\n";
const STYLE: TextStyle = TextStyle::new(16.0);
const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Lề trái của chữ trong khung.
const INSET: f32 = 8.0;

struct Window {
    size: Size,
    opened: bool,
    stress: bool,
    close_after: Option<Duration>,
    close: Option<TimerId>,
    ticks: u32,
    presses: u32,
    focus: AccessNodeId,
    value: String,
    /// Vị trí con trỏ trong ô chữ, tính bằng ký tự.
    caret: usize,
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

fn area(id: AccessNodeId) -> Rect {
    match id {
        LABEL => rect(24.0, 24.0, 300.0, 28.0),
        BUTTON => rect(24.0, 68.0, 140.0, 36.0),
        SOMETIMES => rect(200.0, 68.0, 140.0, 36.0),
        NOTES => rect(24.0, 204.0, 300.0, 60.0),
        _ => rect(24.0, 144.0, 300.0, 36.0),
    }
}

/// Dòng chữ của ô: mỗi `char` là một ký tự, đủ cho chữ dựng sẵn ở đây. Ứng dụng nhận chữ tuỳ ý phải chia theo grapheme.
fn run(value: &str, bounds: Rect, ctx: &mut Context) -> AccessNode {
    let mut run = AccessTextRun::new();
    let mut words = Vec::new();
    let mut after_space = true;
    for (index, (at, c)) in value.char_indices().enumerate() {
        let left = ctx.measure_text(&value[..at], &STYLE).width;
        let right = ctx.measure_text(&value[..at + c.len_utf8()], &STYLE).width;
        run.push(c.len_utf8() as u8, INSET + left, (right - left).max(0.0));
        if after_space && !c.is_whitespace() {
            words.push(index as u8);
        }
        after_space = c.is_whitespace();
    }
    AccessNode::new(AccessRole::TextRun)
        .with_value(value)
        .with_bounds(bounds)
        .with_text_run(run.with_word_starts(words))
}

fn button(name: &str, id: AccessNodeId) -> AccessNode {
    AccessNode::new(AccessRole::Button)
        .with_name(name)
        .with_bounds(area(id))
        .with_action(AccessActionKind::Press)
        .with_action(AccessActionKind::Focus)
}

impl Window {
    fn label(&self) -> String {
        match self.presses {
            0 => "Xin chào".into(),
            n => format!("Đã bấm {n} lần"),
        }
    }

    fn press(&mut self) {
        self.presses += 1;
        println!("nhãn: {}", self.label());
    }

    fn tree(&self, ctx: &mut Context) -> AccessTree {
        let mut tree = AccessTree::new(ROOT, self.focus);
        let mut children = vec![LABEL, BUTTON, FIELD, NOTES];
        let label = match self.stress {
            true => format!("{} · {}", self.label(), self.ticks),
            false => self.label(),
        };
        tree.push(
            LABEL,
            AccessNode::new(AccessRole::Label)
                .with_name(label)
                .with_bounds(area(LABEL)),
        );
        tree.push(BUTTON, button("Bấm thử", BUTTON));
        let caret = AccessTextPosition::new(RUN, self.caret);
        tree.push(
            FIELD,
            AccessNode::new(AccessRole::TextInput)
                .with_name("Họ tên")
                .with_value(self.value.as_str())
                .with_bounds(area(FIELD))
                .with_children(vec![RUN])
                .with_text_selection(AccessTextSelection::caret(caret))
                .with_action(AccessActionKind::Focus)
                .with_action(AccessActionKind::SetValue)
                .with_action(AccessActionKind::SetSelection),
        );
        tree.push(RUN, run(&self.value, area(FIELD), ctx));
        tree.push(
            NOTES,
            AccessNode::new(AccessRole::MultilineTextInput)
                .with_name("Ghi chú")
                .with_value(NOTES_TEXT)
                .with_read_only(true)
                .with_bounds(area(NOTES))
                .with_children(NOTES_RUNS.to_vec()),
        );
        // Đoạn của dòng cuối trống không được rỗng: một ngắt dòng đứng thay, không có trong giá trị của ô.
        for (at, (id, line)) in NOTES_RUNS.into_iter().zip([NOTES_TEXT, "\n"]).enumerate() {
            let line_area = rect(24.0, 211.0 + at as f32 * 20.0, 300.0, 20.0);
            tree.push(id, run(line, line_area, ctx));
        }
        if self.stress && self.ticks.is_multiple_of(2) {
            children.push(SOMETIMES);
            tree.push(SOMETIMES, button("Lúc có lúc không", SOMETIMES));
        }
        // Gốc không đặt tên: engine điền tiêu đề cửa sổ.
        let root = AccessNode::new(AccessRole::Window)
            .with_bounds(Rect::new(Point::default(), self.size))
            .with_children(children);
        tree.push(ROOT, root);
        tree
    }

    fn act(&mut self, target: AccessNodeId, action: AccessAction) {
        println!("hành động: {action:?} node={}", target.0);
        match (target, action) {
            (BUTTON, AccessAction::Press) => self.press(),
            (BUTTON | FIELD, AccessAction::Focus) => self.focus = target,
            (FIELD, AccessAction::SetValue(text)) => {
                self.value = text;
                self.caret = self.value.chars().count();
            }
            (FIELD, AccessAction::SetSelection(selection)) => {
                let end = self.value.chars().count();
                self.caret = selection.focus.character.min(end);
            }
            _ => {}
        }
    }

    fn key(&mut self, key: NamedKey) {
        match key {
            NamedKey::Tab if self.focus == BUTTON => self.focus = FIELD,
            NamedKey::Tab => self.focus = BUTTON,
            NamedKey::Space | NamedKey::Enter if self.focus == BUTTON => self.press(),
            NamedKey::ArrowLeft if self.focus == FIELD => {
                self.caret = self.caret.saturating_sub(1);
            }
            NamedKey::ArrowRight if self.focus == FIELD => {
                self.caret = (self.caret + 1).min(self.value.chars().count());
            }
            _ => {}
        }
    }

    fn open(&mut self, ctx: &mut Context) {
        let close = self.close_after.map(|after| ctx.set_timer_after(after));
        match close.transpose() {
            Ok(id) => self.close = id,
            Err(e) => eprintln!("không đặt được hẹn đóng: {e}"),
        }
        self.tick(ctx);
    }

    fn tick(&mut self, ctx: &mut Context) {
        if !self.stress {
            return;
        }
        self.ticks += 1;
        if self.ticks.is_multiple_of(30) {
            self.focus = if self.focus == BUTTON { FIELD } else { BUTTON };
        }
        if self.ticks.is_multiple_of(300) {
            println!(
                "nhịp {}, đang bật: {}",
                self.ticks,
                ctx.accessibility_active()
            );
        }
        if let Err(e) = ctx.set_timer_after(TICK) {
            eprintln!("không đặt được hẹn giờ: {e}");
        }
    }

    fn draw(&self) -> DisplayList {
        let mut list = DisplayList::new();
        for id in [BUTTON, FIELD, NOTES] {
            let edge = if self.focus == id {
                Color::WHITE
            } else {
                Color::rgb(0.3, 0.35, 0.45)
            };
            let fill = Color::rgb(0.08, 0.10, 0.16);
            list.push_rect(RectPrimitive::new(area(id), fill).bordered(2.0, edge));
        }
        for (id, text) in [
            (LABEL, self.label()),
            (BUTTON, "Bấm thử".into()),
            (FIELD, self.value.clone()),
            (NOTES, NOTES_TEXT.into()),
        ] {
            let at = area(id).origin;
            let at = Point::new(at.x + INSET, at.y + 7.0);
            list.push_text(TextPrimitive::new(at, text, Color::WHITE, STYLE));
        }
        list
    }
}

impl App for Window {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::CloseRequested => return ctx.exit(),
            PlatformEvent::Timer(id) if self.close == Some(id) => return ctx.exit(),
            PlatformEvent::Timer(_) => self.tick(ctx),
            PlatformEvent::Resized { size, .. } => {
                self.size = size;
                if !std::mem::replace(&mut self.opened, true) {
                    self.open(ctx);
                }
            }
            PlatformEvent::AccessibilityRequested => println!("có trình đọc hỏi cây"),
            PlatformEvent::AccessibilityAction { target, action, .. } => self.act(target, action),
            PlatformEvent::FocusChanged(focused) => println!("cửa sổ có focus: {focused}"),
            PlatformEvent::Key {
                key: Key::Named(key),
                state: ButtonState::Pressed,
                modifiers,
                ..
            } if !modifiers.alt => self.key(key),
            PlatformEvent::RedrawRequested => {
                ctx.clear(Color::rgb(0.02, 0.03, 0.05));
                return ctx.draw(self.draw());
            }
            _ => return,
        }
        // Cây gửi trọn mỗi lần đổi, không đợi khung vẽ: cửa sổ thu nhỏ không vẽ khung nào.
        if ctx.accessibility_active() {
            let tree = self.tree(ctx);
            if let Err(e) = ctx.set_accessibility_tree(tree) {
                eprintln!("cây bị từ chối: {e}");
            }
        }
        ctx.request_redraw();
    }
}

fn main() -> Result<(), pavo_engine::Error> {
    let close_after = std::env::args()
        .find_map(|arg| arg.strip_prefix("--close-after=")?.parse().ok())
        .map(Duration::from_secs);
    platform::run(
        WindowConfig::new(TITLE, Size::new(520.0, 420.0)),
        Window {
            size: Size::default(),
            opened: false,
            stress: std::env::args().any(|arg| arg == "--stress"),
            close_after,
            close: None,
            ticks: 0,
            presses: 0,
            focus: BUTTON,
            value: "Nguyễn Văn A".into(),
            caret: 0,
        },
    )?;
    println!("run trả về Ok");
    Ok(())
}
