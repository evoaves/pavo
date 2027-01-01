//! The default report, which goes to the standard error of a process of its own.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::engine::{self, FrameOutcome};

use super::support::{DUPLICATE_K, Stage, form};

/// What a child process may need on a busy machine.
const CHILD_LIMIT: Duration = Duration::from_secs(60);

/// Reads `pipe` to its end while the process at the other end runs: one that fills a pipe waits for a reader.
fn read(mut pipe: impl Read + Send + 'static) -> JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).expect("a readable pipe");
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// A process that runs one test of this binary, where [`in_child`] does the work. Its standard input stays open and
/// empty until it ended.
struct TestProcess {
    child: Child,
    marker: String,
    stdout: Option<JoinHandle<String>>,
    /// None when standard error goes somewhere else.
    stderr: Option<JoinHandle<String>>,
}

impl TestProcess {
    fn start(name: &str, stderr: Stdio) -> Self {
        let marker = format!("{CHILD}{}", std::process::id());
        let binary = std::env::current_exe().expect("the path of the test binary");
        let mut child = Command::new(binary)
            // The marker is a second filter, which no test matches.
            .args(["--exact", &format!("app::tests::process::{name}"), &marker])
            .arg("--nocapture")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .expect("the test binary starts");
        Self {
            stdout: child.stdout.take().map(read),
            stderr: child.stderr.take().map(read),
            child,
            marker,
        }
    }

    /// What the process wrote to standard error. An error when it had to be stopped, or when not exactly the one test
    /// ran, did its work and passed.
    ///
    /// The state of the process decides, not the clock: one that ended was in time, even when this thread sees it only
    /// after `limit`. One that still runs after `limit` is stopped.
    fn finish(mut self, limit: Duration) -> Result<String, String> {
        let deadline = Instant::now() + limit;
        let stopped = loop {
            // Read before the state, so a process that is stopped was still running after `limit`.
            let late = Instant::now() >= deadline;
            let state = self.child.try_wait().expect("the state of the child");
            if state.is_some() {
                break false;
            }
            if late {
                self.child.kill().expect("the child can be stopped");
                break true;
            }
            thread::sleep(Duration::from_millis(5));
        };

        let status = self.child.wait().expect("the end of the child");
        let [stdout, stderr] = [self.stdout, self.stderr].map(|reader| {
            reader.map_or_else(String::new, |reader| reader.join().expect("the output"))
        });
        let one_test_worked = stdout.lines().any(|line| line == "running 1 test")
            && stdout.contains("test result: ok. 1 passed; 0 failed;")
            && stdout.contains(&self.marker);
        if !stopped && status.success() && one_test_worked {
            return Ok(stderr);
        }
        let end = if stopped { "stopped" } else { "ended" };
        Err(format!("{end}, {status}\n{stdout}\n{stderr}"))
    }
}

/// Runs the test `name` of this module in a [`TestProcess`] that gets as much time as it may need.
fn run_child(name: &str, stderr: Stdio) -> Result<String, String> {
    TestProcess::start(name, stderr).finish(CHILD_LIMIT)
}

/// With the id of the parent, the argument that tells a process that it is a child. Not an environment variable: one
/// that is set already would turn the tests themselves into children, which check nothing.
const CHILD: &str = "child-of-process-";

/// Does the work of a child, if this process is one, and confirms it to the parent.
fn in_child(work: fn()) -> bool {
    let marker = std::env::args().find(|argument| argument.starts_with(CHILD));
    if let Some(marker) = &marker {
        work();
        println!("{marker}");
    }
    marker.is_some()
}

/// Waits for input, which never comes: a parent that works stops this process. `CHILD_LIMIT` is for one that does not,
/// so that its test fails instead of running for ever.
fn wait_for_input() {
    thread::spawn(|| {
        thread::sleep(CHILD_LIMIT);
        std::process::exit(1);
    });
    let _ = std::io::stdin().read_line(&mut String::new());
}

#[test]
fn a_child_that_does_not_finish_its_work_is_an_error() {
    if in_child(wait_for_input) {
        return;
    }
    let name = "a_child_that_does_not_finish_its_work_is_an_error";
    let child = TestProcess::start(name, Stdio::piped());
    let late = child.finish(Duration::from_millis(100));
    // Without the marker: the process did not get to the end of its work before it was stopped.
    assert!(
        late.as_ref()
            .is_err_and(|e| e.starts_with("stopped") && !e.contains(CHILD)),
        "{late:?}"
    );
    // The test binary ends with success when no test has the name.
    let missing = run_child("no_such_test", Stdio::piped());
    assert!(
        missing.as_ref().is_err_and(|e| e.starts_with("ended")),
        "{missing:?}"
    );
}

/// The parent may get no time to look at the child until the limit is over.
#[test]
fn a_child_that_ended_is_in_time_however_late_it_is_seen() {
    if in_child(|| {}) {
        return;
    }
    let name = "a_child_that_ended_is_in_time_however_late_it_is_seen";
    let mut process = TestProcess::start(name, Stdio::piped());
    process.child.wait().expect("the end of the child");
    // With a limit of zero, the first look at the child comes after the limit.
    assert_eq!(process.finish(Duration::ZERO), Ok(String::new()));
}

/// More than a pipe holds. Without privileges that is at most 1 MiB on Linux, and less on Windows.
const MUCH: usize = 2 << 20;

#[test]
fn a_child_that_fills_its_pipes_finishes() {
    let much = || {
        println!("{}", "x".repeat(MUCH));
        eprint!("{}", "x".repeat(MUCH));
    };
    if in_child(much) {
        return;
    }
    let name = "a_child_that_fills_its_pipes_finishes";
    let stderr = run_child(name, Stdio::piped());
    let start = |error: String| error.chars().take(100).collect::<String>();
    assert_eq!(stderr.map(|text| text.len()).map_err(start), Ok(MUCH));
}

/// Two failures of an application that does not call `on_error`.
fn fail_twice() {
    let mut stage = Stage::of(form());
    stage.open();
    for duplicate in [Some("k"), None, Some("k")] {
        stage.state().duplicate = duplicate;
        stage.rebuild().rebuild();
    }
}

#[test]
fn failures_go_to_standard_error_by_default() {
    if in_child(fail_twice) {
        return;
    }
    let name = "failures_go_to_standard_error_by_default";
    let stderr = run_child(name, Stdio::piped());
    let lines = format!("pavo: {DUPLICATE_K}\n").repeat(2);
    assert_eq!(stderr, Ok(lines));
}

/// Failures with line breaks in their texts, one from the application and one from the engine.
fn fail_with_line_breaks() {
    let mut stage = Stage::of(form());
    stage.open();
    stage.state().duplicate = Some("a\r\nb");
    stage.send(PlatformEvent::RedrawRequested);
    let error = engine::Error::Surface("timeout\nlost\r".to_owned());
    stage.send(PlatformEvent::Frame(FrameOutcome::GpuError(error)));
}

#[test]
fn a_default_report_is_one_line() {
    if in_child(fail_with_line_breaks) {
        return;
    }
    let stderr = run_child("a_default_report_is_one_line", Stdio::piped());
    let view = DUPLICATE_K.replace("`k`", r"`a\r\nb`");
    let lines = format!("pavo: {view}\npavo: surface: timeout\\nlost\\r\n");
    assert_eq!(stderr, Ok(lines));
}

/// The application of the next test, with an id of its own for each run of the tests.
#[cfg(feature = "single-instance")]
fn single(run: u32) -> crate::app::Application<super::support::Editor> {
    use super::support::{Order, editor};

    editor()
        .on_start(Order::Start)
        .single_instance(format!("pavo.sdk.test.{run}"), |launch| {
            Order::Text(format!("{:?}", launch.arguments()))
        })
}

#[cfg(feature = "single-instance")]
fn start_a_second_copy() {
    let marker = std::env::args()
        .find_map(|argument| argument.strip_prefix(CHILD).map(str::to_owned))
        .expect("the marker");
    let ended = single(marker.parse().expect("the id of the parent")).run();
    assert_eq!(ended, Ok(()));
}

/// Runs `first`, which has the claim, on the event loop of the engine and without a window, until the launch of `second`
/// arrives. The test `name` started that process. Skipped without system fonts.
#[cfg(feature = "single-instance")]
fn receive_the_second_copy(
    name: &str,
    first: crate::app::Application<super::support::Editor>,
    second: TestProcess,
) {
    use pavo_ui::engine::geometry::Size;
    use pavo_ui::engine::headless::{self, HeadlessConfig};
    use pavo_ui::engine::platform::{App, Context};

    use super::support::{Editor, Order, parts};
    use crate::app::application::Runner;

    struct UntilStartedAgain<'a> {
        runner: Runner<Editor>,
        received: &'a mut Vec<Order>,
    }

    impl App for UntilStartedAgain<'_> {
        fn event(&mut self, event: PlatformEvent, cx: &mut Context<'_>) {
            self.runner.event(event, cx);
            self.received
                .clone_from(&self.runner.ui.app().state.received);
            if self.received.len() > 1 {
                cx.exit();
            }
        }
    }

    let (_, mut runner) = parts(first);
    runner.ui = runner.ui.with_draw(false);
    let mut received = Vec::new();
    let config = HeadlessConfig::new(Size::new(200.0, 100.0)).with_duration(Some(CHILD_LIMIT));
    let app = UntilStartedAgain {
        runner,
        received: &mut received,
    };
    let ended = headless::run(config, app, |_| {});
    if let Err(engine::Error::Font(reason)) = &ended {
        super::engine::skip("no system fonts", reason);
        return;
    }
    assert_eq!(ended, Ok(()));
    let marker = second.marker.clone();
    second.finish(CHILD_LIMIT).expect("the second copy ends");
    let test = format!("app::tests::process::{name}");
    let arguments = format!("{:?}", ["--exact", &test, &marker, "--nocapture"]);
    assert_eq!(received, [Order::Start, Order::Text(arguments)]);
}

/// The second copy is a process of its own, which calls `Application::run` like an application does.
#[cfg(feature = "single-instance")]
#[test]
fn a_second_process_sends_its_arguments_and_ends_without_a_window() {
    if in_child(start_a_second_copy) {
        return;
    }
    let first = single(std::process::id())
        .claim()
        .expect("an answer")
        .expect("no other copy");
    let name = "a_second_process_sends_its_arguments_and_ends_without_a_window";
    let second = TestProcess::start(name, Stdio::piped());
    receive_the_second_copy(name, first, second);
}

/// The id of the tests with an early claim. A child gets the id of its parent from its marker.
#[cfg(feature = "single-instance")]
fn early_id(test: &str) -> String {
    let parent = std::env::args().find_map(|argument| argument.strip_prefix(CHILD)?.parse().ok());
    format!("pavo.sdk.{test}.{}", parent.unwrap_or(std::process::id()))
}

/// The second copy starts while the first one still does its slow work between the claim and `run`.
#[cfg(feature = "single-instance")]
#[test]
fn a_second_process_waits_for_the_slow_work_after_an_early_claim() {
    use super::support::{Order, editor};
    use crate::app::InstanceClaim;

    let second_copy = || {
        let claim = InstanceClaim::claim(early_id("slow")).expect("an answer");
        assert!(claim.is_none(), "the first copy runs");
    };
    if in_child(second_copy) {
        return;
    }
    let claim = InstanceClaim::claim(early_id("slow"))
        .expect("an answer")
        .expect("no other copy");
    let name = "a_second_process_waits_for_the_slow_work_after_an_early_claim";
    let mut second = TestProcess::start(name, Stdio::piped());
    thread::sleep(Duration::from_secs(1));
    let state = second.child.try_wait().expect("the state of the child");
    assert_eq!(state, None, "nobody took the launch yet");
    let first = editor()
        .on_start(Order::Start)
        .single_instance_claimed(claim, |launch| {
            Order::Text(format!("{:?}", launch.arguments()))
        })
        .claim()
        .expect("an answer")
        .expect("the claim is held");
    receive_the_second_copy(name, first, second);
}

/// A first copy that fails in its slow work never calls `run`, and does not even drop the claim.
#[cfg(feature = "single-instance")]
#[test]
fn a_process_that_ends_between_the_claim_and_run_does_not_stand_in_the_way() {
    use crate::app::InstanceClaim;

    fn note() -> std::path::PathBuf {
        std::env::temp_dir().join(early_id("unused"))
    }
    let first_copy = || {
        let claim = InstanceClaim::claim(early_id("unused")).expect("an answer");
        std::mem::forget(claim.expect("no other copy"));
        std::fs::write(note(), "").expect("a note for the parent");
        // The parent asks now, and nobody answers it.
        thread::sleep(Duration::from_secs(1));
    };
    if in_child(first_copy) {
        return;
    }
    let name = "a_process_that_ends_between_the_claim_and_run_does_not_stand_in_the_way";
    let first = TestProcess::start(name, Stdio::piped());
    let deadline = Instant::now() + CHILD_LIMIT;
    while !note().exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    std::fs::remove_file(note()).expect("the first copy has the claim");
    let claim = InstanceClaim::claim(early_id("unused")).expect("an answer");
    assert!(claim.is_some(), "this process is the first copy now");
    first.finish(CHILD_LIMIT).expect("the first copy ends");
    // A claim that is dropped without `run` frees the place as well.
    drop(claim);
    let again = InstanceClaim::claim(early_id("unused")).expect("an answer");
    assert!(again.is_some());
}

/// A windowed program may have no usable standard error.
#[cfg(target_os = "linux")]
#[test]
fn a_standard_error_that_cannot_be_written_is_ignored() {
    if in_child(fail_twice) {
        return;
    }
    let full = std::fs::File::options()
        .write(true)
        .open("/dev/full")
        .expect("/dev/full");
    let name = "a_standard_error_that_cannot_be_written_is_ignored";
    let ended = run_child(name, full.into());
    assert_eq!(ended, Ok(String::new()));
}
