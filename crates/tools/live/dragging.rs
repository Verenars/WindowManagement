//! Dragging windows with the mouse.

use objc2_core_graphics::CGEventFlags;
use window_core::{Point, Rect};
use window_macos::surfaces;

use crate::fixture::Fixture;
use crate::input::{CONTROL_OPTION, Drag, NONE, key, press};
use crate::placing::{Cells, inside, part, window};
use crate::taps::taps_of;
use crate::tiling::{expect_pair, tiled_pair};
use crate::{Bench, Result, near, pause, show, wait};

/// Settings that keep the assistant from covering the next drag.
const QUIET: &str = "[placement]\nassist = off";

/// A point on the title bar, away from the buttons.
pub(crate) fn title(frame: Rect) -> Point {
    Point {
        x: (frame.x + frame.w * 0.5).round(),
        y: frame.y + 10.0,
    }
}

/// Whether the preview is visible. It is an ordinary window of the
/// application that covers the display and draws the target inside. Zones
/// float above all windows and are not found this way.
fn previews(bench: &Bench) -> bool {
    surfaces()
        .iter()
        .any(|surface| surface.pid == bench.studio.pid())
}

fn expect_preview(bench: &mut Bench, what: &str, visible: bool) {
    let seen = wait(|| previews(bench) == visible);
    bench.check(
        &format!("{what}, önizleme"),
        match (seen, visible) {
            (true, _) => Ok(()),
            (false, true) => Err("görünmedi".into()),
            (false, false) => Err("kapanmadı".into()),
        },
    );
}

/// How the application listens to the mouse. A terminal often has the
/// permission for a tap that can only look, so with such a tap every drag of
/// this test would work, and none on the Mac of a user.
pub(crate) fn listener(bench: &mut Bench) -> Result<()> {
    const DEAF: &str = "[placement]\nlinked-resize = no\n\
        [snapping]\nenabled = no\nzone-keys = none\nrelease = no";
    let cases = [
        ("yalnızca izlerken", "", 1),
        ("tuşla taşımada", "move-keys = ctrl+alt", 1),
        ("gerek yokken", DEAF, 0),
    ];
    for (name, settings, count) in cases {
        bench.studio.configure(settings)?;
        let pid = bench.studio.pid();
        let good = || {
            taps_of(pid).is_ok_and(|taps| {
                taps.len() == count && taps.iter().all(|tap| tap.enabled && tap.active)
            })
        };
        let result = if wait(good) {
            Ok(())
        } else {
            Err(format!("{count} açık dinleyici yerine {:?}", taps_of(pid)?))
        };
        bench.check(name, result);
    }
    Ok(())
}

/// Every edge and corner of the last display.
pub(crate) fn edges(bench: &mut Bench) -> Result<()> {
    bench.studio.configure(QUIET)?;
    let area = bench.area();
    let full = bench.displays[bench.displays.len() - 1].frame;
    let start = inside(area, 700.0, 300.0, 700.0, 500.0);
    let windows = bench.application(&[&window(start)])?;
    pause(200);
    let (right, bottom) = (full.right() - 1.0, full.bottom() - 1.0);
    // Never touch the last pixel of a corner, it may be a hot corner.
    let spots: &[(&str, Point, Cells)] = &[
        (
            "sağ kenar",
            Point {
                x: right,
                y: area.y + area.h * 0.5,
            },
            [2, 1, 1, 0, 1, 1],
        ),
        (
            "sağ üst köşe",
            Point {
                x: right,
                y: full.y + 14.0,
            },
            [2, 2, 1, 0, 1, 1],
        ),
        (
            "sağ alt köşe",
            Point {
                x: right - 12.0,
                y: bottom,
            },
            [2, 2, 1, 1, 1, 1],
        ),
        (
            "alt kenarın sağı",
            Point {
                x: full.x + full.w * 0.8,
                y: bottom,
            },
            [3, 1, 2, 0, 1, 1],
        ),
        (
            "üst kenar",
            Point {
                x: full.x + full.w * 0.5,
                y: full.y + 2.0,
            },
            [1, 1, 0, 0, 1, 1],
        ),
    ];
    for (name, spot, cells) in spots {
        let from = windows.frame(0).ok_or("pencere yok")?;
        let mut drag = Drag::start(windows.pid, title(from), NONE)?;
        drag.to(*spot)?;
        let expected = part(area, *cells);
        expect_preview(bench, name, true);
        drag.drop_here();
        bench.expect(name, &windows, 0, expected);
        expect_preview(bench, &format!("{name}, sonra"), false);
        // The tiling of macOS may answer the same drag a moment later.
        pause(600);
        bench.expect(&format!("{name}, kalıcı"), &windows, 0, expected);
        bench.run(&format!("on {} restore", windows.pid));
        bench.expect("restore", &windows, 0, start);
        pause(60);
    }
    Ok(())
}

/// Drags that must not place the window, and the way out of a place.
pub(crate) fn cancel(bench: &mut Bench) -> Result<()> {
    bench.studio.configure(QUIET)?;
    let area = bench.area();
    let full = bench.displays[bench.displays.len() - 1].frame;
    let start = inside(area, 700.0, 300.0, 700.0, 500.0);
    let windows = bench.application(&[&window(start)])?;
    pause(200);
    let edge = Point {
        x: full.right() - 1.0,
        y: area.y + area.h * 0.5,
    };

    let mut drag = Drag::start(windows.pid, title(start), NONE)?;
    drag.to(edge)?;
    drag.to(Point {
        x: edge.x - 600.0,
        y: edge.y,
    })?;
    drag.drop_here();
    pause(150);
    let frame = windows.frame(0).ok_or("pencere yok")?;
    bench.check(
        "kenardan geri çekilen",
        if (frame.w - start.w).abs() <= 1.5 && !previews(bench) {
            Ok(())
        } else {
            Err(show(Some(frame)))
        },
    );

    let mut drag = Drag::start(windows.pid, title(frame), NONE)?;
    drag.to(edge)?;
    expect_preview(bench, "Esc öncesi", true);
    press(windows.pid, key::ESCAPE, NONE)?;
    let gone = wait(|| !previews(bench));
    bench.check(
        "Esc",
        if gone {
            Ok(())
        } else {
            Err("önizleme açık kaldı".into())
        },
    );
    drag.drop_here();
    pause(300);
    let frame = windows.frame(0).ok_or("pencere yok")?;
    bench.check(
        "Esc sonrası bırakma",
        if (frame.w - start.w).abs() <= 1.5 {
            Ok(())
        } else {
            Err(show(Some(frame)))
        },
    );

    // A placed window gets its old size back as soon as it is pulled away.
    bench.run(&format!("on {} left-half", windows.pid));
    let half = part(area, [2, 1, 0, 0, 1, 1]);
    bench.expect("left-half", &windows, 0, half);
    let mut drag = Drag::start(windows.pid, title(half), NONE)?;
    let middle = Point {
        x: area.x + area.w * 0.5,
        y: area.y + area.h * 0.4,
    };
    drag.to(Point {
        x: title(half).x + 60.0,
        y: title(half).y + 40.0,
    })?;
    drag.to(middle)?;
    let shrunk = wait(|| {
        windows.frame(0).is_some_and(|frame| {
            (frame.w - start.w).abs() <= 1.5 && (frame.h - start.h).abs() <= 1.5
        })
    });
    let during = windows.frame(0);
    bench.check(
        "çekilen pencere eski boyutunda",
        if shrunk { Ok(()) } else { Err(show(during)) },
    );
    drag.drop_here();
    pause(300);
    let after = windows.frame(0).ok_or("pencere yok")?;
    // It was grabbed in the middle of its title bar.
    let grip = title(after);
    let slipped = (grip.x - middle.x).abs().max((grip.y - middle.y).abs());
    bench.check(
        "bırakılınca imlecin altında",
        if (after.w - start.w).abs() <= 1.5 && slipped <= 5.0 {
            Ok(())
        } else {
            Err(format!("{}, {slipped} nokta kaymış", show(Some(after))))
        },
    );
    Ok(())
}

/// Zones appear while Shift is held.
pub(crate) fn zones(bench: &mut Bench) -> Result<()> {
    bench.studio.configure(&format!(
        "{QUIET}\n[zones]\nzone = 4x2:0,0,1,1\nzone = 4x2:1,0,2,2\nzone = 4x2:3,1,1,1"
    ))?;
    let area = bench.area();
    let start = inside(area, 700.0, 300.0, 700.0, 500.0);
    let windows = bench.application(&[&window(start)])?;
    pause(200);
    for (name, cells) in [
        ("sol üst bölge", [4, 2, 0, 0, 1, 1]),
        ("sağ alt bölge", [4, 2, 3, 1, 1, 1]),
        ("orta bölge", [4, 2, 1, 0, 2, 2]),
    ] {
        let expected = part(area, cells);
        let from = windows.frame(0).ok_or("pencere yok")?;
        let mut drag = Drag::start(windows.pid, title(from), NONE)?;
        let near_start = Point {
            x: title(from).x + 30.0,
            y: title(from).y + 30.0,
        };
        drag.to(near_start)?;
        drag.hold(CGEventFlags::MaskShift);
        drag.to(expected.center())?;
        pause(60);
        drag.drop_here();
        bench.expect(name, &windows, 0, expected);
        pause(60);
    }

    // Escape works while the key for the zones is down.
    let from = windows.frame(0).ok_or("pencere yok")?;
    let zone = part(area, [4, 2, 0, 0, 1, 1]);
    let mut drag = Drag::start(windows.pid, title(from), NONE)?;
    drag.hold(CGEventFlags::MaskShift);
    drag.to(zone.center())?;
    pause(80);
    press(windows.pid, key::ESCAPE, CGEventFlags::MaskShift)?;
    pause(80);
    drag.drop_here();
    pause(200);
    let after = windows.frame(0).ok_or("pencere yok")?;
    bench.check(
        "bölgede Esc sonrası bırakma",
        if near(after, zone) {
            Err("bölgeye yerleşti".into())
        } else {
            Ok(())
        },
    );
    Ok(())
}

/// Moving and resizing with keys held, from anywhere in the window.
pub(crate) fn anywhere(bench: &mut Bench) -> Result<()> {
    bench.studio.configure(&format!(
        "move-keys = ctrl+alt\nresize-keys = ctrl+alt+shift\n{QUIET}"
    ))?;
    let area = bench.area();
    let start = inside(area, 700.0, 300.0, 700.0, 500.0);
    let windows = bench.application(&[&window(start)])?;
    pause(200);
    let inner = start.center();
    let mut drag = Drag::start(windows.pid, inner, CONTROL_OPTION)?;
    drag.to(Point {
        x: inner.x + 100.0,
        y: inner.y - 40.0,
    })?;
    // Resting for a moment does not end the drag.
    pause(260);
    drag.to(Point {
        x: inner.x + 240.0,
        y: inner.y + 130.0,
    })?;
    drag.drop_here();
    let moved = Rect {
        x: start.x + 240.0,
        y: start.y + 130.0,
        ..start
    };
    bench.expect("içinden taşıma", &windows, 0, moved);

    let resize = CGEventFlags(CONTROL_OPTION.0 | CGEventFlags::MaskShift.0);
    let corner = Point {
        x: moved.right() - 80.0,
        y: moved.bottom() - 80.0,
    };
    // Escape puts the window back, even with the keys still down.
    for (what, from, keys) in [
        ("taşımada Esc", moved.center(), CONTROL_OPTION),
        ("boyutlandırmada Esc", corner, resize),
    ] {
        let mut drag = Drag::start(windows.pid, from, keys)?;
        drag.to(Point {
            x: from.x - 180.0,
            y: from.y - 120.0,
        })?;
        let changed = wait(|| windows.frame(0).is_some_and(|frame| !near(frame, moved)));
        press(windows.pid, key::ESCAPE, keys)?;
        bench.expect(what, &windows, 0, moved);
        drag.drop_here();
        pause(80);
        bench.expect(&format!("{what}, sonra"), &windows, 0, moved);
        bench.check(
            &format!("{what}, önce"),
            if changed {
                Ok(())
            } else {
                Err("pencere değişmedi".into())
            },
        );
    }
    let mut drag = Drag::start(windows.pid, corner, resize)?;
    drag.to(Point {
        x: corner.x + 160.0,
        y: corner.y + 90.0,
    })?;
    drag.drop_here();
    let grown = Rect {
        w: moved.w + 160.0,
        h: moved.h + 90.0,
        ..moved
    };
    bench.expect("yakın köşeden boyutlandırma", &windows, 0, grown);

    let mut drag = Drag::start(windows.pid, grown.center(), CONTROL_OPTION)?;
    let edge = Point {
        x: area.right() - 1.0,
        y: area.center().y,
    };
    drag.to(edge)?;
    pause(260);
    expect_preview(bench, "içinden kenara", true);
    drag.drop_here();
    bench.expect(
        "içinden kenara",
        &windows,
        0,
        part(area, [2, 1, 1, 0, 1, 1]),
    );
    Ok(())
}

/// The neighbour of a window follows its border.
pub(crate) fn linked(bench: &mut Bench) -> Result<()> {
    bench.studio.configure(QUIET)?;
    let area = bench.area();
    let start = window(inside(area, 700.0, 300.0, 700.0, 500.0));
    let smallest = (area.w * 0.4).round();
    let stubborn = format!("{start},min={smallest}x300");
    let half = part(area, [2, 1, 1, 0, 1, 1]);
    for (what, other, pulls) in [
        // Twice, because the windows must stay linked afterwards.
        (
            "ortak kenar",
            &start,
            &[(-200.0, -200.0), (320.0, 320.0)][..],
        ),
        // The border stops where the neighbour has no room left.
        (
            "küçülemeyen komşu",
            &stubborn,
            &[(600.0, half.w - smallest), (-300.0, -300.0)],
        ),
    ] {
        let other = bench.windows(&[other])?;
        let pulled = bench.application(&[&start])?;
        pause(200);
        // Windows are linked once they were placed next to each other.
        bench.run(&format!("on {} right-half", other.pid));
        bench.expect("right-half", &other, 0, half);
        bench.run(&format!("on {} left-half", pulled.pid));
        bench.expect("left-half", &pulled, 0, part(area, [2, 1, 0, 0, 1, 1]));
        for (distance, moved) in pulls {
            let what = format!("{what} {distance:+}");
            pull(bench, &what, [&pulled, &other], *distance, *moved)?;
        }
    }
    Ok(())
}

/// Pull the right border of the first window. It should move by about
/// `moved`, and the second window should fill the rest of the display.
fn pull(
    bench: &mut Bench,
    what: &str,
    [pulled, other]: [&Fixture; 2],
    distance: f64,
    moved: f64,
) -> Result<()> {
    let area = bench.area();
    let before = pulled.frame(0).ok_or("pencere yok")?;
    let border = Point {
        x: before.right() - 2.0,
        y: area.center().y,
    };
    let mut drag = Drag::start(pulled.pid, border, NONE)?;
    drag.to(Point {
        x: border.x + distance,
        y: border.y,
    })?;
    drag.drop_here();
    let seen = wait(|| {
        let Some((a, b)) = pulled.frame(0).zip(other.frame(0)) else {
            return false;
        };
        // Applications let a border go only after the first few points.
        (a.w - before.w - moved).abs() <= 24.0
            && (b.x - a.right()).abs() <= 1.5
            && (b.right() - area.right()).abs() <= 1.5
    });
    bench.check(
        what,
        if seen {
            Ok(())
        } else {
            Err(format!(
                "{} | {}",
                show(pulled.frame(0)),
                show(other.frame(0))
            ))
        },
    );
    Ok(())
}

/// Windows on a display that is kept tiled.
pub(crate) fn tiles(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let windows = tiled_pair(bench)?;
    let halves = [0, 1].map(|x| part(area, [2, 1, x, 0, 1, 1]));
    let [left, right] = halves;
    expect_pair(bench, "iki pencere", &windows, halves);

    // Dropped on another window, it takes its place.
    let mut drag = Drag::start(windows.pid, title(right), NONE)?;
    drag.to(left.center())?;
    expect_preview(bench, "öteki pencerenin üstü", true);
    drag.drop_here();
    expect_pair(bench, "öteki pencerenin üstü", &windows, [right, left]);
    bench.run(&format!("on {} undo", windows.pid));
    expect_pair(bench, "yer değişimini geri al", &windows, halves);

    // The edges of the display mean nothing to it.
    let edge = Point {
        x: area.right() - 1.0,
        y: area.center().y,
    };
    let mut drag = Drag::start(windows.pid, title(right), NONE)?;
    drag.to(edge)?;
    expect_preview(bench, "kendi yerinin kenarı", false);
    drag.drop_here();
    expect_pair(bench, "kendi yerinin kenarı", &windows, halves);

    // The border between the main window and the others.
    bench.run(&format!("on {} tile-main", windows.pid));
    let main = wait(|| windows.frame(0).is_some_and(|frame| !near(frame, left)));
    pause(260);
    let before = [0, 1].map(|index| windows.frame(index).unwrap_or(area));
    let whole = before[0].w + before[1].w;
    bench.check(
        "ana pencereli dizilim",
        if main && (whole - area.w).abs() <= 1.5 {
            Ok(())
        } else {
            Err(format!(
                "{} | {}",
                show(Some(before[0])),
                show(Some(before[1]))
            ))
        },
    );
    let border = Point {
        x: before[1].x + 2.0,
        y: area.center().y,
    };
    let mut drag = Drag::start(windows.pid, border, NONE)?;
    drag.to(Point {
        x: border.x - 240.0,
        y: border.y,
    })?;
    drag.drop_here();
    pause(500);
    let after = [0, 1].map(|index| windows.frame(index).unwrap_or(area));
    let moved = before[1].x - after[1].x;
    let fits = (after[0].right() - after[1].x).abs() <= 1.5
        && (after[0].x - area.x).abs() <= 1.5
        && (after[1].right() - area.right()).abs() <= 1.5;
    bench.check(
        "ortak kenar",
        if fits && (moved - 240.0).abs() <= 24.0 {
            Ok(())
        } else {
            Err(format!(
                "{} | {}",
                show(Some(after[0])),
                show(Some(after[1]))
            ))
        },
    );
    bench.run(&format!("on {} undo", windows.pid));
    expect_pair(bench, "ortak kenarı geri al", &windows, before);
    bench.run(&format!("on {} undo", windows.pid));
    expect_pair(bench, "dizilimi geri al", &windows, halves);

    // A window with a place of its own moves like everywhere else.
    bench.run(&format!("on {} center-half", windows.pid));
    let center = part(area, [4, 1, 1, 0, 2, 1]);
    expect_pair(bench, "döşemeden ayrılan", &windows, [area, center]);
    let border = Point {
        x: center.x + 2.0,
        y: area.center().y,
    };
    let mut drag = Drag::start(windows.pid, border, NONE)?;
    drag.to(Point {
        x: border.x + 200.0,
        y: border.y,
    })?;
    drag.drop_here();
    pause(500);
    let narrow = windows.frame(1).unwrap_or(area);
    bench.expect("ayrılanın kenarı, öteki", &windows, 0, area);
    bench.check(
        "ayrılanın kenarı",
        if (center.w - narrow.w - 200.0).abs() <= 24.0 {
            Ok(())
        } else {
            Err(show(Some(narrow)))
        },
    );
    let mut drag = Drag::start(windows.pid, title(narrow), NONE)?;
    drag.to(edge)?;
    expect_preview(bench, "ayrılan pencere kenarda", true);
    drag.drop_here();
    expect_pair(bench, "ayrılan pencere kenarda", &windows, [area, right]);
    bench.run(&format!("on {} restore", windows.pid));
    let pair = wait(|| {
        let frames = [0, 1].map(|index| windows.frame(index).unwrap_or(area));
        near(frames[0], left) && near(frames[1], right)
            || near(frames[0], right) && near(frames[1], left)
    });
    bench.check(
        "yeniden döşemede",
        if pair {
            Ok(())
        } else {
            Err(format!(
                "{} | {}",
                show(windows.frame(0)),
                show(windows.frame(1))
            ))
        },
    );
    Ok(())
}
