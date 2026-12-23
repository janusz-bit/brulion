//! The queue of the copy of wry (`vendor/wry/src/android/main_queue.rs`) that carries messages to
//! Android's main thread. wry compiles it for Android alone; it needs nothing of Android, so it is
//! built here by itself and tried on the machine that runs the tests.
//!
//! wry's own queue held eight messages. The main thread empties it, and also sends into it when an
//! activity is made or its WebView destroyed: with eight waiting, Brulion hung for good.
#![cfg(unix)]

use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

// Formatted as the rest of wry is, not as this workspace.
#[rustfmt::skip]
#[path = "../vendor/wry/src/android/main_queue.rs"]
mod main_queue;
use main_queue::MainQueue;

/// More than the 64 KiB a pipe holds on Linux (and Android).
const MORE_THAN_A_PIPE: usize = 70_000;

/// Runs `work` on a thread of its own and fails when it is not done in time: a send that waits
/// would otherwise hold the whole test run.
fn in_time<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, wait) = mpsc::channel();
    let worker = thread::spawn(move || done.send(work()));
    match wait.recv_timeout(Duration::from_secs(30)) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => {
            panic!("the thread that empties the queue waits for itself")
        }
        // `work` failed: its own message, not this one's.
        Err(RecvTimeoutError::Disconnected) => {
            std::panic::resume_unwind(worker.join().expect_err("only a panic drops the sender"))
        }
    }
}

fn readable<T>(queue: &MainQueue<T>, timeout_ms: i32) -> bool {
    let mut fd = libc::pollfd {
        fd: queue.wake_fd().as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    unsafe { libc::poll(&raw mut fd, 1, timeout_ms) == 1 }
}

/// One turn of the looper as `onFirstActivityCreateWry` sets it up: a byte is read, then every
/// message waiting is taken.
fn turn<T>(queue: &MainQueue<T>) -> Vec<T> {
    let mut byte = [0u8];
    let read = unsafe {
        libc::read(
            queue.wake_fd().as_raw_fd(),
            byte.as_mut_ptr().cast(),
            byte.len(),
        )
    };
    assert_eq!(read, 1, "a read without a byte ends the looper's callback");
    std::iter::from_fn(|| queue.try_recv()).collect()
}

#[test]
fn the_thread_that_empties_the_queue_can_send_into_a_full_one() {
    let taken = in_time(|| {
        let queue = MainQueue::new().unwrap();
        for n in 0..9 {
            queue.send(format!("wiadomość {n}"));
        }
        turn(&queue)
    });
    let sent: Vec<_> = (0..9).map(|n| format!("wiadomość {n}")).collect();
    assert_eq!(taken, sent, "each once, in the order they were sent");
}

#[test]
fn a_full_pipe_holds_nobody_up_and_loses_no_message() {
    in_time(|| {
        let queue = MainQueue::new().unwrap();
        for n in 0..MORE_THAN_A_PIPE {
            queue.send(n);
        }
        assert!(readable(&queue, 0));
        assert!(turn(&queue).into_iter().eq(0..MORE_THAN_A_PIPE));

        // The bytes left in the pipe wake the looper for nothing; the next message still arrives.
        queue.send(MORE_THAN_A_PIPE);
        let mut late = Vec::new();
        while readable(&queue, 0) {
            late.extend(turn(&queue));
        }
        assert_eq!(late, [MORE_THAN_A_PIPE]);
    });
}

#[test]
fn nothing_is_lost_while_other_threads_send_and_the_main_one_answers_them() {
    const THREADS: usize = 4;
    const EACH: usize = 5_000;
    in_time(|| {
        let queue = Arc::new(MainQueue::new().unwrap());
        let senders: Vec<_> = (0..THREADS)
            .map(|thread| {
                let queue = Arc::clone(&queue);
                thread::spawn(move || (0..EACH).for_each(|n| queue.send((thread, n))))
            })
            .collect();
        let mut next = [0; THREADS + 1];
        while next.iter().sum::<usize>() < 2 * THREADS * EACH {
            assert!(
                readable(&queue, 10_000),
                "messages wait, and the looper is not woken"
            );
            for (thread, n) in turn(&queue) {
                assert_eq!(n, next[thread], "the order of thread {thread}");
                next[thread] += 1;
                if thread < THREADS {
                    // What an activity made anew does: the main thread sends to itself.
                    queue.send((THREADS, next[..THREADS].iter().sum::<usize>() - 1));
                }
            }
        }
        senders.into_iter().for_each(|s| s.join().unwrap());
        assert!(queue.try_recv().is_none());
    });
}
