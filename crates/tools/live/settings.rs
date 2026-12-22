//! The settings window, used with the keyboard and the way VoiceOver does.

use objc2_core_graphics::CGEventFlags;
use window_core::Point;
use window_macos::{AxFailure, Element};

use crate::dragging::title;
use crate::input::{COMMAND, CONTROL_OPTION, Drag, NONE, key, press};
use crate::placing::{inside, part, window};
use crate::{Bench, Result, is_front, near, pause, show, wait};

const ALL_KEYS: CGEventFlags = CGEventFlags(CONTROL_OPTION.0 | CGEventFlags::MaskCommand.0);

/// The tested instance with its settings open.
struct Panel(Element);

impl Panel {
    /// The first element with this role and name.
    fn find(&self, role: &str, name: &str) -> Option<Element> {
        fn search(element: &Element, fits: &dyn Fn(&Element) -> bool) -> Option<Element> {
            if fits(element) {
                return Some(element.clone());
            }
            let children = element.elements("AXChildren").ok()?;
            children.iter().find_map(|child| search(child, fits))
        }
        let windows = self.0.elements("AXWindows").ok()?;
        windows.iter().find_map(|window| {
            search(window, &|element| {
                element.text("AXRole").is_ok_and(|found| found == role)
                    && ["AXTitle", "AXDescription", "AXValue"]
                        .into_iter()
                        .any(|text| element.text(text).is_ok_and(|found| found == name))
            })
        })
    }

    /// The same, but it may take a moment to appear.
    fn expect(&self, role: &str, name: &str) -> Result<Element> {
        let mut found = None;
        wait(|| {
            found = self.find(role, name);
            found.is_some()
        });
        found.ok_or_else(|| format!("“{name}” yok ({role})").into())
    }

    /// The settings window. Messages are windows too, but cannot be closed.
    fn window(&self) -> Option<Element> {
        let mut windows = self.0.elements("AXWindows").ok()?.into_iter();
        windows.find(|window| window.element("AXCloseButton").is_ok())
    }

    fn press(&self, role: &str, name: &str) -> Result<()> {
        Ok(self.expect(role, name)?.perform("AXPress")?)
    }

    /// Pick an entry of a pop-up menu.
    fn choose(&self, popup: &str, entry: &str) -> Result<()> {
        let popup = self.expect("AXPopUpButton", popup)?;
        match popup.perform("AXPress") {
            // The answer only comes when the menu is closed again.
            Ok(()) | Err(AxFailure::Busy) => {}
            Err(error) => return Err(error.into()),
        }
        let find = || {
            let menu = popup.elements("AXChildren").ok()?.into_iter().next()?;
            let entries = menu.elements("AXChildren").ok()?;
            let named = |item: &Element| item.text("AXTitle").is_ok_and(|title| title == entry);
            entries.into_iter().find(named)
        };
        let mut found = None;
        wait(|| {
            found = find();
            found.is_some()
        });
        let found = found.ok_or_else(|| format!("menüde “{entry}” yok"))?;
        Ok(found.perform("AXPress")?)
    }

    /// The menu bar after the menus of macOS and of the application itself.
    fn menus(&self) -> String {
        let titles = |bar: Element| {
            let menus = bar.elements("AXChildren").ok()?;
            let own = menus.iter().skip(2).map(|menu| menu.text("AXTitle"));
            Some(
                own.collect::<std::result::Result<Vec<_>, _>>()
                    .ok()?
                    .join(", "),
            )
        };
        self.0
            .element("AXMenuBar")
            .ok()
            .and_then(titles)
            .unwrap_or_else(|| "yok".to_owned())
    }

    /// The name of the control that has the keyboard.
    fn focus(&self) -> String {
        let Ok(element) = self.0.element("AXFocusedUIElement") else {
            return "hiçbiri".to_owned();
        };
        ["AXTitle", "AXDescription"]
            .into_iter()
            .find_map(|name| element.text(name).ok().filter(|name| !name.is_empty()))
            .unwrap_or_else(|| "adsız".to_owned())
    }
}

/// Wait until something has the expected value, and say what it had instead.
fn becomes(expected: &str, seen: impl Fn() -> String) -> std::result::Result<(), String> {
    if wait(|| seen() == expected) {
        Ok(())
    } else {
        Err(format!("“{expected}” yerine “{}”", seen()))
    }
}

fn holds(what: bool, problem: &str) -> std::result::Result<(), String> {
    if what {
        Ok(())
    } else {
        Err(problem.to_owned())
    }
}

pub(crate) fn settings(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let start = inside(area, 300.0, 200.0, 700.0, 500.0);
    let windows = bench.application(&[&window(start)])?;
    let pid = bench.studio.pid();
    let panel = Panel(Element::application(pid).ok_or("uygulama yok")?);
    bench.studio.run("settings")?;
    let typed = |number, modifiers| press(pid, number, modifiers);
    let shortcut = |name: &'static str| {
        let panel = &panel;
        move || {
            panel
                .find("AXButton", name)
                .and_then(|field| field.text("AXValue").ok())
                .unwrap_or_else(|| "yok".to_owned())
        }
    };

    // The keyboard reaches the pages and their controls.
    bench.check("ilk odak", becomes("General", || panel.focus()));
    bench.check("menü çubuğu", becomes("Edit, Window", || panel.menus()));
    typed(key::DOWN, NONE)?;
    bench.check("ok tuşu", becomes("Shortcuts", || panel.focus()));
    typed(key::TAB, NONE)?;
    let search = || -> Result<()> {
        for letter in [key::S, key::O, key::L] {
            typed(letter, NONE)?;
        }
        Ok(())
    };
    let right = || panel.find("AXStaticText", "Right half").is_some();
    let only_left = || panel.find("AXStaticText", "Left half").is_some() && !right();
    search()?;
    bench.check("arama", holds(wait(only_left), "liste süzülmedi"));
    // The menu bar brings the usual shortcuts of text fields.
    typed(key::A, COMMAND)?;
    typed(key::DELETE, NONE)?;
    bench.check("tümünü seç", holds(wait(right), "arama silinmedi"));
    search()?;
    bench.check("yeniden arama", holds(wait(only_left), "liste süzülmedi"));

    // Recording a shortcut keeps the search and the focus.
    panel.press("AXButton", "Left half")?;
    let left = shortcut("Left half");
    bench.check("kaydederken", becomes("Press keys…", left));
    typed(key::L, ALL_KEYS)?;
    bench.check("yeni kısayol", becomes("⌃⌥⌘L", left));
    bench.saved("kaydedilen kısayol", "left-half = ctrl+alt+cmd+l", true);
    bench.check("kalan arama", holds(only_left(), "liste değişti"));
    bench.check("kalan odak", becomes("Left half", || panel.focus()));
    panel.press("AXButton", "Restore the default: Left half")?;
    bench.check("varsayılan kısayol", becomes("⌃⌥←", left));
    bench.saved("silinen değişiklik", "left-half", false);

    // A shortcut only belongs to one action.
    panel.press("AXButton", "Left half")?;
    typed(key::RIGHT, CONTROL_OPTION)?;
    bench.check("alınan kısayol", becomes("⌃⌥→", left));
    bench.saved("kısayolunu yitiren", "right-half = none", true);
    let restore = panel.expect("AXButton", "Restore defaults")?;
    restore.perform("AXPress")?;
    bench.check("bütün varsayılanlar", becomes("⌃⌥←", left));
    bench.check(
        "boşuna düğme",
        holds(
            wait(|| restore.flag("AXEnabled") == Ok(false)),
            "hâlâ basılabiliyor",
        ),
    );
    bench.saved("varsayılanlar", "right-half", false);

    // Everything changes its language at once.
    panel.press("AXRadioButton", "General")?;
    panel.choose("Language", "Türkçe")?;
    let turkish = || {
        panel.find("AXRadioButton", "Kısayollar").is_some()
            && panel.find("AXPopUpButton", "Pencereyi taşı").is_some()
    };
    bench.check("Türkçe", holds(wait(turkish), "eski dilde kaldı"));
    bench.check(
        "Türkçe menüler",
        becomes("Düzen, Pencere", || panel.menus()),
    );
    panel.choose("Dil", "English")?;

    // The same keys cannot both move and resize.
    panel.choose("Move a window", "⌃⌘")?;
    bench.saved("taşıma tuşu", "move-keys = ctrl+cmd", true);
    panel.choose("Resize a window", "⌃⌘")?;
    let moving = || {
        panel
            .find("AXPopUpButton", "Move a window")
            .and_then(|popup| popup.text("AXValue").ok())
            .unwrap_or_else(|| "yok".to_owned())
    };
    bench.check("bırakılan tuş", becomes("Off", moving));

    // Layouts can be saved, applied and deleted.
    panel.press("AXRadioButton", "Layouts")?;
    panel.press("AXButton", "Save the current windows")?;
    panel.expect("AXTextField", "Name of the layout")?;
    bench.run("on dev.verenars.WindowStudio.Fixture maximize");
    bench.expect("taşınan pencere", &windows, 0, area);
    panel.press("AXButton", "Apply: Layout 1")?;
    bench.expect("düzenden dönen", &windows, 0, start);
    panel.press("AXButton", "Delete: Layout 1")?;
    bench.saved("silinen düzen", "[layout]", false);

    // The page is still there next time.
    close(&panel)?;
    let gone = || panel.window().is_none();
    bench.check("kapanan pencere", holds(wait(gone), "hâlâ açık"));
    bench.studio.run("settings")?;
    bench.check("son sayfa", becomes("Layouts", || panel.focus()));
    typed(key::W, COMMAND)?;
    bench.check("⌘W", holds(wait(gone), "hâlâ açık"));
    Ok(())
}

/// Zones drawn with the mouse and changed with the keyboard.
pub(crate) fn drawing(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let start = inside(area, 300.0, 200.0, 700.0, 500.0);
    let windows = bench.application(&[&window(start)])?;
    let pid = bench.studio.pid();
    let panel = Panel(Element::application(pid).ok_or("uygulama yok")?);
    bench
        .studio
        .configure("[zones]\nzone = 4x1:0,0,1,1\nzone = 4x1:1,0,2,1\n")?;
    bench.studio.run("settings")?;
    panel.press("AXRadioButton", "Zones")?;
    if !wait(|| is_front(pid)) {
        return Err("ayarlar penceresi önde değil".into());
    }
    let board = panel.expect("AXLayoutArea", "Zone editor")?.frame()?;
    let at = |column: f64, row: f64| Point {
        x: (board.x + board.w * column / 12.0).round(),
        y: (board.y + board.h * row / 8.0).round(),
    };
    let drag = |from: Point, to: Point, keys| -> Result<()> {
        let mut drag = Drag::start(pid, from, keys)?;
        drag.to(to)?;
        pause(30);
        drag.drop_here();
        Ok(())
    };
    drag(at(9.5, 0.5), at(11.5, 2.5), NONE)?;
    bench.saved("çizilen bölge", "zone = 12x8:9,0,3,3", true);
    drag(at(10.5, 1.5), at(10.5, 5.5), NONE)?;
    bench.saved("taşınan bölge", "zone = 12x8:9,4,3,3", true);
    drag(at(9.0, 5.5), at(7.1, 5.5), NONE)?;
    bench.saved("kenarından çekilen bölge", "zone = 12x8:7,4,5,3", true);

    // The keyboard stays with the editor, however often the page changes.
    let typed = |number, modifiers| -> Result<()> {
        press(pid, number, modifiers)?;
        pause(40);
        Ok(())
    };
    typed(key::LEFT, NONE)?;
    typed(key::LEFT, NONE)?;
    typed(key::DOWN, NONE)?;
    bench.saved("oklarla taşınan bölge", "zone = 12x8:5,5,5,3", true);
    typed(key::LEFT, CGEventFlags::MaskShift)?;
    typed(key::RIGHT, NONE)?;
    bench.saved("oklarla küçülen bölge", "zone = 12x8:6,5,4,3", true);
    let selected = || {
        panel
            .find("AXLayoutArea", "Zone editor")
            .and_then(|board| board.text("AXValue").ok())
            .unwrap_or_else(|| "yok".to_owned())
    };
    bench.check("okunan bölge", becomes("Zone 3: 33% × 38%", selected));
    typed(key::DELETE, NONE)?;
    bench.saved("silinen bölge", "zone = 12x8:", false);
    bench.check("kalan seçim", becomes("No zone is selected", selected));

    // Zones may overlap with ⌥, and new ones start in the middle.
    drag(at(1.5, 1.5), at(4.5, 3.5), CGEventFlags::MaskAlternate)?;
    bench.saved("üstüne çizilen bölge", "zone = 12x8:1,1,4,3", true);
    typed(key::DELETE, NONE)?;
    panel.press("AXButton", "Add a zone")?;
    bench.saved("eklenen bölge", "zone = 12x8:4,2,4,4", true);
    pause(100);
    typed(key::RIGHT, NONE)?;
    bench.saved("eklenince taşınan bölge", "zone = 12x8:5,2,4,4", true);
    bench.run("on dev.verenars.WindowStudio.Fixture zone-3");
    bench.expect(
        "bölgeye giden pencere",
        &windows,
        0,
        part(area, [12, 8, 5, 2, 4, 4]),
    );
    panel.press("AXButton", "Move down: Zone 1")?;
    bench.saved(
        "yer değiştiren bölgeler",
        "zone = 4x1:1,0,2,1\nzone = 4x1:0,0,1,1",
        true,
    );
    panel.press("AXButton", "2 zones: 50% × 100%, 50% × 100%")?;
    bench.saved("hazır bölgeler", "zone = 12x8:", false);
    bench.saved("hazır bölge", "zone = 2x1:1,0,1,1", true);
    close(&panel)
}

fn close(panel: &Panel) -> Result<()> {
    let window = panel.window().ok_or("ayarlar penceresi yok")?;
    Ok(window.element("AXCloseButton")?.perform("AXPress")?)
}

/// The settings window is placed like any other. macOS answers for the windows
/// of a program on the thread that asks, and only the main thread may do that.
pub(crate) fn own(bench: &mut Bench) -> Result<()> {
    let (area, full) = (bench.area(), bench.displays[bench.displays.len() - 1].frame);
    let start = inside(area, 300.0, 200.0, 700.0, 500.0);
    let windows = bench.application(&[&window(start)])?;
    let pid = bench.studio.pid();
    let panel = Panel(Element::application(pid).ok_or("uygulama yok")?);
    bench.studio.run("settings")?;
    if !wait(|| is_front(pid)) {
        return Err("ayarlar penceresi önde değil".into());
    }
    let frame = || panel.window().and_then(|window| window.frame().ok());
    let verdict = |what: bool| {
        if what { Ok(()) } else { Err(show(frame())) }
    };
    // It opens where it was closed.
    if !frame().is_some_and(|frame| area.contains(frame.center())) {
        bench.studio.run("next-display")?;
    }
    bench.studio.run("center")?;
    let before = frame().ok_or("pencere yok")?;

    // Its width is fixed, so it stays at the outer edge.
    let at_right = || {
        frame().is_some_and(|frame| {
            (frame.right() - area.right()).abs() <= 1.0 && (frame.h - area.h).abs() <= 1.5
        })
    };
    bench.studio.run("right-half")?;
    bench.check("kısayolla", verdict(wait(at_right)));
    bench.studio.run("undo")?;
    let returned = || frame().is_some_and(|frame| near(frame, before));
    bench.check("eski yerine", verdict(wait(returned)));

    let now = frame().ok_or("pencere yok")?;
    let mut drag = Drag::start(pid, title(now), NONE)?;
    drag.to(Point {
        x: full.right() - 1.0,
        y: area.y + area.h * 0.5,
    })?;
    pause(100);
    drag.drop_here();
    bench.check("kenara sürükleyince", verdict(wait(at_right)));

    // The user is working with it, so it is left out here.
    bench.studio.run("tile-columns")?;
    bench.expect("öteki pencereler", &windows, 0, area);
    bench.check("dizilirken yerinde", verdict(at_right()));
    bench.studio.run("undo")?;
    bench.expect("geri alınca", &windows, 0, start);
    Ok(())
}
