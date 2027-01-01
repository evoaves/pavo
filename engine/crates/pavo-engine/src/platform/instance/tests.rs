//! Hai đầu trong một tiến trình: khoá, đường truyền, giới hạn. Hai tiến trình thật: `tests/single_instance.rs`.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::active::{MAX_WAITING, claim_place, system::Place};
use super::{Claim, Instance, InstanceError, Launch, claim, wire};
use crate::runtime::scheduler::{Proxy, Waker};

/// Đủ cho máy bận.
const PATIENCE: Duration = Duration::from_secs(20);

/// Thư mục riêng của một test, xoá khi xong. Windows không cần thư mục nhưng cần tên riêng.
struct Base {
    #[cfg(unix)]
    path: std::path::PathBuf,
    name: String,
}

impl Base {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("pavo-test-{}-{number}", std::process::id());
        #[cfg(unix)]
        let path = {
            let path = std::env::temp_dir().join(&name);
            std::fs::create_dir(&path).expect("a new directory");
            path
        };
        Self {
            #[cfg(unix)]
            path,
            name,
        }
    }

    fn place(&self) -> Place {
        #[cfg(unix)]
        let place = Place::inside(&self.path, &self.name, "");
        #[cfg(windows)]
        let place = Place::new(&self.name);
        place.expect("a place")
    }

    fn claim(&self, launch: &Launch, patience: Duration) -> Result<Claim, InstanceError> {
        claim_place(self.place(), launch, patience)
    }

    fn first(&self) -> Instance {
        match self.claim(&launch("first"), PATIENCE) {
            Ok(Claim::First(instance)) => instance,
            other => panic!("not the first: {other:?}"),
        }
    }
}

#[cfg(unix)]
impl Drop for Base {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn launch(argument: &str) -> Launch {
    Launch::new([argument], "/work")
}

/// Một bên gửi tự viết. Trên Windows, đầu nghe có thể đang dựng ống kế tiếp, nên thử lại.
fn connected(place: &Place) -> impl Read + Write + use<> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        match place.connect() {
            Ok(stream) => return stream,
            Err(error) => assert!(Instant::now() < deadline, "{error}"),
        }
        thread::sleep(Duration::from_millis(2));
    }
}

/// Đợi ứng dụng có một lần mở.
fn taken(instance: &Instance) -> Launch {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(launch) = instance.take() {
            return launch;
        }
        assert!(Instant::now() < deadline, "no launch came");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn ids_that_cannot_be_used_are_refused() {
    for id in ["", "a b", "a/b", "a\\b", "é", &"a".repeat(65)] {
        let refused = claim(id, &launch(""));
        assert_eq!(
            refused.map(|_| ()).err(),
            Some(InstanceError::InvalidId(id.to_owned()))
        );
    }
}

#[test]
fn a_message_comes_back_as_it_was() {
    for launch in [
        Launch::new([] as [&str; 0], ""),
        Launch::new(["--open", "", "Tiếng Việt.txt", "a\nb"], "/home/user/ảnh"),
    ] {
        let message = wire::encode(&launch).expect("short enough");
        let (header, body) = message.split_first_chunk().expect("a header");
        assert_eq!(wire::body_length(*header), Some(body.len()));
        assert_eq!(wire::decode(body), Some(launch));
    }
}

#[test]
fn a_damaged_message_is_refused() {
    let message = wire::encode(&launch("file")).expect("short enough");
    let (header, body) = message.split_first_chunk::<{ wire::HEADER }>().unwrap();
    // Thân cắt đúng giữa hai mục vẫn đọc được; chỗ đó do độ dài trong phần đầu chặn (bên nhận đòi đủ số byte).
    let directory_end = 4 + usize::from(body[0]);
    for end in (0..body.len()).filter(|end| *end != directory_end) {
        assert_eq!(wire::decode(&body[..end]), None, "cut at {end}");
    }
    assert_eq!(wire::decode(&[body, &[0]].concat()), None, "one byte more");
    // Độ dài khai của một mục lớn hơn nhiều số byte có thật.
    assert_eq!(wire::decode(&[0, 0, 0, 0, 255, 255, 255, 255]), None);
    for index in 0..5 {
        let mut wrong = *header;
        wrong[index] ^= 1;
        assert_eq!(wire::body_length(wrong), None, "byte {index}");
    }
    let mut long = *header;
    long[5..].copy_from_slice(&(wire::MAX_BODY as u32 + 1).to_le_bytes());
    assert_eq!(wire::body_length(long), None);
}

#[test]
fn a_later_copy_hands_its_launch_to_the_first() {
    let base = Base::new();
    let first = base.first();
    let sent = Launch::new(["a.txt", "--line=3"], "/work/dir");
    thread::scope(|scope| {
        let later = scope.spawn(|| base.claim(&sent, PATIENCE));
        assert_eq!(taken(&first), sent);
        assert!(matches!(later.join().unwrap(), Ok(Claim::Forwarded)));
    });
    assert_eq!(first.take(), None);
}

#[test]
fn a_later_copy_waits_until_the_application_takes_the_launch() {
    let base = Base::new();
    let _first = base.first();
    let start = Instant::now();
    let patience = Duration::from_millis(300);
    let answer = base.claim(&launch("late"), patience);
    assert_eq!(answer.map(|_| ()), Err(InstanceError::NoAnswer));
    assert!(start.elapsed() >= patience);
}

#[test]
fn a_copy_that_waits_becomes_the_first_when_the_first_ends() {
    let base = Base::new();
    let first = base.first();
    thread::scope(|scope| {
        let later = scope.spawn(|| base.claim(&launch("late"), PATIENCE));
        thread::sleep(Duration::from_millis(200));
        assert!(!later.is_finished());
        drop(first);
        assert!(matches!(later.join().unwrap(), Ok(Claim::First(_))));
    });
}

#[test]
fn the_place_is_free_again_after_each_first_copy() {
    let base = Base::new();
    for _ in 0..5 {
        drop(base.first());
    }
}

/// Đếm số lần vòng lặp bị đánh thức.
struct Count(Arc<AtomicUsize>);

impl Waker for Count {
    fn wake(&self) -> bool {
        self.0.fetch_add(1, Ordering::SeqCst);
        true
    }
}

#[test]
fn a_launch_wakes_the_loop_also_when_it_came_before_the_loop() {
    for early in [true, false] {
        let base = Base::new();
        let first = base.first();
        let woken = Arc::new(AtomicUsize::new(0));
        let proxy = Proxy::new(Count(Arc::clone(&woken)));
        thread::scope(|scope| {
            if !early {
                first.attach(proxy.clone());
            }
            let later = scope.spawn(|| base.claim(&launch("file"), PATIENCE));
            if early {
                thread::sleep(Duration::from_millis(200));
                first.attach(proxy.clone());
            }
            let deadline = Instant::now() + PATIENCE;
            while woken.load(Ordering::SeqCst) == 0 {
                assert!(Instant::now() < deadline, "not woken, early: {early}");
                thread::sleep(Duration::from_millis(2));
            }
            assert!(proxy.take().woken);
            assert_eq!(first.take(), Some(launch("file")));
            later.join().unwrap().expect("an answer");
        });
        assert_eq!(woken.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn a_message_that_is_not_one_is_dropped_and_the_next_launch_arrives() {
    let base = Base::new();
    let first = base.first();
    let mut long = wire::encode(&launch("")).expect("short enough");
    long[5..9].copy_from_slice(&u32::MAX.to_le_bytes());
    for wrong in [b"GET / HTTP/1.1\r\n\r\n".to_vec(), long] {
        let mut stream = connected(&base.place());
        stream.write_all(&wrong).expect("a message");
        // Đầu kia đóng mà không trả lời.
        assert!(!matches!(stream.read(&mut [0]), Ok(1..)));
    }
    thread::scope(|scope| {
        let later = scope.spawn(|| base.claim(&launch("next"), PATIENCE));
        assert_eq!(taken(&first), launch("next"));
        assert!(matches!(later.join().unwrap(), Ok(Claim::Forwarded)));
    });
}

#[test]
fn a_sender_that_stops_halfway_is_cut_off() {
    let base = Base::new();
    let first = base.first();
    let message = wire::encode(&launch("half")).expect("short enough");
    let mut slow = connected(&base.place());
    slow.write_all(&message[..message.len() - 1]).expect("half");
    thread::scope(|scope| {
        let later = scope.spawn(|| base.claim(&launch("next"), PATIENCE));
        assert_eq!(taken(&first), launch("next"));
        assert!(matches!(later.join().unwrap(), Ok(Claim::Forwarded)));
    });
    assert!(!matches!(slow.read(&mut [0]), Ok(1..)));
}

#[test]
fn only_so_many_launches_wait() {
    let base = Base::new();
    let first = base.first();
    let message = wire::encode(&launch("one of many")).expect("short enough");
    let mut streams: Vec<_> = (0..MAX_WAITING + 1)
        .map(|_| {
            let mut stream = connected(&base.place());
            stream.write_all(&message).expect("a message");
            stream
        })
        .collect();
    // Lần cuối không có chỗ: đầu kia đóng.
    let last = streams.last_mut().unwrap();
    assert!(!matches!(last.read(&mut [0]), Ok(1..)));
    let count = std::iter::from_fn(|| first.take()).count();
    assert_eq!(count, MAX_WAITING);
}

#[test]
fn arguments_that_are_too_long_are_an_error_only_for_a_later_copy() {
    let base = Base::new();
    let long = Launch::new(["x".repeat(wire::MAX_BODY)], "/");
    let Ok(Claim::First(_first)) = base.claim(&long, PATIENCE) else {
        panic!("the first copy keeps its arguments");
    };
    let later = base.claim(&long, PATIENCE);
    assert_eq!(later.map(|_| ()), Err(InstanceError::TooLarge));
}

/// Không gửi được cho ứng dụng thì ứng dụng cũng không được nhận về sau, nếu không một tệp mở hai lần.
#[test]
fn a_launch_whose_sender_gave_up_is_not_delivered() {
    let base = Base::new();
    let first = base.first();
    let mut stream = connected(&base.place());
    let message = wire::encode(&launch("gone")).expect("short enough");
    stream.write_all(&message).expect("a message");
    drop(stream);
    thread::sleep(Duration::from_millis(300));
    assert_eq!(first.take(), None);
}

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn an_argument_that_is_not_text_arrives_unchanged() {
        let odd = Launch::new([OsString::from_vec(vec![0xff, b'a', 0x80])], "/");
        let message = wire::encode(&odd).expect("short enough");
        assert_eq!(wire::decode(&message[wire::HEADER..]), Some(odd));
    }

    #[test]
    fn the_directory_is_closed_to_other_users() {
        let base = Base::new();
        let _first = base.first();
        let mode = |path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(base.path.join("pavo-instance")), 0o700);
    }

    #[test]
    fn a_directory_that_others_can_open_is_refused() {
        let base = Base::new();
        let directory = base.path.join("pavo-instance");
        fs::create_dir(&directory).unwrap();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
        let place = Place::inside(&base.path, &base.name, "");
        assert!(matches!(place, Err(InstanceError::Unavailable(_))));
    }

    #[test]
    fn a_link_in_place_of_the_directory_is_refused() {
        let base = Base::new();
        let target = base.path.join("target");
        fs::create_dir(&target).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o700)).unwrap();
        std::os::unix::fs::symlink(&target, base.path.join("pavo-instance")).unwrap();
        let place = Place::inside(&base.path, &base.name, "");
        assert!(matches!(place, Err(InstanceError::Unavailable(_))));
    }

    /// `/` là của root. Chạy bằng root thì không có gì để kiểm.
    #[test]
    fn a_directory_of_another_user_is_refused() {
        if rustix::process::geteuid().is_root() {
            println!("SKIPPED: runs as root");
            return;
        }
        let place = Place::inside(std::path::Path::new("/"), "x", "");
        assert!(matches!(place, Err(InstanceError::Unavailable(_))));
    }

    #[test]
    fn copies_on_two_displays_are_separate() {
        let base = Base::new();
        let _first = base.first();
        let other = Place::inside(&base.path, &base.name, ":1").unwrap();
        let other = claim_place(other, &launch(""), PATIENCE);
        assert!(matches!(other, Ok(Claim::First(_))));
    }
}

#[cfg(windows)]
#[test]
fn an_argument_that_is_not_text_arrives_unchanged() {
    use std::os::windows::ffi::OsStringExt;

    let odd = Launch::new([OsString::from_wide(&[0xd800, 0x61])], "C:\\");
    let message = wire::encode(&odd).expect("short enough");
    assert_eq!(wire::decode(&message[wire::HEADER..]), Some(odd));
}
