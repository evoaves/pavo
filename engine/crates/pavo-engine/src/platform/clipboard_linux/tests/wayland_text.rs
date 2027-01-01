//! Chép và dán văn bản qua Wayland, trên [`Session`]: cửa sổ khác là một [`LinuxClipboard`] khác, hay chính compositor giả đóng vai
//! ứng dụng đã chép. Trừ khi nói khác, không có X server nào, nên câu trả lời chỉ có thể tới từ Wayland.

use std::fs::File;
use std::io::{PipeReader, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use super::super::selection::MAX_TRANSFERS;
use super::compositor::{Desk, OLD_PNG, PNG, Session};
use super::display::Display;
use super::*;
use crate::runtime::clipboard::MAX_CLIPBOARD_TEXT_BYTES;

const TEXT: &str = "Tiếng Việt, \u{1f980}\r\n và một dòng nữa";

const PLAIN: Desk = Desk {
    offer: Some(&["text/plain;charset=utf-8"]),
    ..PNG
};

/// Desktop chưa ai chép gì, với từng giao thức.
fn empty_desks() -> [Arc<Session>; 2] {
    [PNG, OLD_PNG].map(|desk| {
        let desk = Desk {
            offer: None,
            ..desk
        };
        Session::new(desk, |_, _| {})
    })
}

/// Câu trả lời khi ứng dụng đã chép cư xử như `source`, và kiểu mà nó được hỏi.
fn pasted(
    desk: Desk,
    silence: Duration,
    source: impl FnOnce(File) + Send + 'static,
) -> (Result<String, ClipboardError>, Option<String>) {
    let (tell, asked) = mpsc::channel();
    let session = Session::new(desk, move |kind, file| {
        tell.send(kind).unwrap();
        source(file);
    });
    let mut ours = session.clipboard();
    ours.silence = silence;
    let answer = ours.get_text();
    drop((ours, session));
    (answer, asked.try_recv().ok())
}

fn sends(data: impl AsRef<[u8]> + Send + 'static) -> impl FnOnce(File) + Send {
    // Bên nhận có thể bỏ dở.
    move |mut file| drop(file.write_all(data.as_ref()))
}

const PATIENT: Duration = Duration::from_secs(20);
const QUICK: Duration = Duration::from_millis(300);

fn all(mut pipe: PipeReader) -> Vec<u8> {
    let mut data = Vec::new();
    pipe.read_to_end(&mut data).unwrap();
    data
}

fn eventually(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + PATIENT;
    while !done() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Dài hơn sức chứa của một ống rất nhiều.
fn long_text() -> String {
    "chữ dài ".repeat(200_000)
}

#[test]
fn a_copied_text_is_pasted_by_another_window() {
    for session in empty_desks() {
        let (mut ours, mut other) = (session.clipboard(), session.clipboard());
        for text in [TEXT.to_owned(), long_text()] {
            assert_eq!(ours.set_text(text.clone()), Ok(()));
            assert!(other.get_text() == Ok(text));
        }
    }
}

#[test]
fn a_copied_text_is_offered_under_five_names_with_the_same_bytes() {
    for session in empty_desks() {
        let mut ours = session.clipboard();
        ours.set_text(TEXT.into()).unwrap();
        let kinds = session.kinds(0).unwrap();
        assert_eq!(
            kinds,
            [
                "text/plain;charset=utf-8",
                "text/plain",
                "STRING",
                "UTF8_STRING",
                "TEXT",
            ]
        );
        for kind in kinds {
            assert_eq!(all(session.ask(0, &kind)), TEXT.as_bytes(), "{kind}");
        }
    }
}

#[test]
fn a_text_just_written_is_read_back() {
    for session in empty_desks() {
        let mut ours = session.clipboard();
        for i in 0..50 {
            ours.set_text(format!("{TEXT} {i}")).unwrap();
            assert_eq!(ours.get_text(), Ok(format!("{TEXT} {i}")));
        }
        // Mỗi lần chép một luồng: các luồng cũ phải kết thúc.
        eventually("luồng của lần chép cũ còn sống", || {
            ours.copied.iter().filter(|copy| !copy.is_over()).count() == 1
        });
        ours.set_text(TEXT.into()).unwrap();
        assert!(ours.copied.len() <= 2);
    }
}

/// Thứ tự của `arboard` 3.7.0 (`wl-clipboard-rs` 0.9.5, `select_mime_type`), trừ việc văn bản thuần luôn đi trước HTML và JSON.
#[test]
fn text_is_asked_for_once_under_the_best_name() {
    const CASES: &[(&[&str], &str)] = &[
        (
            &["TEXT", "UTF8_STRING", "text/plain;charset=utf-8"],
            "text/plain;charset=utf-8",
        ),
        (&["text/plain", "STRING", "UTF8_STRING"], "UTF8_STRING"),
        // Còn lại thì theo thứ tự của bên đã chép.
        (&["image/png", "STRING", "text/plain"], "STRING"),
        (&["text/plain", "TEXT"], "text/plain"),
        (
            &["text/plain;charset=UTF-8", "text/plain"],
            "text/plain;charset=UTF-8",
        ),
        // Bên đã chép đưa HTML ra trước, mà vẫn có văn bản thuần.
        (&["text/html", "text/plain"], "text/plain"),
        (&["text/uri-list", "application/json", "STRING"], "STRING"),
        (&["text/html", "TEXT"], "TEXT"),
        (
            &["text/html", "text/plain;charset=UTF-8"],
            "text/plain;charset=UTF-8",
        ),
        (&["image/png", "application/json"], "application/json"),
        (&["application/x-yaml", "text/html"], "application/x-yaml"),
    ];
    for (offer, best) in CASES {
        for desk in [PNG, OLD_PNG] {
            let desk = Desk {
                offer: Some(offer),
                ..desk
            };
            let (answer, asked) = pasted(desk, PATIENT, sends(TEXT));
            assert_eq!(answer.as_deref(), Ok(TEXT), "{offer:?}");
            assert_eq!(asked.as_deref(), Some(*best), "{offer:?}");
        }
    }
}

#[test]
fn a_clipboard_without_text_is_not_text_and_nothing_is_asked() {
    for offer in [None, Some(&["image/png", "application/octet-stream"][..])] {
        for desk in [PNG, OLD_PNG] {
            let desk = Desk { offer, ..desk };
            let answer = pasted(desk, PATIENT, sends("a"));
            assert_eq!(answer, (Err(ClipboardError::NotText), None));
        }
    }
}

#[test]
fn bytes_that_are_not_utf_8_are_not_text() {
    let (answer, _) = pasted(PLAIN, PATIENT, sends([b'a', 0xff]));
    assert_eq!(answer, Err(ClipboardError::NotText));
}

#[test]
fn a_text_at_the_limit_is_pasted_and_one_byte_more_is_refused() {
    let (answer, _) = pasted(PLAIN, PATIENT, sends(vec![b'a'; MAX_CLIPBOARD_TEXT_BYTES]));
    assert_eq!(answer.unwrap().len(), MAX_CLIPBOARD_TEXT_BYTES);
    let longer = vec![b'a'; MAX_CLIPBOARD_TEXT_BYTES + 1];
    let (answer, _) = pasted(PLAIN, PATIENT, sends(longer));
    assert!(matches!(answer, Err(ClipboardError::TooLarge { .. })));
}

#[test]
fn a_sender_that_never_stops_is_cut_right_above_the_limit() {
    let (answer, _) = pasted(PLAIN, PATIENT, |mut file| {
        while file.write_all(&[b'a'; 4096]).is_ok() {}
    });
    let Err(ClipboardError::TooLarge { len }) = answer else {
        panic!("{:?}", answer.map(|text| text.len()));
    };
    assert!(len > MAX_CLIPBOARD_TEXT_BYTES && len <= MAX_CLIPBOARD_TEXT_BYTES + (64 << 10));
}

#[test]
fn a_silent_sender_is_given_up() {
    let (hold, wait) = mpsc::channel::<()>();
    let start = Instant::now();
    let (answer, asked) = pasted(PLAIN, QUICK, move |mut file| {
        file.write_all(b"half").unwrap();
        let _ = wait.recv_timeout(PATIENT);
    });
    assert_eq!(answer, Err(ClipboardError::NotText));
    assert!(asked.is_some() && start.elapsed() < PATIENT / 2);
    drop(hold);
}

#[test]
fn a_receiver_that_does_not_read_holds_nobody_up() {
    for session in empty_desks() {
        let (mut ours, mut other) = (session.clipboard(), session.clipboard());
        ours.set_text(long_text()).unwrap();
        let stuck = session.ask(0, "text/plain");
        let start = Instant::now();
        assert!(other.get_text() == Ok(long_text()));
        ours.set_text(TEXT.into()).unwrap();
        assert_eq!(other.get_text().as_deref(), Ok(TEXT));
        // Đóng cửa sổ cũng không chờ nó.
        drop(ours);
        assert!(start.elapsed() < PATIENT / 2);
        drop(stuck);
    }
}

/// Bên nhận giữ cùng cái ống, nên nó gỡ được mọi cờ đặt trên đầu ghi mà nó đã đưa.
#[test]
fn a_receiver_that_makes_its_pipe_block_holds_nobody_up() {
    let [session, _] = empty_desks();
    let (mut ours, mut other) = (session.clipboard(), session.clipboard());
    ours.stale = QUICK * 4;
    ours.set_text(long_text()).unwrap();
    let (reader, writer) = std::io::pipe().unwrap();
    session.ask_into(0, "text/plain", &writer);
    // Đã gửi phần đầu, tức là đã đặt cờ.
    let (wait, filled) = (Clock::new(PATIENT, PATIENT), &reader);
    while !wait.wait(filled).unwrap() {}
    rustix::io::ioctl_fionbio(&writer, false).unwrap();
    // Đánh thức luồng trả lời: nó gửi tiếp cho bên nhận này.
    let mut pipe = &reader;
    pipe.read_exact(&mut [0; 8192]).unwrap();
    std::thread::sleep(QUICK);
    assert!(other.get_text() == Ok(long_text()));
    other.set_text(TEXT.into()).unwrap();
    eventually("luồng còn chạy", || ours.copied[0].is_over());
}

#[test]
fn a_lost_compositor_ends_the_thread_of_the_copy() {
    for session in empty_desks() {
        let mut ours = session.clipboard();
        ours.set_text(TEXT.into()).unwrap();
        session.hang_up(0);
        eventually("luồng còn chạy", || ours.copied[0].is_over());
    }
}

#[test]
fn a_text_being_sent_survives_a_new_copy() {
    for session in empty_desks() {
        let (mut ours, mut other) = (session.clipboard(), session.clipboard());
        ours.set_text(long_text()).unwrap();
        let pipe = session.ask(0, "text/plain");
        ours.set_text(TEXT.into()).unwrap();
        other.set_text("khác".into()).unwrap();
        assert!(all(pipe) == long_text().as_bytes());
    }
}

#[test]
fn a_receiver_that_stays_away_too_long_gets_no_more() {
    let [session, _] = empty_desks();
    let mut ours = session.clipboard();
    ours.stale = QUICK;
    ours.set_text(long_text()).unwrap();
    let pipe = session.ask(0, "text/plain");
    std::thread::sleep(QUICK * 4);
    assert!(all(pipe).len() < long_text().len());
}

#[test]
fn receivers_beyond_the_limit_are_refused() {
    let [session, _] = empty_desks();
    let mut ours = session.clipboard();
    ours.set_text(long_text()).unwrap();
    let asked = || session.ask(0, "text/plain");
    let waiting: Vec<_> = (0..MAX_TRANSFERS).map(|_| asked()).collect();
    assert_eq!(all(asked()), b"");
    for pipe in waiting {
        assert!(all(pipe) == long_text().as_bytes());
    }
}

#[test]
fn closing_the_window_gives_the_clipboard_up() {
    for session in empty_desks() {
        let mut ours = session.clipboard();
        ours.set_text(TEXT.into()).unwrap();
        drop(ours);
        eventually("vẫn giữ clipboard", || session.kinds(0).is_none());
        let answer = session.clipboard().get_text();
        assert_eq!(answer, Err(ClipboardError::NotText));
    }
}

#[test]
fn every_seat_gets_the_text() {
    let desk = Desk {
        offer: None,
        seats: 3,
        ..PNG
    };
    let session = Session::new(desk, |_, _| {});
    let (mut ours, mut other) = (session.clipboard(), session.clipboard());
    ours.set_text(TEXT.into()).unwrap();
    for seat in 0..3 {
        assert_eq!(all(session.ask(seat, "TEXT")), TEXT.as_bytes());
    }
    other.set_text("khác".into()).unwrap();
    assert_eq!(ours.get_text().as_deref(), Ok("khác"));
}

/// Mỗi lần bôi đen chữ ở đâu đó, compositor báo một offer mới; giữ chúng thì bộ nhớ hai bên lớn dần.
#[test]
fn offers_that_are_not_needed_are_destroyed() {
    for desk in [PNG, OLD_PNG] {
        // Đã có sẵn nội dung của ứng dụng khác, rồi bị văn bản của ta thay.
        let session = Session::new(desk, |_, _| {});
        let mut ours = session.clipboard();
        ours.set_text(TEXT.into()).unwrap();
        eventually("offer không được huỷ", || {
            session.board().offers.len() <= 1
        });
        assert!(session.kinds(0).is_some());
    }
}

/// X server giả có sẵn để thấy đường nào được chọn.
fn with_x11(session: &Arc<Session>, display: &Display) -> LinuxClipboard {
    LinuxClipboard {
        display: Some(display.name()),
        silence: QUICK,
        ..session.clipboard()
    }
}

#[test]
fn wayland_goes_before_x11() {
    for session in empty_desks() {
        let display = Display::new();
        let mut ours = with_x11(&session, &display);
        ours.silence = PATIENT;
        ours.set_text(TEXT.into()).unwrap();
        assert!(session.kinds(0).is_some() && display.owner().is_none());
    }
}

#[test]
fn a_compositor_that_cannot_help_leaves_text_to_x11_and_is_asked_once() {
    let none = Desk {
        data_control: &[],
        ..PNG
    };
    let no_seat = Desk { seats: 0, ..PNG };
    let frozen = Desk {
        frozen: true,
        ..PNG
    };
    for desk in [none, no_seat, frozen] {
        let session = Session::new(desk, |_, _| {});
        let display = Display::new();
        let mut ours = with_x11(&session, &display);
        for text in [TEXT, "b"] {
            assert_eq!(ours.set_text(text.into()), Ok(()));
            assert_eq!(ours.get_text().as_deref(), Ok(text));
        }
        assert!(display.owner().is_some());
        assert_eq!(session.board().connections, 1);
    }
}

#[test]
fn with_neither_the_clipboard_is_unavailable_until_there_is_one() {
    let desk = Desk {
        data_control: &[],
        ..PNG
    };
    let mut ours = Session::new(desk, |_, _| {}).clipboard();
    assert_eq!(ours.get_text(), Err(ClipboardError::Unavailable));
    let session = Session::new(PLAIN, |_, file| sends(TEXT)(file));
    ours.wayland = session.clipboard().wayland;
    assert_eq!(ours.get_text().as_deref(), Ok(TEXT));
}

#[test]
fn a_compositor_that_freezes_later_holds_the_window_up_for_a_limited_time() {
    let [session, _] = empty_desks();
    let mut ours = session.clipboard();
    ours.set_text(TEXT.into()).unwrap();
    ours.silence = QUICK;
    session.board().frozen = true;
    let start = Instant::now();
    assert!(matches!(
        ours.set_text("b".into()),
        Err(ClipboardError::Os(why)) if why.contains("in time")
    ));
    assert_eq!(ours.get_text(), Err(ClipboardError::NotText));
    drop(ours);
    assert!(start.elapsed() < PATIENT / 2);
}

#[test]
fn a_compositor_that_is_gone_later_is_unavailable() {
    let [session, _] = empty_desks();
    let gone = Arc::new(AtomicBool::new(false));
    let (connect, closed) = (session.clipboard().wayland, Arc::clone(&gone));
    let mut ours = session.clipboard();
    ours.wayland = Box::new(move || match closed.load(Ordering::Relaxed) {
        true => None,
        false => connect(),
    });
    ours.set_text(TEXT.into()).unwrap();
    gone.store(true, Ordering::Relaxed);
    assert_eq!(ours.get_text(), Err(ClipboardError::Unavailable));
    assert_eq!(ours.set_text("b".into()), Err(ClipboardError::Unavailable));
}
