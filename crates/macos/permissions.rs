//! The Accessibility permission.

use std::path::Path;

use objc2_app_kit::NSWorkspace;
use objc2_application_services::{AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType};
use objc2_foundation::{NSArray, NSString, NSURL};

/// How far the permission reaches. Since macOS 27.3 it can be limited to some
/// applications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Not granted.
    None,
    /// Granted for some applications only.
    Some,
    /// Granted for every application.
    All,
}

/// Look up a Core Foundation string constant that older systems do not have.
fn constant(name: &std::ffi::CStr) -> Option<&'static CFString> {
    unsafe extern "C" {
        fn dlsym(
            handle: *mut std::ffi::c_void,
            name: *const std::ffi::c_char,
        ) -> *const *const CFString;
    }
    // RTLD_DEFAULT searches every image that is already loaded.
    const EVERY_IMAGE: *mut std::ffi::c_void = std::ptr::without_provenance_mut(-2isize as usize);
    // SAFETY: The name is a terminated string. A symbol that exists is a
    // global `CFStringRef` constant from AXUIElement.h, which is never freed.
    unsafe {
        let symbol = dlsym(EVERY_IMAGE, name.as_ptr());
        symbol.as_ref().and_then(|constant| constant.as_ref())
    }
}

fn trusted(keys: &[&CFString], values: &[&CFType]) -> bool {
    let options: CFRetained<CFDictionary<CFString, CFType>> =
        CFDictionary::from_slices(keys, values);
    // SAFETY: The keys and values have the types AXUIElement.h documents.
    unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) }
}

/// The current permission. It can change at any time, so it is never cached.
pub fn access() -> Access {
    if !trusted(&[], &[]) {
        return Access::None;
    }
    let target = constant(c"kAXTrustedCheckOptionTargetBundleIdentifier");
    let everything = constant(c"kAXTrustedCheckTargetAllApplications");
    match (target, everything) {
        (Some(target), Some(everything)) if !trusted(&[target], &[everything]) => Access::Some,
        // Without the constants there is no such limit.
        _ => Access::All,
    }
}

/// Ask macOS to show its own dialog for the permission.
pub fn request_access() {
    // SAFETY: The constant is exported on every supported system.
    let prompt = unsafe { kAXTrustedCheckOptionPrompt };
    trusted(&[prompt], &[CFBoolean::new(true)]);
}

/// Open the page of System Settings with the permission.
pub fn open_access_settings() {
    open("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
}

/// Open the page of System Settings with the window tiling switches.
pub fn open_tiling_settings() {
    open("x-apple.systempreferences:com.apple.Desktop-Settings.extension");
}

/// Show a file in Finder.
pub fn reveal(path: &Path) {
    if let Some(path) = path.to_str() {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        NSWorkspace::sharedWorkspace()
            .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
    }
}

fn open(address: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_constants_are_reported() {
        assert!(constant(c"kAXNoSuchConstantExists").is_none());
        let prompt = constant(c"kAXTrustedCheckOptionPrompt").map(ToString::to_string);
        assert_eq!(prompt.as_deref(), Some("AXTrustedCheckOptionPrompt"));
    }
}
