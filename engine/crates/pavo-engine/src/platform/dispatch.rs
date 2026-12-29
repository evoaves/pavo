//! Đưa sự kiện cho ứng dụng: thứ tự phát, lệnh clipboard, lúc hiện cửa sổ và phần cửa sổ ở cuối một lượt phát. Tách khỏi winit
//! để test chạy đúng mã mà cửa sổ dùng.

use std::sync::Arc;

use crate::geometry::Point;
use crate::profile::FrameAttemptOutcome;
use crate::runtime::clipboard::{
    ClipboardBackend, EventOrigin, ImageJob, apply_clipboard, read_clipboard_files,
    read_clipboard_image,
};
use crate::runtime::context::Context;
use crate::runtime::event::{App, PlatformEvent};
use crate::runtime::frame::FrameOutcome;
use crate::runtime::input::{ButtonState, PointerButton};
use crate::runtime::loop_state::{Commands, LoopState};
use crate::runtime::window::WindowCommand;

use super::menu::MenuQueue;
use super::window_frame::{FrameState, FrameWindow};

/// Đưa `event` cho `app` qua `ctx` rồi áp lệnh clipboard của nó (ghi, rồi đọc theo cổng cử chỉ + focus).
/// Trả các lệnh còn lại, phản hồi `ClipboardText`, `ClipboardFiles`, `ClipboardImage` phải phát sau sự kiện này, và việc giải mã ảnh
/// vừa chép (nếu có), để chạy ở luồng khác. App đã gọi `exit` thì vẫn ghi
/// (hợp đồng đã chọn) nhưng KHÔNG đọc: phản hồi sẽ bị bỏ, nên không chạm backend vô ích. Dùng chung với vòng
/// lặp mô phỏng trong test, nên cổng clipboard và thứ tự phát được test trên chính mã này.
///
/// `None`: app đã gọi `exit` ở một sự kiện trước nên KHÔNG được gọi nữa (winit phát nốt hàng đợi sau `exit()`).
/// Đây là chỗ duy nhất của đường cửa sổ gọi `App::event`, nên kiểm ở đây chặn mọi callback. Vòng lặp đang bị trang cho dừng
/// (`LoopState::leave`) thì lần gọi này là lần cuối, như thể app gọi `exit` trong đó.
pub(super) fn deliver_to_app(
    app: &mut impl App,
    event: PlatformEvent,
    mut ctx: Context<'_>,
    clipboard: &mut impl ClipboardBackend,
    focused: bool,
    loop_state: &LoopState,
) -> Option<(Commands, Vec<PlatformEvent>, Option<ImageJob>)> {
    if loop_state.has_exited() {
        return None;
    }
    let origin = EventOrigin::of(&event);
    app.event(event, &mut ctx);
    let mut commands = ctx.commands;
    commands.exit |= loop_state.is_leaving();
    let reply = apply_clipboard(
        clipboard,
        commands.clipboard_write.take(),
        commands.clipboard_read && !commands.exit,
        origin,
        focused,
    );
    let files = read_clipboard_files(
        clipboard,
        commands.clipboard_files && !commands.exit,
        origin,
        focused,
    );
    let limits = commands.clipboard_image.filter(|_| !commands.exit);
    let (job, refusal) = match read_clipboard_image(clipboard, limits, origin, focused) {
        Some(Ok(job)) => (Some(job), None),
        Some(Err(error)) => (None, Some(PlatformEvent::ClipboardImage(Err(error)))),
        None => (None, None),
    };
    let replies = reply.into_iter().chain(files).chain(refusal).collect();
    Some((commands, replies, job))
}

/// Phát lần lượt `events`, dừng ngay sau sự kiện đầu tiên làm app thoát (`dispatch` trả `true`): các sự
/// kiện còn lại không được phát. Trả `true` nếu app đã thoát. Dùng cho mọi chuỗi sự kiện sinh ra từ một
/// lần đánh thức của winit (vd. phím rồi `TextInput`) để "app gọi `exit` thì không nhận thêm sự kiện" đúng cả giữa các sự
/// kiện của chuỗi. Nhiều hẹn đến hạn cùng lúc theo cùng luật, ở `fire_due`.
pub(super) fn dispatch_in_order(
    events: impl IntoIterator<Item = PlatformEvent>,
    dispatch: impl FnMut(PlatformEvent) -> bool,
) -> bool {
    events.into_iter().any(dispatch)
}

/// Phát sự kiện đầu của một callback (`first` trả `true` nếu app đã thoát) rồi mới chạy việc nối tiếp
/// `then` (vd. xử lý `wake` đang chờ ở `resumed`). App đã thoát thì `then` KHÔNG chạy, để "app gọi `exit` thì
/// không nhận thêm sự kiện" đúng cả với `Woken`. Trả `true` nếu app đã thoát.
/// `target` được truyền vào cả hai bước để chúng cùng mượn được một đối tượng (vòng lặp).
fn dispatch_then<T>(
    target: &mut T,
    first: impl FnOnce(&mut T) -> bool,
    then: impl FnOnce(&mut T),
) -> bool {
    let exited = first(target);
    if !exited {
        then(target);
    }
    exited
}

/// Việc phải làm với cửa sổ (được tạo ẩn) sau một sự kiện.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reveal {
    /// Giữ nguyên: đã hiện rồi, chưa thử vẽ khung nào, hoặc app đang thoát.
    Keep,
    /// Hiện cửa sổ.
    Show,
    /// Hiện cửa sổ rồi xin một khung: khung đầu bị bỏ vì cửa sổ chưa thấy được.
    ShowAndRedraw,
}

/// Quyết định hiện cửa sổ sau khi xử lý xong một sự kiện. `attempt`: kết quả lần thử khung, `None` nếu sự kiện
/// không phải `RedrawRequested`. Lần thử đầu tiên LUÔN hiện cửa sổ, kể cả khi lỗi hay app không vẽ gì: cửa sổ
/// ẩn có thể không bao giờ nhận `RedrawRequested` nữa (xem `dispatch_start`), chờ lần sau là ẩn mãi.
pub(super) fn reveal_after(
    shown: &mut bool,
    attempt: Option<FrameAttemptOutcome>,
    exit: bool,
) -> Reveal {
    let Some(attempt) = attempt else {
        return Reveal::Keep;
    };
    if *shown || exit {
        return Reveal::Keep;
    }
    *shown = true;
    if attempt == FrameAttemptOutcome::SkippedHidden {
        Reveal::ShowAndRedraw
    } else {
        Reveal::Show
    }
}

/// Chuỗi sự kiện đầu tiên khi vừa có cửa sổ (còn ẩn): `Resized`, `wake` đang chờ (`drain`), rồi khung đầu. Khung
/// đầu phát THẲNG, không qua `request_redraw`: trên Windows winit phát `RedrawRequested` từ `WM_PAINT`, mà hệ
/// điều hành không gửi `WM_PAINT` cho cửa sổ ẩn. App thoát ở bước nào thì các bước sau không phát.
pub(super) fn dispatch_start<T>(
    target: &mut T,
    resized: PlatformEvent,
    dispatch: impl Fn(&mut T, PlatformEvent) -> bool,
    drain: impl FnOnce(&mut T),
) {
    dispatch_then(
        target,
        |target| dispatch(target, resized),
        |target| {
            drain(target);
            // App thoát ở `Woken` thì `dispatch` tự bỏ qua (`LoopState::has_exited`).
            dispatch(target, PlatformEvent::RedrawRequested);
        },
    );
}

/// Phát các sự kiện do engine sinh ra NGAY SAU một sự kiện, theo thứ tự cố định: phản hồi clipboard của
/// chính sự kiện đó, rồi `Frame` của khung vừa vẽ (nếu có), rồi `drag_release` (lần nhả nút chính khi app vừa bắt đầu
/// kéo cửa sổ). Mỗi sự kiện được phát đầy đủ (kể cả phản hồi
/// của riêng nó) trước sự kiện kế tiếp, nên các phản hồi clipboard luôn đến theo đúng thứ tự yêu cầu: phản
/// hồi của callback `RedrawRequested` đến trước `Frame`, phản hồi của callback `Frame` đến sau nó. Sự kiện
/// không mang mã yêu cầu, nên thứ tự này là thứ duy nhất phân biệt các phản hồi. `dispatch` trả `true` khi
/// ứng dụng đã thoát; khi đó dừng ngay, không phát gì thêm, và hàm trả `true`.
pub(super) fn dispatch_follow_ups(
    clipboard_replies: Vec<PlatformEvent>,
    frame: Option<FrameOutcome>,
    drag_release: Option<PlatformEvent>,
    dispatch: impl FnMut(PlatformEvent) -> bool,
) -> bool {
    dispatch_in_order(
        clipboard_replies
            .into_iter()
            .chain(frame.map(PlatformEvent::Frame))
            .chain(drag_release),
        dispatch,
    )
}

/// Lần nhả nút chính tổng hợp, phát khi vừa bắt đầu kéo cửa sổ (xem `FrameState::run`).
pub(super) fn drag_release(position: Point) -> PlatformEvent {
    PlatformEvent::PointerButton {
        button: PointerButton::Primary,
        state: ButtonState::Released,
        position,
    }
}

/// Phần cửa sổ ở cuối một lượt phát: chạy lệnh của app, hoặc dọn menu nếu app thoát. Trả `None` nếu app thoát, còn
/// không thì việc kéo cửa sổ có vừa bắt đầu hay không.
pub(super) fn finish_turn<W: FrameWindow>(
    frame: &mut FrameState,
    menu: &MenuQueue<W>,
    window: &Arc<W>,
    command: Option<WindowCommand>,
    shown: bool,
    exit: bool,
) -> Option<bool> {
    if exit {
        // Menu chưa kịp mở thì thôi: đang thoát mà bật menu là giữ ứng dụng lại.
        menu.cancel();
        // Đang trong vòng lặp riêng của Windows (vd. hẹn giờ gọi `exit` lúc menu mở) thì winit chỉ thoát khi nó kết thúc.
        if shown {
            window.leave_modal();
        }
        return None;
    }
    Some(frame.command(&menu.window(window), command, shown))
}
