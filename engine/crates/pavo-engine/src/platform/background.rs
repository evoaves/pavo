//! Việc chạy ở luồng khác mà kết quả là một sự kiện cho ứng dụng: giải mã ảnh dán, hộp thoại chọn tệp. Kết quả chờ ở đây tới khi
//! vòng lặp được `Proxy` đánh thức và lấy ra.

use std::sync::mpsc::{Receiver, Sender, channel};

use crate::runtime::clipboard::{ClipboardError, ImageJob};
use crate::runtime::event::PlatformEvent;
#[cfg(feature = "file-dialog")]
use crate::runtime::file_dialog::FileDialogError;
use crate::runtime::scheduler::Proxy;

/// Các việc nền của một cửa sổ; mỗi loại nhiều nhất một việc một lúc.
pub(super) struct Background {
    proxy: Proxy,
    sender: Sender<PlatformEvent>,
    receiver: Receiver<PlatformEvent>,
    image_pending: bool,
    #[cfg(feature = "file-dialog")]
    dialog_open: bool,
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

    /// Chạy `work` ở luồng mới. `lost` là câu trả lời khi `work` không chạy hết: hệ điều hành không cho thêm luồng, hoặc panic.
    fn start(&self, lost: PlatformEvent, work: impl FnOnce() -> PlatformEvent + Send + 'static) {
        let mut answer = Answer {
            event: Some(lost),
            sender: self.sender.clone(),
            proxy: self.proxy.clone(),
        };
        // Không tạo được luồng thì closure bị thả ngay, và `Answer` gửi `lost`.
        let _ = std::thread::Builder::new()
            .name("pavo-background".into())
            .spawn(move || {
                answer.event = Some(work());
                drop(answer);
            });
    }

    /// Kết quả kế tiếp để phát cho ứng dụng.
    pub(super) fn take(&mut self) -> Option<PlatformEvent> {
        let event = self.receiver.try_recv().ok()?;
        match event {
            PlatformEvent::ClipboardImage(_) => self.image_pending = false,
            #[cfg(feature = "file-dialog")]
            PlatformEvent::FileDialogClosed(_) => self.dialog_open = false,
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
