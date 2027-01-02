//! Chỗ để tìm font của từng hệ điều hành. Là nơi duy nhất của kho font đọc biến môi trường.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use super::fontconfig;

/// Cách đọc một biến môi trường.
pub(super) type Vars<'a> = &'a dyn Fn(&str) -> Option<OsString>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::text) enum Os {
    Windows,
    Mac,
    Android,
    Ios,
    /// Linux và các Unix khác.
    Unix,
    /// Trình duyệt: không có tệp nào.
    Web,
}

impl Os {
    pub(in crate::text) fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(target_os = "android") {
            Self::Android
        } else if cfg!(target_os = "ios") {
            Self::Ios
        } else if cfg!(unix) {
            Self::Unix
        } else {
            Self::Web
        }
    }
}

/// Các thư mục font của máy, theo thứ tự quét. Thư mục có thể không tồn tại.
pub(super) fn font_dirs(os: Os, var: Vars<'_>) -> Vec<PathBuf> {
    let under = |base: &str, parts: &[&str]| {
        let base = PathBuf::from(var(base)?);
        Some(parts.iter().fold(base, |path, part| path.join(part)))
    };
    match os {
        Os::Windows => {
            let user = |kind| {
                let parts = ["AppData", kind, "Microsoft", "Windows", "Fonts"];
                under("USERPROFILE", &parts)
            };
            let system = under("SYSTEMROOT", &["Fonts"]);
            let mut dirs = vec![system.unwrap_or_else(|| "C:\\Windows\\Fonts\\".into())];
            // Font người dùng tự cài cho riêng mình.
            dirs.extend([user("Local"), user("Roaming")].into_iter().flatten());
            dirs
        }
        Os::Mac => {
            let mut dirs = vec!["/Library/Fonts".into(), "/System/Library/Fonts".into()];
            dirs.extend(downloaded(Path::new("/System/Library/AssetsV2")));
            dirs.push("/Network/Library/Fonts".into());
            dirs.extend(under("HOME", &["Library", "Fonts"]));
            dirs
        }
        Os::Android => vec!["/system/fonts".into()],
        Os::Ios => vec!["/System/Library/Fonts".into()],
        Os::Unix => {
            let dirs = fontconfig::dirs(var);
            if !dirs.is_empty() {
                return dirs;
            }
            let mut dirs = vec!["/usr/share/fonts".into(), "/usr/local/share/fonts".into()];
            dirs.extend(under("HOME", &[".fonts"]));
            dirs.extend(under("HOME", &[".local", "share", "fonts"]));
            dirs
        }
        Os::Web => Vec::new(),
    }
}

/// Các thư mục font mà macOS tải thêm khi cần, trong `assets`.
pub(super) fn downloaded(assets: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(assets).into_iter().flatten().flatten();
    entries
        .filter(|entry| {
            let name = entry.file_name();
            name.to_string_lossy()
                .starts_with("com_apple_MobileAsset_Font")
        })
        .map(|entry| entry.path())
        .collect()
}
