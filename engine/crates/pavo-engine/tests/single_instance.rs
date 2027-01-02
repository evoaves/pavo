//! Một bản chạy, với hai tiến trình thật: tệp test này tự chạy lại chính nó.

#![cfg(all(
    feature = "single-instance",
    any(windows, target_os = "linux", target_os = "macos")
))]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::thread;
use std::time::Duration;

use pavo_engine::platform::instance::{Claim, Launch, claim};

/// Tham số báo cho một tiến trình rằng nó là con; theo sau là vai, định danh và tham số của lần mở. Không test nào mang tên này.
const CHILD: &str = "--skip=child-of-single-instance";

/// Tiến trình con làm việc ở đây. Trong lượt test bình thường hàm này không làm gì.
#[test]
fn child() {
    let mut arguments = std::env::args_os().skip_while(|argument| argument != CHILD);
    if arguments.next().is_none() {
        return;
    }
    let setup = std::env::var("PAVO_TEST_INSTANCE").expect("role and id");
    let (role, id) = setup.split_once(' ').expect("role and id");
    let instance = match claim(id, &Launch::of_this_process()).expect("an answer") {
        Claim::First(instance) => instance,
        _ => {
            println!("\nforwarded");
            return;
        }
    };
    println!("\nfirst");
    match role {
        // Nhận tới khi bị giết.
        "serve" => loop {
            if let Some(launch) = instance.take() {
                println!("\nlaunch {launch:?}");
            }
            thread::sleep(Duration::from_millis(2));
        },
        // Không nhận gì rồi thoát.
        "busy" => thread::sleep(Duration::from_millis(700)),
        _ => {}
    }
}

struct Copy {
    child: Child,
    output: BufReader<ChildStdout>,
}

impl Copy {
    /// Dòng kế tiếp bắt đầu bằng một trong `words`. Hết đầu ra là lỗi.
    fn line(&mut self, words: &[&str]) -> String {
        loop {
            let mut line = String::new();
            let read = self.output.read_line(&mut line).expect("the output");
            assert_ne!(read, 0, "the process ended before it wrote {words:?}");
            if words.iter().any(|word| line.starts_with(word)) {
                return line.trim_end().to_owned();
            }
        }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Một ứng dụng của một test, với thư mục của riêng nó.
struct Application {
    id: String,
    directory: PathBuf,
    /// `HOME` và `XDG_RUNTIME_DIR` của các tiến trình con.
    home: PathBuf,
}

impl Application {
    fn new(name: &str) -> Self {
        let id = format!("test.{}.{name}", std::process::id());
        // `TMPDIR` của macOS đã dài gần 50 byte: đặt `HOME` ở đó thì socket không vừa, và mọi test đi đường dự phòng.
        let base = if cfg!(target_os = "macos") {
            PathBuf::from("/tmp")
        } else {
            std::env::temp_dir()
        };
        let directory = base.join(format!("pavo-{}", &id[5..]));
        std::fs::create_dir(&directory).expect("a new directory");
        let home = directory.clone();
        Self {
            id,
            directory,
            home,
        }
    }

    fn start(&self, role: &str, argument: &str, directory: &Path) -> Copy {
        let mut child = Command::new(std::env::current_exe().expect("this program"))
            .args(["child", "--exact", "--nocapture", CHILD])
            // Bộ chạy test từ chối tham số lạ; bộ lọc thêm thì không, vì `child` đã khớp.
            .arg(argument)
            .env("PAVO_TEST_INSTANCE", format!("{role} {}", self.id))
            .env("XDG_RUNTIME_DIR", &self.home)
            .env("HOME", &self.home)
            .current_dir(directory)
            .stdout(Stdio::piped())
            .spawn()
            .expect("a process");
        let output = BufReader::new(child.stdout.take().expect("its output"));
        Copy { child, output }
    }
}

impl Drop for Application {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

const ANSWERS: &[&str] = &["first", "forwarded"];

/// Đường dẫn của Unix socket chỉ dài được khoảng 100 byte; thư mục người dùng thì dài bao nhiêu cũng được.
#[cfg(unix)]
#[test]
fn a_home_too_long_for_a_socket_still_hands_over() {
    let mut application = Application::new("long");
    application.home = application.directory.join("h".repeat(120));
    std::fs::create_dir(&application.home).expect("a long directory");
    let here = std::env::current_dir().expect("a directory");
    let mut first = application.start("serve", "one", &here);
    assert_eq!(first.line(ANSWERS), "first");
    let mut second = application.start("serve", "two", &here);
    assert_eq!(second.line(ANSWERS), "forwarded");
    assert!(second.child.wait().expect("its end").success());
    let launch = first.line(&["launch"]);
    assert!(launch.contains("\"two\"]"), "{launch}");
}

#[test]
fn a_second_process_hands_over_its_arguments_and_its_directory() {
    let application = Application::new("forward");
    let here = std::env::current_dir().expect("a directory");
    let mut first = application.start("serve", "one", &here);
    assert_eq!(first.line(ANSWERS), "first");
    for argument in ["ảnh 1.png", "two"] {
        let place = application.directory.canonicalize().unwrap();
        let mut second = application.start("serve", argument, &place);
        assert_eq!(second.line(ANSWERS), "forwarded");
        assert!(second.child.wait().expect("its end").success());
        let launch = first.line(&["launch"]);
        assert!(launch.contains(&format!("{argument:?}]")), "{launch}");
        // `canonicalize` thêm `\\?\` trên Windows; so phần cuối là đủ.
        let name = application.directory.file_name().unwrap().to_str().unwrap();
        assert!(launch.contains(&format!("{name}\"")), "{launch}");
    }
}

#[test]
fn a_first_process_that_was_killed_does_not_stand_in_the_way() {
    let application = Application::new("killed");
    let here = std::env::current_dir().expect("a directory");
    for _ in 0..3 {
        let mut first = application.start("serve", "one", &here);
        assert_eq!(first.line(ANSWERS), "first");
        first.child.kill().expect("a running process");
        first.child.wait().expect("its end");
    }
}

#[test]
fn a_process_takes_over_from_a_first_one_that_ends_without_an_answer() {
    let application = Application::new("takeover");
    let here = std::env::current_dir().expect("a directory");
    let mut first = application.start("busy", "one", &here);
    assert_eq!(first.line(ANSWERS), "first");
    let mut second = application.start("once", "two", &here);
    assert_eq!(second.line(ANSWERS), "first");
}

#[test]
fn of_many_processes_that_start_together_one_is_the_first() {
    let application = Application::new("many");
    let here = std::env::current_dir().expect("a directory");
    let mut copies: Vec<_> = (0..8)
        .map(|_| application.start("serve", "many", &here))
        .collect();
    let answers: Vec<_> = copies.iter_mut().map(|copy| copy.line(ANSWERS)).collect();
    let first = answers.iter().filter(|answer| *answer == "first").count();
    assert_eq!(first, 1, "{answers:?}");
}
