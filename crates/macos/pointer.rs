//! Mouse events from the whole system, delivered on a thread of their own.
//!
//! The tap is an active one even if it never changes anything. macOS gives an
//! application with the Accessibility permission such a tap, but wants Input
//! Monitoring as well for a tap that can only look. The system holds an event
//! until an active tap returns it. Unless it may be swallowed, it is therefore
//! returned at once and handled afterwards.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::ffi::c_void;
use std::io;
use std::ptr::{NonNull, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvError, SyncSender, channel, sync_channel};
use std::time::Instant;

use crate::looper::{Waker, contained, hurry, wait};
use objc2_core_foundation::{CFMachPort, CFRetained, CFRunLoop, kCFRunLoopDefaultMode};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy, CGEventType, CGMouseButton,
    CGWarpMouseCursorPosition,
};
use thiserror::Error;
use window_core::{Modifiers, Point};

/// Why the mouse cannot be followed.
#[derive(Debug, Error)]
pub enum TapError {
    /// macOS gives this program no events. Usually the Accessibility
    /// permission is missing.
    #[error("macOS does not allow it")]
    Denied,
    /// The system did not start another thread.
    #[error("{0}")]
    Thread(#[from] io::Error),
}

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    /// The main button went down.
    Down,
    /// The pointer moved with the main button held.
    Drag,
    /// The main button went up.
    Up,
    /// Nothing, but the time the handler asked for has passed.
    Tick,
}

/// One mouse event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerEvent {
    /// What happened.
    pub kind: PointerKind,
    /// Where, in global coordinates.
    pub at: Point,
    /// The window under the pointer, or zero if the system did not say.
    pub window: u32,
    /// Modifier keys held at that moment.
    pub modifiers: Modifiers,
    /// Seconds since the tap was started.
    pub time: f64,
}

/// What a handler wants after an event.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Answer {
    /// Keep the event from other applications. Only possible in
    /// [`TapMode::Control`].
    pub swallow: bool,
    /// Send a [`PointerKind::Tick`] after this many seconds, unless another
    /// event comes first.
    pub wake: Option<f64>,
}

/// What a tap may do with the events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapMode {
    /// See the events that nobody else has swallowed, without holding them
    /// up.
    Watch,
    /// Receive the events before everyone else, with the option to swallow
    /// them. The system waits for the handler.
    Control,
}

/// A running event tap. Dropping it stops the thread.
pub struct PointerTap {
    waker: Waker,
    stopping: Arc<AtomicBool>,
    /// The thread holds the other end until it is done. Nothing is ever sent.
    ended: Receiver<Infallible>,
}

type Handler = Box<dyn FnMut(PointerEvent) -> Answer>;

struct Context {
    handler: Handler,
    mode: TapMode,
    port: Option<CFRetained<CFMachPort>>,
    started: Instant,
    /// Events that were returned already and still have to be handled.
    seen: VecDeque<PointerEvent>,
    /// When the next tick is due, in seconds since the start.
    due: Option<f64>,
    /// Ticks in a row that found the button up.
    loose: u8,
}

impl Context {
    fn new(mode: TapMode, handler: Handler) -> Self {
        Self {
            handler,
            mode,
            port: None,
            started: Instant::now(),
            seen: VecDeque::new(),
            due: None,
            loose: 0,
        }
    }

    /// Take an event from the system. Returns whether to swallow it.
    fn take(&mut self, event: PointerEvent) -> bool {
        match self.mode {
            TapMode::Watch => {
                self.seen.push_back(event);
                false
            }
            TapMode::Control => self.handle(event),
        }
    }

    /// Handle what was only noted, send a tick if one is due, and return how
    /// long to wait for the next.
    fn catch_up(&mut self) -> Option<f64> {
        while let Some(event) = self.seen.pop_front() {
            self.handle(event);
        }
        self.tick()
    }

    fn handle(&mut self, event: PointerEvent) -> bool {
        // Without an answer the event goes its way.
        let answer = contained(|| (self.handler)(event)).unwrap_or_default();
        self.due = answer.wake.map(|seconds| event.time + seconds.max(0.001));
        answer.swallow
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Send a tick if one is due, and return how long to wait for the next.
    fn tick(&mut self) -> Option<f64> {
        let now = self.now();
        if self.due.is_some_and(|due| due <= now) {
            let kind = tick_kind(&mut self.loose, is_button_held());
            self.handle(PointerEvent {
                kind,
                at: pointer_location(),
                window: 0,
                modifiers: held_modifiers(),
                time: now,
            });
        }
        self.due.map(|due| due - self.now())
    }
}

/// What a tick stands for. The system can switch a tap off for a moment, and
/// if the button goes up just then, nobody says so. The second tick without
/// the button makes up for that; until then its event may still be on the way.
fn tick_kind(loose: &mut u8, held: bool) -> PointerKind {
    *loose = if held { 0 } else { loose.saturating_add(1) };
    if *loose > 1 {
        *loose = 0;
        PointerKind::Up
    } else {
        PointerKind::Tick
    }
}

impl PointerTap {
    /// Start a tap. The handler runs on the tap's thread.
    ///
    /// # Errors
    ///
    /// [`TapError::Denied`] without the Accessibility permission.
    pub fn start(
        mode: TapMode,
        handler: impl FnMut(PointerEvent) -> Answer + Send + 'static,
    ) -> Result<Self, TapError> {
        let (ready, started) = sync_channel(1);
        let (running, ended) = channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&stopping);
        std::thread::Builder::new()
            .name("pointer".into())
            .spawn(move || {
                run(mode, Box::new(handler), ready, &stop);
                drop(running);
            })?;
        // The thread hangs up if macOS does not let it listen.
        let waker = started.recv().map_err(|RecvError| TapError::Denied)?;
        Ok(Self {
            waker,
            stopping,
            ended,
        })
    }
}

impl Drop for PointerTap {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.waker.wake();
        // After this no event reaches the handler any more.
        let Err(RecvError) = self.ended.recv();
    }
}

const fn mask(kind: CGEventType) -> u64 {
    1 << kind.0
}

fn run(mode: TapMode, handler: Handler, ready: SyncSender<Waker>, stopping: &AtomicBool) {
    // Every press and drag of the user passes through this thread.
    hurry();
    let events = mask(CGEventType::LeftMouseDown)
        | mask(CGEventType::LeftMouseDragged)
        | mask(CGEventType::LeftMouseUp);
    let place = match mode {
        TapMode::Watch => CGEventTapPlacement::TailAppendEventTap,
        TapMode::Control => CGEventTapPlacement::HeadInsertEventTap,
    };
    let context: *mut Context = Box::into_raw(Box::new(Context::new(mode, handler)));
    // SAFETY: The callback has the documented signature. The context outlives
    // the tap: it is freed below, after the port has been invalidated.
    let port = unsafe {
        CGEvent::tap_create(
            CGEventTapLocation::AnnotatedSessionEventTap,
            place,
            CGEventTapOptions::Default,
            events,
            Some(on_event),
            context.cast(),
        )
    };
    // Without permission macOS may also create a tap and leave it switched off.
    let port = port.filter(|port| CGEvent::tap_is_enabled(port));
    let parts = port.and_then(|port| {
        let source = CFMachPort::new_run_loop_source(None, Some(&port), 0)?;
        Some((port, source, CFRunLoop::current()?, Waker::new()?))
    });
    if let Some((port, source, run_loop, waker)) = parts {
        // SAFETY: No event has been delivered yet, because the source is not
        // attached to the run loop until the next statement.
        unsafe { (*context).port = Some(port.clone()) };
        // SAFETY: The constant is exported on every supported system.
        run_loop.add_source(Some(&source), unsafe { kCFRunLoopDefaultMode });
        if ready.send(waker).is_ok() {
            while !stopping.load(Ordering::Acquire) {
                // SAFETY: The callback only runs inside `wait` on this same
                // thread, so nothing else uses the context right now.
                let next = unsafe { (*context).catch_up() };
                wait(next);
            }
        }
        CGEvent::tap_enable(&port, false);
        port.invalidate();
    }
    // SAFETY: The context came from Box::into_raw above. The callback runs
    // only inside this thread's run loop, which has ended.
    drop(unsafe { Box::from_raw(context) });
}

unsafe extern "C-unwind" fn on_event(
    _proxy: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    context: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: The context is the one created in `run`. The callback is only
    // called on that thread and never re-entered.
    let context = unsafe { &mut *context.cast::<Context>() };
    if matches!(
        kind,
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
    ) {
        if let Some(port) = &context.port {
            CGEvent::tap_enable(port, true);
        }
        return event.as_ptr();
    }
    let kind = match kind {
        CGEventType::LeftMouseDown => PointerKind::Down,
        CGEventType::LeftMouseDragged => PointerKind::Drag,
        CGEventType::LeftMouseUp => PointerKind::Up,
        _ => return event.as_ptr(),
    };
    // SAFETY: The system passes a live event that outlives this call.
    let input = unsafe { event.as_ref() };
    let at = CGEvent::location(Some(input));
    let window =
        CGEvent::integer_value_field(Some(input), CGEventField::MouseEventWindowUnderMousePointer);
    let swallow = context.take(PointerEvent {
        kind,
        at: Point::new(at.x, at.y),
        window: u32::try_from(window).unwrap_or(0),
        modifiers: modifiers_from(CGEvent::flags(Some(input))),
        time: context.now(),
    });
    if swallow { null_mut() } else { event.as_ptr() }
}

fn modifiers_from(flags: CGEventFlags) -> Modifiers {
    [
        (CGEventFlags::MaskControl, Modifiers::CONTROL),
        (CGEventFlags::MaskAlternate, Modifiers::OPTION),
        (CGEventFlags::MaskShift, Modifiers::SHIFT),
        (CGEventFlags::MaskCommand, Modifiers::COMMAND),
    ]
    .into_iter()
    .filter(|(flag, _)| flags.contains(*flag))
    .fold(Modifiers::NONE, |all, (_, key)| all.with(key))
}

/// The modifier keys held right now.
pub fn held_modifiers() -> Modifiers {
    modifiers_from(CGEventSource::flags_state(
        CGEventSourceStateID::CombinedSessionState,
    ))
}

/// Whether the left mouse button is down, on the mouse itself or for the
/// events of this login session, which include those of other programs.
fn is_button_held() -> bool {
    [
        CGEventSourceStateID::HIDSystemState,
        CGEventSourceStateID::CombinedSessionState,
    ]
    .into_iter()
    .any(|state| CGEventSource::button_state(state, CGMouseButton::Left))
}

/// Where the pointer is right now.
pub fn pointer_location() -> Point {
    let event = CGEvent::new(None);
    let at = CGEvent::location(event.as_deref());
    Point::new(at.x, at.y)
}

/// Move the pointer without creating a mouse event.
pub fn warp_pointer(to: Point) {
    CGWarpMouseCursorPosition(objc2_core_foundation::CGPoint::new(to.x, to.y));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A context whose handler notes the events and wants to swallow them.
    fn greedy(mode: TapMode) -> (Context, Rc<RefCell<Vec<PointerKind>>>) {
        let handled = Rc::new(RefCell::new(Vec::new()));
        let notes = Rc::clone(&handled);
        let handler = move |event: PointerEvent| {
            notes.borrow_mut().push(event.kind);
            Answer {
                swallow: true,
                wake: None,
            }
        };
        (Context::new(mode, Box::new(handler)), handled)
    }

    fn event(kind: PointerKind) -> PointerEvent {
        PointerEvent {
            kind,
            at: Point::new(0.0, 0.0),
            window: 0,
            modifiers: Modifiers::NONE,
            time: 0.0,
        }
    }

    #[test]
    fn watching_returns_events_before_they_are_handled() {
        use PointerKind::{Down, Drag};
        let (mut context, handled) = greedy(TapMode::Watch);
        assert!(!context.take(event(Down)));
        assert!(!context.take(event(Drag)));
        assert_eq!(*handled.borrow(), []);
        assert_eq!(context.catch_up(), None);
        assert_eq!(*handled.borrow(), [Down, Drag]);
        // Each of them only once.
        context.catch_up();
        assert_eq!(handled.borrow().len(), 2);
    }

    #[test]
    fn control_asks_the_handler_before_it_returns_an_event() {
        let (mut context, handled) = greedy(TapMode::Control);
        assert!(context.take(event(PointerKind::Down)));
        assert_eq!(*handled.borrow(), [PointerKind::Down]);
        context.catch_up();
        assert_eq!(handled.borrow().len(), 1);
    }

    #[test]
    fn a_lost_release_is_noticed() {
        let mut loose = 0;
        let kinds = [true, false, true, false, false, true].map(|held| tick_kind(&mut loose, held));
        use PointerKind::{Tick, Up};
        assert_eq!(kinds, [Tick, Tick, Tick, Tick, Up, Tick]);
    }

    #[test]
    fn flags_become_modifiers() {
        let flags = CGEventFlags::MaskShift | CGEventFlags::MaskAlternate;
        assert_eq!(
            modifiers_from(flags),
            Modifiers::OPTION.with(Modifiers::SHIFT)
        );
        assert_eq!(
            modifiers_from(CGEventFlags::MaskAlphaShift),
            Modifiers::NONE
        );
    }
}
