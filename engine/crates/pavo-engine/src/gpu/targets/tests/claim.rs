//! Giữ chỗ ([`PoolBook::claim`]) và chốt ([`PoolBook::settle_claims`]).

use super::*;

/// Giữ chỗ cho cùng ô, cùng byte và cùng pin như `acquire`; chưa đếm texture nào cho tới khi chốt.
#[test]
fn a_claim_takes_the_slot_and_bytes_of_an_acquire() {
    let clock = Clock::new();
    let [mut claimed, mut acquired] = [(); 2].map(|()| {
        let mut book = new_book(IdlePolicy::ADR, None);
        frame(&mut book, clock.at(0), &[A, B]);
        book.begin_frame();
        book
    });
    let created = claimed.created();
    let mut pins = [FramePins::default(), FramePins::default()];
    for desc in [A, A, B, A] {
        let a = claimed.claim(desc, TargetKind::Layer, &mut pins[0]);
        let b = acquired.acquire(desc, TargetKind::Layer, &mut pins[1]);
        assert_eq!(a, b);
        assert_eq!(claimed.bytes(), acquired.bytes());
        assert_eq!(pins[0], pins[1]);
    }
    assert_eq!(claimed.created(), created, "chưa đếm trước khi chốt");
    let made: Vec<bool> = claimed.claims().iter().map(|claim| claim.made).collect();
    assert_eq!(made, [true, true, false, false]);
    let unmade = claimed.settle_claims(|_| true, &mut pins[0]);
    assert_eq!(unmade, [PoolSlot(2), PoolSlot(3)]);
    assert_eq!(claimed.created(), acquired.created());
    let [a, b] = pins;
    end(&mut claimed, clock.at(16), a);
    end(&mut acquired, clock.at(16), b);
    for slot in (0..4).map(PoolSlot) {
        assert_eq!(state(&claimed, slot), state(&acquired, slot));
    }
}

/// Chỗ không dùng: ô mới rời sổ cùng byte và pin, không đếm texture; ô vốn rảnh rảnh lại với loại và tuổi cũ.
#[test]
fn an_unused_claim_leaves_no_trace() {
    let clock = Clock::new();
    let mut book = new_book(IdlePolicy::ADR, None);
    frame(&mut book, clock.at(0), &[A]);
    frame(&mut book, clock.at(16), &[]);
    let (bytes, created) = (book.bytes(), book.created());
    let before = state(&book, PoolSlot(0));
    assert_eq!(before, idle(1, clock.at(0), false), "tiền đề");
    book.begin_frame();
    let mut pins = FramePins::default();
    for desc in [A, A, B] {
        book.claim(desc, TargetKind::Layer, &mut pins)
            .expect("giữ chỗ");
    }
    assert!(book.bytes() > bytes, "chỗ giữ tính đủ byte");
    assert_eq!(book.settle_claims(|_| false, &mut pins), []);
    assert_eq!(state(&book, PoolSlot(0)), before);
    let kind = book.slot(PoolSlot(0)).map(|slot| slot.kind);
    assert_eq!(kind, Some(TargetKind::Viewport));
    assert_eq!((book.bytes(), book.created()), (bytes, created));
    assert_eq!(
        (1..3).map(PoolSlot).find_map(|slot| state(&book, slot)),
        None
    );
    assert!((0..3).all(|i| !pins.contains(PoolSlot(i))));
    // Tuổi chạy tiếp như khi khung không đụng tới ô.
    end(&mut book, clock.at(32), pins);
    assert_eq!(state(&book, PoolSlot(0)), idle(2, clock.at(0), false));
}
