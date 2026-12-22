//! A small typed layer over the public Accessibility client API.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::ptr::{NonNull, null};

use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use objc2_application_services::{
    AXCopyMultipleAttributeOptions, AXError, AXUIElement, AXValue, AXValueType,
};
use objc2_core_foundation::{CFArray, CFBoolean, CFRetained, CFString, CFType, CGPoint, CGSize};
use thiserror::Error;
use window_core::{Point, Rect};

/// Longest wait for an answer from another application, in seconds. A hung
/// application must not hold up the next shortcut for long.
const TIMEOUT: f32 = 0.35;

/// Why a request to another application failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum AxFailure {
    /// The user has not allowed this application to control the target.
    #[error("accessibility access is not allowed")]
    Denied,
    /// The application did not answer in time.
    #[error("the application did not respond")]
    Busy,
    /// The window or application no longer exists.
    #[error("the window is gone")]
    Gone,
    /// The element does not have this attribute or action.
    #[error("the window does not support this")]
    Unsupported,
    /// Another error code.
    #[error("accessibility error {0}")]
    Other(i32),
}

fn check(status: AXError) -> Result<(), AxFailure> {
    Err(match status {
        AXError::Success => return Ok(()),
        AXError::APIDisabled => AxFailure::Denied,
        AXError::CannotComplete => AxFailure::Busy,
        AXError::InvalidUIElement => AxFailure::Gone,
        AXError::AttributeUnsupported
        | AXError::ActionUnsupported
        | AXError::ParameterizedAttributeUnsupported
        | AXError::NotImplemented
        | AXError::NoValue => AxFailure::Unsupported,
        other => AxFailure::Other(other.0),
    })
}

/// Limit how long any request from this process may take.
pub fn limit_waiting() {
    // SAFETY: The system-wide element is always available. Setting its timeout
    // changes the default for every element of this process.
    unsafe {
        AXUIElement::new_system_wide().set_messaging_timeout(TIMEOUT);
    }
}

/// An application, window or control, usually in another process.
///
/// Two elements are equal when they refer to the same object, which makes a
/// window usable as a map key for as long as it exists.
///
/// Every request is a message to the other process. It fails with an
/// [`AxFailure`] if that process does not answer, does not know the attribute
/// or may not be asked.
#[derive(Clone)]
pub struct Element(CFRetained<AXUIElement>);

// SAFETY: An AXUIElement is an immutable reference to an object in another
// process. Core Foundation counts references atomically, and every request is
// a self-contained message, so elements can move between threads.
unsafe impl Send for Element {}

impl PartialEq for Element {
    fn eq(&self, other: &Self) -> bool {
        let (a, b): (&CFType, &CFType) = (&self.0, &other.0);
        a == b
    }
}

impl Eq for Element {}

impl Hash for Element {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let element: &CFType = &self.0;
        element.hash(state);
    }
}

impl fmt::Debug for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Element(pid {})", self.pid().unwrap_or(0))
    }
}

/// The state of a window, read in one request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowState {
    /// Current frame.
    pub frame: Rect,
    /// An ordinary window or dialog, not a sheet, popover or palette.
    pub standard: bool,
    /// Sent to the Dock.
    pub minimized: bool,
    /// In native full screen.
    pub full_screen: bool,
}

/// The right to send requests to an element from this thread. Only
/// [`Element::ask`] hands it out.
struct Line<'a>(&'a AXUIElement);

impl Line<'_> {
    fn value(&self, name: &'static str) -> Result<CFRetained<CFType>, AxFailure> {
        let mut raw = null();
        // SAFETY: The output is writable for the call. On success it holds one
        // reference that is handed to CFRetained exactly once.
        unsafe {
            check(
                self.0.copy_attribute_value(
                    &CFString::from_static_str(name),
                    NonNull::from(&mut raw),
                ),
            )?;
            NonNull::new(raw.cast_mut())
                .map(|raw| CFRetained::from_raw(raw))
                .ok_or(AxFailure::Unsupported)
        }
    }

    fn values(&self, names: &[&'static str]) -> Result<CFRetained<CFArray<CFType>>, AxFailure> {
        let names: Vec<_> = names
            .iter()
            .map(|name| CFString::from_static_str(name))
            .collect();
        let names = CFArray::from_retained_objects(&names);
        let mut raw = null();
        // SAFETY: The request holds CFStrings and the output is writable. The
        // result is one retained array of CF objects, where an attribute that
        // could not be read is an AXValue that holds the error.
        unsafe {
            check(self.0.copy_multiple_attribute_values(
                names.as_opaque(),
                AXCopyMultipleAttributeOptions::empty(),
                NonNull::from(&mut raw),
            ))?;
            NonNull::new(raw.cast_mut())
                .map(|raw| CFRetained::from_raw(raw.cast()))
                .ok_or(AxFailure::Unsupported)
        }
    }

    fn set(&self, name: &'static str, value: &CFType) -> Result<(), AxFailure> {
        // SAFETY: Both arguments are live CF objects for the whole call.
        check(unsafe {
            self.0
                .set_attribute_value(&CFString::from_static_str(name), value)
        })
    }

    fn can_set(&self, name: &'static str) -> Result<bool, AxFailure> {
        let mut writable = 0;
        // SAFETY: The output is a writable Boolean for the whole call.
        check(unsafe {
            self.0.is_attribute_settable(
                &CFString::from_static_str(name),
                NonNull::from(&mut writable),
            )
        })?;
        Ok(writable != 0)
    }

    fn perform(&self, name: &'static str) -> Result<(), AxFailure> {
        // SAFETY: The action name is a live CFString for the whole call.
        check(unsafe { self.0.perform_action(&CFString::from_static_str(name)) })
    }

    fn at(&self, point: Point) -> Result<Element, AxFailure> {
        let mut raw = null();
        // SAFETY: The output is writable for the call. On success it holds one
        // reference that is handed to CFRetained exactly once.
        unsafe {
            check(self.0.copy_element_at_position(
                point.x as f32,
                point.y as f32,
                NonNull::from(&mut raw),
            ))?;
            NonNull::new(raw.cast_mut())
                .map(|raw| Element(CFRetained::from_raw(raw)))
                .ok_or(AxFailure::Gone)
        }
    }
}

impl Element {
    /// The application with this process identifier.
    pub fn application(pid: i32) -> Option<Self> {
        if pid <= 0 {
            return None;
        }
        // SAFETY: Creating the reference sends no message. A process that is
        // gone shows up as an error in the first request.
        Some(Self(unsafe { AXUIElement::new_application(pid) }))
    }

    pub(crate) fn raw(&self) -> &AXUIElement {
        &self.0
    }

    pub(crate) fn from_raw(raw: CFRetained<AXUIElement>) -> Self {
        Self(raw)
    }

    /// The process that owns this element.
    pub fn pid(&self) -> Option<i32> {
        let mut pid = 0;
        // SAFETY: The output is a writable pid_t for the whole call. The
        // element knows the answer itself.
        let status = unsafe { self.0.pid(NonNull::from(&mut pid)) };
        check(status).ok().map(|()| pid)
    }

    fn is_ours(&self) -> bool {
        self.pid()
            .is_some_and(|pid| u32::try_from(pid) == Ok(std::process::id()))
    }

    /// Send requests from the right thread.
    ///
    /// Any thread may ask another process. But for our own windows macOS works
    /// on the thread that asks, and AppKit ends the program unless that is the
    /// main thread.
    ///
    /// The main thread never waits for a thread that sends requests, so this
    /// one can wait for the main thread.
    fn ask<T: Send>(
        &self,
        request: impl FnOnce(&Line<'_>) -> Result<T, AxFailure> + Send,
    ) -> Result<T, AxFailure> {
        if !self.is_ours() || MainThreadMarker::new().is_some() {
            return request(&Line(&self.0));
        }
        let element = self.clone();
        let mut answer = Err(AxFailure::Busy);
        DispatchQueue::main().exec_sync(|| {
            let element = element;
            answer = request(&Line(&element.0));
        });
        answer
    }

    /// A related element, such as the focused window of an application.
    pub fn element(&self, name: &'static str) -> Result<Self, AxFailure> {
        self.ask(|line| {
            line.value(name)?
                .downcast::<AXUIElement>()
                .map(Self)
                .map_err(|_other_type| AxFailure::Unsupported)
        })
    }

    /// A list of related elements, such as the windows of an application.
    pub fn elements(&self, name: &'static str) -> Result<Vec<Self>, AxFailure> {
        self.ask(|line| {
            let list = line
                .value(name)?
                .downcast::<CFArray>()
                .map_err(|_other_type| AxFailure::Unsupported)?;
            // SAFETY: Accessibility arrays hold CF objects. The type of each
            // one is checked before it is used as an element.
            let list = unsafe { list.cast_unchecked::<CFType>() };
            Ok(list
                .iter()
                .filter_map(|item| item.downcast::<AXUIElement>().ok())
                .map(Self)
                .collect())
        })
    }

    /// A yes or no attribute.
    pub fn flag(&self, name: &'static str) -> Result<bool, AxFailure> {
        self.ask(|line| {
            line.value(name)?
                .downcast_ref::<CFBoolean>()
                .map(CFBoolean::as_bool)
                .ok_or(AxFailure::Unsupported)
        })
    }

    /// Change a yes or no attribute.
    pub fn set_flag(&self, name: &'static str, on: bool) -> Result<(), AxFailure> {
        self.ask(|line| line.set(name, CFBoolean::new(on)))
    }

    /// A text attribute, such as a role.
    pub fn text(&self, name: &'static str) -> Result<String, AxFailure> {
        self.ask(|line| {
            line.value(name)?
                .downcast_ref::<CFString>()
                .map(ToString::to_string)
                .ok_or(AxFailure::Unsupported)
        })
    }

    /// Whether an attribute can be changed.
    pub fn can_set(&self, name: &'static str) -> bool {
        self.ask(|line| line.can_set(name)) == Ok(true)
    }

    /// Perform an action, such as `AXRaise` or `AXPress`.
    pub fn perform(&self, name: &'static str) -> Result<(), AxFailure> {
        self.ask(|line| line.perform(name))
    }

    /// The deepest element of this application at a point.
    pub fn at(&self, point: Point) -> Result<Self, AxFailure> {
        self.ask(|line| line.at(point))
    }

    /// The position and size in one request.
    pub fn frame(&self) -> Result<Rect, AxFailure> {
        self.ask(|line| {
            let values = line.values(&["AXPosition", "AXSize"])?;
            frame_from(&values, 0).ok_or(AxFailure::Unsupported)
        })
    }

    /// Whether the window still exists, as far as we can tell. One that does not
    /// answer may only be busy.
    pub fn exists(&self) -> bool {
        matches!(
            self.frame(),
            Ok(_) | Err(AxFailure::Busy | AxFailure::Denied)
        )
    }

    /// Everything needed to decide whether a window can be managed.
    pub fn window_state(&self) -> Result<WindowState, AxFailure> {
        self.ask(|line| {
            let values = line.values(&[
                "AXPosition",
                "AXSize",
                "AXRole",
                "AXSubrole",
                "AXMinimized",
                "AXFullScreen",
            ])?;
            state_from(&values).ok_or(AxFailure::Unsupported)
        })
    }

    /// Move the top left corner.
    pub fn set_position(&self, x: f64, y: f64) -> Result<(), AxFailure> {
        self.ask(|line| {
            let mut point = CGPoint::new(x, y);
            let point = NonNull::from(&mut point).cast();
            // SAFETY: The value is a CGPoint, as the type states, and is copied.
            let value = unsafe { AXValue::new(AXValueType::CGPoint, point) };
            line.set("AXPosition", &*value.ok_or(AxFailure::Unsupported)?)
        })
    }

    /// Change the size.
    pub fn set_size(&self, w: f64, h: f64) -> Result<(), AxFailure> {
        self.ask(|line| {
            let mut size = CGSize::new(w, h);
            let size = NonNull::from(&mut size).cast();
            // SAFETY: The value is a CGSize, as the type states, and is copied.
            let value = unsafe { AXValue::new(AXValueType::CGSize, size) };
            line.set("AXSize", &*value.ok_or(AxFailure::Unsupported)?)
        })
    }

    /// The window that contains this element, or the element itself.
    pub fn window(&self) -> Result<Self, AxFailure> {
        if self.text("AXRole").is_ok_and(|role| role == "AXWindow") {
            return Ok(self.clone());
        }
        self.element("AXWindow")
            .or_else(|_| self.element("AXTopLevelUIElement"))
    }
}

/// Decode the attributes [`Element::window_state`] asks for.
fn state_from(values: &CFArray<CFType>) -> Option<WindowState> {
    let text = |index: usize| {
        values
            .get(index)
            .and_then(|value| value.downcast_ref::<CFString>().map(ToString::to_string))
            .unwrap_or_default()
    };
    let flag = |index: usize| {
        values
            .get(index)
            .and_then(|value| value.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool))
            .unwrap_or(false)
    };
    // Some toolkits leave the subrole empty or unknown for real windows.
    let standard = text(2) == "AXWindow"
        && matches!(
            text(3).as_str(),
            "" | "AXStandardWindow" | "AXDialog" | "AXUnknown"
        );
    Some(WindowState {
        frame: frame_from(values, 0)?,
        standard,
        minimized: flag(4),
        full_screen: flag(5),
    })
}

/// Decode a position and a size that follow each other in a bulk answer.
fn frame_from(values: &CFArray<CFType>, start: usize) -> Option<Rect> {
    let (position, size) = (values.get(start)?, values.get(start + 1)?);
    let mut point = CGPoint::ZERO;
    let mut extent = CGSize::ZERO;
    // SAFETY: Each output has the requested type. The call returns false and
    // writes nothing if the value holds something else, such as an error.
    let decoded = unsafe {
        position
            .downcast_ref::<AXValue>()?
            .value(AXValueType::CGPoint, NonNull::from(&mut point).cast())
            && size
                .downcast_ref::<AXValue>()?
                .value(AXValueType::CGSize, NonNull::from(&mut extent).cast())
    };
    let frame = Rect::new(point.x, point.y, extent.width, extent.height);
    (decoded && frame.is_valid()).then_some(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_map_to_reasons() {
        assert_eq!(check(AXError::Success), Ok(()));
        assert_eq!(check(AXError::APIDisabled), Err(AxFailure::Denied));
        assert_eq!(check(AXError::CannotComplete), Err(AxFailure::Busy));
        assert_eq!(check(AXError::InvalidUIElement), Err(AxFailure::Gone));
        assert_eq!(check(AXError::NoValue), Err(AxFailure::Unsupported));
        assert_eq!(check(AXError::Failure), Err(AxFailure::Other(-25200)));
    }

    #[test]
    fn applications_are_compared_by_identity() {
        assert!(Element::application(0).is_none());
        assert!(Element::application(-4).is_none());
        let pid = std::process::id().cast_signed();
        assert_eq!(Element::application(pid), Element::application(pid));
        assert_ne!(Element::application(pid), Element::application(1));
        assert_eq!(
            Element::application(pid).and_then(|app| app.pid()),
            Some(pid)
        );
    }
}
