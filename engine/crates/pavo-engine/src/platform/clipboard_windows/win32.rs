//! Mọi lời gọi Win32 của clipboard, bọc thành hàm an toàn (ADR 0030). Một trong năm tệp `unsafe` của bản Windows; bốn tệp kia là
//! `win32.rs` của `platform/tray/windows`, `platform/instance/windows`, `platform/open_file/windows` và `platform/file_dialog/windows`.
//!
//! Không handle hay con trỏ nào ra khỏi tệp này. Hai loại khối nhớ, hai chủ: khối đọc được là của clipboard, không bao giờ giải phóng ở
//! đây; khối sắp ghi là của [`Memory`], tới khi clipboard nhận nó.

#![deny(
    clippy::undocumented_unsafe_blocks,
    clippy::multiple_unsafe_ops_per_block
)]

use std::cell::Cell;
use std::io;
use std::marker::PhantomData;
use std::ptr::{NonNull, null_mut};
use std::slice;

use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL};
use windows_sys::Win32::Security::{ImpersonateAnonymousToken, RevertToSelf};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Ole::{CF_DIBV5, CF_HDROP, CF_UNICODETEXT};
use windows_sys::Win32::System::Threading::GetCurrentThread;
use windows_sys::Win32::UI::Shell::DragQueryFileW;
use windows_sys::w;

use super::{Ask, Data, Open, is_whole_list};

thread_local! {
    /// Luồng này đang giữ một [`Clipboard`].
    static OPEN: Cell<bool> = const { Cell::new(false) };
}

/// Clipboard đang mở trên luồng này, tới khi bị thả. Con trỏ trong `PhantomData` giữ nó ở đúng luồng đó.
pub(super) struct Clipboard(PhantomData<*const ()>);

impl Clipboard {
    /// Mở một lần, không chờ. Mỗi luồng chỉ giữ được một cái: Windows có thể cho cùng luồng mở lần nữa, và khi đó thả cái này sẽ đóng
    /// clipboard trong lúc cái kia còn đọc.
    pub(super) fn open() -> io::Result<Self> {
        if OPEN.get() {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        // SAFETY: hàm được phép nhận cửa sổ null; khi đó clipboard gắn với luồng này.
        if unsafe { OpenClipboard(null_mut()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        OPEN.set(true);
        Ok(Self(PhantomData))
    }

    /// Khối nhớ của `data`. Nó thuộc về clipboard và còn đó tới khi clipboard đóng hay bị thay; [`Locked`] mượn `self` để giữ điều này.
    fn memory(&self, data: Data) -> io::Result<Locked<'_>> {
        let format = format(data)?;
        // SAFETY: hàm chỉ nhận một số; clipboard đang mở trên luồng này (`self`). Kết quả null được xét ngay dưới.
        let memory = unsafe { GetClipboardData(format) };
        if memory.is_null() {
            return Err(io::Error::last_os_error());
        }
        Locked::new(memory)
    }

    /// Đặt một khối mới lên clipboard; `clear` thì bỏ mọi nội dung cũ trước, sau khi khối mới đã sẵn sàng.
    pub(super) fn put(
        &mut self,
        data: Data,
        len: usize,
        clear: bool,
        fill: impl FnOnce(&mut [u8]),
    ) -> io::Result<()> {
        let format = format(data)?;
        let mut memory = Memory::new(len)?;
        memory.fill(fill)?;
        if clear {
            // Thất bại thì vẫn đặt khối mới, như `clipboard-win`: nó thay nội dung cùng loại, và chính lời gọi dưới báo lỗi nếu có.
            // SAFETY: không tham số; clipboard đang mở trên luồng này. `&mut self` nên không còn ai mượn khối cũ.
            unsafe { EmptyClipboard() };
        }
        // SAFETY: clipboard đang mở trên luồng này; `memory` là khối dời được do `GlobalAlloc` cấp, đã hết khoá, và `&mut self` nên không
        // còn ai mượn khối cùng loại mà lời gọi này thay.
        let placed = unsafe { SetClipboardData(format, memory.0) };
        if placed.is_null() {
            // Khối vẫn là của ta: `memory` bị thả ở đây và giải phóng nó, sau khi mã lỗi đã được đọc.
            return Err(io::Error::last_os_error());
        }
        // Khối nay là của Windows: không được giải phóng.
        std::mem::forget(memory);
        Ok(())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // Ngăn Windows giữ lại token của tiến trình có quyền cao (crbug.com/441834), như `clipboard-win`.
        let _anonymous = Anonymous::start();
        // Thất bại thì không còn cách nào khác để đóng.
        // SAFETY: không tham số; đi cặp với đúng một `OpenClipboard` đã thành công trên luồng này.
        unsafe { CloseClipboard() };
        OPEN.set(false);
    }
}

impl Open for Clipboard {
    fn bytes<R>(&self, data: Data, read: impl FnOnce(&[u8]) -> R) -> io::Result<R> {
        Ok(read(self.memory(data)?.bytes()))
    }

    fn files<R>(&self, read: impl FnOnce(Ask<'_>) -> R) -> io::Result<R> {
        let list = self.memory(Data::Files)?;
        if !is_whole_list(list.bytes()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(read(&|file, out| {
            let room = u32::try_from(out.len()).unwrap_or(u32::MAX);
            // Ô trống phải là null: đó là cách hỏi độ dài.
            let target = if room == 0 {
                null_mut()
            } else {
                out.as_mut_ptr()
            };
            // SAFETY: khối là một `CF_HDROP` đang khoá (`list`), và danh sách kết thúc bên trong nó; `target` là null, hoặc có chỗ cho
            // `room` đơn vị. Chỉ số quá lớn thì hàm trả 0.
            unsafe { DragQueryFileW(list.memory, file, target, room) }
        }))
    }

    fn replace(&mut self, data: Data, len: usize, fill: impl FnOnce(&mut [u8])) -> io::Result<()> {
        self.put(data, len, true, fill)
    }
}

/// Số hiệu của định dạng. Chỉ những loại mà dữ liệu là một khối nhớ toàn cục, không phải handle của GDI.
fn format(data: Data) -> io::Result<u32> {
    match data {
        Data::Text => Ok(CF_UNICODETEXT.into()),
        Data::Files => Ok(CF_HDROP.into()),
        Data::DibV5 => Ok(CF_DIBV5.into()),
        Data::Png => {
            // SAFETY: tên là hằng UTF-16 có số 0 ở cuối.
            match unsafe { RegisterClipboardFormatW(w!("PNG")) } {
                0 => Err(io::Error::last_os_error()),
                format => Ok(format),
            }
        }
    }
}

/// Một khối nhớ toàn cục đang khoá, mượn từ chủ của nó.
struct Locked<'a> {
    memory: HGLOBAL,
    start: NonNull<u8>,
    _owner: PhantomData<&'a ()>,
}

impl Locked<'_> {
    /// `memory` là một khối còn sống; bên gọi chọn thời hạn mượn không dài hơn nó.
    fn new(memory: HGLOBAL) -> io::Result<Self> {
        // SAFETY: `memory` là một khối toàn cục còn sống, từ `GetClipboardData` với một định dạng của `format`, hay từ `GlobalAlloc`.
        let start = unsafe { GlobalLock(memory) };
        let start = NonNull::new(start.cast()).ok_or_else(io::Error::last_os_error)?;
        Ok(Self {
            memory,
            start,
            _owner: PhantomData,
        })
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: khối còn sống và đang khoá (`self`). Thất bại thì hàm trả 0, tức một lát rỗng.
        let len = unsafe { GlobalSize(self.memory) };
        // SAFETY: `start` không null và trỏ tới `len` byte của khối, còn khoá suốt thời hạn mượn `self`. Không ai ghi vào khối trong lúc
        // đó: clipboard do luồng này giữ, và thay nội dung cần `&mut Clipboard`. `u8` không đòi căn lề.
        unsafe { slice::from_raw_parts(self.start.as_ptr(), len) }
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // Trả 0 là bình thường khi hết khoá; lỗi thật thì không có gì để làm thêm.
        // SAFETY: đi cặp với đúng một `GlobalLock` đã thành công, và khối còn sống.
        unsafe { GlobalUnlock(self.memory) };
    }
}

/// Một khối nhớ toàn cục của ta, một chủ.
struct Memory(HGLOBAL, usize);

impl Memory {
    /// Khối dời được, như `SetClipboardData` đòi, toàn số 0.
    fn new(len: usize) -> io::Result<Self> {
        // SAFETY: hàm chỉ nhận cờ và cỡ; kết quả null được xét ngay dưới.
        let memory = unsafe { GlobalAlloc(GHND, len) };
        if memory.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(memory, len))
    }

    /// Khoá khối, để `fill` ghi, rồi mở khoá.
    fn fill(&mut self, fill: impl FnOnce(&mut [u8])) -> io::Result<()> {
        let locked = Locked::new(self.0)?;
        // SAFETY: `start` không null và trỏ tới ít nhất `self.1` byte, đã là số 0 từ lúc cấp, còn khoá tới hết hàm; `&mut self` nên đây là
        // tham chiếu duy nhất. `u8` không đòi căn lề.
        fill(unsafe { slice::from_raw_parts_mut(locked.start.as_ptr(), self.1) });
        Ok(())
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: khối do `GlobalAlloc` cấp, chỉ kiểu này giữ nó, và khối mà Windows đã nhận thì không tới đây (`mem::forget`).
        unsafe { GlobalFree(self.0) };
    }
}

/// Luồng này đang mang danh tính vô danh, tới khi bị thả.
struct Anonymous;

impl Anonymous {
    /// `None`: Windows không cho; clipboard vẫn được đóng với danh tính sẵn có.
    fn start() -> Option<Self> {
        // SAFETY: không tham số; trả một handle giả, không phải đóng.
        let thread = unsafe { GetCurrentThread() };
        // SAFETY: `thread` là handle của chính luồng này, có đủ quyền.
        let started = unsafe { ImpersonateAnonymousToken(thread) };
        (started != 0).then_some(Self)
    }
}

impl Drop for Anonymous {
    fn drop(&mut self) {
        // Thất bại thì luồng ở lại với ít quyền hơn, không phải nhiều hơn; `clipboard-win` cũng bỏ qua.
        // SAFETY: không tham số; đi cặp với `ImpersonateAnonymousToken` đã thành công trên luồng này.
        unsafe { RevertToSelf() };
    }
}

/// Không chạm clipboard, nên chạy cùng mọi test khác.
#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Memory::GlobalFlags;

    use super::*;

    /// Phần của `GlobalFlags` đếm số lần khoá; `windows-sys` để nó sau một feature khác.
    const GMEM_LOCKCOUNT: u32 = 0xFF;

    fn locks(memory: &Memory) -> u32 {
        // SAFETY: khối còn sống (`memory`).
        unsafe { GlobalFlags(memory.0) & GMEM_LOCKCOUNT }
    }

    #[test]
    fn a_block_keeps_what_was_written_and_is_unlocked_afterwards() {
        let mut memory = Memory::new(5).unwrap();
        memory
            .fill(|out| {
                assert_eq!(out, [0; 5]);
                out.copy_from_slice(b"abcde");
            })
            .unwrap();
        assert_eq!(locks(&memory), 0);
        let locked = Locked::new(memory.0).unwrap();
        assert_eq!(locks(&memory), 1);
        assert!(locked.bytes().starts_with(b"abcde"));
        drop(locked);
        assert_eq!(locks(&memory), 0);
    }

    #[test]
    fn a_panic_while_writing_leaves_the_block_unlocked() {
        let mut memory = Memory::new(1).unwrap();
        let wrote = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            memory.fill(|_| panic!("on purpose"))
        }));
        assert!(wrote.is_err());
        assert_eq!(locks(&memory), 0);
    }

    #[test]
    fn a_block_larger_than_the_address_space_is_an_error() {
        assert!(Memory::new(usize::MAX / 2).is_err());
    }
}
