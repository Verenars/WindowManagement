//! Small AppKit helpers. Every view that is laid out by hand starts at its top
//! left corner.

use std::cell::RefCell;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityAnnouncementKey,
    NSAccessibilityAnnouncementRequestedNotification, NSAccessibilityPostNotificationWithUserInfo,
    NSAccessibilityPriorityKey, NSAccessibilityPriorityLevel, NSApplication, NSBox, NSBoxType,
    NSButton, NSButtonType, NSCellImagePosition, NSColor, NSControl, NSFont, NSImage,
    NSImageScaling, NSImageSymbolConfiguration, NSImageView, NSLineBreakMode, NSPopUpButton,
    NSTextField, NSTitlePosition, NSView,
};
use objc2_foundation::{NSDictionary, NSNumber, NSObject, NSPoint, NSRect, NSSize, NSString};

/// Regular, medium and semibold, as AppKit numbers them.
pub(crate) const REGULAR: f64 = 0.0;
pub(crate) const MEDIUM: f64 = 0.23;
pub(crate) const SEMIBOLD: f64 = 0.3;

define_class!(
    // SAFETY: NSObject has no subclassing requirements. The closure is only
    // reached through this class, which is confined to the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSHandler"]
    #[ivars = Box<dyn Fn(&NSObject)>]
    pub(crate) struct Handler;

    // SAFETY: NSObject already implements the protocol.
    unsafe impl NSObjectProtocol for Handler {}

    impl Handler {
        #[unsafe(method(fire:))]
        fn fire(&self, sender: &NSObject) {
            (self.ivars())(sender);
        }
    }
);

impl Handler {
    pub(crate) fn new(
        mtm: MainThreadMarker,
        action: impl Fn(&NSObject) + 'static,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Box::new(action));
        // SAFETY: NSObject's initializer takes no arguments.
        unsafe { msg_send![super(this), init] }
    }
}

define_class!(
    // SAFETY: An NSView subclass that only turns its coordinate system around
    // and keeps the targets of its controls alive.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSSurface"]
    #[ivars = RefCell<Vec<Retained<Handler>>>]
    pub(crate) struct Surface;

    impl Surface {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }
    }
);

impl Surface {
    pub(crate) fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RefCell::default());
        // SAFETY: The signature is that of NSView's designated initializer.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    /// Run `action` whenever the control is used. Controls hold their target
    /// weakly, so this view keeps it.
    pub(crate) fn on(&self, control: &NSControl, action: impl Fn(&NSObject) + 'static) {
        let handler = Handler::new(self.mtm(), action);
        // SAFETY: `fire:` takes the sender. The handler lives as long as this
        // view, which also owns the control.
        unsafe {
            control.setTarget(Some(&handler));
            control.setAction(Some(sel!(fire:)));
        }
        self.ivars().borrow_mut().push(handler);
    }

    /// Remove every view and handler.
    pub(crate) fn clear(&self) {
        for view in self.subviews() {
            view.removeFromSuperview();
        }
        self.ivars().borrow_mut().clear();
    }
}

pub(crate) const fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

/// Whether a point is inside a rectangle.
pub(crate) fn contains(frame: NSRect, at: NSPoint) -> bool {
    let (low, high) = (frame.min(), frame.max());
    at.x >= low.x && at.y >= low.y && at.x < high.x && at.y < high.y
}

pub(crate) fn text(value: &str) -> Retained<NSString> {
    NSString::from_str(value)
}

/// One line of text.
pub(crate) fn label(
    parent: &NSView,
    frame: NSRect,
    value: &str,
    size: f64,
    weight: f64,
) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&text(value), parent.mtm());
    field.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field.setFrame(frame);
    parent.addSubview(&field);
    field
}

/// Smaller, quieter text that wraps. Returns the height it needs.
pub(crate) fn note(parent: &NSView, x: f64, y: f64, width: f64, value: &str) -> f64 {
    let field = NSTextField::wrappingLabelWithString(&text(value), parent.mtm());
    field.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    field.setSelectable(false);
    let size = field.sizeThatFits(NSSize::new(width, 1000.0));
    field.setFrame(rect(x, y, width, size.height));
    parent.addSubview(&field);
    size.height
}

/// A filled rectangle with rounded corners.
pub(crate) fn plate(
    parent: &NSView,
    frame: NSRect,
    radius: f64,
    fill: &NSColor,
) -> Retained<NSBox> {
    let plate = NSBox::initWithFrame(NSBox::alloc(parent.mtm()), frame);
    plate.setBoxType(NSBoxType::Custom);
    plate.setTitlePosition(NSTitlePosition::NoTitle);
    plate.setBorderWidth(0.0);
    plate.setCornerRadius(radius);
    plate.setFillColor(fill);
    // Decoration would only slow VoiceOver down.
    plate.setAccessibilityElement(false);
    parent.addSubview(&plate);
    plate
}

/// A thin line between rows.
pub(crate) fn separator(parent: &NSView, x: f64, y: f64, width: f64) {
    plate(
        parent,
        rect(x, y, width, 1.0),
        0.0,
        &NSColor::separatorColor(),
    );
}

/// A system symbol, or `None` if this version of macOS does not have it.
pub(crate) fn symbol(name: &str, size: f64) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&text(name), None)?;
    let style = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, MEDIUM);
    image.imageWithSymbolConfiguration(&style).or(Some(image))
}

/// A symbol in the middle of a box, so that symbols of different widths line
/// up in a list.
pub(crate) fn boxed_symbol(name: &str, size: f64, (w, h): (f64, f64)) -> Option<Retained<NSImage>> {
    let image = symbol(name, size)?;
    let own = image.size();
    let middle = |room: f64, needed: f64| ((room - needed) / 2.0).round();
    let corner = (middle(w, own.width), middle(h, own.height));
    Some(boxed(image, corner, (w, h)))
}

/// An icon with some room after it. Pop-up buttons put their title closer to
/// the icon than menus do.
pub(crate) fn spaced(image: Retained<NSImage>) -> Retained<NSImage> {
    const GAP: f64 = 4.0;
    let own = image.size();
    boxed(image, (0.0, 0.0), (own.width + GAP, own.height))
}

/// A template image inside a larger one.
fn boxed(image: Retained<NSImage>, (x, y): (f64, f64), (w, h): (f64, f64)) -> Retained<NSImage> {
    let own = image.size();
    let paint = RcBlock::new(move |_: NSRect| {
        image.drawInRect(rect(x, y, own.width, own.height));
        Bool::YES
    });
    let boxed = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(w, h), false, &paint);
    boxed.setTemplate(true);
    boxed
}

/// A picture next to a text that says the same.
pub(crate) fn icon(
    parent: &NSView,
    frame: NSRect,
    image: Option<&NSImage>,
    tint: Option<&NSColor>,
) -> Retained<NSImageView> {
    let view = NSImageView::initWithFrame(NSImageView::alloc(parent.mtm()), frame);
    view.setImageScaling(NSImageScaling::ScaleProportionallyDown);
    view.setImage(image);
    view.setContentTintColor(tint);
    view.setAccessibilityElement(false);
    parent.addSubview(&view);
    view
}

/// A standard push button that is as wide as its title needs.
pub(crate) fn button(
    parent: &Surface,
    title: &str,
    action: impl Fn() + 'static,
) -> Retained<NSButton> {
    // SAFETY: The button has neither a target nor an action yet; `on` sets
    // both right away.
    let button =
        unsafe { NSButton::buttonWithTitle_target_action(&text(title), None, None, parent.mtm()) };
    parent.on(&button, move |_| action());
    button.sizeToFit();
    parent.addSubview(&button);
    button
}

/// A small borderless button that only shows a symbol. `hint` says what it
/// does. VoiceOver also reads what it does that to.
pub(crate) fn tool(
    parent: &Surface,
    frame: NSRect,
    name: &str,
    (hint, object): (&str, &str),
    action: impl Fn() + 'static,
) -> Retained<NSButton> {
    let button = button(parent, "", action);
    button.setButtonType(NSButtonType::MomentaryChange);
    button.setBordered(false);
    button.setImage(symbol(name, 13.0).as_deref());
    button.setImagePosition(NSCellImagePosition::ImageOnly);
    button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    button.setToolTip(Some(&text(hint)));
    button.setAccessibilityLabel(Some(&text(&about(hint, object))));
    button.setFrame(frame);
    button
}

/// The name of a control in a list, for VoiceOver.
pub(crate) fn about(what: &str, object: &str) -> String {
    if object.is_empty() {
        what.to_owned()
    } else {
        format!("{what}: {object}")
    }
}

/// Let VoiceOver say what others can only see.
pub(crate) fn announce(message: &str) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let (message, priority) = (
        text(message),
        NSNumber::new_isize(NSAccessibilityPriorityLevel::High.0),
    );
    // SAFETY: The constants are exported on every supported system. The
    // application is an accessibility element, and both values have the types
    // AppKit documents for their keys.
    unsafe {
        let details = NSDictionary::<NSString, AnyObject>::from_slices(
            &[NSAccessibilityAnnouncementKey, NSAccessibilityPriorityKey],
            &[message.as_ref(), priority.as_ref()],
        );
        NSAccessibilityPostNotificationWithUserInfo(
            &app,
            NSAccessibilityAnnouncementRequestedNotification,
            Some(&details),
        );
    }
}

/// A pop-up button with text choices.
pub(crate) fn popup(
    parent: &Surface,
    choices: &[&str],
    selected: usize,
    action: impl Fn(usize) + 'static,
) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(parent.mtm()),
        rect(0.0, 0.0, 120.0, 26.0),
        false,
    );
    for (index, choice) in choices.iter().enumerate() {
        // Adding by title would merge equal titles.
        if let Some(menu) = popup.menu() {
            let item = objc2_app_kit::NSMenuItem::new(parent.mtm());
            item.setTitle(&text(choice));
            item.setTag(isize::try_from(index).unwrap_or(0));
            menu.addItem(&item);
        }
    }
    popup.selectItemAtIndex(isize::try_from(selected).unwrap_or(0));
    parent.on(&popup, move |sender| {
        if let Some(index) = sender
            .downcast_ref::<NSPopUpButton>()
            .and_then(|popup| usize::try_from(popup.indexOfSelectedItem()).ok())
        {
            action(index);
        }
    });
    popup.sizeToFit();
    parent.addSubview(&popup);
    popup
}

/// Move a view so that its right edge is at `right`, centered on `middle`.
pub(crate) fn align_right(view: &NSView, right: f64, middle: f64) {
    let size = view.frame().size;
    view.setFrameOrigin(NSPoint::new(
        (right - size.width).round(),
        (middle - size.height / 2.0).round(),
    ));
}
