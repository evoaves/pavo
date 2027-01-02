//! Đọc danh sách thư mục font trong cấu hình của fontconfig (Linux và các Unix khác).
//!
//! Chỉ ba phần tử có nghĩa ở đây: `dir`, `reset-dirs` và `include`. Các luật chọn font của fontconfig không được dùng.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use super::places::Vars;
use crate::text::svg::xml::Document;

/// Cỡ tối đa của một tệp cấu hình.
const MAX_BYTES: u64 = 4 << 20;
/// Số tệp cấu hình tối đa, kể cả tệp được `include`.
const MAX_FILES: usize = 4096;
/// Số tầng `include` tối đa.
const MAX_DEPTH: usize = 64;

/// Các thư mục font mà cấu hình của máy và của người dùng liệt kê; rỗng khi không có cấu hình.
pub(super) fn dirs(var: Vars<'_>) -> Vec<PathBuf> {
    let mut config = Config {
        var,
        dirs: Vec::new(),
        files: HashSet::new(),
    };
    if let Some(file) = var("FONTCONFIG_FILE") {
        config.merge(Path::new(&file), 0);
        return config.dirs;
    }
    let home = || Some(Path::new(&var("HOME")?).join(".config"));
    let user = var("XDG_CONFIG_HOME").map(PathBuf::from).or_else(home);
    let merged = user.is_some_and(|user| {
        config
            .merge(&user.join("fontconfig/fonts.conf"), 0)
            .is_some()
    });
    if !merged {
        config.merge(Path::new("/etc/fonts/local.conf"), 0);
    }
    config.merge(Path::new("/etc/fonts/fonts.conf"), 0);
    config.dirs
}

struct Config<'a> {
    var: Vars<'a>,
    dirs: Vec<PathBuf>,
    /// Tệp đã đọc, theo đường dẫn thật.
    files: HashSet<PathBuf>,
}

impl Config<'_> {
    /// Đọc thêm tệp `path`. `None` khi không đọc được hết; những gì đứng trước chỗ hỏng vẫn được giữ. Tệp đã đọc thì bỏ qua.
    fn merge(&mut self, path: &Path, depth: usize) -> Option<()> {
        let real = fs::canonicalize(path).ok()?;
        if !self.files.insert(real) {
            return Some(());
        }
        if depth > MAX_DEPTH || self.files.len() > MAX_FILES {
            return None;
        }
        let mut text = String::new();
        let file = File::open(path).ok()?;
        file.take(MAX_BYTES).read_to_string(&mut text).ok()?;
        let document = Document::parse(&text)?;
        if document.name(0) != "fontconfig" {
            return None;
        }
        for part in document.children(0) {
            let value = || {
                let text = unescape(document.text(part))?;
                let prefix = document.attribute(part, "prefix").unwrap_or("default");
                (!text.is_empty()).then_some((text, prefix))
            };
            match document.name(part) {
                "reset-dirs" => self.dirs.clear(),
                "dir" => {
                    let (text, prefix) = value()?;
                    let dir = self.resolve(&text, path, prefix, Kind::Dir)?;
                    self.dirs.push(dir);
                }
                "include" => {
                    let (text, prefix) = value()?;
                    let included = self.resolve(&text, path, prefix, Kind::Include)?;
                    self.include(&included, depth + 1);
                }
                _ => {}
            }
        }
        Some(())
    }

    /// `path` là một tệp, hoặc một thư mục có các tệp `.conf` bắt đầu bằng chữ số, đọc theo thứ tự tên.
    fn include(&mut self, path: &Path, depth: usize) {
        if !path.is_dir() {
            self.merge(path, depth);
            return;
        }
        let entries = fs::read_dir(path).into_iter().flatten().flatten();
        let mut files: Vec<PathBuf> = entries
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.as_encoded_bytes();
                name.first().is_some_and(u8::is_ascii_digit) && name.ends_with(b".conf")
            })
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .collect();
        files.sort();
        for file in files {
            self.merge(&file, depth);
        }
    }

    /// Đường dẫn `text` trong tệp cấu hình `file`. `None` khi `prefix` lạ.
    fn resolve(&self, text: &str, file: &Path, prefix: &str, kind: Kind) -> Option<PathBuf> {
        let base = match (prefix, kind) {
            ("cwd", _) | ("default", Kind::Dir) => ".".into(),
            ("default", Kind::Include) => {
                let dir = self.filled("FONTCONFIG_PATH");
                dir.unwrap_or_else(|| "/etc/fonts".into())
            }
            ("relative", _) => file.parent()?.into(),
            ("xdg", _) => {
                let (name, other) = match kind {
                    Kind::Dir => ("XDG_DATA_HOME", "~/.local/share"),
                    Kind::Include => ("XDG_CONFIG_HOME", "~/.config"),
                };
                let base = self.filled(name).map(|base| self.expand(&base));
                base.filter(|base| base.is_absolute())
                    .unwrap_or_else(|| self.expand(Path::new(other)))
            }
            _ => return None,
        };
        // `join` bỏ gốc khi đường dẫn đã đầy đủ.
        Some(base.join(self.expand(Path::new(text))))
    }

    /// Thay `~` ở đầu bằng thư mục của người dùng.
    fn expand(&self, path: &Path) -> PathBuf {
        match path.strip_prefix("~") {
            Ok(rest) => {
                let home = self.filled("HOME");
                home.unwrap_or_else(|| "/".into()).join(rest)
            }
            Err(_) => path.into(),
        }
    }

    /// Biến môi trường `name`, nếu không rỗng.
    fn filled(&self, name: &str) -> Option<PathBuf> {
        let value = (self.var)(name).filter(|value| !value.is_empty());
        value.map(PathBuf::from)
    }
}

/// Phần tử chứa đường dẫn: mỗi loại có gốc mặc định riêng.
#[derive(Clone, Copy)]
enum Kind {
    Dir,
    Include,
}

/// Thay các thực thể có sẵn của XML. `None` khi gặp thực thể lạ.
fn unescape(text: &str) -> Option<Cow<'_, str>> {
    if !text.contains('&') {
        return Some(text.into());
    }
    let mut parts = text.split('&');
    let mut out = String::from(parts.next()?);
    for part in parts {
        let (name, rest) = part.split_once(';')?;
        out.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let number = name.strip_prefix('#')?;
                let code = match number.strip_prefix('x') {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => number.parse(),
                };
                char::from_u32(code.ok()?)?
            }
        });
        out.push_str(rest);
    }
    Some(out.into())
}
