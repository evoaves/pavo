//! Mọi lời gọi COM của hộp thoại chọn tệp, bọc thành một hàm an toàn (ADR 0031 QĐ-4). Một trong năm tệp `unsafe` của bản Windows; bốn tệp kia
//! là `win32.rs` của `platform/tray/windows`, `platform/instance/windows`, `platform/open_file/windows` và `platform/clipboard_windows`.
//!
//! Không đối tượng hay con trỏ nào ra khỏi tệp này. Crate `windows` giữ số tham chiếu của từng đối tượng và trả lại khi nó bị thả.

#![deny(
    clippy::undocumented_unsafe_blocks,
    clippy::multiple_unsafe_ops_per_block
)]

use std::ffi::{OsString, c_void};
use std::marker::PhantomData;
use std::num::NonZeroIsize;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog,
    IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::{Error, Interface, PCWSTR, PWSTR, Result};

use super::{Plan, Problem};

/// COM đang chạy trên luồng này. Không `Send`: phải dừng ở đúng luồng đã khởi động nó.
struct Com(PhantomData<*const ()>);

impl Com {
    fn start() -> Result<Self> {
        // SAFETY: đối số đầu phải là null; hàm không giữ con trỏ nào. Thành công (cả `S_FALSE`) thì `Drop` gọi `CoUninitialize` đúng một lần,
        // trên cùng luồng.
        let started =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        started.ok()?;
        Ok(Self(PhantomData))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: khớp với lần khởi động thành công ở `start`, trên cùng luồng vì `Com` không `Send`. Mọi đối tượng COM của tệp này nằm trong
        // `Dialog` hay biến cục bộ sống ngắn hơn: `Dialog` mượn `Com`.
        unsafe { CoUninitialize() };
    }
}

/// Chuỗi kết thúc bằng số 0, sống lâu bằng biến giữ nó.
struct Text(Vec<u16>);

impl Text {
    fn new(text: &[u16]) -> Self {
        Self(text.iter().copied().chain([0]).collect())
    }

    /// Dùng được khi `self` còn sống.
    fn pointer(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

/// Chuỗi mà COM cấp và ta phải trả.
struct Allocated(PWSTR);

impl Allocated {
    fn read(&self) -> OsString {
        // SAFETY: con trỏ từ một lời gọi COM thành công, `path` đã xem nó khác null; kết thúc bằng số 0, và chỉ bị giải phóng ở `Drop`.
        let text = unsafe { self.0.as_wide() };
        OsString::from_wide(text)
    }
}

impl Drop for Allocated {
    fn drop(&mut self) {
        let memory: *const c_void = self.0.as_ptr().cast();
        // SAFETY: khối do COM cấp cho ta, và `Allocated` là chủ duy nhất của nó.
        unsafe { CoTaskMemFree(Some(memory)) };
    }
}

struct Dialog<'a> {
    dialog: IFileDialog,
    /// Cùng đối tượng, khi là hộp thoại mở: chỉ nó trả được nhiều mục.
    open: Option<IFileOpenDialog>,
    _com: PhantomData<&'a Com>,
}

impl<'a> Dialog<'a> {
    /// Hộp thoại đã nhận mọi lựa chọn của `plan`, chưa hiện.
    fn new(plan: &Plan, _com: &'a Com) -> Result<Self> {
        let (dialog, open) = if plan.save {
            // SAFETY: COM đang chạy trên luồng này (`_com`). Kiểu trả về quyết định mã giao diện, và lớp này có giao diện đó.
            let save = unsafe { CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER) }?;
            (save, None)
        } else {
            // SAFETY: như trên.
            let open: IFileOpenDialog =
                unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }?;
            (open.cast()?, Some(open))
        };
        let this = Self {
            dialog,
            open,
            _com: PhantomData,
        };
        this.set(plan)?;
        Ok(this)
    }

    fn set(&self, plan: &Plan) -> Result<()> {
        let dialog = &self.dialog;
        // SAFETY: đối tượng còn sống; hàm chỉ trả một số.
        let mut options = unsafe { dialog.GetOptions() }?;
        if plan.folders {
            options |= FOS_PICKFOLDERS;
        }
        if plan.many {
            options |= FOS_ALLOWMULTISELECT;
        }
        // SAFETY: đối tượng còn sống; đối số là một số.
        unsafe { dialog.SetOptions(options) }?;

        let filters: Vec<_> = plan
            .filters
            .iter()
            .map(|(name, patterns)| (Text::new(name), Text::new(patterns)))
            .collect();
        let specs: Vec<_> = filters
            .iter()
            .map(|(name, patterns)| COMDLG_FILTERSPEC {
                pszName: name.pointer(),
                pszSpec: patterns.pointer(),
            })
            .collect();
        if !specs.is_empty() {
            // SAFETY: mọi con trỏ trong `specs` trỏ vào `filters`, còn sống qua lời gọi; hộp thoại chép chúng.
            unsafe { dialog.SetFileTypes(&specs) }?;
        }
        if let Some(extension) = &plan.extension {
            let extension = Text::new(extension);
            // SAFETY: chuỗi kết thúc bằng số 0, còn sống qua lời gọi; hộp thoại chép nó.
            unsafe { dialog.SetDefaultExtension(extension.pointer()) }?;
        }
        if let Some(name) = &plan.file_name {
            let name = Text::new(name);
            // SAFETY: như trên.
            unsafe { dialog.SetFileName(name.pointer()) }?;
        }
        if let Some(title) = &plan.title {
            let title = Text::new(title);
            // SAFETY: như trên.
            unsafe { dialog.SetTitle(title.pointer()) }?;
        }
        // Thư mục không có hay không mở được thì Windows tự chọn, như tài liệu của `FileDialog::with_directory` hứa.
        if let Some(folder) = &plan.folder
            && let Ok(folder) = shell_item(folder)
        {
            // SAFETY: cả hai đối tượng còn sống; hộp thoại tự giữ thêm một tham chiếu.
            let _ = unsafe { dialog.SetFolder(&folder) };
        }
        Ok(())
    }

    /// Hiện hộp thoại và chờ. Hàm này chạy vòng thông điệp của chính nó, nên luồng không cần có sẵn.
    fn show(&self, owner: Option<NonZeroIsize>) -> Result<()> {
        let owner = owner.map(|window| HWND(window.get() as *mut c_void));
        // SAFETY: đối tượng còn sống. Số hiệu cửa sổ không bị đọc như con trỏ: cửa sổ đã huỷ thì Windows báo lỗi.
        unsafe { self.dialog.Show(owner) }
    }

    /// Các mục đã chọn. Chỉ gọi sau khi `show` thành công.
    fn items(&self) -> Result<Vec<IShellItem>> {
        let Some(open) = &self.open else {
            // SAFETY: đối tượng còn sống; kết quả là một tham chiếu của ta.
            return Ok(vec![unsafe { self.dialog.GetResult() }?]);
        };
        // SAFETY: như trên.
        let items = unsafe { open.GetResults() }?;
        // SAFETY: đối tượng còn sống; hàm chỉ trả một số.
        let count = unsafe { items.GetCount() }?;
        (0..count)
            .map(|index| {
                // SAFETY: đối tượng còn sống; số thứ tự ngoài danh sách là một lỗi, không phải truy cập sai.
                unsafe { items.GetItemAt(index) }
            })
            .collect()
    }
}

fn shell_item(path: &[u16]) -> Result<IShellItem> {
    let path = Text::new(path);
    // SAFETY: chuỗi kết thúc bằng số 0, còn sống qua lời gọi. Chỉ gọi khi COM đang chạy (từ `Dialog::set`).
    unsafe { SHCreateItemFromParsingName(path.pointer(), None) }
}

/// `None`: mục này không phải tệp của hệ thống tệp.
fn path(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: đối tượng còn sống; chuỗi trả về là của ta, `Allocated` giải phóng nó.
    let name = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.ok()?;
    // Mã thành công không hứa có chuỗi: mục có thể do phần mở rộng của Explorer do bên khác viết trả ra.
    (!name.is_null()).then(|| Allocated(name).read().into())
}

fn problem(showing: bool) -> impl Fn(Error) -> Problem {
    move |error| Problem {
        showing,
        code: error.code().0,
        text: error.message(),
    }
}

/// Hiện hộp thoại trên luồng này và chờ người dùng. Mỗi mục đã chọn là đường dẫn của nó, hay `None` nếu nó không có.
pub(super) fn ask(
    plan: &Plan,
    owner: Option<NonZeroIsize>,
) -> std::result::Result<Vec<Option<PathBuf>>, Problem> {
    let com = Com::start().map_err(problem(false))?;
    let dialog = Dialog::new(plan, &com).map_err(problem(false))?;
    dialog.show(owner).map_err(problem(true))?;
    let items = dialog.items().map_err(problem(false))?;
    Ok(items.iter().map(path).collect())
}

/// Hộp thoại thật của Windows, không hiện ra.
#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn a_dialog_of_windows_takes_every_option() {
        let com = Com::start().unwrap();
        let temp = std::env::temp_dir().canonicalize().unwrap();
        let dialog = crate::runtime::file_dialog::FileDialog::open_files()
            .with_title("Tiêu đề")
            .with_directory(&temp)
            .with_file_name("tên.png")
            .with_filter("Ảnh", &["png", "jpg"]);
        let many = Dialog::new(&Plan::new(&dialog), &com).unwrap();
        // SAFETY: đối tượng còn sống; hàm chỉ trả một số.
        let options = unsafe { many.dialog.GetOptions() }.unwrap();
        assert!(options.contains(FOS_ALLOWMULTISELECT));
        assert!(!options.contains(FOS_PICKFOLDERS));
        // SAFETY: đối tượng còn sống; kết quả là một tham chiếu của ta.
        let folder = unsafe { many.dialog.GetFolder() }.unwrap();
        assert_eq!(path(&folder).unwrap().canonicalize().unwrap(), temp);

        for plan in [
            Plan {
                folders: true,
                folder: Some(wide(r"C:\không có\thư mục này")),
                ..Plan::default()
            },
            Plan {
                save: true,
                filters: vec![(wide("Mọi tệp"), wide("*.*"))],
                extension: Some(wide("txt")),
                ..Plan::default()
            },
        ] {
            let dialog = Dialog::new(&plan, &com).unwrap();
            // SAFETY: đối tượng còn sống; hàm chỉ trả một số.
            let options = unsafe { dialog.dialog.GetOptions() }.unwrap();
            assert_eq!(options.contains(FOS_PICKFOLDERS), plan.folders);
        }
    }

    #[test]
    fn a_folder_that_does_not_exist_is_no_item() {
        let _com = Com::start().unwrap();
        assert!(shell_item(&wide(r"C:\không có\thư mục này")).is_err());
    }
}
