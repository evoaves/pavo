//! Linux: `xdg-open` (ADR 0029 QĐ-3).

use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::{Child, Command};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};

use super::Tell;
use super::command::{Keep, Ran, run};
use crate::runtime::open_file::OpenFileError;

/// Một chương trình và các tham số đứng trước tham số cuối.
struct Tool(&'static str, &'static [&'static str]);

impl Tool {
    fn on(&self, last: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(self.0);
        command.args(self.1).arg(last);
        command
    }
}

struct Tools {
    open: Tool,
    /// In ra kiểu MIME của một tệp.
    kind: Tool,
    /// In ra ứng dụng mặc định của một kiểu MIME; không có thì không in gì.
    default: Tool,
    patience: Duration,
}

const XDG: Tools = Tools {
    open: Tool("xdg-open", &[]),
    kind: Tool("xdg-mime", &["query", "filetype"]),
    default: Tool("xdg-mime", &["query", "default"]),
    patience: Duration::from_secs(5),
};

pub(super) fn open(path: &Path, tell: Tell) {
    XDG.open(path, tell);
}

pub(super) fn open_link(url: &str, tell: Tell) {
    XDG.open_link(url, tell);
}

impl Tools {
    /// `url` đã qua `check_link`, nên không có gì mà đoạn shell của `xdg-open` hiểu khác đi. Đứng ở `/`: không thư mục nào của ứng dụng
    /// bị hiểu thành `https:`.
    fn open_link(&self, url: &str, tell: Tell) {
        let secure = url.as_bytes().get(4).is_some_and(|byte| *byte != b':');
        let kind = if secure { "https" } else { "http" };
        let mut command = self.open.on(url);
        command.current_dir("/");
        self.start(command, || Some(format!("x-scheme-handler/{kind}")), tell);
    }

    fn open(&self, path: &Path, tell: Tell) {
        // `xdg-open` là một đoạn shell: nó xét từng dòng của tên để tìm URL, và có lúc cho tên đi qua `echo`, mà `echo` của `dash` hiểu
        // dấu chéo ngược. Khi đó nó mở một tệp khác.
        if path
            .as_os_str()
            .as_bytes()
            .iter()
            .any(|byte| b"\n\r\\".contains(byte))
        {
            return tell(Err(OpenFileError::Failed(
                "xdg-open cannot open a path with a line break or a backslash".into(),
            )));
        }
        self.start(self.open.on(path), || self.kind_of(path), tell);
    }

    /// Chạy `command`, là `xdg-open`. `kind` cho kiểu MIME của thứ được mở, chỉ được hỏi khi không mở được.
    fn start(&self, mut command: Command, kind: impl FnOnce() -> Option<String>, tell: Tell) {
        let outcome = match run(&mut command, Keep::Nothing, self.patience) {
            // Không có desktop thì `xdg-open` tự chạy ứng dụng, và chỉ kết thúc cùng nó.
            Ok(Ran::Running(mut child)) => {
                tell(Ok(()));
                let _ = child.wait();
                return;
            }
            Ok(Ran::Ended(status, _)) => match status.code() {
                Some(0) => Ok(()),
                Some(2) => Err(OpenFileError::NotFound),
                // Cả 3 và 4 đều có thể là một ứng dụng đã chạy rồi hỏng.
                _ if kind().is_some_and(|kind| self.has_no_application(&kind)) => {
                    Err(OpenFileError::NoApplication)
                }
                _ => Err(OpenFileError::Failed(format!("xdg-open: {status}"))),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(OpenFileError::Unsupported)
            }
            Err(error) => Err(OpenFileError::Failed(format!("xdg-open: {error}"))),
        };
        tell(outcome);
    }

    /// Kiểu MIME của tệp, nếu hệ thống biết.
    fn kind_of(&self, path: &Path) -> Option<String> {
        let (code, kind) = self.ask(self.kind.on(path))?;
        (code == 0 && !kind.is_empty()).then_some(kind)
    }

    /// Hệ thống nói rõ là không có ứng dụng nào cho kiểu đó.
    fn has_no_application(&self, kind: &str) -> bool {
        // Một số bản `xdg-mime` trả 4 khi không tìm thấy.
        self.ask(self.default.on(kind))
            .is_some_and(|(code, name)| [0, 4].contains(&code) && name.is_empty())
    }

    /// Mã thoát và chữ mà `command` in ra; `None` nếu không có đủ cả hai.
    fn ask(&self, mut command: Command) -> Option<(i32, String)> {
        match run(&mut command, Keep::Output, self.patience).ok()? {
            Ran::Ended(status, text) => status.code().zip(text),
            Ran::Running(mut child) => {
                stop(&mut child);
                None
            }
        }
    }
}

/// Dừng `child` và mọi tiến trình mà nó đã gọi: [`run`] cho nó một nhóm riêng. Chỉ dừng nó thì chương trình đang treo ở dưới còn lại
/// mãi, cùng luồng đọc chữ của chương trình đó. Nhóm còn đúng là của nó, vì chưa ai `wait` nó.
fn stop(child: &mut Child) {
    let _ = kill_process_group(Pid::from_child(child), Signal::KILL);
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc::channel;
    use std::time::Instant;

    use super::super::Outcome;
    use super::*;

    /// `xdg-open` giả là một đoạn `sh`; tham số cuối là `$0`. Không có ứng dụng nào được mở.
    fn tools(open: &'static [&'static str]) -> Tools {
        Tools {
            open: Tool("sh", open),
            kind: Tool("sh", &["-c", "echo video/mp4"]),
            default: Tool("sh", &["-c", "echo player.desktop"]),
            patience: Duration::from_secs(20),
        }
    }

    fn outcome(tools: &Tools, path: &str) -> Outcome {
        let (sender, answer) = channel();
        tools.open(
            Path::new(path),
            Box::new(move |outcome| sender.send(outcome).unwrap()),
        );
        answer.try_recv().expect("phải có đúng một câu trả lời")
    }

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("pavo-open-{}-{name}", std::process::id()))
    }

    #[test]
    fn the_real_programs_get_the_path_as_their_last_argument() {
        let shown = |command: Command| {
            let all = [command.get_program()]
                .into_iter()
                .chain(command.get_args());
            all.map(|part| part.to_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(XDG.open.on("/a b")), ["xdg-open", "/a b"]);
        assert_eq!(
            shown(XDG.kind.on("/a b")),
            ["xdg-mime", "query", "filetype", "/a b"]
        );
        assert_eq!(
            shown(XDG.default.on("video/mp4")),
            ["xdg-mime", "query", "default", "video/mp4"]
        );
    }

    #[test]
    fn a_strange_name_arrives_as_one_argument() {
        let path = "/tmp/-x $(exit 9) 'a\" & 100%20; ảnh.mp4";
        let same = tools(&[
            "-c",
            r#"[ "$#" = 0 ] && [ "$0" = "/tmp/-x \$(exit 9) 'a\" & 100%20; ảnh.mp4" ] || exit 1"#,
        ]);
        assert_eq!(outcome(&same, path), Ok(()));
        assert_ne!(outcome(&same, "/tmp/other"), Ok(()));
    }

    /// `xdg-open` xét tên theo từng dòng, nên dòng thứ hai có thể bị hiểu là URL.
    #[test]
    fn a_line_break_in_the_name_is_refused() {
        let fine = tools(&["-c", "exit 0"]);
        for path in ["/tmp/a\nhttps://example.com", "/tmp/a\rb"] {
            assert!(matches!(
                outcome(&fine, path),
                Err(OpenFileError::Failed(_))
            ));
        }
    }

    /// Không nhận ra desktop thì `xdg-open` cho tên đi qua `echo`, và `echo` của `dash` hiểu `\c` là "hết chữ": nó sẽ mở `/tmp/a.jar`.
    #[test]
    fn a_backslash_in_the_name_is_refused() {
        let fine = tools(&["-c", "exit 0"]);
        for path in [r"/tmp/a.jar\c.mp4", r"/tmp/a\nb.mp4", r"/tmp/d\c/a.mp4"] {
            assert!(matches!(
                outcome(&fine, path),
                Err(OpenFileError::Failed(_))
            ));
        }
    }

    #[test]
    fn the_exit_codes_become_reasons() {
        assert_eq!(outcome(&tools(&["-c", "exit 0"]), "/a"), Ok(()));
        assert_eq!(
            outcome(&tools(&["-c", "exit 2"]), "/a"),
            Err(OpenFileError::NotFound)
        );
        // Có ứng dụng cho loại này, nên lý do là thứ khác, kể cả khi mã là 3.
        for (script, code) in [(&["-c", "exit 3"], '3'), (&["-c", "exit 4"], '4')] {
            let why = outcome(&tools(script), "/a");
            assert!(matches!(why, Err(OpenFileError::Failed(why)) if why.contains(code)));
        }
    }

    /// Mã 4 là "không mở được", vì bất cứ lý do gì: hỏi tiếp xem có ứng dụng nào không.
    #[test]
    fn a_failure_without_a_registered_application_says_so() {
        for script in [&["-c", "exit 3"], &["-c", "exit 4"]] {
            let mut none = tools(script);
            none.default = Tool("sh", &["-c", r#"[ "$0" = video/mp4 ] || echo sai"#]);
            assert_eq!(outcome(&none, "/a"), Err(OpenFileError::NoApplication));
        }
        // Không biết kiểu của tệp, hay không hỏi được, thì không đoán.
        for (kind, default) in [
            (Tool("sh", &["-c", ":"]), Tool("sh", &["-c", ":"])),
            (
                Tool("sh", &["-c", "echo a/b"]),
                Tool("sh", &["-c", "exit 1"]),
            ),
            (
                Tool("sh", &["-c", "echo a/b"]),
                Tool("pavo-no-program", &[]),
            ),
            (Tool("pavo-no-program", &[]), Tool("sh", &["-c", ":"])),
        ] {
            let mut unknown = tools(&["-c", "exit 4"]);
            (unknown.kind, unknown.default) = (kind, default);
            assert!(matches!(
                outcome(&unknown, "/a"),
                Err(OpenFileError::Failed(_))
            ));
        }
    }

    #[test]
    fn a_system_without_xdg_open_is_unsupported() {
        let mut missing = tools(&[]);
        missing.open = Tool("pavo-no-program", &[]);
        assert_eq!(outcome(&missing, "/a"), Err(OpenFileError::Unsupported));
    }

    fn link_outcome(tools: &Tools, url: &str) -> Outcome {
        let (sender, answer) = channel();
        tools.open_link(url, Box::new(move |outcome| sender.send(outcome).unwrap()));
        answer.try_recv().expect("phải có đúng một câu trả lời")
    }

    /// Một tham số, nguyên văn, và từ `/`: không thư mục nào của ứng dụng bị hiểu thành `https:`.
    #[test]
    fn a_link_arrives_as_it_is() {
        let same = tools(&[
            "-c",
            r#"[ "$#" = 0 ] && [ "$0" = "https://a.b/\$(exit 9)?c='d'&e=%22;*#f" ] && [ "$(pwd)" = / ] || exit 1"#,
        ]);
        let url = "https://a.b/$(exit 9)?c='d'&e=%22;*#f";
        assert_eq!(link_outcome(&same, url), Ok(()));
        assert_ne!(link_outcome(&same, "https://a.b/"), Ok(()));
    }

    /// Hỏi ứng dụng cho `http` hay `https`, không hỏi kiểu của tệp.
    #[test]
    fn a_link_without_a_browser_says_so() {
        for (url, scheme) in [("https://a", "https"), ("HTTP://a", "http")] {
            let mut none = tools(&["-c", "exit 3"]);
            none.kind = Tool("pavo-no-program", &[]);
            assert!(matches!(
                link_outcome(&none, url),
                Err(OpenFileError::Failed(why)) if why.contains('3')
            ));
            none.default = match scheme {
                "https" => Tool(
                    "sh",
                    &["-c", r#"[ "$0" = x-scheme-handler/https ] || echo sai"#],
                ),
                _ => Tool(
                    "sh",
                    &["-c", r#"[ "$0" = x-scheme-handler/http ] || echo sai"#],
                ),
            };
            assert_eq!(link_outcome(&none, url), Err(OpenFileError::NoApplication));
        }
        let mut missing = tools(&[]);
        missing.open = Tool("pavo-no-program", &[]);
        assert_eq!(
            link_outcome(&missing, "https://a"),
            Err(OpenFileError::Unsupported)
        );
    }

    /// Không có desktop thì `xdg-open` tự chạy ứng dụng và chỉ kết thúc cùng nó.
    #[test]
    fn a_program_that_stays_counts_as_opened_and_leaves_no_zombie() {
        let note = scratch("pid");
        let mut slow = tools(&["-c", r#"echo $$ > "$0"; sleep 2; exit 4"#]);
        slow.patience = Duration::from_millis(500);
        let start = Instant::now();
        let (sender, answer) = channel();
        slow.open(
            &note,
            Box::new(move |outcome| sender.send((outcome, Instant::now())).unwrap()),
        );
        let (outcome, told) = answer.try_recv().unwrap();
        assert_eq!(outcome, Ok(()));
        // Trả lời trước khi chương trình xong, rồi mới chờ nó.
        assert!(start.elapsed() >= Duration::from_secs(2));
        assert!(told.elapsed() >= Duration::from_millis(500));
        let pid = std::fs::read_to_string(&note).unwrap();
        let _ = std::fs::remove_file(&note);
        assert!(!Path::new("/proc").join(pid.trim()).exists());
    }

    /// Chương trình hỏi thông tin mà treo thì bị dừng: câu trả lời vẫn tới.
    #[test]
    fn a_question_that_hangs_is_given_up() {
        let mut stuck = tools(&["-c", "exit 4"]);
        stuck.kind = Tool("sh", &["-c", "exec sleep 60"]);
        stuck.patience = Duration::from_secs(1);
        let start = Instant::now();
        assert!(matches!(
            outcome(&stuck, "/a"),
            Err(OpenFileError::Failed(_))
        ));
        assert!(start.elapsed() < Duration::from_secs(30));
    }

    /// `xdg-mime` là một đoạn shell: thứ treo thường là chương trình mà nó gọi, và chương trình đó cũng phải dừng.
    #[test]
    fn a_question_that_hangs_leaves_no_process() {
        let note = scratch("hung");
        let mut stuck = tools(&["-c", "exit 4"]);
        stuck.kind = Tool("sh", &["-c", r#"sleep 60 & echo $! > "$0"; wait"#]);
        stuck.patience = Duration::from_secs(1);
        let asked = outcome(&stuck, note.to_str().unwrap());
        assert!(matches!(asked, Err(OpenFileError::Failed(_))));
        let pid = std::fs::read_to_string(&note).unwrap();
        let _ = std::fs::remove_file(&note);
        let stat = Path::new("/proc").join(pid.trim()).join("stat");
        // Tiến trình mồ côi đã chết có thể còn chờ tiến trình gốc dọn.
        let runs = || std::fs::read_to_string(&stat).is_ok_and(|stat| !stat.contains(") Z "));
        let end = Instant::now() + Duration::from_secs(10);
        while runs() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!runs(), "`sleep` còn chạy");
    }

    /// Một tiến trình nền còn giữ ống thì không được chờ nó, và chữ thiếu không được hiểu là "không có ứng dụng".
    #[test]
    fn a_daemon_that_keeps_the_pipe_does_not_hold_the_answer() {
        let mut held = tools(&["-c", "exit 4"]);
        held.default = Tool("sh", &["-c", "sleep 20 & exit 0"]);
        held.patience = Duration::from_secs(1);
        let start = Instant::now();
        assert!(matches!(
            outcome(&held, "/a"),
            Err(OpenFileError::Failed(_))
        ));
        assert!(start.elapsed() < Duration::from_secs(15));
    }
}
