//! Mọi lời gọi Win32 của phần một bản chạy, bọc thành hàm an toàn (ADR 0027 QĐ-4). Một trong năm tệp `unsafe` của bản Windows; bốn tệp kia là
//! `win32.rs` của `platform/tray/windows`, `platform/open_file/windows`, `platform/clipboard_windows` và `platform/file_dialog/windows`.
//!
//! Không handle thô hay con trỏ nào ra khỏi tệp này: handle nằm trong [`OwnedHandle`] hoặc [`File`], bộ nhớ mà Windows cấp nằm trong
//! [`Local`].

#![deny(
    clippy::undocumented_unsafe_blocks,
    clippy::multiple_unsafe_ops_per_block
)]

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
    TokenElevation, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientSessionId, GetNamedPipeServerProcessId,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, PeekNamedPipe,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

/// Cờ mở ống: đầu kia chỉ được hỏi ta là ai.
pub(super) const IDENTIFICATION: u32 = SECURITY_IDENTIFICATION;

/// Bộ đệm nhận của ống. Thông điệp dài hơn thì bên gửi đợi bên nhận đọc bớt.
const INPUT: u32 = 64 * 1024;
/// Bộ đệm trả lời: thừa cho đúng một byte, nên ghi nó không bao giờ đợi.
const OUTPUT: u32 = 64;

/// Bộ nhớ do `LocalAlloc` cấp, một chủ.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: con trỏ do một hàm Win32 trả về với lời dặn giải phóng bằng `LocalFree`; chỉ kiểu này giữ nó, nên chỉ giải phóng
        // một lần.
        unsafe { LocalFree(self.0) };
    }
}

/// Mô tả an ninh cho một đối tượng sắp tạo.
pub(super) struct Security(Local);

impl Security {
    pub(super) fn from_sddl(sddl: &str) -> io::Result<Self> {
        let sddl = wide(sddl);
        let mut descriptor = null_mut();
        // SAFETY: `sddl` là UTF-16 có số 0 ở cuối và sống hết lời gọi; `descriptor` là chỗ ghi hợp lệ; cỡ trả về được phép null.
        let made = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        };
        check(made)?;
        Ok(Self(Local(descriptor)))
    }

    /// Chỉ dùng khi `self` còn sống: kết quả trỏ vào nó. Handle tạo ra không truyền cho tiến trình con.
    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: 0,
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// `BOOL` của Win32: 0 là lỗi, và mã lỗi phải đọc ngay.
fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Tạo mutex `name`; `None` khi nó đã có. Không ai chờ hay chiếm mutex này: nó có mặt là đủ.
pub(super) fn create_mutex(name: &str, security: &Security) -> io::Result<Option<OwnedHandle>> {
    let name = wide(name);
    let attributes = security.attributes();
    // SAFETY: `name` có số 0 ở cuối; `attributes` và mô tả an ninh mà nó trỏ tới sống hết lời gọi.
    let handle = unsafe { CreateMutexW(&attributes, 0, name.as_ptr()) };
    // SAFETY: hàm chỉ đọc mã lỗi của luồng này. Gọi ngay sau `CreateMutexW`, trước mọi lời gọi khác.
    let error = unsafe { GetLastError() };
    if handle.is_null() {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    // SAFETY: `handle` vừa được tạo, khác null, và chưa ai khác giữ.
    let mutex = unsafe { OwnedHandle::from_raw_handle(handle) };
    Ok((error != ERROR_ALREADY_EXISTS).then_some(mutex))
}

/// Tạo một đầu nghe của ống `name`. Với `only`, lỗi khi ống đã có.
pub(super) fn create_pipe(name: &str, only: bool, security: &Security) -> io::Result<File> {
    let name = wide(name);
    let attributes = security.attributes();
    let first = if only {
        FILE_FLAG_FIRST_PIPE_INSTANCE
    } else {
        0
    };
    // SAFETY: `name` có số 0 ở cuối; `attributes` và mô tả an ninh mà nó trỏ tới sống hết lời gọi; các cờ là hằng của hàm này.
    let handle = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | first,
            PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            OUTPUT,
            INPUT,
            0,
            &attributes,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `handle` vừa được tạo, hợp lệ, và chưa ai khác giữ. Ống đồng bộ, nên đọc ghi như tệp được.
    Ok(unsafe { File::from_raw_handle(handle) })
}

/// Đợi một bên nối vào `pipe`.
pub(super) fn wait_for_client(pipe: &File) -> io::Result<()> {
    // SAFETY: handle sống nhờ `pipe`; ống đồng bộ nên `OVERLAPPED` được phép null.
    let connected = check(unsafe { ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) });
    match connected {
        // Bên kia nối trước khi ta kịp đợi.
        Err(error) if error.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) => Ok(()),
        other => other,
    }
}

/// Số byte đọc được ngay. Lỗi khi bên kia đã đóng và không còn gì để đọc.
pub(super) fn available(pipe: &File) -> io::Result<usize> {
    let mut count = 0;
    // SAFETY: handle sống nhờ `pipe`; không đọc dữ liệu nên bộ đệm null với cỡ 0; `count` là chỗ ghi hợp lệ, hai chỗ kia được phép null.
    check(unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            &mut count,
            null_mut(),
        )
    })?;
    Ok(count as usize)
}

/// Phiên của bên đã nối vào `pipe`.
pub(super) fn client_session(pipe: &File) -> io::Result<u32> {
    let mut session = 0;
    // SAFETY: handle sống nhờ `pipe`; `session` là chỗ ghi hợp lệ.
    check(unsafe { GetNamedPipeClientSessionId(pipe.as_raw_handle(), &mut session) })?;
    Ok(session)
}

/// Tiến trình đã dựng ống mà `pipe` nối tới.
pub(super) fn server_of(pipe: &File) -> io::Result<u32> {
    let mut process = 0;
    // SAFETY: handle sống nhờ `pipe`; `process` là chỗ ghi hợp lệ.
    check(unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut process) })?;
    Ok(process)
}

pub(super) fn session_of(process: u32) -> io::Result<u32> {
    let mut session = 0;
    // SAFETY: hàm nhận mọi số tiến trình; `session` là chỗ ghi hợp lệ.
    check(unsafe { ProcessIdToSessionId(process, &mut session) })?;
    Ok(session)
}

/// Cho tiến trình đó đưa cửa sổ của nó lên trước. Windows từ chối thì thôi: cửa sổ chỉ nháy ở thanh tác vụ.
pub(super) fn allow_foreground(process: u32) {
    // SAFETY: hàm nhận mọi số tiến trình và không đụng tới bộ nhớ của ta.
    unsafe { AllowSetForegroundWindow(process) };
}

/// Thẻ quyền của một tiến trình, chỉ để hỏi.
fn token_of(process: u32) -> io::Result<OwnedHandle> {
    // SAFETY: hàm nhận mọi số tiến trình; trả null khi lỗi.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `handle` vừa được mở, khác null, và chưa ai khác giữ.
    let process = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut token = null_mut();
    // SAFETY: handle sống nhờ `process`; `token` là chỗ ghi hợp lệ.
    check(unsafe { OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut token) })?;
    // SAFETY: `token` vừa được mở, và chưa ai khác giữ.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

/// SID của người dùng chạy tiến trình đó, dạng chữ.
pub(super) fn user_of(process: u32) -> io::Result<String> {
    let token = token_of(process)?;
    let mut size = 0;
    // SAFETY: cỡ 0 với bộ đệm null là cách hỏi cỡ; hàm chỉ ghi `size`. Nó luôn trả lỗi "thiếu chỗ", nên kết quả bỏ qua.
    unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut size) };
    // `u64` để bộ đệm thẳng hàng cho `TOKEN_USER`, và không bao giờ nhỏ hơn nó.
    let words = (size as usize)
        .max(size_of::<TOKEN_USER>())
        .div_ceil(size_of::<u64>());
    let mut buffer = vec![0_u64; words];
    // SAFETY: bộ đệm dài ít nhất `size` byte và ghi được; `size` là chỗ ghi hợp lệ.
    check(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    })?;
    // SAFETY: lời gọi trên thành công nên đầu bộ đệm là một `TOKEN_USER`; bộ đệm đủ dài và thẳng hàng cho nó.
    let sid = unsafe { buffer.as_ptr().cast::<TOKEN_USER>().read() }
        .User
        .Sid;
    let mut text = null_mut();
    // SAFETY: `sid` trỏ vào `buffer`, còn sống; `text` là chỗ ghi hợp lệ.
    check(unsafe { ConvertSidToStringSidW(sid, &mut text) })?;
    let text = Local(text.cast());
    let start = text.0.cast::<u16>().cast_const();
    let mut units = Vec::new();
    loop {
        // SAFETY: chuỗi có số 0 ở cuối, và vòng này dừng ở đó, nên vị trí đang tính còn trong chuỗi.
        let at = unsafe { start.add(units.len()) };
        // SAFETY: `at` nằm trong chuỗi, thẳng hàng, và `text` còn giữ bộ nhớ.
        let unit = unsafe { at.read() };
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    String::from_utf16(&units).map_err(|_| io::ErrorKind::InvalidData.into())
}

pub(super) fn user_of_this_process() -> io::Result<String> {
    user_of(std::process::id())
}

/// Tiến trình này có chạy bằng quyền quản trị đã nâng không.
pub(super) fn is_elevated() -> io::Result<bool> {
    let token = token_of(std::process::id())?;
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut size = 0;
    // SAFETY: `elevation` là bộ đệm đúng kiểu và đúng cỡ của loại thông tin này; `size` là chỗ ghi hợp lệ.
    check(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            (&raw mut elevation).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )
    })?;
    Ok(elevation.TokenIsElevated != 0)
}
