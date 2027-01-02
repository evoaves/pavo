//! macOS: chương trình `open` của hệ thống (ADR 0029 QĐ-4).

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use super::Tell;
use super::command::{Keep, Ran, run};
use crate::runtime::open_file::OpenFileError;

#[cfg(target_os = "macos")]
pub(super) fn open(path: &Path, tell: Tell) {
    open_with(
        Command::new("/usr/bin/open"),
        path,
        Duration::from_secs(5),
        tell,
    );
}

#[cfg(target_os = "macos")]
pub(super) fn open_link(url: &str, tell: Tell) {
    open_link_with(
        Command::new("/usr/bin/open"),
        url,
        Duration::from_secs(5),
        tell,
    );
}

/// `open` mở một tệp có tên như vậy trước khi hiểu chữ là địa chỉ, nên nó đứng ở `/`, nơi không ứng dụng nào đặt được thư mục `https:`.
fn open_link_with(mut command: Command, url: &str, patience: Duration, tell: Tell) {
    command.current_dir("/");
    open_with(command, Path::new(url), patience, tell);
}

fn open_with(mut command: Command, path: &Path, patience: Duration, tell: Tell) {
    let outcome = match run(command.arg(path), Keep::Errors, patience) {
        Ok(Ran::Running(mut child)) => {
            tell(Ok(()));
            let _ = child.wait();
            return;
        }
        Ok(Ran::Ended(status, _)) if status.success() => Ok(()),
        Ok(Ran::Ended(status, text)) => {
            let text = text.unwrap_or_default();
            // `open` chỉ có một mã thoát cho mọi lỗi. -10814 là `kLSApplicationNotFoundErr`.
            // Chữ đó có tên của tệp, nên bỏ tên đi trước khi tìm.
            let said = text.replace(&*path.to_string_lossy(), "");
            let missing = ["No application knows how to open", "-10814"];
            if missing.iter().any(|sign| said.contains(sign)) {
                Err(OpenFileError::NoApplication)
            } else if text.is_empty() {
                Err(OpenFileError::Failed(format!("open: {status}")))
            } else {
                Err(OpenFileError::Failed(text))
            }
        }
        Err(error) => Err(OpenFileError::Failed(format!("open: {error}"))),
    };
    tell(outcome);
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::super::Outcome;
    use super::*;

    /// `open` giả là một đoạn `sh`.
    fn outcome(script: &str) -> Outcome {
        outcome_for("/a b.mp4", script)
    }

    fn outcome_for(path: &str, script: &str) -> Outcome {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        let (sender, answer) = channel();
        open_with(
            command,
            Path::new(path),
            Duration::from_secs(20),
            Box::new(move |outcome| sender.send(outcome).unwrap()),
        );
        answer.try_recv().expect("phải có đúng một câu trả lời")
    }

    #[test]
    fn open_gets_the_path_and_its_answer_is_read() {
        assert_eq!(outcome(r#"[ "$0" = "/a b.mp4" ]"#), Ok(()));
        for text in [
            "No application knows how to open /a b.mp4.",
            "The application cannot be opened (kLSApplicationNotFoundErr: -10814).",
        ] {
            assert_eq!(
                outcome(&format!("echo '{text}' >&2; exit 1")),
                Err(OpenFileError::NoApplication)
            );
        }
        assert_eq!(
            outcome("echo 'The file /a b.mp4 does not exist.' >&2; exit 1"),
            Err(OpenFileError::Failed(
                "The file /a b.mp4 does not exist.".into()
            ))
        );
        // Tên của tệp nằm trong chữ đó, và không được quyết định lý do.
        let named = outcome_for(
            "/report-10814.pdf",
            r#"echo "The file $0 cannot be read." >&2; exit 1"#,
        );
        assert!(matches!(named, Err(OpenFileError::Failed(_))));
        assert!(matches!(outcome("exit 7"), Err(OpenFileError::Failed(why)) if why.contains('7')));
    }

    /// `open` tìm một tệp cùng tên trước khi hiểu chữ là địa chỉ: ở `/` không ai đặt được một thư mục `https:`.
    #[test]
    fn open_gets_a_link_as_it_is_and_looks_for_no_file() {
        let outcome = |script: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            let (sender, answer) = channel();
            open_link_with(
                command,
                "https://a.b/$(exit 9)?c='d'&e",
                Duration::from_secs(20),
                Box::new(move |outcome| sender.send(outcome).unwrap()),
            );
            answer.try_recv().expect("phải có đúng một câu trả lời")
        };
        let same =
            r#"[ "$#" = 0 ] && [ "$0" = "https://a.b/\$(exit 9)?c='d'&e" ] && [ "$(pwd)" = / ]"#;
        assert_eq!(outcome(same), Ok(()));
        assert_eq!(
            outcome("echo \"No application knows how to open URL $0\" >&2; exit 1"),
            Err(OpenFileError::NoApplication)
        );
        assert!(matches!(outcome("exit 7"), Err(OpenFileError::Failed(_))));
    }
}
