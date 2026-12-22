//! Saved window layouts and placement rules for applications.

use crate::action::Action;
use crate::display::Displays;
use crate::geometry::Rect;
use crate::parse::InvalidText;
use crate::region::Region;
use crate::text::clean_name;
use crate::tiling::assign;
use std::fmt;
use std::str::FromStr;

/// A window as far as layouts are concerned: who owns it and where it is.
/// Titles are left out on purpose, they can contain private text.
#[derive(Clone, Debug, PartialEq)]
pub struct AppWindow {
    /// Bundle identifier of the application.
    pub app: String,
    /// Current frame.
    pub frame: Rect,
}

/// The remembered place of one window.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    /// Bundle identifier of the application.
    pub app: String,
    /// Display by position in the display order.
    pub display: usize,
    /// Left, top, width and height as shares of the usable area.
    pub share: [f64; 4],
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [x, y, w, h] = self.share;
        write!(
            f,
            "{} {} {x:.5} {y:.5} {w:.5} {h:.5}",
            self.app,
            self.display + 1
        )
    }
}

impl FromStr for Slot {
    type Err = InvalidText;

    fn from_str(text: &str) -> Result<Self, InvalidText> {
        let mut parts = text.split_whitespace();
        let mut read = || {
            let app = parts.next()?.to_owned();
            let display = parts.next()?.parse::<usize>().ok()?.checked_sub(1)?;
            let mut number = || {
                let value: f64 = parts.next()?.parse().ok()?;
                (-4.0..=4.0).contains(&value).then_some(value)
            };
            let share = [number()?, number()?, number()?, number()?];
            let [_, _, w, h] = share;
            (parts.next().is_none() && w > 0.0 && h > 0.0).then_some(Self {
                app,
                display,
                share,
            })
        };
        read().ok_or(InvalidText {
            expected: "APP DISPLAY LEFT TOP WIDTH HEIGHT",
        })
    }
}

/// A named arrangement of windows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// Name chosen by the user.
    pub name: String,
    /// Remembered windows, front to back.
    pub slots: Vec<Slot>,
}

impl Layout {
    /// Remember where windows are.
    pub fn capture(name: &str, windows: &[AppWindow], displays: &Displays) -> Self {
        let slots = windows
            .iter()
            .filter(|window| is_app_id(&window.app))
            .filter_map(|window| {
                let display = displays.of_window(window.frame)?;
                let area = displays.get(display)?.visible;
                let frame = window.frame;
                Some(Slot {
                    app: window.app.clone(),
                    display,
                    share: [
                        (frame.x - area.x) / area.w,
                        (frame.y - area.y) / area.h,
                        frame.w / area.w,
                        frame.h / area.h,
                    ],
                })
            })
            .collect();
        Self {
            name: clean_name(name),
            slots,
        }
    }

    /// Where each open window goes. Returns window indices and frames.
    ///
    /// Several windows of one application are matched by the shortest way.
    /// Displays that are missing now fall back to the first one.
    pub fn frames(&self, windows: &[AppWindow], displays: &Displays) -> Vec<(usize, Rect)> {
        let mut apps: Vec<&str> = self.slots.iter().map(|slot| slot.app.as_str()).collect();
        apps.sort_unstable();
        apps.dedup();
        let mut result = Vec::new();
        for app in apps {
            let slots: Vec<Rect> = self
                .slots
                .iter()
                .filter(|slot| slot.app == app)
                .filter_map(|slot| slot.frame(displays))
                .collect();
            let open: Vec<(usize, Rect)> = windows
                .iter()
                .enumerate()
                .filter(|(_, window)| window.app == app)
                .map(|(index, window)| (index, window.frame))
                .take(slots.len())
                .collect();
            let frames: Vec<_> = open.iter().map(|(_, frame)| *frame).collect();
            // With fewer windows than slots, the front slots are filled first.
            let used = slots.get(..open.len()).unwrap_or(&slots);
            for ((index, _), slot) in open.iter().zip(assign(&frames, used)) {
                if let Some(frame) = used.get(slot) {
                    result.push((*index, *frame));
                }
            }
        }
        result.sort_by_key(|(index, _)| *index);
        result
    }
}

impl Slot {
    fn frame(&self, displays: &Displays) -> Option<Rect> {
        let display = displays.get(self.display).or_else(|| displays.get(0))?;
        let area = display.visible;
        let [x, y, w, h] = self.share;
        let frame = Rect::new(
            area.x + x * area.w,
            area.y + y * area.h,
            w * area.w,
            h * area.h,
        );
        Some(frame.rounded())
    }
}

/// Where a rule or a script puts a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The place of a catalog action, such as the left half.
    Action(Action),
    /// Any block of cells.
    Region(Region),
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Action(action) => f.write_str(action.id()),
            Self::Region(region) => region.fmt(f),
        }
    }
}

impl FromStr for Place {
    type Err = InvalidText;

    fn from_str(text: &str) -> Result<Self, InvalidText> {
        match Action::from_id(text) {
            Some(action) if action.kind().is_placement() => Ok(Self::Action(action)),
            Some(_) => Err(InvalidText {
                expected: "an action that places a window",
            }),
            None => text.parse().map(Self::Region),
        }
    }
}

/// Places every new window of an application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppRule {
    /// Bundle identifier of the application.
    pub app: String,
    /// Where its windows open.
    pub place: Place,
    /// The display to use, starting at zero, or the one the window opened on.
    pub display: Option<u8>,
}

impl fmt::Display for AppRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.app, self.place)?;
        match self.display {
            Some(display) => write!(f, " {}", display + 1),
            None => Ok(()),
        }
    }
}

impl FromStr for AppRule {
    type Err = InvalidText;

    fn from_str(text: &str) -> Result<Self, InvalidText> {
        let mut parts = text.split_whitespace();
        let mut read = || {
            let app = parts.next().filter(|app| is_app_id(app))?.to_owned();
            let place = parts.next()?.parse().ok()?;
            let display = match parts.next() {
                Some(number) => Some(number.parse::<u8>().ok()?.checked_sub(1)?),
                None => None,
            };
            parts.next().is_none().then_some(Self {
                app,
                place,
                display,
            })
        };
        read().ok_or(InvalidText {
            expected: "APP PLACE [DISPLAY]",
        })
    }
}

/// Whether text can be a bundle identifier.
pub fn is_app_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 255
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::Display;

    fn desk(count: u32) -> Displays {
        Displays::new(
            (0..count)
                .map(|id| {
                    let frame = Rect::new(f64::from(id) * 2560.0, 0.0, 2560.0, 1440.0);
                    Display {
                        id,
                        frame,
                        visible: frame.inset(0.0, 30.0, 0.0, 44.0),
                    }
                })
                .collect(),
        )
    }

    fn window(app: &str, x: f64, w: f64) -> AppWindow {
        AppWindow {
            app: app.to_owned(),
            frame: Rect::new(x, 30.0, w, 700.0),
        }
    }

    #[test]
    fn a_layout_puts_every_window_back() {
        let displays = desk(2);
        let saved = [
            window("a.editor", 0.0, 1707.0),
            window("a.shell", 1707.0, 853.0),
            window("a.shell", 2560.0, 1111.0),
        ];
        let layout = Layout::capture("  İş \n günü ", &saved, &displays);
        assert_eq!(layout.name, "İş günü");
        let now = [
            window("a.shell", 2600.0, 400.0),
            window("a.other", 50.0, 300.0),
            window("a.shell", 1000.0, 400.0),
            window("a.editor", 900.0, 500.0),
        ];
        let frames = layout.frames(&now, &displays);
        assert_eq!(
            frames,
            [
                (0, saved[2].frame),
                (2, saved[1].frame),
                (3, saved[0].frame),
            ]
        );
    }

    #[test]
    fn missing_displays_and_windows_are_tolerated() {
        let layout = Layout::capture("x", &[window("a.shell", 2560.0, 1280.0)], &desk(2));
        let frames = layout.frames(&[window("a.shell", 5.0, 100.0)], &desk(1));
        assert_eq!(frames, [(0, Rect::new(0.0, 30.0, 1280.0, 700.0))]);
        assert!(layout.frames(&[], &desk(1)).is_empty());
        assert!(
            layout
                .frames(&[window("a.b", 0.0, 1.0)], &desk(1))
                .is_empty()
        );
    }

    #[test]
    fn extra_windows_of_an_application_stay_where_they_are() {
        let displays = desk(1);
        let layout = Layout::capture("x", &[window("a.shell", 0.0, 1280.0)], &displays);
        let open = [
            window("a.shell", 700.0, 500.0),
            window("a.shell", 800.0, 500.0),
        ];
        assert_eq!(layout.frames(&open, &displays).len(), 1);
    }

    #[test]
    fn slots_round_trip_exactly_enough() {
        let displays = desk(2);
        let source = window("com.apple.Safari", 3413.0, 1707.0);
        let layout = Layout::capture("x", std::slice::from_ref(&source), &displays);
        let slot = layout.slots.first().map(ToString::to_string);
        let parsed: Option<Slot> = slot.and_then(|text| text.parse().ok());
        assert_eq!(
            parsed.and_then(|slot| slot.frame(&displays)),
            Some(source.frame)
        );
        for text in [
            "",
            "a.b 1 0 0 1",
            "a.b 0 0 0 1 1",
            "a.b 1 0 0 0 1",
            "a.b 1 0 0 1 NaN",
        ] {
            assert!(text.parse::<Slot>().is_err(), "{text}");
        }
    }

    #[test]
    fn rules_round_trip_and_reject_noise() {
        for text in [
            "com.apple.Safari left-half",
            "com.apple.Safari maximize 2",
            "com.apple.Terminal 4x2:1,0,2,1 1",
        ] {
            let rule: Result<AppRule, _> = text.parse();
            assert_eq!(rule.map(|rule| rule.to_string()), Ok(text.to_owned()));
        }
        for text in [
            "",
            "a.b",
            "a.b grid",
            "a.b left-half 0",
            "a.b left-half 1 2",
            "a/b center",
        ] {
            assert!(text.parse::<AppRule>().is_err(), "{text}");
        }
    }
}
