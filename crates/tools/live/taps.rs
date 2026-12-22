//! What the window server knows about the event taps of a process.

use objc2_core_graphics::{CGError, CGEventTapInformation, CGEventTapOptions, CGGetEventTapList};

use crate::Result;

/// How a process receives mouse events.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tap {
    /// Whether it gets any events. macOS also creates taps for programs that
    /// may not have them, but leaves those switched off.
    pub(crate) enabled: bool,
    /// Whether it could change the events. Such a tap needs the Accessibility
    /// permission. One that can only look needs Input Monitoring instead.
    pub(crate) active: bool,
}

/// The event taps of a process.
#[expect(unsafe_code, reason = "the system fills the list through a pointer")]
pub(crate) fn taps_of(pid: i32) -> Result<Vec<Tap>> {
    /// Far more than all programs together have.
    const ROOM: u32 = 256;
    let mut list: Vec<CGEventTapInformation> = Vec::with_capacity(ROOM as usize);
    let mut count = 0;
    // SAFETY: The list has room for this many entries, and the count is a
    // valid place for a number.
    let result = unsafe { CGGetEventTapList(ROOM, list.as_mut_ptr(), &raw mut count) };
    if result != CGError::Success {
        return Err(format!("dinleyiciler okunamadı ({})", result.0).into());
    }
    // SAFETY: The system has written this many entries, and never more than
    // there was room for.
    unsafe { list.set_len(count.min(ROOM) as usize) };
    Ok(list
        .iter()
        .filter(|tap| tap.tappingProcess == pid)
        .map(|tap| Tap {
            enabled: tap.enabled,
            active: tap.options == CGEventTapOptions::Default,
        })
        .collect())
}
