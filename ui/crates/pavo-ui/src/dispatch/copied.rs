//! Nút chép (`IconButton::copying`) báo đã chép: hình của nó là dấu tick trong [`SHOWN`].
//!
//! - Lỗi ghi clipboard của hệ điều hành không được báo, nên lần bấm ghi rồi **đọc lại trong cùng sự kiện**, như lần cắt
//!   của ô nhập: tick chỉ hiện khi câu trả lời khớp từng byte với chữ đã ghi. Đọc chỉ được phép trong lúc xử lý phím hay
//!   chuột, nên lần bấm của trình đọc màn hình vẫn chép mà không có tick.
//! - Nhiều nhất **một** nút có tick, và một hẹn giờ: clipboard chỉ giữ chữ chép sau cùng.
//! - Tick gắn với **đời** của nút (id và thế hệ), và với chữ đã chép: nút bị gỡ, hàng của danh sách ảo bị bỏ, hay cùng
//!   id mà nay chép chữ khác thì tick và hẹn của nó đi ngay. Chữ chỉ dài thêm (câu trả lời đang tới) thì giữ.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use super::{Env, InputNode, InputState};
use crate::engine::clipboard::ClipboardError;
use crate::runtime::UiRuntime;
use crate::widget_state::canvas::Life;

/// Quãng dấu tick hiện.
pub(crate) const SHOWN: Duration = Duration::from_secs(1);

/// Một lần chép: đời của nút và chữ đã ghi. `Debug` không in chữ.
#[derive(Clone)]
pub(crate) struct Copy {
    life: Life,
    text: Arc<str>,
}

impl fmt::Debug for Copy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Copy")
            .field("id", &self.life.id)
            .field("bytes", &self.text.len())
            .finish()
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Copied {
    /// Lần bấm của sự kiện đang xử lý, chờ `UiApp` ghi nhận lần xin đọc của nó; `Some(None)`: lần ghi bị từ chối.
    pub(crate) asked: Option<Option<Copy>>,
    /// Nút đang có tick.
    shown: Option<Copy>,
}

/// `node` là nút chép vừa được bấm.
pub(super) fn press<Msg>(env: &mut Env<'_, Msg>, node: &InputNode<Msg>, text: &Arc<str>) {
    let written = env.host.set_clipboard_text(text.to_string()).is_ok();
    let life = env.runtime.life(&node.id).filter(|_| written);
    env.input.copied.asked = Some(life.map(|life| Copy {
        life,
        text: text.clone(),
    }));
    if written {
        env.host.request_clipboard_text();
    }
}

/// Câu trả lời của lần đọc lại. Tick của lần trước luôn thôi; tick mới chỉ hiện khi khớp, nút còn đó và có được hẹn giờ
/// để tắt nó.
pub(crate) fn answered<Msg>(
    env: &mut Env<'_, Msg>,
    copy: Copy,
    answer: &Result<String, ClipboardError>,
) {
    clear(env);
    let confirmed = answer.as_ref().is_ok_and(|read| *read == *copy.text);
    let alive = env.runtime.generation(&copy.life.id) == Some(copy.life.generation);
    if confirmed && alive && env.ui_timers.arm_copied(env.host) {
        env.runtime.set_copied(&copy.life.id, true);
        env.host.request_redraw();
        env.input.copied.shown = Some(copy);
    }
}

/// Bỏ tick và hẹn của nó.
pub(crate) fn clear<Msg>(env: &mut Env<'_, Msg>) {
    let Some(copy) = env.input.copied.shown.take() else {
        return;
    };
    env.ui_timers.cancel_copied(env.host);
    // Nút đã sang đời khác thì state mới của nó vốn không có tick.
    if env.runtime.set_copied(&copy.life.id, false) {
        env.host.request_redraw();
    }
}

/// Chạy lại trên engine mới: hẹn cũ đã mất cùng engine cũ, nên không huỷ gì ở host.
pub(crate) fn forget(runtime: &mut UiRuntime, input: &mut InputState) {
    if let Some(copy) = std::mem::take(&mut input.copied).shown {
        runtime.set_copied(&copy.life.id, false);
    }
}

/// Cuối mỗi sự kiện và ngay trước khi vẽ: bỏ tick khi nút của nó không còn, hay nay chép chữ khác.
pub(crate) fn sync<Msg>(env: &mut Env<'_, Msg>, exited: bool) {
    let Some(copy) = &env.input.copied.shown else {
        return;
    };
    let same_life = env.runtime.generation(&copy.life.id) == Some(copy.life.generation);
    let same_text = env
        .index
        .node(&copy.life.id)
        .and_then(|node| node.copies.as_deref())
        .is_some_and(|now| now.starts_with(&*copy.text));
    if exited || !same_life || !same_text {
        clear(env);
    }
}
