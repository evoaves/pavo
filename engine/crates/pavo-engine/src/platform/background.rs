//! Việc chạy ở luồng khác mà kết quả là một sự kiện cho ứng dụng: giải mã ảnh dán, hộp thoại chọn tệp, mở tệp bằng ứng dụng khác. Kết quả chờ ở đây tới khi
//! vòng lặp được `Proxy` đánh thức và lấy ra.

#[cfg(feature = "open-file")]
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

#[cfg(feature = "open-file")]
use super::open_file;
use crate::runtime::clipboard::{ClipboardError, ImageJob};
use crate::runtime::event::PlatformEvent;
#[cfg(feature = "file-dialog")]
use crate::runtime::file_dialog::FileDialogError;
#[cfg(feature = "open-file")]
use crate::runtime::open_file::{OpenFileError, OpenLinkError};
use crate::runtime::scheduler::Proxy;

/// Các việc nền của một cửa sổ; mỗi loại nhiều nhất một việc một lúc, trừ mở tệp (`open_file::LIMIT`).
pub(super) struct Background {
    proxy: Proxy,
    sender: Sender<PlatformEvent>,
    receiver: Receiver<PlatformEvent>,
    image_pending: bool,
    #[cfg(feature = "file-dialog")]
    dialog_open: bool,
    /// Số tệp và liên kết đang mở mà ứng dụng chưa nhận câu trả lời.
    #[cfg(feature = "open-file")]
    opening: usize,
}

impl Background {
    pub(super) fn new(proxy: Proxy) -> Self {
        let (sender, receiver) = channel();
        Self {
            proxy,
            sender,
            receiver,
            image_pending: false,
            #[cfg(feature = "file-dialog")]
            dialog_open: false,
            #[cfg(feature = "open-file")]
            opening: 0,
        }
    }

    /// Đang giải mã một ảnh dán.
    pub(super) fn image_pending(&self) -> bool {
        self.image_pending
    }

    /// Giải mã ảnh vừa chép từ clipboard (trên Linux: chép rồi giải mã); kết quả là `ClipboardImage`.
    pub(super) fn decode(&mut self, job: ImageJob) {
        self.image_pending = true;
        let lost = ClipboardError::Os("the image could not be decoded".into());
        self.start(PlatformEvent::ClipboardImage(Err(lost)), move || {
            PlatformEvent::ClipboardImage(job())
        });
    }

    /// Mở được một hộp thoại chọn tệp: nền này có, và chưa có cái nào đang mở.
    #[cfg(feature = "file-dialog")]
    pub(super) fn dialog_ready(&self) -> bool {
        super::file_dialog::SUPPORTED && !self.dialog_open
    }

    /// Chờ hộp thoại đóng; kết quả là `FileDialogClosed`.
    #[cfg(feature = "file-dialog")]
    pub(super) fn wait_for_dialog(&mut self, wait: super::file_dialog::Wait) {
        self.dialog_open = true;
        let lost = FileDialogError::Failed("it could not be waited for".into());
        self.start(PlatformEvent::FileDialogClosed(Err(lost)), move || {
            PlatformEvent::FileDialogClosed(wait())
        });
    }

    /// Còn mở thêm được bao nhiêu tệp; `None` là nền này không mở được.
    #[cfg(feature = "open-file")]
    pub(super) fn open_slots(&self) -> Option<usize> {
        open_file::SUPPORTED.then(|| open_file::LIMIT.saturating_sub(self.opening))
    }

    /// Mở `path` bằng ứng dụng mặc định của hệ thống; kết quả là `FileOpened`.
    #[cfg(feature = "open-file")]
    pub(super) fn open_file(&mut self, path: PathBuf) {
        self.open_file_with(path, open_file::open);
    }

    /// `open` nhận đường dẫn tuyệt đối và trả lời qua `Tell`, rồi có thể còn chạy tiếp.
    #[cfg(feature = "open-file")]
    fn open_file_with(
        &mut self,
        path: PathBuf,
        open: impl FnOnce(&Path, open_file::Tell) + Send + 'static,
    ) {
        self.opening += 1;
        // Tính ở đây, không ở luồng kia: thư mục đang đứng có thể đổi ngay sau đó.
        let absolute = open_file::absolute(&path);
        let lost = PlatformEvent::FileOpened {
            path: path.clone(),
            result: Err(OpenFileError::Failed("it could not be tried".into())),
        };
        self.start_telling(lost, move |mut answer| {
            let tell: open_file::Tell = Box::new(move |result| {
                answer.event = Some(PlatformEvent::FileOpened { path, result });
                drop(answer);
            });
            match absolute {
                Ok(absolute) => open(&absolute, tell),
                Err(error) => tell(Err(error)),
            }
        });
    }

    /// Mở `url` bằng trình duyệt; kết quả là `LinkOpened`.
    #[cfg(feature = "open-file")]
    pub(super) fn open_link(&mut self, url: String) {
        self.open_link_with(url, open_file::open_link);
    }

    /// Như `open_file_with`; `open` nhận nguyên địa chỉ.
    #[cfg(feature = "open-file")]
    fn open_link_with(
        &mut self,
        url: String,
        open: impl FnOnce(&str, open_file::Tell) + Send + 'static,
    ) {
        self.opening += 1;
        let lost = PlatformEvent::LinkOpened {
            url: url.clone(),
            result: Err(OpenLinkError::Failed("it could not be tried".into())),
        };
        self.start_telling(lost, move |mut answer| {
            let link = url.clone();
            let tell: open_file::Tell = Box::new(move |result| {
                let result = result.map_err(OpenLinkError::from_opening);
                answer.event = Some(PlatformEvent::LinkOpened { url, result });
                drop(answer);
            });
            open(&link, tell);
        });
    }

    /// Chạy `work` ở luồng mới. `lost` là câu trả lời khi `work` không chạy hết: hệ điều hành không cho thêm luồng, hoặc panic.
    fn start(&self, lost: PlatformEvent, work: impl FnOnce() -> PlatformEvent + Send + 'static) {
        self.start_telling(lost, move |mut answer| {
            answer.event = Some(work());
            drop(answer);
        });
    }

    /// Như `start`, nhưng `work` tự chọn lúc trả lời: lúc nó thả [`Answer`].
    fn start_telling(&self, lost: PlatformEvent, work: impl FnOnce(Answer) + Send + 'static) {
        let answer = Answer {
            event: Some(lost),
            sender: self.sender.clone(),
            proxy: self.proxy.clone(),
        };
        // Không tạo được luồng thì closure bị thả ngay, và `Answer` gửi `lost`.
        let _ = std::thread::Builder::new()
            .name("pavo-background".into())
            .spawn(move || work(answer));
    }

    /// Kết quả kế tiếp để phát cho ứng dụng.
    pub(super) fn take(&mut self) -> Option<PlatformEvent> {
        let event = self.receiver.try_recv().ok()?;
        match event {
            PlatformEvent::ClipboardImage(_) => self.image_pending = false,
            #[cfg(feature = "file-dialog")]
            PlatformEvent::FileDialogClosed(_) => self.dialog_open = false,
            #[cfg(feature = "open-file")]
            PlatformEvent::FileOpened { .. } | PlatformEvent::LinkOpened { .. } => {
                self.opening = self.opening.saturating_sub(1);
            }
            _ => {}
        }
        Some(event)
    }
}

/// Câu trả lời của một việc nền, gửi khi bị thả: mọi lối ra của việc đó đều gửi đúng một câu.
struct Answer {
    event: Option<PlatformEvent>,
    sender: Sender<PlatformEvent>,
    proxy: Proxy,
}

impl Drop for Answer {
    fn drop(&mut self) {
        // Vòng lặp đã đóng thì không còn ai nhận.
        if let Some(event) = self.event.take()
            && self.sender.send(event).is_ok()
        {
            self.proxy.answered();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::graphics::image::DecodedImage;
    use crate::runtime::scheduler::Waker;

    struct Bell(std::sync::Mutex<Sender<()>>);

    impl Waker for Bell {
        fn wake(&self) -> bool {
            self.0.lock().unwrap().send(()).is_ok()
        }
    }

    fn background() -> (Background, Proxy, Receiver<()>) {
        let (sender, bell) = channel();
        let proxy = Proxy::new(Bell(sender.into()));
        (Background::new(proxy.clone()), proxy, bell)
    }

    fn wait(bell: &Receiver<()>) {
        bell.recv_timeout(Duration::from_secs(20))
            .expect("vòng lặp không được đánh thức");
    }

    #[test]
    fn a_decoded_image_wakes_the_loop_and_waits_there() {
        let (mut background, proxy, bell) = background();
        let image = DecodedImage::from_rgba8(1, 1, vec![1, 2, 3, 4]).unwrap();
        let answer = image.clone();
        let here = std::thread::current().id();
        background.decode(Box::new(move || {
            assert_ne!(std::thread::current().id(), here);
            Ok(answer)
        }));
        assert!(background.image_pending());
        wait(&bell);
        let requests = proxy.take();
        assert!(requests.answered);
        assert!(!requests.woken, "ứng dụng không được nhận `Woken`");
        assert_eq!(
            background.take(),
            Some(PlatformEvent::ClipboardImage(Ok(image)))
        );
        assert!(!background.image_pending());
        assert_eq!(background.take(), None);
    }

    #[cfg(all(
        feature = "file-dialog",
        not(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))
    ))]
    #[test]
    fn one_dialog_is_open_until_its_answer_is_taken() {
        let (mut background, _proxy, bell) = background();
        assert!(background.dialog_ready());
        for answer in [Ok(vec!["a".into()]), Err(FileDialogError::Cancelled)] {
            let given = answer.clone();
            background.wait_for_dialog(Box::new(move || given));
            wait(&bell);
            assert!(!background.dialog_ready());
            assert!(!background.image_pending());
            let event = background.take();
            assert_eq!(event, Some(PlatformEvent::FileDialogClosed(answer)));
            assert!(background.dialog_ready());
            background.proxy.take();
        }
        background.wait_for_dialog(Box::new(|| panic!("cố ý")));
        wait(&bell);
        let event = background.take();
        assert!(
            matches!(
                event,
                Some(PlatformEvent::FileDialogClosed(Err(
                    FileDialogError::Failed(_)
                )))
            ),
            "{event:?}"
        );
        assert!(background.dialog_ready());
    }

    #[cfg(feature = "open-file")]
    const SLOTS: Option<usize> = if open_file::SUPPORTED {
        Some(open_file::LIMIT)
    } else {
        None
    };

    /// Câu trả lời tới trước khi việc mở kết thúc: ứng dụng được mở có thể sống rất lâu. Nó mang đường dẫn như ứng dụng đã đưa, còn hệ
    /// thống nhận đường dẫn tuyệt đối.
    #[cfg(feature = "open-file")]
    #[test]
    fn an_opened_file_is_answered_while_the_other_application_still_runs() {
        let (mut background, _proxy, bell) = background();
        assert_eq!(background.open_slots(), SLOTS);
        let (seen, given) = channel();
        let (end, running) = channel::<()>();
        background.open_file_with("-a.mp4".into(), move |path, tell| {
            seen.send(path.to_owned()).unwrap();
            tell(Ok(()));
            let _ = running.recv();
        });
        wait(&bell);
        assert_eq!(
            given.recv().unwrap(),
            std::env::current_dir().unwrap().join("-a.mp4")
        );
        assert_eq!(background.open_slots(), SLOTS.map(|slots| slots - 1));
        let answer = PlatformEvent::FileOpened {
            path: "-a.mp4".into(),
            result: Ok(()),
        };
        assert_eq!(background.take(), Some(answer));
        assert_eq!(background.open_slots(), SLOTS);
        drop(end);
        assert!(
            bell.recv_timeout(Duration::from_millis(200)).is_err(),
            "chỉ một câu trả lời"
        );
        assert_eq!(background.take(), None);
    }

    #[cfg(feature = "open-file")]
    #[test]
    fn every_end_of_opening_a_file_is_answered_once() {
        let (mut background, _proxy, bell) = background();
        // Đường dẫn rỗng không tới được hệ thống.
        background.open_file_with(PathBuf::new(), |_, _| panic!("không được gọi"));
        wait(&bell);
        let missing = PlatformEvent::FileOpened {
            path: PathBuf::new(),
            result: Err(OpenFileError::NotFound),
        };
        assert_eq!(background.take(), Some(missing));
        background.proxy.take();
        background.open_file_with("a".into(), |_, _| panic!("cố ý"));
        wait(&bell);
        let event = background.take();
        assert!(
            matches!(
                event,
                Some(PlatformEvent::FileOpened {
                    result: Err(OpenFileError::Failed(_)),
                    ..
                })
            ),
            "{event:?}"
        );
        assert_eq!(background.open_slots(), SLOTS);
        assert_eq!(background.take(), None);
    }

    /// Liên kết chiếm chỗ như tệp, chạy ở luồng khác, và được trả lời đúng một lần, kể cả khi việc mở hỏng.
    #[cfg(feature = "open-file")]
    #[test]
    fn a_link_is_opened_on_another_thread_and_answered_once() {
        let (mut background, _proxy, bell) = background();
        let url = "https://example.com/?a=b";
        let here = std::thread::current().id();
        let wanted = [
            (Ok(()), Ok(())),
            (
                Err(OpenFileError::NoApplication),
                Err(OpenLinkError::NoApplication),
            ),
        ];
        for (told, answer) in wanted {
            background.open_link_with(url.into(), move |link, tell| {
                assert_ne!(std::thread::current().id(), here);
                assert_eq!(link, url);
                tell(told);
            });
            assert_eq!(background.open_slots(), SLOTS.map(|slots| slots - 1));
            wait(&bell);
            let event = PlatformEvent::link_opened(url.into(), answer);
            assert_eq!(background.take(), Some(event));
            assert_eq!(background.open_slots(), SLOTS);
            background.proxy.take();
        }
        background.open_link_with(url.into(), |_, _| panic!("cố ý"));
        wait(&bell);
        let event = background.take();
        assert!(
            matches!(
                event,
                Some(PlatformEvent::LinkOpened {
                    result: Err(OpenLinkError::Failed(_)),
                    ..
                })
            ),
            "{event:?}"
        );
        assert_eq!(background.open_slots(), SLOTS);
        assert_eq!(background.take(), None);
    }

    /// Tám lời gọi cùng lúc, xen tệp với liên kết: mỗi cái được trả lời đúng một lần bằng đúng loại của nó, và mọi chỗ được trả lại.
    /// Ba lượt liền, nên một chỗ bị mất sẽ lộ ra. Lượt cuối đóng cửa sổ khi chưa cái nào xong: không luồng nào kẹt hay panic.
    #[cfg(feature = "open-file")]
    #[test]
    fn a_burst_of_files_and_links_is_answered_and_survives_a_closed_window() {
        let (mut background, _proxy, _bell) = background();
        for closed in [false, false, true] {
            let (done, finished) = channel();
            let gate = std::sync::Arc::new(std::sync::Barrier::new(open_file::LIMIT + 1));
            for i in 0..open_file::LIMIT {
                let (gate, done) = (gate.clone(), done.clone());
                let open = move |tell: open_file::Tell| {
                    gate.wait();
                    tell(Ok(()));
                    done.send(()).unwrap();
                };
                if i % 2 == 0 {
                    background.open_link_with(format!("https://a/{i}"), move |_, tell| open(tell));
                } else {
                    background.open_file_with(i.to_string().into(), move |_, tell| open(tell));
                }
            }
            assert_eq!(background.open_slots(), SLOTS.map(|_| 0));
            if closed {
                background = self::background().0;
            }
            gate.wait();
            for _ in 0..open_file::LIMIT {
                finished.recv_timeout(Duration::from_secs(20)).unwrap();
            }
            let mut answers = Vec::new();
            while let Some(event) = background.take() {
                answers.push(match event {
                    PlatformEvent::LinkOpened { url, result } => (url, result.is_ok()),
                    PlatformEvent::FileOpened { path, result } => {
                        (path.display().to_string(), result.is_ok())
                    }
                    other => panic!("{other:?}"),
                });
            }
            answers.sort();
            let wanted = [
                "1",
                "3",
                "5",
                "7",
                "https://a/0",
                "https://a/2",
                "https://a/4",
                "https://a/6",
            ];
            let mut wanted = wanted.map(|name| (name.to_owned(), true)).to_vec();
            if closed {
                wanted.clear();
            }
            assert_eq!(answers, wanted);
            assert_eq!(background.open_slots(), SLOTS);
        }
    }

    /// Không có câu trả lời thì ứng dụng chờ mãi và không dán được ảnh nào nữa.
    #[test]
    fn a_job_that_panics_still_answers() {
        let (mut background, _proxy, bell) = background();
        background.decode(Box::new(|| panic!("cố ý")));
        wait(&bell);
        assert!(matches!(
            background.take(),
            Some(PlatformEvent::ClipboardImage(Err(ClipboardError::Os(_))))
        ));
        assert!(!background.image_pending());
    }
}
