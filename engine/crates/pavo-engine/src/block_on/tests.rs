//! Test của `block_on`. Mỗi ca chạy hai lần: với hàm của engine và với `pollster` 1.0.3, mốc so mà hàm này thay. Số lần hỏi future
//! cũng phải bằng nhau.

use std::future::{Future, poll_fn};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::Duration;

/// Đủ để luồng đang chờ ngủ thật. Máy chậm hơn thì ca đó chỉ yếu đi, không đỏ oan.
const LET_IT_PARK: Duration = Duration::from_millis(50);

/// Chạy `run` ở luồng riêng, để một lần lỡ tín hiệu là test đỏ chứ không treo cả lượt chạy.
fn within_limit<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, result) = mpsc::channel();
    thread::spawn(move || {
        let _ = done.send(catch_unwind(AssertUnwindSafe(run)));
    });
    match result.recv_timeout(Duration::from_secs(20)) {
        Ok(Ok(value)) => value,
        Ok(Err(panic)) => resume_unwind(panic),
        Err(_) => panic!("block_on không trả về: lỡ tín hiệu đánh thức"),
    }
}

/// Future gọi `step` với số thứ tự của lần hỏi (từ 1) và ghi số lần hỏi vào `polls`.
fn scripted<T>(
    polls: &Arc<AtomicUsize>,
    mut step: impl FnMut(usize, &mut Context<'_>) -> Poll<T>,
) -> impl Future<Output = T> {
    let polls = Arc::clone(polls);
    poll_fn(move |cx| step(polls.fetch_add(1, Ordering::SeqCst) + 1, cx))
}

/// Việc xong ở một luồng khác, sau khi luồng đang chờ đã ngủ. Hỏi sớm hơn thì chưa xong, nên một lần hỏi thừa lộ ra ở số lần hỏi.
#[derive(Clone, Default)]
struct Later(Arc<AtomicBool>);

impl Later {
    fn start(&self, waker: &Waker) {
        let (done, waker) = (Arc::clone(&self.0), waker.clone());
        thread::spawn(move || {
            thread::sleep(LET_IT_PARK);
            done.store(true, Ordering::SeqCst);
            waker.wake();
        });
    }

    fn poll(&self) -> Poll<()> {
        if self.0.load(Ordering::SeqCst) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

/// Đếm số lần bị bỏ.
struct CountDrop(Arc<AtomicUsize>);

impl Drop for CountDrop {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

macro_rules! block_on_tests {
    ($name:ident, $block_on:path) => {
        mod $name {
            use super::*;

            #[test]
            fn a_ready_future_is_polled_once() {
                let (value, polls) = within_limit(|| {
                    let polls = Arc::default();
                    let value = $block_on(scripted(&polls, |_, _| Poll::Ready(7)));
                    (value, polls.load(Ordering::SeqCst))
                });
                assert_eq!((value, polls), (7, 1));
            }

            /// Lần hỏi thứ hai không cần đánh thức: `pollster` cũng vậy.
            #[test]
            fn a_pending_future_is_polled_again_before_the_first_sleep() {
                let polls = within_limit(|| {
                    let polls = Arc::default();
                    $block_on(scripted(&polls, |poll, _| match poll {
                        1 => Poll::Pending,
                        _ => Poll::Ready(()),
                    }));
                    polls.load(Ordering::SeqCst)
                });
                assert_eq!(polls, 2);
            }

            #[test]
            fn another_thread_wakes_the_sleeping_thread() {
                let polls = within_limit(|| {
                    let polls = Arc::default();
                    let later = Later::default();
                    $block_on(scripted(&polls, |poll, cx| match poll {
                        1 => Poll::Pending,
                        2 => {
                            later.start(cx.waker());
                            Poll::Pending
                        }
                        _ => later.poll(),
                    }));
                    polls.load(Ordering::SeqCst)
                });
                assert_eq!(polls, 3);
            }

            #[test]
            fn a_wake_before_the_sleep_is_not_lost() {
                let polls = within_limit(|| {
                    let polls = Arc::default();
                    $block_on(scripted(&polls, |poll, cx| match poll {
                        1 => Poll::Pending,
                        // Chính luồng này, trong lúc đang hỏi.
                        2 => {
                            cx.waker().wake_by_ref();
                            Poll::Pending
                        }
                        // Luồng khác, xong hẳn trước khi luồng này ngủ.
                        3 => {
                            let waker = cx.waker().clone();
                            thread::spawn(move || waker.wake()).join().unwrap();
                            Poll::Pending
                        }
                        _ => Poll::Ready(()),
                    }));
                    polls.load(Ordering::SeqCst)
                });
                assert_eq!(polls, 4);
            }

            /// Đánh thức ngay trong lần hỏi đầu, khi hàm chưa ghi lại luồng đang chờ.
            #[test]
            fn a_wake_during_the_first_poll_is_kept() {
                let polls = within_limit(|| {
                    let polls = Arc::default();
                    $block_on(scripted(&polls, |poll, cx| match poll {
                        1 => {
                            cx.waker().wake_by_ref();
                            Poll::Pending
                        }
                        2 => Poll::Pending,
                        _ => Poll::Ready(()),
                    }));
                    polls.load(Ordering::SeqCst)
                });
                assert_eq!(polls, 3);
            }

            #[test]
            fn several_wakes_at_once_give_one_poll() {
                let polls = within_limit(|| {
                    let polls = Arc::default();
                    let later = Later::default();
                    $block_on(scripted(&polls, |poll, cx| match poll {
                        1 => Poll::Pending,
                        2 => {
                            for _ in 0..3 {
                                cx.waker().wake_by_ref();
                            }
                            Poll::Pending
                        }
                        3 => {
                            later.start(cx.waker());
                            Poll::Pending
                        }
                        _ => later.poll(),
                    }));
                    polls.load(Ordering::SeqCst)
                });
                assert_eq!(polls, 4);
            }

            /// `unpark` của phần khác trên cùng luồng: trước khi gọi, trong lúc hỏi, và trong lúc ngủ.
            #[test]
            fn an_unpark_of_other_code_does_not_poll() {
                let polls = within_limit(|| {
                    let polls = Arc::default();
                    let later = Later::default();
                    thread::current().unpark();
                    $block_on(scripted(&polls, |poll, cx| match poll {
                        1 => Poll::Pending,
                        2 => {
                            let sleeper = thread::current();
                            sleeper.unpark();
                            let (later, waker) = (later.clone(), cx.waker().clone());
                            thread::spawn(move || {
                                for _ in 0..3 {
                                    thread::sleep(LET_IT_PARK);
                                    sleeper.unpark();
                                }
                                later.start(&waker);
                            });
                            Poll::Pending
                        }
                        _ => later.poll(),
                    }));
                    polls.load(Ordering::SeqCst)
                });
                assert_eq!(polls, 3);
            }

            #[test]
            fn the_future_is_dropped_once_before_the_return() {
                let drops = within_limit(|| {
                    let drops = Arc::default();
                    let held = CountDrop(Arc::clone(&drops));
                    $block_on(scripted(&Arc::default(), move |poll, cx| {
                        let _ = &held;
                        cx.waker().wake_by_ref();
                        if poll < 3 {
                            Poll::Pending
                        } else {
                            Poll::Ready(())
                        }
                    }));
                    drops.load(Ordering::SeqCst)
                });
                assert_eq!(drops, 1);
            }

            #[test]
            fn a_panic_of_the_future_comes_out_and_drops_it_once() {
                let (payload, drops, after) = within_limit(|| {
                    let drops = Arc::default();
                    let held = CountDrop(Arc::clone(&drops));
                    let panic = catch_unwind(AssertUnwindSafe(|| {
                        $block_on(scripted(&Arc::default(), move |poll, cx| {
                            let _ = &held;
                            assert!(poll < 3, "lỗi của future");
                            cx.waker().wake_by_ref();
                            Poll::<()>::Pending
                        }));
                    }))
                    .unwrap_err();
                    // Luồng này vẫn chờ được future khác.
                    let after = $block_on(async { 5 });
                    let payload = panic.downcast_ref::<&str>().map(|text| text.to_string());
                    (payload, drops.load(Ordering::SeqCst), after)
                });
                assert_eq!(payload.as_deref(), Some("lỗi của future"));
                assert_eq!((drops, after), (1, 5));
            }

            /// Lời gọi bên trong nuốt `unpark` dành cho lời gọi bên ngoài; cờ riêng của bên ngoài vẫn phải còn.
            #[test]
            fn a_nested_call_does_not_lose_the_wake_of_the_outer_one() {
                let (outer, inner) = within_limit(|| {
                    let (outer, inner) = (Arc::default(), Arc::default());
                    let later = Later::default();
                    $block_on(scripted(&outer, |poll, cx| match poll {
                        1 => Poll::Pending,
                        2 => {
                            cx.waker().wake_by_ref();
                            $block_on(scripted(&inner, |poll, cx| match poll {
                                1 => Poll::Pending,
                                2 => {
                                    later.start(cx.waker());
                                    Poll::Pending
                                }
                                _ => later.poll(),
                            }));
                            Poll::Pending
                        }
                        _ => Poll::Ready(()),
                    }));
                    (outer.load(Ordering::SeqCst), inner.load(Ordering::SeqCst))
                });
                assert_eq!((outer, inner), (3, 3));
            }

            /// Waker giữ lại sau khi hàm đã trả về: gọi thì không sao, và không làm lời gọi sau hỏi thừa.
            #[test]
            fn a_waker_kept_after_the_return_is_harmless() {
                let (kept, polls) = within_limit(|| {
                    let mut kept = None;
                    $block_on(scripted(&Arc::default(), |poll, cx| {
                        kept = Some(cx.waker().clone());
                        if poll < 2 {
                            Poll::Pending
                        } else {
                            Poll::Ready(())
                        }
                    }));
                    let kept = kept.unwrap();
                    kept.wake_by_ref();
                    let polls = Arc::default();
                    let later = Later::default();
                    $block_on(scripted(&polls, |poll, cx| match poll {
                        1 => Poll::Pending,
                        2 => {
                            kept.wake_by_ref();
                            later.start(cx.waker());
                            Poll::Pending
                        }
                        _ => later.poll(),
                    }));
                    (kept, polls.load(Ordering::SeqCst))
                });
                assert_eq!(polls, 3);
                // Luồng đã chờ nay kết thúc hoặc sắp kết thúc.
                kept.wake();
            }
        }
    };
}

block_on_tests!(engine, crate::block_on);
block_on_tests!(pollster_1_0_3, pollster::block_on);
