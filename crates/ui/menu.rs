//! The icon in the menu bar and its menu.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSColor, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags, NSImage, NSMenu,
    NSMenuDelegate, NSMenuItem, NSStatusBar, NSStatusBarButton, NSStatusItem,
    NSVariableStatusItemLength,
};
use objc2_foundation::{NSObject, ns_string};
use window_core::{Action, Group, Kind, Modifiers, Shortcut};
use window_macos::{Access, access, app, frontmost, key_character};

use crate::event::{Event, Page, emit, language, settings, t};
use crate::glyph::{action_image, menu_bar_image};
use crate::kit::{symbol, text};

/// Tags below this belong to [`Extra`], the others to the action catalog.
const ACTIONS: isize = 100;
const LAYOUTS: isize = 1000;

/// Menu items that are not in the action catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(isize)]
enum Extra {
    Settings = 1,
    Access,
    Zones,
    Layouts,
    Quit,
}

impl Extra {
    const ALL: [Self; 5] = [
        Self::Settings,
        Self::Access,
        Self::Zones,
        Self::Layouts,
        Self::Quit,
    ];

    fn event(self) -> Event {
        match self {
            Self::Settings => Event::ShowSettings(None),
            Self::Access => Event::RequestAccess,
            Self::Zones => Event::ShowSettings(Some(Page::Zones)),
            Self::Layouts => Event::ShowSettings(Some(Page::Layouts)),
            Self::Quit => Event::Quit,
        }
    }
}

fn event_for(tag: isize) -> Option<Event> {
    if tag >= LAYOUTS {
        return usize::try_from(tag - LAYOUTS).ok().map(Event::ApplyLayout);
    }
    if tag >= ACTIONS {
        let index = usize::try_from(tag - ACTIONS).ok()?;
        return Action::ALL.get(index).copied().map(Event::Perform);
    }
    Extra::ALL
        .into_iter()
        .find(|extra| *extra as isize == tag)
        .map(Extra::event)
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the only state is
    // a number of displays.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WSMenuTarget"]
    #[ivars = Cell<usize>]
    struct Target;

    // SAFETY: NSObject already implements the protocol.
    unsafe impl NSObjectProtocol for Target {}

    // SAFETY: AppKit calls the method on the main thread with a live menu.
    unsafe impl NSMenuDelegate for Target {
        #[unsafe(method(menuNeedsUpdate:))]
        fn needs_update(&self, menu: &NSMenu) {
            self.fill(menu);
        }
    }

    impl Target {
        #[unsafe(method(choose:))]
        fn choose(&self, sender: &NSMenuItem) {
            if let Some(event) = event_for(sender.tag()) {
                emit(event);
            }
        }
    }
);

/// The status item. Its menu is filled each time it opens, so it always shows
/// the current shortcuts and the application in front.
pub(crate) struct StatusMenu {
    item: Option<Retained<NSStatusItem>>,
    menu: Retained<NSMenu>,
    target: Retained<Target>,
}

impl StatusMenu {
    pub(crate) fn new(mtm: MainThreadMarker) -> Self {
        let this = Target::alloc(mtm).set_ivars(Cell::new(1));
        // SAFETY: NSObject's initializer takes no arguments.
        let target: Retained<Target> = unsafe { msg_send![super(this), init] };
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("Window Studio"));
        menu.setAutoenablesItems(false);
        menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));
        Self {
            item: None,
            menu,
            target,
        }
    }

    /// Show or hide the icon and draw its current state.
    pub(crate) fn update(&mut self, mtm: MainThreadMarker, displays: usize) {
        self.target.ivars().set(displays);
        let settings = settings();
        if !settings.menu_icon {
            if let Some(item) = self.item.take() {
                NSStatusBar::systemStatusBar().removeStatusItem(&item);
            }
            return;
        }
        let item = self.item.get_or_insert_with(|| {
            let item =
                NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
            item.setMenu(Some(&self.menu));
            item
        });
        if let Some(button) = item.button(mtm) {
            let paused = !settings.snap.enabled;
            let image = menu_bar_image(paused);
            image.setAccessibilityDescription(Some(ns_string!("Window Studio")));
            button.setImage(Some(&image));
            button.setToolTip(Some(&text(if paused {
                t(
                    "Window Studio · Sürükleyerek yakalama kapalı",
                    "Window Studio · Drag to snap is off",
                )
            } else {
                "Window Studio"
            })));
        }
    }

    pub(crate) fn close(&self) {
        self.menu.cancelTracking();
    }

    /// The icon in the menu bar.
    pub(crate) fn button(&self, mtm: MainThreadMarker) -> Option<Retained<NSStatusBarButton>> {
        self.item.as_ref()?.button(mtm)
    }
}

impl Target {
    fn fill(&self, menu: &NSMenu) {
        let settings = settings();
        menu.removeAllItems();
        if access() != Access::All {
            let row = self.item(
                menu,
                t("Erişilebilirlik izni ver…", "Allow Accessibility access…"),
                Extra::Access as isize,
            );
            show_image(&row, warning().as_deref());
            line(menu);
        }

        self.actions(menu, Group::Halves, |action| action != Action::CenterHalf);
        line(menu);
        self.actions(menu, Group::Corners, |_| true);
        line(menu);
        // The six that turn with the display are the ones people know.
        self.actions(menu, Group::Thirds, |action| action <= Action::LastThird);
        line(menu);
        for action in [Action::Maximize, Action::Center, Action::Restore] {
            self.action(menu, action);
        }
        if self.ivars().get() > 1 {
            line(menu);
            for action in [Action::NextDisplay, Action::PreviousDisplay] {
                self.action(menu, action);
            }
        }
        line(menu);
        self.action(menu, Action::Grid);

        let zones = self.submenu(
            menu,
            Group::Zones.title().get(language()),
            "rectangle.split.3x1",
        );
        for (action, _) in actions_of(Group::Zones).zip(&settings.zones) {
            self.action(&zones, action);
        }
        line(&zones);
        self.item(
            &zones,
            t("Bölgeleri düzenle…", "Edit zones…"),
            Extra::Zones as isize,
        );

        let layouts = self.submenu(
            menu,
            Group::Layouts.title().get(language()),
            "rectangle.3.group",
        );
        for (index, layout) in settings.layouts.iter().enumerate() {
            let tag = LAYOUTS + isize::try_from(index).unwrap_or(0);
            let row = self.item(&layouts, &layout.name, tag);
            let shortcut = actions_of(Group::Layouts)
                .find(|action| {
                    action.kind() == Kind::Layout(u8::try_from(index).unwrap_or(u8::MAX))
                })
                .and_then(|action| settings.shortcuts.get(action));
            set_key(&row, shortcut);
        }
        if !settings.layouts.is_empty() {
            line(&layouts);
        }
        self.action(&layouts, Action::SaveLayout);
        self.item(
            &layouts,
            t("Düzenleri yönet…", "Manage layouts…"),
            Extra::Layouts as isize,
        );

        let more = self.submenu(
            menu,
            t("Daha fazla yerleşim", "More positions"),
            "ellipsis.rectangle",
        );
        self.action(&more, Action::CenterHalf);
        line(&more);
        self.actions(&more, Group::Thirds, |action| action > Action::LastThird);
        line(&more);
        for (group, icon) in [
            (Group::Fourths, "rectangle.split.3x1"),
            (Group::Sixths, "rectangle.split.3x3"),
            (Group::Eighths, "rectangle.split.3x3"),
            (Group::Ninths, "rectangle.split.3x3"),
        ] {
            let children = self.submenu(&more, group.title().get(language()), icon);
            self.actions(&children, group, |_| true);
        }
        line(&more);
        self.actions(&more, Group::Size, |action| {
            !matches!(action, Action::Maximize | Action::Center | Action::Restore)
        });
        line(&more);
        self.actions(&more, Group::Edges, |_| true);

        let arrange = self.submenu(
            menu,
            Group::Arrange.title().get(language()),
            "square.grid.2x2",
        );
        self.actions(&arrange, Group::Arrange, |action| action < Action::TileApp);
        line(&arrange);
        self.actions(&arrange, Group::Arrange, |action| action >= Action::TileApp);
        line(&arrange);
        self.actions(&arrange, Group::Focus, |_| true);

        line(menu);
        for action in [Action::Undo, Action::Redo] {
            self.action(menu, action);
        }
        line(menu);
        let snapping = self.action(menu, Action::ToggleSnapping);
        snapping.setTitle(&text(t("Sürükleyerek yakala", "Drag to snap")));
        check(&snapping, settings.snap.enabled);
        let tiling = self.action(menu, Action::ToggleAutoTile);
        tiling.setTitle(&text(t(
            "Bu ekranı otomatik döşe",
            "Keep this display tiled",
        )));
        check(&tiling, crate::is_display_tiled());
        // Ignoring needs an identifier to remember.
        if let Some(app) = frontmost()
            .and_then(app)
            .filter(|app| app.pid != own_pid() && !app.id.is_empty())
        {
            let row = self.action(menu, Action::ToggleIgnore);
            row.setTitle(&text(&match language() {
                window_core::Language::Turkish => format!("“{}” uygulamasını yok say", app.name),
                window_core::Language::English => format!("Ignore “{}”", app.name),
            }));
            check(&row, settings.is_ignored(&app.id));
        }
        line(menu);
        let row = self.item(menu, t("Ayarlar…", "Settings…"), Extra::Settings as isize);
        show_image(&row, symbol("gearshape", 13.0).as_deref());
        row.setKeyEquivalent(ns_string!(","));
        // Show the comma itself, not the letter of the key that has the comma
        // on another keyboard layout.
        row.setAllowsAutomaticKeyEquivalentLocalization(false);
        let row = self.item(
            menu,
            t("Window Studio’dan Çık", "Quit Window Studio"),
            Extra::Quit as isize,
        );
        row.setKeyEquivalent(ns_string!("q"));
    }

    fn item(&self, menu: &NSMenu, title: &str, tag: isize) -> Retained<NSMenuItem> {
        // SAFETY: `choose:` takes the sending item. The target lives as long
        // as the menu, because the same value owns both.
        let row = unsafe {
            let row = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.mtm()),
                &text(title),
                Some(sel!(choose:)),
                ns_string!(""),
            );
            row.setTarget(Some(self));
            row
        };
        row.setTag(tag);
        menu.addItem(&row);
        row
    }

    fn action(&self, menu: &NSMenu, action: Action) -> Retained<NSMenuItem> {
        let position = Action::ALL.iter().position(|other| *other == action);
        let tag = ACTIONS
            + position
                .and_then(|index| isize::try_from(index).ok())
                .unwrap_or(0);
        let row = self.item(menu, action.title(language()), tag);
        show_image(&row, action_image(action).as_deref());
        set_key(&row, settings().shortcuts.get(action));
        row
    }

    fn actions(&self, menu: &NSMenu, group: Group, filter: impl Fn(Action) -> bool) {
        for action in actions_of(group).filter(|action| filter(*action)) {
            self.action(menu, action);
        }
    }

    fn submenu(&self, menu: &NSMenu, title: &str, icon: &str) -> Retained<NSMenu> {
        let row = NSMenuItem::new(self.mtm());
        let children = NSMenu::initWithTitle(NSMenu::alloc(self.mtm()), &text(title));
        children.setAutoenablesItems(false);
        row.setTitle(&text(title));
        show_image(&row, symbol(icon, 13.0).as_deref());
        row.setSubmenu(Some(&children));
        menu.addItem(&row);
        children
    }
}

fn own_pid() -> i32 {
    i32::try_from(std::process::id()).unwrap_or(0)
}

fn actions_of(group: Group) -> impl Iterator<Item = Action> {
    Action::ALL
        .iter()
        .copied()
        .filter(move |action| action.group() == group)
}

fn line(menu: &NSMenu) {
    menu.addItem(&NSMenuItem::separatorItem(menu.mtm()));
}

fn check(item: &NSMenuItem, on: bool) {
    item.setState(if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
}

fn warning() -> Option<Retained<NSImage>> {
    let image = symbol("exclamationmark.triangle.fill", 13.0)?;
    let style = objc2_app_kit::NSImageSymbolConfiguration::configurationWithHierarchicalColor(
        &NSColor::systemOrangeColor(),
    );
    image.imageWithSymbolConfiguration(&style)
}

/// Show an image next to a menu item. macOS 27 hides such images unless they
/// are asked for.
fn show_image(item: &NSMenuItem, image: Option<&NSImage>) {
    const VISIBLE: isize = 1;
    item.setImage(image);
    if item.respondsToSelector(sel!(setPreferredImageVisibility:)) {
        // SAFETY: NSMenuItem.h declares the property as an NSInteger
        // enumeration, and the item was just asked whether it has it.
        unsafe {
            let _: () = msg_send![item, setPreferredImageVisibility: VISIBLE];
        }
    }
}

/// Show a shortcut on a menu item.
fn set_key(item: &NSMenuItem, shortcut: Option<Shortcut>) {
    let Some(shortcut) = shortcut else {
        return;
    };
    let Some(character) = key_character(shortcut.key) else {
        return;
    };
    let mut flags = NSEventModifierFlags::empty();
    for (key, flag) in [
        (Modifiers::CONTROL, NSEventModifierFlags::Control),
        (Modifiers::OPTION, NSEventModifierFlags::Option),
        (Modifiers::SHIFT, NSEventModifierFlags::Shift),
        (Modifiers::COMMAND, NSEventModifierFlags::Command),
    ] {
        if shortcut.modifiers.has(key) {
            flags |= flag;
        }
    }
    item.setKeyEquivalent(&text(&character));
    item.setKeyEquivalentModifierMask(flags);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tag_leads_back_to_its_command() {
        for (index, action) in (0..).zip(Action::ALL) {
            assert_eq!(event_for(ACTIONS + index), Some(Event::Perform(*action)));
        }
        assert_eq!(event_for(LAYOUTS + 3), Some(Event::ApplyLayout(3)));
        for extra in Extra::ALL {
            assert_eq!(event_for(extra as isize), Some(extra.event()));
        }
        assert_eq!(event_for(0), None);
        assert_eq!(event_for(-1), None);
        let actions = isize::try_from(Action::ALL.len()).unwrap_or(isize::MAX);
        assert!(ACTIONS + actions < LAYOUTS);
    }
}
