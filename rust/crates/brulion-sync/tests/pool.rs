//! tst_sync_url's rows of the job pool.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_sync::pool::JobPool;
use common::engine::EventLoop;

#[test]
fn pool_bounds_concurrency() {
    let el = EventLoop::new();
    let pool = JobPool::new(3, el.post());
    let active = Rc::new(Cell::new(0));
    let peak = Rc::new(Cell::new(0));
    let done = Rc::new(RefCell::new(Vec::new()));
    for n in 1..=7 {
        let (active, peak, done, el2) = (active.clone(), peak.clone(), done.clone(), el.clone());
        pool.add(Box::new(move |finish| {
            active.set(active.get() + 1);
            peak.set(peak.get().max(active.get()));
            el2.push(Box::new(move || {
                active.set(active.get() - 1);
                done.borrow_mut().push(n);
                finish();
            }));
        }));
    }
    let idle = Rc::new(Cell::new(false));
    let i = idle.clone();
    pool.start(Box::new(move || i.set(true)));
    assert!(el.run_until(|| idle.get()));
    let mut d = done.borrow().clone();
    d.sort();
    assert_eq!(d, vec![1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(peak.get(), 3);
}

fn add(pool: &JobPool, seen: &Rc<RefCell<Vec<String>>>, s: String) {
    let (p, seen2) = (pool.clone(), seen.clone());
    pool.add(Box::new(move |finish| {
        seen2.borrow_mut().push(s.clone());
        if s.len() < 3 {
            add(&p, &seen2, format!("{s}x"));
            add(&p, &seen2, format!("{s}y"));
        }
        finish();
    }));
}

#[test]
fn pool_accepts_jobs_added_by_jobs() {
    let el = EventLoop::new();
    let pool = JobPool::new(2, el.post());
    let seen = Rc::new(RefCell::new(Vec::new()));
    add(&pool, &seen, "a".into());
    let idle = Rc::new(Cell::new(false));
    let i = idle.clone();
    pool.start(Box::new(move || i.set(true)));
    assert!(el.run_until(|| idle.get()));
    let mut s = seen.borrow().clone();
    s.sort();
    assert_eq!(s, vec!["a", "ax", "axx", "axy", "ay", "ayx", "ayy"]);
}

#[test]
fn pool_idle_for_empty_queue() {
    let el = EventLoop::new();
    let pool = JobPool::new(4, el.post());
    let idle = Rc::new(Cell::new(false));
    let i = idle.clone();
    pool.start(Box::new(move || i.set(true)));
    assert!(idle.get());
}

#[test]
fn pool_stops_taking_jobs() {
    let el = EventLoop::new();
    let pool = JobPool::new(1, el.post());
    let seen = Rc::new(RefCell::new(Vec::new()));
    for n in 1..=4 {
        let (p, seen, el2) = (pool.clone(), seen.clone(), el.clone());
        pool.add(Box::new(move |finish| {
            seen.borrow_mut().push(n);
            if n == 2 {
                p.stop();
            }
            el2.push(Box::new(finish));
        }));
    }
    let idle = Rc::new(Cell::new(false));
    let i = idle.clone();
    pool.start(Box::new(move || i.set(true)));
    assert!(el.run_until(|| idle.get()));
    assert_eq!(*seen.borrow(), vec![1, 2]);
    assert!(pool.is_stopped());
}

#[test]
fn pool_ignores_double_done() {
    let el = EventLoop::new();
    let pool = JobPool::new(1, el.post());
    let runs = Rc::new(Cell::new(0));
    for _ in 0..3 {
        let runs = runs.clone();
        pool.add(Box::new(move |finish| {
            runs.set(runs.get() + 1);
            finish();
            // (A second call: `Done` is FnOnce here, so the type system refuses it; the pool's
            // guard against it stays for done callbacks shared by clones.)
        }));
    }
    let idle_calls = Rc::new(Cell::new(0));
    let i = idle_calls.clone();
    pool.start(Box::new(move || i.set(i.get() + 1)));
    el.run_all();
    assert_eq!(runs.get(), 3);
    assert_eq!(idle_calls.get(), 1);
    assert_eq!(pool.running(), 0);
}

#[test]
fn pool_handles_many_synchronous_jobs_without_recursion() {
    let el = EventLoop::new();
    let pool = JobPool::new(4, el.post());
    let runs = Rc::new(Cell::new(0));
    for _ in 0..20_000 {
        let runs = runs.clone();
        pool.add(Box::new(move |finish| {
            runs.set(runs.get() + 1);
            finish();
        }));
    }
    let idle = Rc::new(Cell::new(false));
    let i = idle.clone();
    pool.start(Box::new(move || i.set(true)));
    assert!(el.run_until(|| idle.get()));
    assert_eq!(runs.get(), 20_000);
}
