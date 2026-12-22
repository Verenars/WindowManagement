//! Threads that wait for system events in a run loop of their own, and what
//! they need to end well.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::ptr::null_mut;
use std::thread::ScopedJoinHandle;

use objc2_core_foundation::{
    CFRetained, CFRunLoop, CFRunLoopSource, CFRunLoopSourceContext, kCFRunLoopDefaultMode,
};

/// `QOS_CLASS_USER_INTERACTIVE` of sys/qos.h.
const USER_INTERACTIVE: u32 = 0x21;

unsafe extern "C" {
    /// Declared in pthread/qos.h. Returns zero or an error number.
    safe fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
}

/// Let the calling thread run before the work of other programs. For threads
/// whose answer holds up what the user sees.
pub(crate) fn hurry() {
    let error = pthread_set_qos_class_self_np(USER_INTERACTIVE, 0);
    // Otherwise the thread does the same work, only later on a busy Mac.
    debug_assert_eq!(error, 0, "the thread keeps its priority");
}

/// Wakes a thread that is in [`wait`].
pub(crate) struct Waker {
    run_loop: CFRetained<CFRunLoop>,
    source: CFRetained<CFRunLoopSource>,
}

// SAFETY: CFRunLoop.h allows signalling a source and waking its run loop from
// any thread, and nothing else is done with them after `new`.
unsafe impl Send for Waker {}
// SAFETY: As above. Both calls lock the object they act on.
unsafe impl Sync for Waker {}

unsafe extern "C-unwind" fn nothing(_context: *mut c_void) {}

impl Waker {
    /// Create a waker for the calling thread.
    pub(crate) fn new() -> Option<Self> {
        let run_loop = CFRunLoop::current()?;
        let mut context = CFRunLoopSourceContext {
            version: 0,
            info: null_mut(),
            retain: None,
            release: None,
            copyDescription: None,
            equal: None,
            hash: None,
            schedule: None,
            cancel: None,
            perform: Some(nothing),
        };
        // SAFETY: The context is copied by the call and has no resources. The
        // constant is exported on every supported system.
        unsafe {
            let source = CFRunLoopSource::new(None, 0, &mut context)?;
            run_loop.add_source(Some(&source), kCFRunLoopDefaultMode);
            Some(Self { run_loop, source })
        }
    }

    /// End the current or the next [`wait`] of the thread. A call that comes
    /// before the thread waits is not lost.
    pub(crate) fn wake(&self) {
        self.source.signal();
        self.run_loop.wake_up();
    }
}

/// Wait until a source of this thread's run loop was handled, or at most this
/// long. Without a limit the thread sleeps until something happens.
pub(crate) fn wait(seconds: Option<f64>) {
    // About thirty years, which Core Foundation still handles exactly.
    const FOREVER: f64 = 1.0e9;
    // SAFETY: The constant is exported on every supported system.
    let mode = unsafe { kCFRunLoopDefaultMode };
    CFRunLoop::run_in_mode(mode, seconds.unwrap_or(FOREVER).max(0.0), true);
}

/// Run a handler inside a callback of the system, which must not see it
/// unwind. `None` means that it panicked; the panic hook has reported it.
pub(crate) fn contained<T>(handler: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(handler)).ok()
}

/// Wait for a thread and take its result. A panic continues here.
pub(crate) fn joined<T>(thread: ScopedJoinHandle<'_, T>) -> T {
    thread.join().unwrap_or_else(|panic| resume_unwind(panic))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    #[test]
    fn a_thread_wakes_even_if_it_was_not_waiting_yet() {
        let (send, receive) = channel();
        let (done, finished) = channel();
        std::thread::spawn(move || {
            send.send(Waker::new().unwrap()).unwrap();
            // The signal arrives before the thread starts to wait.
            std::thread::sleep(Duration::from_millis(20));
            wait(None);
            done.send(()).unwrap();
        });
        receive.recv().unwrap().wake();
        assert!(finished.recv_timeout(Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn a_hurried_thread_belongs_to_the_most_urgent_class() {
        unsafe extern "C" {
            safe fn qos_class_self() -> u32;
        }
        let class = std::thread::spawn(|| {
            hurry();
            qos_class_self()
        });
        assert_eq!(class.join().unwrap(), USER_INTERACTIVE);
    }

    #[test]
    fn waiting_ends_after_the_limit() {
        let _waker = Waker::new();
        let start = Instant::now();
        wait(Some(0.02));
        assert!(start.elapsed() >= Duration::from_millis(15));
    }
}
