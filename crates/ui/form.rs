//! Pages of grouped rows, in the style of System Settings.

use std::ops::RangeInclusive;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSBox, NSButton, NSColor, NSControl, NSControlSize, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSSegmentSwitchTracking, NSSegmentedControl, NSSlider, NSSwitch,
    NSTextAlignment, NSView,
};
use objc2_foundation::{NSArray, NSSize};
use window_core::{Language, Modifiers, Settings};

use crate::event::{change, language, t};
use crate::kit::{
    MEDIUM, REGULAR, SEMIBOLD, Surface, align_right, button, label, note, plate, popup, rect,
    separator, text,
};

/// Width of a page.
pub(crate) const WIDTH: f64 = 640.0;
/// Space left and right of the groups.
pub(crate) const MARGIN: f64 = 28.0;
/// Width of a group.
pub(crate) const INNER: f64 = WIDTH - 2.0 * MARGIN;
/// Space inside a group.
const PADDING: f64 = 14.0;
const ROW: f64 = 42.0;
/// Where the first row or heading starts.
const TOP: f64 = 10.0;
/// Space below the last row.
pub(crate) const END: f64 = 16.0;

/// The title of a button and what it does.
pub(crate) type Choice<'a> = (&'a str, Box<dyn Fn()>);

/// A page under construction, from top to bottom.
pub(crate) struct Form {
    pub(crate) view: Retained<Surface>,
    y: f64,
}

/// Rows on a common background.
pub(crate) struct Group<'a> {
    form: &'a mut Form,
    back: Retained<NSBox>,
    top: f64,
}

impl Form {
    pub(crate) fn new(mtm: MainThreadMarker) -> Self {
        Self {
            view: Surface::new(mtm, rect(0.0, 0.0, WIDTH, 100.0)),
            y: TOP,
        }
    }

    /// Heading above a group.
    pub(crate) fn heading(&mut self, title: &str) {
        if self.y > TOP {
            self.y += 12.0;
        }
        label(
            &self.view,
            rect(MARGIN + 4.0, self.y, INNER, 18.0),
            title,
            13.0,
            SEMIBOLD,
        );
        self.y += 25.0;
    }

    /// A quiet line of explanation.
    pub(crate) fn note(&mut self, value: &str) {
        self.y += note(&self.view, MARGIN + 4.0, self.y, INNER - 8.0, value) + 10.0;
    }

    pub(crate) fn group(&mut self, rows: impl FnOnce(&mut Group)) {
        let top = self.y;
        let back = plate(
            &self.view,
            rect(MARGIN, top, INNER, 10.0),
            10.0,
            &group_color(),
        );
        let mut group = Group {
            form: self,
            back,
            top,
        };
        rows(&mut group);
        let height = group.form.y - top;
        group.back.setFrame(rect(MARGIN, top, INNER, height));
        self.y += 12.0;
    }

    /// Set this much height aside and return its top edge.
    pub(crate) fn reserve(&mut self, height: f64) -> f64 {
        let top = self.y;
        self.y += height;
        top
    }

    /// Room for anything else. The closure gets the page and the top edge.
    pub(crate) fn custom(&mut self, height: f64, build: impl FnOnce(&Surface, f64)) {
        build(&self.view, self.y);
        self.y += height + 12.0;
    }

    /// Buttons in a line, from the left.
    pub(crate) fn buttons(&mut self, list: Vec<Choice>) {
        let mut x = MARGIN;
        for (title, action) in list {
            let button = button(&self.view, title, action);
            let size = button.frame().size;
            button.setFrame(rect(x, self.y, size.width, size.height));
            x += size.width + 8.0;
        }
        self.y += 40.0;
    }

    pub(crate) fn finish(self) -> Retained<Surface> {
        self.view
            .setFrameSize(NSSize::new(WIDTH, (self.y + END).ceil()));
        self.view
    }
}

fn group_color() -> Retained<NSColor> {
    NSColor::quaternarySystemFillColor()
}

impl Group<'_> {
    /// Add a row and return the middle line for its control. `room` is the
    /// width the control needs.
    pub(crate) fn row(&mut self, title: &str, help: &str, room: f64) -> f64 {
        let top = self.form.y;
        if top > self.top {
            separator(
                &self.form.view,
                MARGIN + PADDING,
                top,
                INNER - 2.0 * PADDING,
            );
        }
        let x = MARGIN + PADDING;
        let width = INNER - 2.0 * PADDING - room - 12.0;
        let mut height = ROW;
        if help.is_empty() {
            label(
                &self.form.view,
                rect(x, top + 12.0, width, 18.0),
                title,
                13.0,
                REGULAR,
            );
        } else {
            label(
                &self.form.view,
                rect(x, top + 9.0, width, 18.0),
                title,
                13.0,
                REGULAR,
            );
            height = 9.0 + 18.0 + note(&self.form.view, x, top + 27.0, width, help) + 11.0;
        }
        self.form.y = top + height;
        top + height / 2.0
    }

    /// Room for anything else inside the group.
    pub(crate) fn custom(&mut self, height: f64, build: impl FnOnce(&Surface, f64)) {
        if self.form.y > self.top {
            separator(
                &self.form.view,
                MARGIN + PADDING,
                self.form.y,
                INNER - 2.0 * PADDING,
            );
        }
        build(&self.form.view, self.form.y);
        self.form.y += height;
    }

    /// Put a control at the end of the current row.
    pub(crate) fn place(&self, control: &NSView, middle: f64) {
        align_right(control, MARGIN + INNER - PADDING, middle);
    }

    pub(crate) fn view(&self) -> &Surface {
        &self.form.view
    }

    /// A switch that is not part of the settings file.
    pub(crate) fn toggle(
        &mut self,
        title: &str,
        help: &str,
        on: bool,
        action: impl Fn(bool) + 'static,
    ) {
        let middle = self.row(title, help, 48.0);
        let view = &self.form.view;
        let switch =
            NSSwitch::initWithFrame(NSSwitch::alloc(view.mtm()), rect(0.0, 0.0, 40.0, 24.0));
        switch.setControlSize(NSControlSize::Small);
        switch.setState(if on {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        name(&switch, title);
        view.on(&switch, move |sender| {
            if let Some(switch) = sender.downcast_ref::<NSSwitch>() {
                action(switch.state() == NSControlStateValueOn);
            }
        });
        switch.sizeToFit();
        view.addSubview(&switch);
        self.place(&switch, middle);
    }

    pub(crate) fn switch(
        &mut self,
        title: &str,
        help: &str,
        on: bool,
        set: fn(&mut Settings, bool),
    ) {
        self.toggle(title, help, on, move |on| {
            change(|settings| set(settings, on))
        });
    }

    /// One of several choices.
    pub(crate) fn choice(
        &mut self,
        title: &str,
        help: &str,
        choices: &[&str],
        selected: usize,
        set: impl Fn(&mut Settings, usize) + 'static,
    ) {
        let control = popup(&self.form.view, choices, selected, move |index| {
            change(|settings| set(settings, index));
        });
        name(&control, title);
        let width = control.frame().size.width.min(300.0);
        control.setFrameSize(NSSize::new(width, control.frame().size.height));
        let middle = self.row(title, help, width);
        self.place(&control, middle);
    }

    /// Several choices that can be on at the same time.
    pub(crate) fn several(
        &mut self,
        title: &str,
        help: &str,
        choices: &[(&str, bool)],
        set: impl Fn(&mut Settings, usize, bool) + 'static,
    ) {
        let labels: Vec<_> = choices.iter().map(|(label, _)| text(label)).collect();
        // SAFETY: The control has no target yet; `on` sets one right away.
        let control = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &NSArray::from_retained_slice(&labels),
                NSSegmentSwitchTracking::SelectAny,
                None,
                None,
                self.form.view.mtm(),
            )
        };
        for (index, (_, on)) in (0..).zip(choices) {
            control.setSelected_forSegment(*on, index);
        }
        name(&control, title);
        self.form.view.on(&control, move |sender| {
            if let Some(control) = sender.downcast_ref::<NSSegmentedControl>() {
                let segment = control.selectedSegment();
                if let Ok(index) = usize::try_from(segment) {
                    let on = control.isSelectedForSegment(segment);
                    change(|settings| set(settings, index, on));
                }
            }
        });
        control.sizeToFit();
        self.form.view.addSubview(&control);
        let middle = self.row(title, help, control.frame().size.width);
        self.place(&control, middle);
    }

    /// A number with a slider.
    pub(crate) fn number(
        &mut self,
        title: &str,
        help: &str,
        unit: &'static str,
        value: u16,
        range: RangeInclusive<u16>,
        set: impl Fn(&mut Settings, u16) + 'static,
    ) {
        const TRACK: f64 = 180.0;
        const VALUE: f64 = 62.0;
        let middle = self.row(title, help, TRACK + VALUE);
        let right = MARGIN + INNER - PADDING;
        let view = &self.form.view;
        let show = move |value: u16| match (unit, language()) {
            ("%", Language::Turkish) => format!("%{value}"),
            ("%", Language::English) => format!("{value}%"),
            ("", _) => value.to_string(),
            _ => format!("{value} {unit}"),
        };
        let shown = label(
            view,
            rect(right - VALUE, middle - 9.0, VALUE, 18.0),
            &show(value),
            12.0,
            REGULAR,
        );
        shown.setAlignment(NSTextAlignment::Right);
        shown.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
            12.0, REGULAR,
        )));
        shown.setTextColor(Some(&NSColor::secondaryLabelColor()));

        let slider = NSSlider::initWithFrame(
            NSSlider::alloc(view.mtm()),
            rect(right - VALUE - TRACK - 4.0, middle - 11.0, TRACK, 22.0),
        );
        slider.setMinValue(f64::from(*range.start()));
        slider.setMaxValue(f64::from(*range.end()));
        slider.setDoubleValue(f64::from(value));
        slider.setContinuous(true);
        name(&slider, title);
        slider.setAccessibilityValueDescription(Some(&text(&show(value))));
        view.on(&slider, move |sender| {
            let Some(control) = sender.downcast_ref::<NSControl>() else {
                return;
            };
            let value = u16::try_from(control.integerValue()).unwrap_or(0);
            let words = text(&show(value));
            shown.setStringValue(&words);
            control.setAccessibilityValueDescription(Some(&words));
            change(|settings| set(settings, value));
        });
        view.addSubview(&slider);
    }

    /// Modifier keys, from a list of useful combinations.
    pub(crate) fn keys(
        &mut self,
        title: &str,
        help: &str,
        none: &'static str,
        value: Modifiers,
        set: impl Fn(&mut Settings, Modifiers) + 'static,
    ) {
        let mut choices = modifier_choices();
        if !choices.contains(&value) {
            choices.push(value);
        }
        let titles: Vec<String> = choices
            .iter()
            .map(|keys| {
                if keys.is_empty() {
                    none.to_owned()
                } else {
                    keys.symbols()
                }
            })
            .collect();
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        let selected = choices.iter().position(|keys| *keys == value).unwrap_or(0);
        self.choice(title, help, &titles, selected, move |settings, index| {
            if let Some(keys) = choices.get(index) {
                set(settings, *keys);
            }
        });
    }

    /// A row that ends with buttons.
    pub(crate) fn buttons(&mut self, title: &str, help: &str, list: Vec<Choice>) {
        let made: Vec<Retained<NSButton>> = list
            .into_iter()
            .map(|(title, action)| button(&self.form.view, title, action))
            .collect();
        let room: f64 = made.iter().map(|b| b.frame().size.width + 8.0).sum();
        let middle = self.row(title, help, room);
        let mut right = MARGIN + INNER - PADDING;
        for button in made.iter().rev() {
            align_right(button, right, middle);
            right -= button.frame().size.width + 8.0;
        }
    }

    /// A row with text at its end.
    pub(crate) fn value(&mut self, title: &str, help: &str, value: &str, color: &NSColor) {
        const ROOM: f64 = 200.0;
        let middle = self.row(title, help, ROOM);
        let right = MARGIN + INNER - PADDING;
        let shown = label(
            self.view(),
            rect(right - ROOM, middle - 9.0, ROOM, 18.0),
            value,
            13.0,
            MEDIUM,
        );
        shown.setAlignment(NSTextAlignment::Right);
        shown.setTextColor(Some(color));
    }
}

/// Modifier combinations that are offered in a menu.
fn modifier_choices() -> Vec<Modifiers> {
    use Modifiers as M;
    vec![
        M::NONE,
        M::SHIFT,
        M::CONTROL,
        M::OPTION,
        M::COMMAND,
        M::CONTROL.with(M::OPTION),
        M::CONTROL.with(M::COMMAND),
        M::OPTION.with(M::COMMAND),
        M::CONTROL.with(M::SHIFT),
        M::OPTION.with(M::SHIFT),
        M::CONTROL.with(M::OPTION).with(M::COMMAND),
    ]
}

/// Give a control the name of its row, for VoiceOver.
fn name(control: &NSView, title: &str) {
    control.setAccessibilityLabel(Some(&text(title)));
}

/// The word for "off" in menus of modifier keys.
pub(crate) fn off() -> &'static str {
    t("Kapalı", "Off")
}
