//! One window at a time.

use std::thread;
use std::time::Duration;

use objc2_core_graphics::CGEventFlags;
use window_core::Rect;
use window_macos::key_repeat;

use crate::input::{CONTROL_OPTION, hold_down, key, press};
use crate::{Bench, Result, near, pause, wait};

/// A block of cells: columns, rows, first column, first row, width, height.
pub(crate) type Cells = [u8; 6];

/// How much wider a window gets with one step.
const STEP: f64 = 30.0;

const PLACES: &[(&str, Cells)] = &[
    ("left-half", [2, 1, 0, 0, 1, 1]),
    ("right-half", [2, 1, 1, 0, 1, 1]),
    ("top-half", [1, 2, 0, 0, 1, 1]),
    ("bottom-half", [1, 2, 0, 1, 1, 1]),
    ("center-half", [4, 1, 1, 0, 2, 1]),
    ("top-left", [2, 2, 0, 0, 1, 1]),
    ("top-right", [2, 2, 1, 0, 1, 1]),
    ("bottom-left", [2, 2, 0, 1, 1, 1]),
    ("bottom-right", [2, 2, 1, 1, 1, 1]),
    ("first-third", [3, 1, 0, 0, 1, 1]),
    ("first-two-thirds", [3, 1, 0, 0, 2, 1]),
    ("center-third", [3, 1, 1, 0, 1, 1]),
    ("center-two-thirds", [6, 1, 1, 0, 4, 1]),
    ("last-two-thirds", [3, 1, 1, 0, 2, 1]),
    ("last-third", [3, 1, 2, 0, 1, 1]),
    ("top-third", [1, 3, 0, 0, 1, 1]),
    ("middle-third", [1, 3, 0, 1, 1, 1]),
    ("bottom-third", [1, 3, 0, 2, 1, 1]),
    ("top-two-thirds", [1, 3, 0, 0, 1, 2]),
    ("bottom-two-thirds", [1, 3, 0, 1, 1, 2]),
    ("first-fourth", [4, 1, 0, 0, 1, 1]),
    ("second-fourth", [4, 1, 1, 0, 1, 1]),
    ("third-fourth", [4, 1, 2, 0, 1, 1]),
    ("last-fourth", [4, 1, 3, 0, 1, 1]),
    ("first-three-fourths", [4, 1, 0, 0, 3, 1]),
    ("center-three-fourths", [8, 1, 1, 0, 6, 1]),
    ("last-three-fourths", [4, 1, 1, 0, 3, 1]),
    ("top-left-sixth", [3, 2, 0, 0, 1, 1]),
    ("top-center-sixth", [3, 2, 1, 0, 1, 1]),
    ("top-right-sixth", [3, 2, 2, 0, 1, 1]),
    ("bottom-left-sixth", [3, 2, 0, 1, 1, 1]),
    ("bottom-center-sixth", [3, 2, 1, 1, 1, 1]),
    ("bottom-right-sixth", [3, 2, 2, 1, 1, 1]),
    ("top-first-eighth", [4, 2, 0, 0, 1, 1]),
    ("top-second-eighth", [4, 2, 1, 0, 1, 1]),
    ("top-third-eighth", [4, 2, 2, 0, 1, 1]),
    ("top-last-eighth", [4, 2, 3, 0, 1, 1]),
    ("bottom-first-eighth", [4, 2, 0, 1, 1, 1]),
    ("bottom-second-eighth", [4, 2, 1, 1, 1, 1]),
    ("bottom-third-eighth", [4, 2, 2, 1, 1, 1]),
    ("bottom-last-eighth", [4, 2, 3, 1, 1, 1]),
    ("top-left-ninth", [3, 3, 0, 0, 1, 1]),
    ("top-center-ninth", [3, 3, 1, 0, 1, 1]),
    ("top-right-ninth", [3, 3, 2, 0, 1, 1]),
    ("middle-left-ninth", [3, 3, 0, 1, 1, 1]),
    ("middle-center-ninth", [3, 3, 1, 1, 1, 1]),
    ("middle-right-ninth", [3, 3, 2, 1, 1, 1]),
    ("bottom-left-ninth", [3, 3, 0, 2, 1, 1]),
    ("bottom-center-ninth", [3, 3, 1, 2, 1, 1]),
    ("bottom-right-ninth", [3, 3, 2, 2, 1, 1]),
    ("maximize", [1, 1, 0, 0, 1, 1]),
    ("zone-1", [4, 1, 0, 0, 1, 1]),
    ("zone-2", [4, 1, 1, 0, 2, 1]),
    ("region 12x8:1,1,5,3", [12, 8, 1, 1, 5, 3]),
];

/// The part of an area that some cells cover.
pub(crate) fn part(area: Rect, cells: Cells) -> Rect {
    let [columns, rows, x, y, w, h] = cells.map(f64::from);
    let line = |start: f64, length: f64, at: f64, of: f64| (start + length * at / of).round();
    let (left, right) = (
        line(area.x, area.w, x, columns),
        line(area.x, area.w, x + w, columns),
    );
    let (top, bottom) = (
        line(area.y, area.h, y, rows),
        line(area.y, area.h, y + h, rows),
    );
    Rect::new(left, top, right - left, bottom - top)
}

/// The left, top, width and height of a test window inside an area.
pub(crate) fn inside(area: Rect, x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(area.x + x, area.y + y, w, h)
}

/// The description of a test window.
pub(crate) fn window(frame: Rect) -> String {
    format!("{},{},{},{}", frame.x, frame.y, frame.w, frame.h)
}

/// Every action with a fixed place.
pub(crate) fn places(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let windows = bench.windows(&[&window(inside(area, 300.0, 200.0, 700.0, 500.0))])?;
    for (action, cells) in PLACES {
        bench.run(&format!("on {} {action}", windows.pid));
        bench.expect(action, &windows, 0, part(area, *cells));
    }
    Ok(())
}

/// Actions that start from the current frame.
pub(crate) fn sizes(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let start = inside(area, 300.0, 200.0, 700.0, 500.0);
    let windows = bench.windows(&[&window(start)])?;
    let mut step = |action: &str, expected: Rect| {
        bench.run(&format!("on {} {action}", windows.pid));
        bench.expect(action, &windows, 0, expected);
        // Continue from what the window really did.
        windows.frame(0).unwrap_or(expected)
    };
    let grown = |r: Rect, x: f64, y: f64| Rect::new(r.x - x / 2.0, r.y - y / 2.0, r.w + x, r.h + y);
    let now = step("larger", grown(start, 30.0, 30.0));
    let now = step("wider", grown(now, 30.0, 0.0));
    let now = step("taller", grown(now, 0.0, 30.0));
    let now = step("narrower", grown(now, -30.0, 0.0));
    let now = step("shorter", grown(now, 0.0, -30.0));
    let now = step("smaller", grown(now, -30.0, -30.0));
    let now = step("push-left", Rect { x: area.x, ..now });
    let now = step(
        "push-down",
        Rect {
            y: area.bottom() - now.h,
            ..now
        },
    );
    let now = step(
        "push-right",
        Rect {
            x: area.right() - now.w,
            ..now
        },
    );
    let now = step("push-up", Rect { y: area.y, ..now });
    let now = step(
        "center",
        Rect::new(
            area.x + (area.w - now.w) / 2.0,
            area.y + (area.h - now.h) / 2.0,
            now.w,
            now.h,
        ),
    );
    let tall = step(
        "maximize-height",
        Rect {
            y: area.y,
            h: area.h,
            ..now
        },
    );
    step(
        "maximize-width",
        Rect {
            x: area.x,
            w: area.w,
            ..tall
        },
    );
    step(
        "almost-maximize",
        Rect::new(
            area.x + area.w * 0.05,
            area.y + area.h * 0.05,
            area.w * 0.9,
            area.h * 0.9,
        ),
    );
    step("restore", start);
    Ok(())
}

/// Repeated actions, undo, redo, and the way back.
pub(crate) fn repeat(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let start = inside(area, 300.0, 200.0, 700.0, 500.0);
    let windows = bench.windows(&[&window(start)])?;
    let steps: &[(&str, Rect)] = &[
        ("right-half", part(area, [2, 1, 1, 0, 1, 1])),
        ("right-half", part(area, [3, 1, 1, 0, 2, 1])),
        ("right-half", part(area, [3, 1, 2, 0, 1, 1])),
        ("right-half", part(area, [2, 1, 1, 0, 1, 1])),
        ("undo", part(area, [3, 1, 2, 0, 1, 1])),
        ("undo", part(area, [3, 1, 1, 0, 2, 1])),
        ("redo", part(area, [3, 1, 2, 0, 1, 1])),
        ("top-left", part(area, [2, 2, 0, 0, 1, 1])),
        ("restore", start),
        ("undo", part(area, [2, 2, 0, 0, 1, 1])),
        ("redo", start),
    ];
    for (action, expected) in steps {
        bench.run(&format!("on {} {action}", windows.pid));
        bench.expect(action, &windows, 0, *expected);
    }
    bench
        .studio
        .configure("[placement]\nrepeat = nothing\nmaximize-toggles = yes")?;
    let steps: &[(&str, Rect)] = &[
        ("left-half", part(area, [2, 1, 0, 0, 1, 1])),
        ("left-half", part(area, [2, 1, 0, 0, 1, 1])),
        ("maximize", area),
        ("maximize", start),
    ];
    for (action, expected) in steps {
        bench.run(&format!("on {} {action}", windows.pid));
        bench.expect(action, &windows, 0, *expected);
    }
    bench
        .studio
        .configure("[gaps]\ninner = 10\ntop = 20\nbottom = 20\nleft = 20\nright = 20")?;
    bench.run(&format!("on {} right-half", windows.pid));
    let framed = Rect::new(area.x + 20.0, area.y + 20.0, area.w - 40.0, area.h - 40.0);
    let half = (framed.w - 10.0) / 2.0;
    bench.expect(
        "right-half, boşluklu",
        &windows,
        0,
        Rect::new(framed.right() - half, framed.y, half, framed.h),
    );
    Ok(())
}

/// From one display to the other and back.
pub(crate) fn displays(bench: &mut Bench) -> Result<()> {
    if bench.displays.len() < 2 {
        return Err("ikinci ekran bağlı değil".into());
    }
    let (first, last) = (bench.displays[0].visible, bench.area());
    let start = inside(last, 300.0, 200.0, 700.0, 500.0);
    let windows = bench.windows(&[&window(start)])?;
    let left = [2, 1, 0, 0, 1, 1];
    let number = bench.displays.len();
    let steps: &[(&str, Rect)] = &[
        ("left-half", part(last, left)),
        ("next-display", part(first, left)),
        ("previous-display", part(last, left)),
        ("display-1", part(first, left)),
        // The right half of the last display, seen from its neighbour.
        ("right-half", part(first, [2, 1, 1, 0, 1, 1])),
        ("right-half", part(last, left)),
        ("restore", start),
    ];
    for (action, expected) in steps {
        bench.run(&format!("on {} {action}", windows.pid));
        bench.expect(action, &windows, 0, *expected);
    }
    bench.run(&format!("on {} display-1", windows.pid));
    bench.run(&format!("on {} display-{number}", windows.pid));
    bench.expect("gidip gelen serbest pencere", &windows, 0, start);
    Ok(())
}

/// Windows that do not take every size.
pub(crate) fn stubborn(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let start = inside(area, 300.0, 200.0, 700.0, 500.0);
    let wide = area.w * 0.6;
    let tall = (area.h * 0.7).round();
    let minimum = bench.windows(&[&format!("{},min={wide}x{tall}", window(start))])?;
    let steps: &[(&str, Rect)] = &[
        (
            "right-half",
            Rect::new(area.right() - wide, area.y, wide, area.h),
        ),
        (
            "bottom-right",
            Rect::new(area.right() - wide, area.bottom() - tall, wide, tall),
        ),
        ("top-left", Rect::new(area.x, area.y, wide, tall)),
    ];
    for (action, expected) in steps {
        bench.run(&format!("on {} {action}", minimum.pid));
        bench.expect(&format!("{action}, en az boyut"), &minimum, 0, *expected);
    }
    drop(minimum);

    let fixed = bench.windows(&[&format!("{},fixed", window(start))])?;
    let middle = area.y + ((area.h - start.h) / 2.0).floor();
    for (action, expected) in [
        (
            "right-half",
            Rect::new(area.right() - start.w, middle, start.w, start.h),
        ),
        (
            "bottom-left",
            Rect::new(area.x, area.bottom() - start.h, start.w, start.h),
        ),
    ] {
        bench.run(&format!("on {} {action}", fixed.pid));
        bench.expect(&format!("{action}, sabit boyut"), &fixed, 0, expected);
    }
    drop(fixed);

    // A window that is too wide for its column still stays on the display.
    let beside = inside(area, area.w - wide - 100.0, 200.0, wide, 500.0);
    let columns = bench.windows(&[
        &window(inside(area, 100.0, 200.0, 700.0, 500.0)),
        &format!("{},min={wide}x200", window(beside)),
    ])?;
    bench.run(&format!("on {} tile-columns", columns.pid));
    bench.expect(
        "yanındaki pencere",
        &columns,
        0,
        part(area, [2, 1, 0, 0, 1, 1]),
    );
    bench.expect(
        "sütuna sığmayan pencere",
        &columns,
        1,
        Rect::new(area.right() - wide, area.y, wide, area.h),
    );
    drop(columns);

    // Terminals only grow by whole characters.
    let cells = bench.windows(&[&format!("{},cell=9x19", window(start))])?;
    for (action, cells_of) in [
        ("bottom-right", [2, 2, 1, 1, 1, 1]),
        ("top-left", [2, 2, 0, 0, 1, 1]),
    ] {
        bench.run(&format!("on {} {action}", cells.pid));
        let target = part(area, cells_of);
        // It must touch the corner and stay below the size by one cell.
        let seen = wait(|| {
            cells.frame(0).is_some_and(|frame| {
                let corner = if action == "top-left" {
                    (frame.x - target.x).abs() <= 1.5 && (frame.y - target.y).abs() <= 1.5
                } else {
                    (frame.right() - target.right()).abs() <= 1.5
                        && (frame.bottom() - target.bottom()).abs() <= 1.5
                };
                corner && (target.w - frame.w).abs() <= 9.0 && (target.h - frame.h).abs() <= 19.0
            })
        });
        bench.check(
            &format!("{action}, satır satır büyüyen"),
            if seen {
                Ok(())
            } else {
                Err(crate::show(cells.frame(0)))
            },
        );
    }
    Ok(())
}

/// Shortcuts, as if they were typed, and the time they take.
pub(crate) fn keys(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let start = inside(area, 300.0, 200.0, 700.0, 500.0);
    let windows = bench.application(&[&window(start)])?;
    pause(150);
    let (left, right) = (
        part(area, [2, 1, 0, 0, 1, 1]),
        part(area, [2, 1, 1, 0, 1, 1]),
    );
    for (name, number, expected) in [
        ("⌃⌥←", key::LEFT, left),
        ("⌃⌥→", key::RIGHT, right),
        ("⌃⌥U", key::U, part(area, [2, 2, 0, 0, 1, 1])),
        ("⌃⌥↩", key::RETURN, area),
        ("⌃⌥Z", key::Z, part(area, [2, 2, 0, 0, 1, 1])),
        ("⌃⌥⌫", key::DELETE, start),
    ] {
        press(windows.pid, number, CONTROL_OPTION)?;
        bench.expect(name, &windows, 0, expected);
    }
    if bench.displays.len() > 1 {
        let next = CGEventFlags(CONTROL_OPTION.0 | CGEventFlags::MaskCommand.0);
        press(windows.pid, key::LEFT, next)?;
        let first = bench.displays[bench.displays.len() - 2].frame;
        let moved = wait(|| {
            windows
                .frame(0)
                .is_some_and(|frame| first.contains(frame.center()))
        });
        bench.check(
            "⌃⌥⌘←",
            if moved {
                Ok(())
            } else {
                Err(crate::show(windows.frame(0)))
            },
        );
        press(windows.pid, key::RIGHT, next)?;
        bench.expect("⌃⌥⌘→", &windows, 0, start);
    }

    // Some shortcuts go on while their keys are down, and not a step longer.
    bench.studio.configure("[shortcuts]\nlarger = ctrl+alt+l")?;
    let long = key_repeat().map(|keys| keys.delay + keys.interval * 6);
    if let Some(long) = long.filter(|long| *long < Duration::from_secs(3)) {
        pause(50);
        let before = windows.frame(0).ok_or("pencere yok")?;
        let time = u64::try_from(long.as_millis())?;
        hold_down(windows.pid, key::L, CONTROL_OPTION, time)?;
        pause(60);
        let after = windows.frame(0).ok_or("pencere yok")?;
        pause(200);
        let steps = (after.w - before.w) / STEP;
        bench.check(
            "basılı tutulan kısayol",
            if (4.0..=8.5).contains(&steps) {
                Ok(())
            } else {
                Err(format!("{steps} adım"))
            },
        );
        bench.expect("bırakılan kısayol", &windows, 0, after);
    }
    bench.studio.configure("")?;

    let mut times = Vec::new();
    for round in 0..40 {
        let (number, expected) = if round % 2 == 0 {
            (key::LEFT, left)
        } else {
            (key::RIGHT, right)
        };
        let begin = press(windows.pid, number, CONTROL_OPTION)?;
        while !windows.frame(0).is_some_and(|frame| near(frame, expected)) {
            if begin.elapsed() > Duration::from_secs(1) {
                return Err(format!("{}. tuş kayboldu", round + 1).into());
            }
            // Asking without a break would keep the window server from its
            // work, and that is a part of what is measured.
            thread::sleep(Duration::from_micros(100));
        }
        times.push(begin.elapsed());
        // A person needs longer than this, too.
        pause(40);
    }
    times.sort();
    println!(
        "  tuştan yerleşime: ortanca {:.1} ms, en uzun {:.1} ms",
        times[times.len() / 2].as_secs_f64() * 1000.0,
        times[times.len() - 1].as_secs_f64() * 1000.0
    );
    Ok(())
}
