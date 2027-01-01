//! Chạy một chương trình ngắn của hệ thống mà không để lại tiến trình xác sống, và không chờ mãi nếu nó không ngắn.

use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use crate::time::Instant;

/// Luồng chữ cần giữ lại; luồng kia bị bỏ.
#[allow(dead_code)] // Mỗi hệ dùng một trong hai loại chữ.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Keep {
    Nothing,
    Output,
    Errors,
}

pub(super) enum Ran {
    /// Đã kết thúc. Chữ là `None` khi không giữ, hoặc khi một tiến trình khác còn giữ đầu kia của ống.
    Ended(ExitStatus, Option<String>),
    /// Hết hạn mà vẫn chạy. Người nhận phải gọi `wait`.
    Running(Child),
}

/// Chạy `command`, chờ nó tối đa `patience`.
pub(super) fn run(command: &mut Command, keep: Keep, patience: Duration) -> io::Result<Ran> {
    let pipe = |kept| if kept { Stdio::piped() } else { Stdio::null() };
    let mut child = command
        .stdin(Stdio::null())
        .stdout(pipe(keep == Keep::Output))
        .stderr(pipe(keep == Keep::Errors))
        // Ctrl+C ở terminal của ta không được đóng ứng dụng vừa mở.
        .process_group(0)
        .spawn()?;
    let text = match (child.stdout.take(), child.stderr.take()) {
        (Some(output), _) => Some(read(output)),
        (_, Some(errors)) => Some(read(errors)),
        _ => None,
    };
    let end = Instant::now() + patience;
    loop {
        if let Some(status) = child.try_wait()? {
            let text = text.and_then(|text| text.recv_timeout(Duration::from_secs(1)).ok());
            return Ok(Ran::Ended(status, text));
        }
        if Instant::now() >= end {
            return Ok(Ran::Running(child));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Đọc tối đa 4 KiB ở một luồng riêng: một tiến trình nền có thể giữ đầu kia của ống mãi.
fn read(pipe: impl Read + Send + 'static) -> Receiver<String> {
    let (sender, text) = channel();
    // Không tạo được luồng thì `sender` bị thả, và người nhận biết là không có chữ.
    let _ = thread::Builder::new()
        .name("pavo-open-file".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            if pipe.take(4096).read_to_end(&mut bytes).is_ok() {
                let _ = sender.send(String::from_utf8_lossy(&bytes).trim().to_owned());
            }
        });
    text
}
