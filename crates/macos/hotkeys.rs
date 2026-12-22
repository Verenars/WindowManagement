//! System-wide shortcuts through Carbon, the only public interface that
//! delivers a shortcut without reading every key press.
//!
//! `objc2-carbon` does not bind these functions, so they are declared here.

use std::cell::RefCell;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::ptr::null_mut;

use thiserror::Error;
use window_core::{Modifiers, Shortcut};

type Ref = *mut c_void;

#[repr(C)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

type Handler = unsafe extern "C" fn(Ref, Ref, Ref) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Ref;
    fn InstallEventHandler(
        target: Ref,
        handler: Handler,
        count: usize,
        events: *const EventTypeSpec,
        context: Ref,
        out: *mut Ref,
    ) -> i32;
    fn RemoveEventHandler(handler: Ref) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: Ref,
        options: u32,
        out: *mut Ref,
    ) -> i32;
    fn UnregisterEventHotKey(key: Ref) -> i32;
    fn GetEventKind(event: Ref) -> u32;
    fn GetEventParameter(
        event: Ref,
        name: u32,
        kind: u32,
        actual: *mut u32,
        capacity: usize,
        size: *mut usize,
        data: Ref,
    ) -> i32;
}

const KEYBOARD_CLASS: u32 = u32::from_be_bytes(*b"keyb");
const PRESSED: u32 = 5;
const RELEASED: u32 = 6;
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
const SIGNATURE: u32 = u32::from_be_bytes(*b"WdSt");
const NOT_HANDLED: i32 = -9874;
const ALREADY_TAKEN: i32 = -9878;

/// Why a shortcut could not be registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum HotKeyError {
    /// Another application or macOS uses it.
    #[error("the shortcut is already in use")]
    Taken,
    /// Another error code.
    #[error("the shortcut could not be registered ({0})")]
    Failed(i32),
}

/// What happened to the keys of a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyChange {
    /// They went down.
    Pressed,
    /// They went up again.
    Released,
}

/// The registered shortcuts of this application. Lives on the main thread,
/// where Carbon delivers its events.
pub struct HotKeys {
    handler: Ref,
    keys: RefCell<Vec<Registered>>,
    /// Owned by this value and given to the C handler as its context.
    callback: *mut Callback,
    main_thread: PhantomData<*mut ()>,
}

type Callback = Box<dyn Fn(u32, KeyChange)>;

struct Registered {
    id: u32,
    key: Ref,
}

impl HotKeys {
    /// Start listening. `changed` receives the number a shortcut was
    /// registered with.
    ///
    /// # Errors
    ///
    /// Fails if macOS does not accept the event handler.
    pub fn new(
        _mtm: objc2::MainThreadMarker,
        changed: impl Fn(u32, KeyChange) + 'static,
    ) -> Result<Self, HotKeyError> {
        let callback: *mut Callback = Box::into_raw(Box::new(Box::new(changed)));
        let events = [PRESSED, RELEASED].map(|kind| EventTypeSpec {
            class: KEYBOARD_CLASS,
            kind,
        });
        let mut handler = null_mut();
        // SAFETY: The event descriptions are read during the call. The context
        // stays valid until `drop` removes the handler and frees it.
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                on_event,
                events.len(),
                events.as_ptr(),
                callback.cast(),
                &mut handler,
            )
        };
        let this = Self {
            handler,
            keys: RefCell::default(),
            callback,
            main_thread: PhantomData,
        };
        if status == 0 {
            Ok(this)
        } else {
            Err(HotKeyError::Failed(status))
        }
    }

    /// Register a shortcut under a number.
    ///
    /// # Errors
    ///
    /// [`HotKeyError::Taken`] if macOS keeps the shortcut for someone else.
    pub fn register(&self, id: u32, shortcut: Shortcut) -> Result<(), HotKeyError> {
        let mut key = null_mut();
        // SAFETY: The output is writable for the call. The key is released
        // exactly once, in `unregister` or `drop`.
        let status = unsafe {
            RegisterEventHotKey(
                u32::from(shortcut.key.code()),
                carbon_modifiers(shortcut.modifiers),
                EventHotKeyId {
                    signature: SIGNATURE,
                    id,
                },
                GetApplicationEventTarget(),
                0,
                &mut key,
            )
        };
        match status {
            0 => {
                self.keys.borrow_mut().push(Registered { id, key });
                Ok(())
            }
            ALREADY_TAKEN => Err(HotKeyError::Taken),
            other => Err(HotKeyError::Failed(other)),
        }
    }

    /// Release the shortcut with this number.
    pub fn unregister(&self, id: u32) {
        self.keys.borrow_mut().retain(|entry| {
            if entry.id == id {
                release(entry);
            }
            entry.id != id
        });
    }

    /// Release every shortcut.
    pub fn clear(&self) {
        for entry in self.keys.borrow_mut().drain(..) {
            release(&entry);
        }
    }
}

fn release(entry: &Registered) {
    // SAFETY: The key came from RegisterEventHotKey and its entry is removed
    // from the list together with this call.
    let status = unsafe { UnregisterEventHotKey(entry.key) };
    // It only fails for keys that were never registered.
    debug_assert_eq!(status, 0);
}

impl Drop for HotKeys {
    fn drop(&mut self) {
        self.clear();
        // SAFETY: The handler is removed first, so nothing refers to the
        // callback any more when it is freed. Both came from `new`.
        unsafe {
            if !self.handler.is_null() {
                RemoveEventHandler(self.handler);
            }
            drop(Box::from_raw(self.callback));
        }
    }
}

const fn carbon_modifiers(modifiers: Modifiers) -> u32 {
    let mut out = 0;
    if modifiers.has(Modifiers::COMMAND) {
        out |= 1 << 8;
    }
    if modifiers.has(Modifiers::SHIFT) {
        out |= 1 << 9;
    }
    if modifiers.has(Modifiers::OPTION) {
        out |= 1 << 11;
    }
    if modifiers.has(Modifiers::CONTROL) {
        out |= 1 << 12;
    }
    out
}

unsafe extern "C" fn on_event(_next: Ref, event: Ref, context: Ref) -> i32 {
    // SAFETY: Carbon passes a live event.
    let change = match unsafe { GetEventKind(event) } {
        PRESSED => KeyChange::Pressed,
        RELEASED => KeyChange::Released,
        _ => return NOT_HANDLED,
    };
    let mut id = EventHotKeyId::default();
    // SAFETY: The event is the same. The output has the size and layout
    // of the requested type.
    let status = unsafe {
        GetEventParameter(
            event,
            DIRECT_OBJECT,
            HOT_KEY_ID,
            null_mut(),
            size_of::<EventHotKeyId>(),
            null_mut(),
            (&raw mut id).cast(),
        )
    };
    if status != 0 || id.signature != SIGNATURE {
        return NOT_HANDLED;
    }
    // SAFETY: The context is the callback installed by `HotKeys::new`. It is
    // freed only after this handler has been removed, on this same thread.
    let callback = unsafe { &*context.cast::<Callback>() };
    callback(id.id, change);
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_use_carbon_bits() {
        let all = Modifiers::CONTROL
            .with(Modifiers::OPTION)
            .with(Modifiers::SHIFT)
            .with(Modifiers::COMMAND);
        assert_eq!(carbon_modifiers(all), 0x1b00);
        assert_eq!(carbon_modifiers(Modifiers::NONE), 0);
        assert_eq!(carbon_modifiers(Modifiers::OPTION), 0x0800);
    }
}
