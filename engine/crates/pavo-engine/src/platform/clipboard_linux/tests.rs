//! Chạy mã đọc thật với một compositor giả và một X server giả trên socket: không cần màn hình, và bên gửi có thể cư xử xấu tuỳ ý.

pub(in crate::platform) mod compositor;
mod display;
mod selection;
mod wayland_text;
mod x_server;

use std::io::Write;

use super::*;

fn quick() -> Clock {
    Clock::new(Duration::from_millis(300), Duration::from_secs(20))
}

/// Hạn của test không được chạm tới: máy CI chậm không được làm test đỏ.
fn patient() -> Clock {
    Clock::new(Duration::from_secs(20), Duration::from_secs(60))
}

/// Trần `max` byte, chưa tính phần cộng thêm cho header.
fn room(max: u64) -> Incoming {
    Incoming::new(&DecodeLimits::new(max, 100))
}

fn too_large(answer: &Result<Vec<u8>, ClipboardError>) -> bool {
    matches!(answer, Err(ClipboardError::Image(Error::Budget(_))))
}

fn os_error(answer: &Result<Vec<u8>, ClipboardError>, part: &str) -> bool {
    matches!(answer, Err(ClipboardError::Os(why)) if why.contains(part))
}

/// Dữ liệu mà byte nào sai chỗ cũng thấy.
fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 7 + i / 251) as u8).collect()
}

#[test]
fn data_at_the_limit_is_kept_and_one_byte_more_is_refused() {
    let limit = 1000 + 64 * 1024;
    let mut incoming = room(1000);
    incoming.push(&pattern(limit - 1)).unwrap();
    incoming.push(&[9]).unwrap();
    assert!(matches!(
        incoming.push(&[9]),
        Err(ClipboardError::Image(Error::Budget(_)))
    ));
    assert_eq!(incoming.finish().unwrap().len(), limit);
}

#[test]
fn no_data_at_all_is_an_error_of_the_sender() {
    assert!(os_error(&room(10).finish(), "sent nothing"));
}

#[test]
fn a_drip_of_data_does_not_extend_the_total_time() {
    let (reader, mut writer) = std::io::pipe().unwrap();
    writer.write_all(&[1]).unwrap();
    let mut clock = Clock::new(Duration::from_secs(20), Duration::from_millis(200));
    let start = Instant::now();
    // Luôn có byte để đọc, và mỗi lần đều được tính là có tiến triển.
    while clock.wait(&reader).is_ok() {
        clock.progress();
        assert!(start.elapsed() < Duration::from_secs(15), "không có hạn");
    }
    assert!(start.elapsed() >= Duration::from_millis(200));
}

#[test]
fn progress_extends_the_silence() {
    let (reader, _writer) = std::io::pipe().unwrap();
    let mut clock = Clock::new(Duration::from_millis(400), Duration::from_secs(20));
    let start = Instant::now();
    std::thread::sleep(Duration::from_millis(250));
    clock.progress();
    while clock.wait(&reader).is_ok() {}
    assert!(start.elapsed() >= Duration::from_millis(650));
}
