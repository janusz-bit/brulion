//! tst_atrament_taskqueue's cases in Rust, where they apply. The C++ platforms share one queue of
//! posted tasks and timers (`ui/taskqueue.h`); in Rust, per GPUI's design, a platform keeps its
//! own (`Platform::post`, `post_delayed`, `cancel` of task ids the App gives back to `run_task`),
//! so these run on the test platform's queue and virtual clock through the App: tasks in order
//! and never inside `post`, timers when due and in order of their time, a cancelled one never —
//! also when an earlier timer cancels it in the same advance of the clock.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use atrament_ui::Subscription;
use atrament_ui::testplatform::ms;
use common::Harness;

#[test]
fn posted_in_order() {
    let mut h = Harness::new();
    let ran = Rc::new(RefCell::new(Vec::new()));
    for n in [1, 2] {
        let ran = ran.clone();
        h.app.post(move |_| ran.borrow_mut().push(n));
    }
    assert!(ran.borrow().is_empty());
    h.platform.run_until_parked(&mut h.app);
    assert_eq!(*ran.borrow(), [1, 2]);
    h.platform.run_until_parked(&mut h.app);
    assert_eq!(ran.borrow().len(), 2);
}

#[test]
fn timers_when_due() {
    let mut h = Harness::new();
    let ran = Rc::new(RefCell::new(Vec::new()));
    let timer = |h: &mut Harness, after: u64| {
        let ran = ran.clone();
        h.app
            .set_timeout(ms(after), move |_| ran.borrow_mut().push(after))
    };
    let _thirty = timer(&mut h, 30);
    let _ten = timer(&mut h, 10);
    h.platform.advance_clock(&mut h.app, ms(9));
    assert!(ran.borrow().is_empty());
    h.platform.advance_clock(&mut h.app, ms(1)); // (due: exactly then)
    assert_eq!(*ran.borrow(), [10]);
    h.platform.advance_clock(&mut h.app, ms(30));
    assert_eq!(*ran.borrow(), [10, 30]);
    h.platform.advance_clock(&mut h.app, ms(60));
    assert_eq!(ran.borrow().len(), 2);
}

#[test]
fn cancelled() {
    let mut h = Harness::new();
    let ran = Rc::new(RefCell::new(0));
    let r = ran.clone();
    let timer = h.app.set_timeout(ms(10), move |_| *r.borrow_mut() += 1);
    drop(timer); // (a timer is cancelled by dropping its subscription: once)
    h.app.update(|_| {}); // (the cancelled timers go at the end of an update)
    h.platform.advance_clock(&mut h.app, ms(1000));
    assert_eq!(*ran.borrow(), 0);
    assert_eq!(h.platform.pending_timers(), 0);
}

#[test]
fn cancelled_by_an_earlier_one() {
    let mut h = Harness::new();
    let second = Rc::new(RefCell::new(0));
    let later: Rc<RefCell<Option<Subscription>>> = Rc::new(RefCell::new(None));
    let l = later.clone();
    let _first = h
        .app
        .set_timeout(ms(5), move |_| drop(l.borrow_mut().take()));
    let s = second.clone();
    *later.borrow_mut() = Some(h.app.set_timeout(ms(6), move |_| *s.borrow_mut() += 1));
    h.platform.advance_clock(&mut h.app, ms(10));
    assert_eq!(*second.borrow(), 0);
    assert!(later.borrow().is_none());
}
