//! Mọi lời gọi Win32 của việc mở tệp, bọc thành một hàm an toàn (ADR 0029 QĐ-5). Một trong năm tệp `unsafe` của bản Windows; bốn tệp
//! kia là `win32.rs` của `platform/tray/windows`, `platform/instance/windows`, `platform/clipboard_windows` và `platform/file_dialog/windows`.
//!
//! Không con trỏ nào ra khỏi tệp này.

#![deny(
    clippy::undocumented_unsafe_blocks,
    clippy::multiple_unsafe_ops_per_block
)]

use std::marker::PhantomData;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{GetLastError, RPC_E_CHANGED_MODE};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    ILFree, SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    SHParseDisplayName, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// COM đang bật trên luồng này, tới khi bị thả. Con trỏ trong `PhantomData` giữ nó ở đúng luồng đó.
struct Com(PhantomData<*const ()>);

impl Com {
    /// `None`: luồng đã bật COM kiểu khác. Shell vẫn dùng được, và không phải ta tắt nó.
    fn start() -> Result<Option<Self>, i32> {
        let mode = (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32;
        // SAFETY: tham số đầu bắt buộc null; cờ là hằng của hàm này.
        let result = unsafe { CoInitializeEx(null(), mode) };
        match result {
            RPC_E_CHANGED_MODE => Ok(None),
            failed if failed < 0 => Err(failed),
            _ => Ok(Some(Self(PhantomData))),
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: đi cặp với đúng một `CoInitializeEx` đã thành công trên luồng này; kiểu không `Send` nên không thả ở luồng khác.
        unsafe { CoUninitialize() };
    }
}

/// Một mục của shell, một chủ.
struct Item(*mut ITEMIDLIST);

impl Item {
    /// `path` có số 0 ở cuối.
    fn parse(path: &[u16]) -> Result<Self, i32> {
        debug_assert_eq!(path.last(), Some(&0));
        let mut item = null_mut();
        // SAFETY: `path` có số 0 ở cuối và sống hết lời gọi; `item` là chỗ ghi hợp lệ; ngữ cảnh và chỗ ghi thuộc tính được phép null
        // khi không hỏi thuộc tính nào.
        let result =
            unsafe { SHParseDisplayName(path.as_ptr(), null_mut(), &mut item, 0, null_mut()) };
        if result < 0 {
            Err(result)
        } else {
            Ok(Self(item))
        }
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        // SAFETY: con trỏ do `SHParseDisplayName` cấp, chỉ kiểu này giữ nó, nên chỉ giải phóng một lần; hàm nhận cả null.
        unsafe { ILFree(self.0) };
    }
}

fn terminated(text: &[u16]) -> Vec<u16> {
    text.iter().copied().chain([0]).collect()
}

/// Mở `file` như khi người dùng bấm đúp vào nó. Lỗi là mã của Win32 hay một `HRESULT`. Chặn luồng gọi nó, kể cả khi Windows hỏi
/// người dùng.
///
/// Shell nhận một mục (PIDL) chứ không phải chữ: nó không tìm tệp khác tên gần giống (`a` thành `a.exe`), và mở được đường dẫn dài hơn
/// 260 đơn vị. `file` là một đường dẫn tuyệt đối hay một địa chỉ `http`, `https`; `rules.rs` lo việc đó.
pub(super) fn open(file: &[u16], folder: Option<&[u16]>) -> Result<(), i32> {
    // Khai trước `item`, nên bị thả sau nó.
    let _com = Com::start()?;
    let item = Item::parse(&terminated(file))?;
    let folder = folder.map(terminated);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // Luồng này kết thúc ngay sau lời gọi, nên phải xong hẳn trong lời gọi; lỗi trả về chứ không hiện hộp báo.
        fMask: SEE_MASK_IDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpDirectory: folder.as_ref().map_or(null(), |folder| folder.as_ptr()),
        nShow: SW_SHOWNORMAL,
        lpIDList: item.0.cast(),
        ..Default::default()
    };
    // SAFETY: `info` đủ cỡ đã khai và mọi trường không dùng là 0; `folder` có số 0 ở cuối; nó và `item` sống hết lời gọi.
    let opened = unsafe { ShellExecuteExW(&mut info) };
    if opened != 0 {
        return Ok(());
    }
    // SAFETY: hàm chỉ đọc mã lỗi của luồng này. Gọi ngay sau `ShellExecuteExW`, trước mọi lời gọi khác.
    Err(unsafe { GetLastError() } as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shell thật đọc được địa chỉ thành một mục. Chỉ đọc: không có gì được mở.
    #[test]
    fn the_shell_reads_a_web_address() {
        let _com = Com::start().unwrap();
        for url in ["https://example.com/a?b=c#d", "HTTP://example.com"] {
            let units: Vec<u16> = url.encode_utf16().collect();
            assert!(Item::parse(&terminated(&units)).is_ok(), "{url}");
        }
    }
}
