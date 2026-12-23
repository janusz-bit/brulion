// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The messages for Android's main thread and the pipe that wakes its looper for them.
//!
//! Not a file of wry: Brulion's change (src-tauri/vendor/wry.patch). wry sends through
//! `bounded(8)`, which only the main thread empties, and the main thread itself sends into it when
//! an activity is made or its WebView destroyed: with eight messages waiting it waited for itself
//! for ever. Sending never waits here, neither for room among the messages nor in the pipe.

use crossbeam_channel::{Receiver, Sender, unbounded};
use std::{
  io,
  os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
};

pub(crate) struct MainQueue<T> {
  sender: Sender<T>,
  receiver: Receiver<T>,
  wake_reader: OwnedFd,
  wake_writer: OwnedFd,
}

impl<T> MainQueue<T> {
  pub(crate) fn new() -> io::Result<Self> {
    let mut pipe = [0; 2];
    if unsafe { libc::pipe(pipe.as_mut_ptr()) } != 0 {
      return Err(io::Error::last_os_error());
    }
    let [wake_reader, wake_writer] = pipe.map(|fd| unsafe { OwnedFd::from_raw_fd(fd) });
    // The writer alone: the looper's callback takes a read without a byte for an error.
    let flags = unsafe { libc::fcntl(wake_writer.as_raw_fd(), libc::F_GETFL) };
    if flags == -1
      || unsafe {
        libc::fcntl(
          wake_writer.as_raw_fd(),
          libc::F_SETFL,
          flags | libc::O_NONBLOCK,
        )
      } == -1
    {
      return Err(io::Error::last_os_error());
    }
    let (sender, receiver) = unbounded();
    Ok(Self {
      sender,
      receiver,
      wake_reader,
      wake_writer,
    })
  }

  /// Hands `message` to the main thread; from any thread, the main one too.
  pub(crate) fn send(&self, message: T) {
    // Never refused: the receiver lives as long as `self`.
    if self.sender.send(message).is_ok() {
      // A pipe without room holds bytes the looper has yet to see, and it takes every message
      // waiting for the first of them. A signal can end the write before the byte is in: again.
      while unsafe { libc::write(self.wake_writer.as_raw_fd(), [0u8].as_ptr().cast(), 1) } == -1
        && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
      {}
    }
  }

  /// The next message, if one waits.
  pub(crate) fn try_recv(&self) -> Option<T> {
    self.receiver.try_recv().ok()
  }

  /// Readable while there may be messages.
  pub(crate) fn wake_fd(&self) -> BorrowedFd<'_> {
    self.wake_reader.as_fd()
  }
}
