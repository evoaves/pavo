//! `Application::single_instance` without a second process; `process.rs` has the test with two.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::platform::instance::{Claim, InstanceError, Launch, claim};
use pavo_ui::engine::platform::{PlatformEvent, WindowCommand};
use pavo_ui::runtime::Ui;

use super::single_example;
use super::support::{Form, Msg, Stage, form, texts};
use crate::app::{Application, Error, InstanceClaim};

fn single(id: &str) -> Application<Form> {
    form().single_instance(id, |_| Msg::Save)
}

#[test]
fn an_id_that_cannot_be_used_is_an_error_of_run() {
    let ended = single("two words").run();
    let reason = InstanceError::InvalidId("two words".to_owned());
    assert_eq!(ended, Err(Error::SingleInstance(reason)));
}

#[test]
fn a_mistake_in_a_shortcut_comes_before_the_look_for_another_copy() {
    let chord = "N".to_owned();
    let ended = single("two words").shortcut("N", Msg::Save).run();
    assert_eq!(ended, Err(Error::PlainShortcut { chord }));
}

#[test]
fn the_launch_that_another_copy_took_ends_run() {
    let ended = single("a").answered(Ok(Claim::Forwarded));
    assert!(matches!(ended, Ok(None)));
}

#[test]
fn a_copy_that_does_not_answer_is_an_error_of_run() {
    for reason in [InstanceError::NoAnswer, InstanceError::TooLarge] {
        let ended = single("a").answered(Err(reason.clone()));
        assert_eq!(ended.err(), Some(Error::SingleInstance(reason)));
    }
}

#[test]
fn a_system_that_cannot_tell_is_reported_and_the_application_runs() {
    let reports = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&reports);
    let application = single("a").on_error(move |error| log.borrow_mut().push(error.clone()));
    let reason = InstanceError::Unavailable("no directory".to_owned());
    let Ok(Some(application)) = application.answered(Err(reason)) else {
        panic!("the application does not run");
    };
    assert_eq!(
        texts(&reports),
        ["cannot look for another running copy: no directory"]
    );
    Stage::of(application).open();
}

#[test]
fn the_example_opens_the_files_of_a_later_start_and_comes_to_the_front() {
    let launch = Launch::new(["a.txt", "b.txt"], "work");
    // The start message takes the same way to `Ui::on_message`.
    let message = single_example::Msg::StartedAgain(launch);
    let mut stage = Stage::of(single_example::application(Vec::new()).on_start(message));
    stage.open();
    let files = ["a.txt", "b.txt"].map(|file| PathBuf::from("work").join(file));
    assert_eq!(stage.state().files, files);
    assert_eq!(stage.window.host.commands, [WindowCommand::Raise]);
}

/// Ends at the first later start.
struct Ending;

impl Ui for Ending {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn on_message(&mut self, (): (), cx: &mut UiCx<'_>) {
        cx.exit();
    }

    fn view(&self) -> Element<()> {
        Element::label("ending")
    }
}

/// An application that ends reads no message, so a start that waits then has to become the first copy.
#[test]
fn a_start_that_waits_when_the_application_ends_is_not_lost() {
    let id = format!("pavo.sdk.ending.{}", std::process::id());
    let application = Application::new("Ending", Ending).single_instance(id.clone(), |_| ());
    let mut stage = Stage::of(application.claim().unwrap().expect("no other copy"));
    stage.open();
    let later = [1, 2].map(|_| {
        let id = id.clone();
        thread::spawn(move || claim(&id, &Launch::new(["a.txt"], "")))
    });
    // Both wait then. On a machine that is too slow for it the test proves less, and still passes.
    thread::sleep(Duration::from_millis(500));
    while !stage.window.host.exited() {
        stage.send(PlatformEvent::Woken);
        thread::sleep(Duration::from_millis(5));
    }
    drop(stage);
    // Each copy that opens ends at once, which lets the next one in.
    let answers = later.map(|start| start.join().unwrap().expect("an answer"));
    let forwarded = |answer: &&Claim| matches!(answer, Claim::Forwarded);
    assert_eq!(answers.iter().filter(forwarded).count(), 1);
}

#[test]
fn a_claim_taken_before_run_gets_the_later_starts() {
    let id = format!("pavo.sdk.early.{}", std::process::id());
    let held = InstanceClaim::claim(id.clone())
        .unwrap()
        .expect("no other copy");
    // The application is built after the claim, and does not look for a copy a second time.
    let application = form().single_instance_claimed(held, |_| Msg::Save);
    let mut stage = Stage::of(application.claim().unwrap().expect("the claim is held"));
    stage.open();
    let later = thread::spawn(move || claim(&id, &Launch::new(["a.txt"], "")));
    let patience = Instant::now() + Duration::from_secs(10);
    while !later.is_finished() && Instant::now() < patience {
        stage.send(PlatformEvent::Woken);
        thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(later.join().unwrap(), Ok(Claim::Forwarded)));
}

#[test]
fn a_claim_before_run_tells_the_second_copy_to_end() {
    assert!(matches!(
        InstanceClaim::answered(Ok(Claim::Forwarded)),
        Ok(None)
    ));
}

#[test]
fn a_claim_before_run_fails_as_run_does() {
    let reason = InstanceError::InvalidId("two words".to_owned());
    let ended = InstanceClaim::claim("two words");
    assert_eq!(ended.err(), Some(Error::SingleInstance(reason)));
    for reason in [InstanceError::NoAnswer, InstanceError::TooLarge] {
        let ended = InstanceClaim::answered(Err(reason.clone()));
        assert_eq!(ended.err(), Some(Error::SingleInstance(reason)));
    }
}

#[test]
fn a_system_that_cannot_tell_is_reported_by_run_after_an_early_claim() {
    let reports = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&reports);
    let reason = InstanceError::Unavailable("no directory".to_owned());
    let held = InstanceClaim::answered(Err(reason))
        .unwrap()
        .expect("the application runs");
    let application = form()
        .single_instance_claimed(held, |_| Msg::Save)
        .on_error(move |error| log.borrow_mut().push(error.clone()));
    let application = application.claim().unwrap().expect("the application runs");
    assert_eq!(
        texts(&reports),
        ["cannot look for another running copy: no directory"]
    );
    Stage::of(application).open();
}
