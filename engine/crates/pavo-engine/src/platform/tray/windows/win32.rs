//! Mọi lời gọi Win32 của khay, bọc thành hàm an toàn. Một trong bốn tệp của engine được có `unsafe` (ADR 0024 QĐ-3).
//!
//! S1 đến S9 trong comment là các điều kiện an toàn ở QĐ-3 của ADR. Ba điều giữ cho cả tệp:
//!
//! - **Handle không ra khỏi tệp này (S2).** Cửa sổ, icon và menu là kiểu tự dọn, một chủ, giữ con trỏ thô nên không `Send` (S3).
//! - **Số hiệu cửa sổ nằm ở hai chỗ:** `LOCAL` của luồng khay, và [`Wake`] sau một khoá cho luồng khác (S4). Chỉ luồng khay huỷ được cửa sổ
//!   (luật của `DestroyWindow`), và `WM_DESTROY` xoá cả hai chỗ. Vì vậy số hiệu khác null đọc từ `LOCAL` luôn là cửa sổ còn sống.
//! - **Windows gọi lại [`window_proc`] ngay trong lúc ta gọi nó (S5).** Không khoá hay `RefCell` nào mà hàm đó dùng được giữ qua một lời gọi
//!   Win32, trừ khoá của [`Wake`] quanh `PostMessageW`, hàm chỉ xếp thông điệp vào hàng.

#![deny(
    clippy::undocumented_unsafe_blocks,
    clippy::multiple_unsafe_ops_per_block
)]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::panic::catch_unwind;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, Thread};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, S_OK, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
#[cfg(feature = "notifications")]
use windows_sys::Win32::UI::Shell::{
    NIF_INFO, NIIF_NONE, NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CW_USEDEFAULT, ChangeWindowMessageFilterEx, CreateIcon, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW,
    GetCursorPos, GetMessageW, HICON, HMENU, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG,
    MSGFLT_ALLOW, PM_REMOVE, PeekMessageW, PostMessageW, RegisterClassExW, RegisterWindowMessageW,
    SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TrackPopupMenu, WM_APP,
    WM_CLOSE, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_QUIT, WM_RBUTTONUP,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    WS_OVERLAPPED,
};
#[cfg(feature = "notifications")]
use windows_sys::Win32::UI::WindowsAndMessaging::{IDI_APPLICATION, LoadIconW};

use super::super::rules::{Press, WakeFlags, icon_bits};
#[cfg(feature = "notifications")]
use crate::platform::notification::Balloon;

/// Thông điệp riêng của cửa sổ ẩn: đánh thức, và chuột trên icon.
const WM_WAKE: u32 = WM_APP + 1;
const WM_ICON: u32 = WM_APP + 2;
/// Mỗi cửa sổ chỉ có một icon, trừ cửa sổ của luồng thông báo: ở đó người gọi đặt số.
const ICON_ID: u32 = 1;
/// Cạnh lớn nhất của icon, bằng luật của `WindowConfig::with_icon`.
const MAX_ICON_EDGE: u32 = 256;
/// Số thông điệp xử lý giữa hai lần chạy `future`. Có hạn, vì `WM_PAINT` không ai vẽ thì tới mãi.
const PENDING_LIMIT: usize = 64;

/// `text` dạng UTF-16 có số 0 ở cuối (S7).
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Đánh thức luồng khay từ luồng bất kỳ.
struct Wake {
    state: Mutex<WakeState>,
    /// Dùng khi không còn cửa sổ để gửi thông điệp.
    thread: Thread,
}

struct WakeState {
    /// Số hiệu cửa sổ, 0 là không có. Chỉ dùng cho `PostMessageW`, khi giữ khoá này (S4).
    window: usize,
    flags: WakeFlags,
}

impl Wake {
    fn lock(&self) -> MutexGuard<'_, WakeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Từ khi hàm này trả về, không luồng nào gửi tới số hiệu cũ nữa (S4).
    fn forget_window(&self) {
        self.lock().window = 0;
    }
}

impl std::task::Wake for Wake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let mut state = self.lock();
        let WakeState { window, flags } = &mut *state;
        flags.wake(|| *window != 0 && post(*window as HWND, WM_WAKE));
        drop(state);
        self.thread.unpark();
    }
}

/// Xếp một thông điệp không tham số vào hàng của cửa sổ, hay của luồng đang chạy nếu `window` là null. `false` là không gửi được (hàng đầy, cửa sổ đã mất): người gọi quyết (S9).
fn post(window: HWND, message: u32) -> bool {
    #[cfg(test)]
    testing::POSTS.set(testing::POSTS.get() + 1);
    #[cfg(test)]
    if testing::post_must_fail() {
        return false;
    }
    // SAFETY: hàm không đọc bộ nhớ nào của ta: hai tham số là 0, và số hiệu cửa sổ sai chỉ làm nó trả 0. Người gọi bảo đảm số hiệu chưa
    // bị dùng lại: `Wake` giữ khoá mà `forget_window` cần (S4), chỗ khác gọi trên chính luồng khay.
    unsafe { PostMessageW(window, message, 0, 0) != 0 }
}

/// Trạng thái của cửa sổ ẩn. Mỗi khay có luồng riêng, và Windows gọi [`window_proc`] trên luồng đã tạo cửa sổ.
struct Local {
    /// Null khi chưa có hay đã huỷ.
    window: Cell<HWND>,
    wake: RefCell<Option<Arc<Wake>>>,
    /// Vì sao khay không dùng được cửa sổ nữa.
    problem: Cell<Option<&'static str>>,
    /// Số của thông điệp `TaskbarCreated`, 0 là không đăng ký được.
    taskbar_created: Cell<u32>,
    explorer_started: Cell<bool>,
    presses: RefCell<VecDeque<Press>>,
    /// Tin về bong bóng, kèm số icon của nó.
    #[cfg(feature = "notifications")]
    balloons: RefCell<VecDeque<(u32, Balloon)>>,
}

thread_local! {
    static LOCAL: Local = const {
        Local {
            window: Cell::new(null_mut()),
            wake: RefCell::new(None),
            problem: Cell::new(None),
            taskbar_created: Cell::new(0),
            explorer_started: Cell::new(false),
            presses: RefCell::new(VecDeque::new()),
            #[cfg(feature = "notifications")]
            balloons: RefCell::new(VecDeque::new()),
        }
    };
}

impl Local {
    fn wake(&self) {
        // Chép ra trước khi gọi: không giữ `RefCell` qua lời gọi Win32 (S5).
        let wake = self.wake.borrow().clone();
        if let Some(wake) = wake {
            std::task::Wake::wake(wake);
        }
    }

    /// Cửa sổ không dùng được nữa. Từ đây lời đánh thức đi qua `Thread::unpark`.
    fn lose(&self, problem: &'static str) {
        if self.problem.get().is_none() {
            self.problem.set(Some(problem));
        }
        let wake = self.wake.borrow().clone();
        if let Some(wake) = wake {
            wake.forget_window();
        }
    }

    /// `Some` là đã xử lý xong; `None` thì để `DefWindowProcW` làm.
    fn on_message(
        &self,
        window: HWND,
        message: u32,
        #[cfg_attr(not(feature = "notifications"), allow(unused_variables))] wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            #[cfg(test)]
            testing::WM_DESTROY_INSIDE => {
                testing::destroy_window();
                Some(0)
            }
            // Chương trình khác gửi được `WM_CLOSE`. Khay chỉ đóng khi ứng dụng thả `Tray`.
            WM_CLOSE => Some(0),
            // Ta tự huỷ thì `window` đã được xoá trước, nên đây là ai khác huỷ.
            WM_DESTROY if window == self.window.get() => {
                self.window.set(null_mut());
                self.lose("the hidden window of the tray was destroyed");
                // Hàm này có thể đang chạy bên trong `GetMessageW`, và lời gọi đó chỉ trả về khi hàng của luồng có thông điệp. Cửa sổ null là
                // gửi cho chính luồng này. Hỏng là hàng đã đầy: `GetMessageW` vẫn trả về (S9).
                post(null_mut(), WM_NULL);
                Some(0)
            }
            // Chỉ để `GetMessageW` trả về: dấu trong `Wake` mới là lời đánh thức.
            WM_WAKE => Some(0),
            WM_ICON => {
                // Kiểu thông điệp mặc định của khay: `wparam` là số của icon, `lparam` là tin.
                #[cfg(feature = "notifications")]
                if let Some(balloon) = balloon(lparam) {
                    let icon = u32::try_from(wparam).unwrap_or(0);
                    self.balloons.borrow_mut().push_back((icon, balloon));
                    self.wake();
                    return Some(0);
                }
                let press = match u32::try_from(lparam) {
                    Ok(WM_LBUTTONUP) => Press::LeftUp,
                    Ok(WM_LBUTTONDBLCLK) => Press::LeftDouble,
                    Ok(WM_RBUTTONUP) => Press::RightUp,
                    _ => return Some(0),
                };
                self.presses.borrow_mut().push_back(press);
                self.wake();
                Some(0)
            }
            _ if message != 0 && message == self.taskbar_created.get() => {
                self.explorer_started.set(true);
                self.wake();
                Some(0)
            }
            _ => None,
        }
    }
}

/// Tin của Explorer về bong bóng; `None` là tin khác.
#[cfg(feature = "notifications")]
fn balloon(lparam: LPARAM) -> Option<Balloon> {
    match u32::try_from(lparam) {
        Ok(NIN_BALLOONUSERCLICK) => Some(Balloon::Clicked),
        Ok(NIN_BALLOONHIDE | NIN_BALLOONTIMEOUT) => Some(Balloon::Gone),
        _ => None,
    }
}

/// Hàm xử lý của cửa sổ ẩn. Chỉ ghi nhận; hàm của ứng dụng không bao giờ chạy trong đó, và không panic nào ra ngoài (S6).
///
/// # Safety
///
/// Chỉ để Windows gọi, với tham số của một thông điệp gửi tới `window`.
unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // `try_with`: luồng đang kết thúc thì `LOCAL` có thể đã bị thả.
    let handled = catch_unwind(|| {
        LOCAL
            .try_with(|local| local.on_message(window, message, wparam, lparam))
            .ok()
            .flatten()
    });
    match handled {
        Ok(Some(result)) => result,
        // SAFETY: bốn tham số là nguyên của Windows cho đúng lần gọi này, như điều kiện của hàm này.
        Ok(None) => unsafe { DefWindowProcW(window, message, wparam, lparam) },
        Err(_) => 0,
    }
}

/// Cửa sổ ẩn của luồng khay và hàng thông điệp của nó. Mỗi luồng chỉ có một. Thả ra là huỷ.
pub(in crate::platform::tray) struct MessageWindow {
    wake: Arc<Wake>,
    /// Buộc vào luồng đã tạo (S3).
    _thread: std::marker::PhantomData<HWND>,
}

impl MessageWindow {
    /// Không tạo được cửa sổ thì vẫn trả về, và [`problem`] nói vì sao.
    pub(in crate::platform::tray) fn new() -> Self {
        // SAFETY: tham số là hằng số của Windows, và lời gọi chỉ đổi chế độ của luồng này. Bị từ chối (Windows trước bản 1703) thì trả null
        // và giữ chế độ cũ: khay vẫn chạy (S9).
        let _ = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let name = wide("TaskbarCreated");
        // SAFETY: `name` có số 0 ở cuối và sống hết lời gọi (S7). Trả 0 là hỏng: `on_message` không bao giờ so khớp số 0 (S9).
        let taskbar_created = unsafe { RegisterWindowMessageW(name.as_ptr()) };
        let window = create_window();
        let wake = Arc::new(Wake {
            state: Mutex::new(WakeState {
                window: window as usize,
                flags: WakeFlags::default(),
            }),
            thread: thread::current(),
        });
        LOCAL.with(|local| {
            local.window.set(window);
            local.wake.replace(Some(wake.clone()));
            local.problem.set(None);
            local.taskbar_created.set(taskbar_created);
            local.explorer_started.set(false);
            local.presses.take();
            #[cfg(feature = "notifications")]
            local.balloons.take();
            if window.is_null() {
                local.lose("cannot create the hidden window of the tray");
            }
        });
        if !window.is_null() && taskbar_created != 0 {
            // SAFETY: `window` vừa được tạo trên luồng này nên còn sống; con trỏ kết quả được phép là null. Hỏng thì chỉ ứng dụng chạy quyền quản
            // trị không nhận được tin: khay vẫn chạy (S9).
            let _ = unsafe {
                ChangeWindowMessageFilterEx(window, taskbar_created, MSGFLT_ALLOW, null_mut())
            };
        }
        Self {
            wake,
            _thread: std::marker::PhantomData,
        }
    }

    pub(in crate::platform::tray) fn waker(&self) -> std::task::Waker {
        self.wake.clone().into()
    }

    /// Có ai đánh thức từ lần hỏi trước không.
    pub(in crate::platform::tray) fn take_wake(&self) -> bool {
        self.wake.lock().flags.take()
    }

    /// Chờ một thông điệp rồi xử lý nó. `WM_QUIT` bị bỏ qua: khay chỉ dừng khi ứng dụng thả nó.
    pub(in crate::platform::tray) fn wait(&self) {
        let mut message = MSG::default();
        match get_message(&mut message) {
            // -1 là lỗi, không phải "tiếp tục" (S9).
            -1 => LOCAL.with(|local| local.lose("the message loop of the tray failed")),
            0 => {}
            _ => dispatch(&message),
        }
    }

    /// Xử lý những thông điệp đã có trong hàng, không chờ.
    pub(in crate::platform::tray) fn dispatch_pending(&self) {
        for _ in 0..PENDING_LIMIT {
            let mut message = MSG::default();
            // SAFETY: như `GetMessageW` ở `get_message`; `PM_REMOVE` lấy thông điệp khỏi hàng.
            let got = unsafe { PeekMessageW(&raw mut message, null_mut(), 0, 0, PM_REMOVE) };
            if got == 0 {
                return;
            }
            if message.message != WM_QUIT {
                dispatch(&message);
            }
        }
    }
}

impl Drop for MessageWindow {
    fn drop(&mut self) {
        // Xoá số hiệu dưới khoá và nhả khoá trước khi huỷ (S4). Xoá ở `LOCAL` trước để `WM_DESTROY` này không bị coi là mất cửa sổ.
        self.wake.forget_window();
        let window = LOCAL.with(|local| {
            local.wake.take();
            local.window.replace(null_mut())
        });
        if !window.is_null() {
            // SAFETY: số hiệu khác null trong `LOCAL` là cửa sổ còn sống, do luồng này tạo (kiểu này không `Send`). Không `RefCell` nào đang
            // được mượn khi `window_proc` chạy lồng bên trong (S5). Hỏng thì cửa sổ mất cùng luồng (S9).
            let _ = unsafe { DestroyWindow(window) };
        }
    }
}

/// Chờ một thông điệp. Kết quả là của `GetMessageW`: 0 là `WM_QUIT`, -1 là lỗi.
fn get_message(message: &mut MSG) -> i32 {
    #[cfg(test)]
    if testing::wait_must_fail() {
        return -1;
    }
    // SAFETY: `message` là vùng ghi được, sống hết lời gọi; cửa sổ null là mọi thông điệp của luồng này. `window_proc` có thể chạy lồng: không gì
    // của `LOCAL` đang được mượn (S5).
    unsafe { GetMessageW(message, null_mut(), 0, 0) }
}

/// Null nếu Windows từ chối.
fn create_window() -> HWND {
    // SAFETY: tên null là hỏi module của chính tệp chạy; không có con trỏ nào khác. Kết quả null thì hai lời gọi dưới vẫn nhận (S9).
    let instance = unsafe { GetModuleHandleW(null()) };
    // Hai bản engine trong một tiến trình có hai `window_proc`: tên mang địa chỉ hàm để bản này không dùng nhầm lớp cửa sổ của bản kia.
    let name = wide(&format!(
        "pavo-engine-tray-{:x}",
        window_proc as *const () as usize
    ));
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: name.as_ptr(),
        ..WNDCLASSEXW::default()
    };
    // SAFETY: `class` đúng cỡ, trường không đặt là 0 (hợp lệ: không có con trỏ chuột, nền hay menu), và `name` có số 0 ở cuối, sống hết
    // lời gọi (S7). `window_proc` là hàm tĩnh, sống bằng module.
    // Kết quả bỏ qua: từ khay thứ hai lớp đã có; hỏng thật thì `CreateWindowExW` ở dưới trả null (S9).
    let _ = unsafe { RegisterClassExW(&raw const class) };
    // Cửa sổ cấp cao nhất, không phải loại chỉ nhận thông điệp: `TaskbarCreated` chỉ được phát cho loại này. `WS_EX_TOOLWINDOW` giữ nó khỏi
    // thanh tác vụ (theo `tray-icon`). Không bao giờ hiện vì không có `WS_VISIBLE`.
    let style = WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW;
    // SAFETY: `name` như trên, cũng dùng làm tiêu đề; cửa sổ cha, menu và tham số riêng được phép là null. `window_proc` chạy lồng trong lời gọi
    // này; nó chỉ đọc `LOCAL`, và không gì của `LOCAL` đang được mượn (S5).
    unsafe {
        CreateWindowExW(
            style,
            name.as_ptr(),
            name.as_ptr(),
            WS_OVERLAPPED,
            CW_USEDEFAULT,
            0,
            CW_USEDEFAULT,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        )
    }
}

/// Đưa thông điệp tới cửa sổ của nó, có thể là cửa sổ mà hàm của ứng dụng đã tạo trên luồng này.
fn dispatch(message: &MSG) {
    // SAFETY: `message` do `GetMessageW` hay `PeekMessageW` vừa ghi. Không khoá hay `RefCell` nào đang giữ (S5). Kết quả là của hàm xử lý, không
    // phải mã lỗi.
    unsafe { DispatchMessageW(message) };
}

/// Vì sao luồng này không có cửa sổ dùng được. `None` là đang có.
pub(in crate::platform::tray) fn problem() -> Option<&'static str> {
    LOCAL.with(|local| {
        let missing = local.window.get().is_null();
        let problem = local.problem.get();
        problem.or(missing.then_some("the tray thread has no hidden window"))
    })
}

/// Cú bấm kế tiếp trên icon.
pub(in crate::platform::tray) fn next_press() -> Option<Press> {
    LOCAL.with(|local| local.presses.borrow_mut().pop_front())
}

/// Tin kế tiếp về một bong bóng, kèm số icon của nó.
#[cfg(feature = "notifications")]
pub(in crate::platform::tray) fn next_balloon() -> Option<(u32, Balloon)> {
    LOCAL.with(|local| local.balloons.borrow_mut().pop_front())
}

/// Explorer có khởi động từ lần hỏi trước không.
pub(in crate::platform::tray) fn take_explorer_started() -> bool {
    LOCAL.with(|local| local.explorer_started.take())
}

/// Ảnh của icon.
pub(in crate::platform::tray) struct Icon(HICON);

impl Icon {
    /// `None` nếu kích thước không khớp hay Windows từ chối.
    pub(in crate::platform::tray) fn new(rgba: &[u8], width: u32, height: u32) -> Option<Self> {
        let edges = 1..=MAX_ICON_EDGE;
        // S8: kiểm trước khi đưa con trỏ. Hai cạnh đã có hạn nên phép nhân không tràn.
        if !edges.contains(&width)
            || !edges.contains(&height)
            || rgba.len() != (width * height * 4) as usize
        {
            return None;
        }
        let (color, mask) = icon_bits(rgba, width as usize);
        let (width, height) = (width as i32, height as i32);
        // SAFETY: với 1 mặt phẳng, 32 bit mỗi điểm, hàm đọc `width * height * 4` byte ở `color` (bằng độ dài đã kiểm) và `height` hàng tròn 16 bit
        // ở `mask` (cách `icon_bits` dựng nó). Cả hai sống hết lời gọi; Windows chép dữ liệu. Module được phép là null.
        let icon = unsafe {
            CreateIcon(
                null_mut(),
                width,
                height,
                1,
                32,
                mask.as_ptr(),
                color.as_ptr(),
            )
        };
        (!icon.is_null()).then_some(Self(icon))
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: icon do `CreateIcon` tạo, chỉ có một chủ và chỉ huỷ ở đây. Explorer giữ bản chép riêng. Hỏng thì chỉ rò một handle (S9).
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

/// Menu bật lên của icon.
pub(in crate::platform::tray) struct Menu(HMENU);

impl Menu {
    pub(in crate::platform::tray) fn new() -> Option<Self> {
        // SAFETY: không có tham số.
        let menu = unsafe { CreatePopupMenu() };
        (!menu.is_null()).then_some(Self(menu))
    }

    /// Thêm một mục. `command` là số mà [`show_menu`] trả về; phải khác 0. `None` nếu Windows từ chối.
    pub(in crate::platform::tray) fn item(
        &mut self,
        command: u32,
        label: &str,
        enabled: bool,
        checked: bool,
    ) -> Option<()> {
        let mut flags = MF_STRING;
        if !enabled {
            flags |= MF_GRAYED;
        }
        if checked {
            flags |= MF_CHECKED;
        }
        let label = wide(label);
        // SAFETY: menu còn sống vì `self` còn. Với `MF_STRING`, con trỏ là chuỗi có số 0 ở cuối, sống hết lời gọi (S7); Windows chép nó.
        let added = unsafe { AppendMenuW(self.0, flags, command as usize, label.as_ptr()) };
        (added != 0).then_some(())
    }

    pub(in crate::platform::tray) fn separator(&mut self) -> Option<()> {
        // SAFETY: menu còn sống vì `self` còn. Với `MF_SEPARATOR` hai tham số cuối bị bỏ qua.
        let added = unsafe { AppendMenuW(self.0, MF_SEPARATOR, 0, null()) };
        (added != 0).then_some(())
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: menu do `CreatePopupMenu` tạo, chỉ có một chủ, không gắn vào cửa sổ hay menu khác, và chỉ huỷ ở đây. Nó không đang mở:
        // `show_menu` mượn nó tới khi menu đóng. Hỏng thì chỉ rò một handle (S9).
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

/// Việc với icon ở khay.
#[derive(Clone, Copy)]
pub(in crate::platform::tray) enum Request {
    Add,
    Modify,
}

/// `text` trong một trường chữ cỡ cố định: cắt cho vừa, và ô cuối luôn là số 0 (S7).
fn field<const N: usize>(text: &str) -> [u16; N] {
    let mut field = [0; N];
    for (slot, unit) in field[..N - 1].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
    field
}

/// Thêm hay sửa icon của luồng này. `false` thường là Explorer chưa chạy: người gọi chờ, không coi là lỗi (S9).
pub(in crate::platform::tray) fn notify(request: Request, icon: &Icon, tooltip: &str) -> bool {
    let window = LOCAL.with(|local| local.window.get());
    if window.is_null() {
        return false;
    }
    let data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_ICON,
        hIcon: icon.0,
        szTip: field(tooltip),
        ..NOTIFYICONDATAW::default()
    };
    let request = match request {
        Request::Add => NIM_ADD,
        Request::Modify => NIM_MODIFY,
    };
    // SAFETY: `data` đúng cỡ, sống hết lời gọi, trường không đặt là 0. Cửa sổ là của luồng này và còn sống; `icon` được mượn nên cũng vậy.
    // Hàm gửi thông điệp cho Explorer, nên `window_proc` có thể chạy lồng: không gì của `LOCAL` đang được mượn (S5).
    unsafe { Shell_NotifyIconW(request, &raw const data) != 0 }
}

/// Gỡ icon của luồng này.
pub(in crate::platform::tray) fn delete_icon() {
    // Hỏng thường là không có icon để gỡ. Cũng có thể Explorer đang bận: icon khi đó ở lại tới khi cửa sổ này mất và con trỏ chuột đi qua nó. Cả hai
    // đều bỏ qua (S9).
    let _ = delete(ICON_ID);
}

/// Gỡ icon số `id` của luồng này. `false`: Explorer không gỡ, vì bận hay vì không có icon đó.
fn delete(id: u32) -> bool {
    let window = LOCAL.with(|local| local.window.get());
    if window.is_null() {
        // Icon không còn cửa sổ thì Explorer tự bỏ.
        return true;
    }
    let data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: id,
        ..NOTIFYICONDATAW::default()
    };
    // SAFETY: như ở `notify`, không có icon hay chữ. Hỏng thì người gọi quyết (S9).
    unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const data) != 0 }
}

/// Thêm icon số `id` mang bong bóng `title`, `body`. `false`: Explorer không nhận.
#[cfg(feature = "notifications")]
pub(in crate::platform::tray) fn show_balloon(
    id: u32,
    tooltip: &str,
    title: &str,
    body: &str,
) -> bool {
    let window = LOCAL.with(|local| local.window.get());
    if window.is_null() {
        return false;
    }
    // SAFETY: module null cùng một số có sẵn của Windows, không phải con trỏ tới bộ nhớ. Icon là của hệ thống, dùng chung: không huỷ. Hỏng thì
    // trả null, và icon ở khay trống (S9).
    let icon = unsafe { LoadIconW(null_mut(), IDI_APPLICATION) };
    let data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: id,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_INFO,
        uCallbackMessage: WM_ICON,
        hIcon: icon,
        szTip: field(tooltip),
        szInfo: field(body),
        szInfoTitle: field(title),
        dwInfoFlags: NIIF_NONE,
        ..NOTIFYICONDATAW::default()
    };
    // SAFETY: như ở `notify`; icon của hệ thống sống mãi.
    unsafe { Shell_NotifyIconW(NIM_ADD, &raw const data) != 0 }
}

/// Gỡ icon của [`show_balloon`]; bong bóng mất theo. `false` như ở [`delete`].
#[cfg(feature = "notifications")]
pub(in crate::platform::tray) fn remove_balloon(id: u32) -> bool {
    delete(id)
}

/// Góc trên trái của icon, theo pixel vật lý. Không biết thì là chỗ con trỏ chuột.
fn menu_corner(window: HWND) -> (i32, i32) {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: window,
        uID: ICON_ID,
        ..NOTIFYICONIDENTIFIER::default()
    };
    let mut rect = RECT::default();
    // SAFETY: `id` đúng cỡ, `rect` ghi được, cả hai sống hết lời gọi.
    let found = unsafe { Shell_NotifyIconGetRect(&raw const id, &raw mut rect) };
    if found == S_OK {
        return (rect.left, rect.top);
    }
    let mut point = POINT::default();
    // SAFETY: `point` ghi được và sống hết lời gọi. Hỏng (màn hình đang khoá) thì `point` vẫn là (0, 0): menu mở ở góc màn hình (S9).
    let _ = unsafe { GetCursorPos(&raw mut point) };
    (point.x, point.y)
}

/// Mở menu cạnh icon và chờ nó đóng. Trả về số của mục được chọn, 0 nếu không chọn hay không mở được.
pub(in crate::platform::tray) fn show_menu(menu: &Menu) -> u32 {
    let window = LOCAL.with(|local| local.window.get());
    if window.is_null() {
        return 0;
    }
    let (x, y) = menu_corner(window);
    // SAFETY: chỉ nhận số hiệu cửa sổ, đang sống trên luồng này. Hàm có thể gọi lồng `window_proc`: không gì của `LOCAL` đang được mượn (S5).
    // Không có bước này thì bấm ra ngoài menu không đóng. Windows từ chối thì menu vẫn mở được (S9).
    let _ = unsafe { SetForegroundWindow(window) };
    let flags = TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD;
    // SAFETY: `menu` được mượn suốt lời gọi nên không ai huỷ nó khi đang mở; cửa sổ là của luồng này (cửa sổ mất giữa chừng thì Windows đóng
    // menu); vùng chừa ra được phép là null. Vòng thông điệp riêng của menu gọi `window_proc`: không gì của `LOCAL` đang được mượn (S5).
    let command = unsafe { TrackPopupMenu(menu.0, flags, x, y, 0, window, null()) };
    // Đọc lại: cửa sổ có thể đã bị huỷ khi menu mở.
    let window = LOCAL.with(|local| local.window.get());
    if !window.is_null() {
        // Tài liệu của `TrackPopupMenu` đòi, để lần mở sau không tự đóng ngay. Hỏng thì chỉ mất điều đó (S9).
        post(window, WM_NULL);
    }
    // Với `TPM_RETURNCMD`, kết quả là số của mục, không phải đúng/sai.
    u32::try_from(command).unwrap_or(0)
}

/// Lời gọi Win32 chỉ test cần (ADR 0024 QĐ-3).
#[cfg(test)]
pub(in crate::platform::tray) mod testing {
    use windows_sys::Win32::System::Threading::{
        GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources,
    };
    use windows_sys::Win32::UI::HiDpi::{
        AreDpiAwarenessContextsEqual, GetThreadDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsWindow, PostQuitMessage, SendMessageW, WM_CANCELMODE,
    };

    use super::*;

    thread_local! {
        /// Số lần `post` kế tiếp trên luồng này phải hỏng.
        static FAILING_POSTS: Cell<u32> = const { Cell::new(0) };
        /// Số lần `post` đã được gọi trên luồng này.
        pub(in crate::platform::tray) static POSTS: Cell<u32> = const { Cell::new(0) };
        /// `GetMessageW` kế tiếp của luồng này phải trả -1.
        static FAILING_WAIT: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn wait_must_fail() -> bool {
        FAILING_WAIT.take()
    }

    pub(in crate::platform::tray) fn fail_next_wait() {
        FAILING_WAIT.set(true);
    }

    pub(super) fn post_must_fail() -> bool {
        let left = FAILING_POSTS.get();
        FAILING_POSTS.set(left.saturating_sub(1));
        left > 0
    }

    pub(in crate::platform::tray) fn fail_next_post() {
        FAILING_POSTS.set(1);
    }

    /// Bảo cửa sổ ẩn tự huỷ ngay trong hàm xử lý của nó.
    pub(super) const WM_DESTROY_INSIDE: u32 = WM_APP + 3;

    /// Cửa sổ ẩn của một khay, để luồng test gửi thông điệp tới. Chỉ là con số: dùng sau khi cửa sổ mất cũng không hỏng bộ nhớ.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(in crate::platform::tray) struct WindowId(usize);

    impl WindowId {
        /// Của luồng đang chạy.
        pub(in crate::platform::tray) fn current() -> Self {
            Self(LOCAL.with(|local| local.window.get()) as usize)
        }

        pub(in crate::platform::tray) fn exists(self) -> bool {
            // SAFETY: hàm chỉ tra con số, nhận mọi giá trị.
            unsafe { IsWindow(self.0 as HWND) != 0 }
        }

        /// Gửi và chờ cửa sổ xử lý xong.
        fn send(self, message: u32, lparam: LPARAM) {
            // SAFETY: mọi thông điệp test gửi (`WM_CLOSE`, `WM_CANCELMODE`, `WM_ICON`, `WM_DESTROY_INSIDE`, `TaskbarCreated`) không mang con trỏ;
            // số hiệu sai chỉ làm hàm trả 0.
            unsafe { SendMessageW(self.0 as HWND, message, 0, lparam) };
        }

        /// Đặt một thông điệp không kèm lời đánh thức vào hàng của khay.
        pub(in crate::platform::tray) fn post(self, message: u32) {
            assert!(post(self.0 as HWND, message));
        }

        pub(in crate::platform::tray) fn close(self) {
            self.send(WM_CLOSE, 0);
        }

        /// Huỷ cửa sổ trong một lời gọi mà Windows chạy ngay bên trong `GetMessageW` của khay, như khi một cửa sổ khác của ứng dụng trên
        /// luồng đó nhận `SendMessageW` rồi huỷ cửa sổ này.
        pub(in crate::platform::tray) fn destroy_inside(self) {
            self.send(WM_DESTROY_INSIDE, 0);
        }

        /// Đóng menu đang mở.
        pub(in crate::platform::tray) fn cancel_menu(self) {
            self.send(WM_CANCELMODE, 0);
        }

        /// Như Explorer báo chuột trên icon.
        pub(in crate::platform::tray) fn mouse(self, message: u32) {
            self.send(WM_ICON, message as LPARAM);
        }

        /// Như Explorer vừa khởi động lại, nhưng chỉ báo cửa sổ này.
        pub(in crate::platform::tray) fn explorer_started(self) {
            let name = wide("TaskbarCreated");
            // SAFETY: như ở `MessageWindow::new`.
            let message = unsafe { RegisterWindowMessageW(name.as_ptr()) };
            assert_ne!(message, 0);
            self.send(message, 0);
        }
    }

    /// Đặt `WM_QUIT` vào hàng của luồng đang chạy.
    pub(in crate::platform::tray) fn post_quit() {
        // SAFETY: chỉ nhận một con số.
        unsafe { PostQuitMessage(0) };
    }

    /// Huỷ cửa sổ ẩn của luồng đang chạy, như mã của ứng dụng có thể làm.
    pub(in crate::platform::tray) fn destroy_window() {
        let window = LOCAL.with(|local| local.window.get());
        // SAFETY: cửa sổ của luồng này và còn sống; null thì hàm chỉ trả 0. Không gì của `LOCAL` đang được mượn (S5).
        let destroyed = unsafe { DestroyWindow(window) };
        assert_ne!(destroyed, 0);
    }

    /// Luồng đang chạy có ở chế độ DPI mà ADR đòi không.
    pub(in crate::platform::tray) fn is_per_monitor_v2() -> bool {
        // SAFETY: không có tham số.
        let current = unsafe { GetThreadDpiAwarenessContext() };
        // SAFETY: hai tham số là giá trị của Windows, không phải con trỏ ta quản lý.
        let equal = unsafe {
            AreDpiAwarenessContextsEqual(current, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
        };
        equal != 0
    }

    /// Số handle GDI và USER của tiến trình.
    pub(in crate::platform::tray) fn handle_counts() -> [u32; 2] {
        // SAFETY: không có tham số; trả về handle giả, không cần đóng.
        let process = unsafe { GetCurrentProcess() };
        [GR_GDIOBJECTS, GR_USEROBJECTS].map(|kind| {
            // SAFETY: handle của chính tiến trình này, có đủ quyền đọc.
            unsafe { GetGuiResources(process, kind) }
        })
    }
}
