//! What macOS tells the application.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSRunningApplication, NSWorkspace,
    NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
    NSWorkspaceActiveSpaceDidChangeNotification, NSWorkspaceApplicationKey,
    NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidHideApplicationNotification,
    NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
    NSWorkspaceDidUnhideApplicationNotification, NSWorkspaceDidWakeNotification,
};
use objc2_foundation::{
    NSActivityOptions, NSArray, NSDistributedNotificationCenter, NSNotification,
    NSNotificationName, NSProcessInfo, NSString, NSURL, ns_string,
};
use window_core::Command;
use window_macos::frontmost;

use crate::controller::{Controller, with};

define_class!(
    // SAFETY: NSObject has no requirements for its subclasses, and this one
    // has no instance variables.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSDelegate"]
    pub(crate) struct Delegate;

    // SAFETY: NSObject already conforms to the protocol.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: The signatures match the protocol.
    unsafe impl NSApplicationDelegate for Delegate {
        /// The application was opened again, for example in Finder. This is
        /// the way in when the menu bar icon is hidden.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _: &NSApplication, _: bool) -> bool {
            window_ui::with(|ui| ui.show_settings(None));
            false
        }

        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _: &NSApplication, urls: &NSArray<NSURL>) {
            for url in urls {
                let Some(url) = url.absoluteString() else {
                    continue;
                };
                let command = Command::from_url(&url.to_string());
                with(|controller| match command {
                    Ok(command) => controller.command(command, None),
                    Err(error) => controller.trouble(error.into()),
                });
            }
        }

        #[unsafe(method(applicationDidChangeScreenParameters:))]
        fn displays_changed(&self, _: &NSNotification) {
            with(Controller::displays_changed);
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _: &NSNotification) {
            with(Controller::finish);
        }
    }

    impl Delegate {
        #[unsafe(method(activated:))]
        fn activated(&self, notification: &NSNotification) {
            let pid = process(notification).or_else(frontmost);
            with(|controller| controller.activated(pid));
        }

        #[unsafe(method(launched:))]
        fn launched(&self, notification: &NSNotification) {
            if let Some(pid) = process(notification) {
                with(|controller| controller.launched(pid));
            }
        }

        #[unsafe(method(terminated:))]
        fn terminated(&self, notification: &NSNotification) {
            if let Some(pid) = process(notification) {
                with(|controller| controller.terminated(pid));
            }
        }

        /// Other windows are visible now: another Space, or an application
        /// was hidden or shown.
        #[unsafe(method(rearranged:))]
        fn rearranged(&self, _: &NSNotification) {
            with(Controller::space_changed);
        }

        #[unsafe(method(awake:))]
        fn awake(&self, _: &NSNotification) {
            with(Controller::displays_changed);
        }

        #[unsafe(method(appearance:))]
        fn appearance(&self, _: &NSNotification) {
            window_ui::with(window_ui::Ui::refresh_appearance);
        }

        #[unsafe(method(accessChanged:))]
        fn access_changed(&self, _: &NSNotification) {
            with(Controller::access_changing);
            // The notification comes a moment before the change is visible.
            let marker = MainThreadMarker::from(self);
            window_ui::later(marker, 0.3, || with(Controller::access_changed));
        }

        #[unsafe(method(keyboardChanged:))]
        fn keyboard_changed(&self, _: &NSNotification) {
            with(Controller::keyboard_changed);
        }
    }
);

/// The application a workspace notification is about.
fn process(notification: &NSNotification) -> Option<i32> {
    let info = notification.userInfo()?;
    // SAFETY: The constant is exported on every supported system.
    let app = info.objectForKey(unsafe { NSWorkspaceApplicationKey })?;
    app.downcast::<NSRunningApplication>()
        .ok()
        .map(|app| app.processIdentifier())
}

/// What has to stay alive until the application quits.
#[must_use]
pub(crate) struct Lifecycle {
    _delegate: Retained<Delegate>,
    _activity: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

/// Listen to macOS, and tell it that the answers cannot wait.
pub(crate) fn install(app: &NSApplication) -> Lifecycle {
    let mtm = app.mtm();
    // An application without a window is a candidate for App Nap. Its threads
    // are slowed down then, and with them every click that passes through the
    // tap. The Mac may still go to sleep.
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        ns_string!("Shortcuts and drags are answered at once"),
    );
    // SAFETY: `init` of NSObject has no requirements.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    let observer: &AnyObject = &delegate;

    // SAFETY: The constants are exported on every supported system.
    let events: [(&NSNotificationName, Sel); 8] = unsafe {
        [
            (
                NSWorkspaceDidActivateApplicationNotification,
                sel!(activated:),
            ),
            (NSWorkspaceDidLaunchApplicationNotification, sel!(launched:)),
            (
                NSWorkspaceDidTerminateApplicationNotification,
                sel!(terminated:),
            ),
            (
                NSWorkspaceActiveSpaceDidChangeNotification,
                sel!(rearranged:),
            ),
            (NSWorkspaceDidHideApplicationNotification, sel!(rearranged:)),
            (
                NSWorkspaceDidUnhideApplicationNotification,
                sel!(rearranged:),
            ),
            (NSWorkspaceDidWakeNotification, sel!(awake:)),
            (
                NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                sel!(appearance:),
            ),
        ]
    };
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    for (name, selector) in events {
        // SAFETY: The delegate implements the selector with one notification
        // as its argument, and it lives as long as the application.
        unsafe {
            workspace.addObserver_selector_name_object(observer, selector, Some(name), None);
        }
    }
    let everywhere: [(&NSString, Sel); 2] = [
        // Sent when an entry in the Accessibility list changes.
        (
            ns_string!("com.apple.accessibility.api"),
            sel!(accessChanged:),
        ),
        (
            ns_string!("com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged"),
            sel!(keyboardChanged:),
        ),
    ];
    let distributed = NSDistributedNotificationCenter::defaultCenter();
    for (name, selector) in everywhere {
        // SAFETY: As above.
        unsafe {
            distributed.addObserver_selector_name_object(observer, selector, Some(name), None);
        }
    }
    Lifecycle {
        _delegate: delegate,
        _activity: activity,
    }
}
