//! Several windows at once.

use window_core::Rect;
use window_macos::surfaces;

use crate::fixture::{Fixture, ID};
use crate::placing::{inside, part, window};
use crate::{Bench, Result, near, pause, show, wait};

fn frames(windows: &Fixture) -> Vec<Rect> {
    (0..windows.ids.len())
        .filter_map(|index| windows.frame(index))
        .collect()
}

/// Whether the frames cover the area without overlapping.
fn cover(frames: &[Rect], area: Rect) -> bool {
    let covered: f64 = frames.iter().map(|frame| frame.w * frame.h).sum();
    let apart = frames.iter().enumerate().all(|(index, a)| {
        frames[index + 1..].iter().all(|b| {
            let w = a.right().min(b.right()) - a.x.max(b.x);
            let h = a.bottom().min(b.bottom()) - a.y.max(b.y);
            w <= 1.5 || h <= 1.5
        })
    });
    let inside = frames.iter().all(|frame| {
        frame.x >= area.x - 1.5
            && frame.y >= area.y - 1.5
            && frame.right() <= area.right() + 1.5
            && frame.bottom() <= area.bottom() + 1.5
    });
    apart && inside && (covered / (area.w * area.h) - 1.0).abs() < 0.01
}

fn expect_cover(bench: &mut Bench, what: &str, windows: &Fixture, area: Rect) {
    let seen = wait(|| cover(&frames(windows), area));
    let list: Vec<_> = frames(windows)
        .into_iter()
        .map(|frame| show(Some(frame)))
        .collect();
    bench.check(what, if seen { Ok(()) } else { Err(list.join(" | ")) });
}

/// Four windows scattered over an area.
fn scattered(area: Rect) -> Vec<Rect> {
    [
        (100.0, 100.0, 700.0, 500.0),
        (900.0, 150.0, 600.0, 450.0),
        (250.0, 700.0, 650.0, 500.0),
        (1200.0, 650.0, 700.0, 520.0),
    ]
    .iter()
    .map(|(x, y, w, h)| inside(area, *x, *y, *w, *h))
    .collect()
}

fn open(bench: &Bench, frames: &[Rect], application: bool) -> Result<Fixture> {
    let texts: Vec<_> = frames.iter().map(|frame| window(*frame)).collect();
    let texts: Vec<_> = texts.iter().map(String::as_str).collect();
    if application {
        bench.application(&texts)
    } else {
        bench.windows(&texts)
    }
}

/// Every arrangement, and undoing it as a whole.
pub(crate) fn arrange(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let start = scattered(area);
    let windows = open(bench, &start, false)?;
    for action in [
        "tile-grid",
        "tile-columns",
        "tile-rows",
        "tile-main",
        "tile-spiral",
        "tile-app",
    ] {
        bench.run(&format!("on {} {action}", windows.pid));
        expect_cover(bench, action, &windows, area);
        bench.run(&format!("on {} undo", windows.pid));
        for (index, frame) in start.iter().enumerate() {
            bench.expect(&format!("{action}, geri al"), &windows, index, *frame);
        }
    }
    for action in ["cascade", "cascade-app"] {
        bench.run(&format!("on {} {action}", windows.pid));
        let seen = wait(|| {
            let mut frames = frames(&windows);
            frames.sort_by(|a, b| a.x.total_cmp(&b.x));
            frames.windows(2).all(|pair| {
                let (dx, dy) = (pair[1].x - pair[0].x, pair[1].y - pair[0].y);
                dx > 8.0 && dy > 8.0 && dx <= 40.0 && dy <= 40.0
            })
        });
        bench.check(
            action,
            if seen {
                Ok(())
            } else {
                Err("basamak yok".into())
            },
        );
        bench.run(&format!("on {} undo", windows.pid));
    }
    bench.run(&format!("on {} mirror", windows.pid));
    for (index, frame) in start.iter().enumerate() {
        let mirrored = Rect {
            x: area.x + area.right() - frame.right(),
            ..*frame
        };
        bench.expect("mirror", &windows, index, mirrored);
    }
    Ok(())
}

/// Which test window is in front of the others.
fn front(windows: &Fixture) -> Option<usize> {
    let id = surfaces()
        .into_iter()
        .find(|surface| surface.pid == windows.pid)?
        .id;
    windows.ids.iter().position(|other| *other == id)
}

/// Moving between windows, and letting them trade places.
pub(crate) fn focus(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let parts = [
        part(area, [2, 1, 0, 0, 1, 1]),
        part(area, [2, 2, 1, 0, 1, 1]),
        part(area, [2, 2, 1, 1, 1, 1]),
        part(area, [2, 2, 1, 1, 1, 1]),
    ];
    // The last window opens in front.
    let windows = open(bench, &parts, true)?;
    for (action, expected) in [
        ("focus-up", 1),
        ("focus-left", 0),
        ("focus-right", 1),
        ("focus-down", 3),
        ("focus-stack", 2),
        ("focus-stack", 3),
    ] {
        bench.run(&format!("on {} {action}", windows.pid));
        let seen = wait(|| front(&windows) == Some(expected));
        bench.check(
            action,
            if seen {
                Ok(())
            } else {
                Err(format!("{expected} yerine {:?} önde", front(&windows)))
            },
        );
    }
    bench.run(&format!("on {} swap-up", windows.pid));
    bench.expect("swap-up", &windows, 3, parts[1]);
    bench.expect("swap-up, öbürü", &windows, 1, parts[3]);
    bench.run(&format!("on {} swap-left", windows.pid));
    bench.expect("swap-left", &windows, 3, parts[0]);
    bench.expect("swap-left, öbürü", &windows, 0, parts[1]);
    if bench.displays.len() > 1 {
        let other = bench.displays[0].visible;
        let away = inside(other, 200.0, 200.0, 600.0, 400.0);
        let mut windows = windows;
        windows.add(&window(away))?;
        bench.run(&format!("on {} focus-right", windows.pid));
        bench.run(&format!("on {} gather", windows.pid));
        let last = windows.ids.len() - 1;
        let gathered = wait(|| {
            windows
                .frame(last)
                .is_some_and(|frame| area.contains(frame.center()))
        });
        bench.check(
            "gather",
            if gathered {
                Ok(())
            } else {
                Err(show(windows.frame(last)))
            },
        );
        // The front window stayed where it was, but gave the command.
        bench.run(&format!("on {} undo", windows.pid));
        bench.expect("gather, geri al", &windows, last, away);
        bench.expect("gather, geri al, öndeki", &windows, 1, parts[3]);
    }
    Ok(())
}

/// Saving where windows are, and bringing them back.
pub(crate) fn layouts(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let start = scattered(area);
    let windows = open(bench, &start, true)?;
    bench.run(&format!("on {} save-layout", windows.pid));
    bench.run(&format!("on {} tile-columns", windows.pid));
    expect_cover(bench, "tile-columns", &windows, area);
    bench.run("layout Layout 1");
    // The windows of one application are alike, so any of them may take any
    // of its places.
    let seen = wait(|| {
        let now = frames(&windows);
        start
            .iter()
            .all(|frame| now.iter().any(|other| near(*frame, *other)))
    });
    let list: Vec<_> = frames(&windows)
        .into_iter()
        .map(|frame| show(Some(frame)))
        .collect();
    bench.check("layout", if seen { Ok(()) } else { Err(list.join(" | ")) });
    bench.run(&format!("on {} undo", windows.pid));
    expect_cover(bench, "layout, geri al", &windows, area);
    Ok(())
}

/// What happens when an application opens a window.
pub(crate) fn rules(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let start = inside(area, 300.0, 200.0, 700.0, 500.0);
    let display = bench.displays.len();
    bench
        .studio
        .configure(&format!("[rules]\nrule = {ID} last-third {display}"))?;
    let mut windows = open(bench, &[start], true)?;
    let expected = part(area, [3, 1, 2, 0, 1, 1]);
    bench.expect("ilk pencere", &windows, 0, expected);
    windows.add(&window(start))?;
    bench.expect("sonraki pencere", &windows, 1, expected);
    drop(windows);

    // macOS does not announce applications without a Dock icon.
    let mut windows = bench.agent(&[&window(start)])?;
    bench.expect("Dock simgesi yok, ilk pencere", &windows, 0, expected);
    windows.add(&window(start))?;
    bench.expect("Dock simgesi yok, sonraki pencere", &windows, 1, expected);
    drop(windows);

    bench.studio.configure(&format!("[ignored]\napp = {ID}"))?;
    let windows = open(bench, &[start], true)?;
    let refused = bench.studio.run(&format!("on {} left-half", windows.pid));
    bench.check(
        "yok sayılan uygulama",
        match refused {
            Err(_) => Ok(()),
            Ok(_) => Err("komut kabul edildi".into()),
        },
    );
    pause(100);
    bench.expect("yok sayılan pencere", &windows, 0, start);
    Ok(())
}

/// A display that tiles itself.
pub(crate) fn automatic(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let id = bench.displays[bench.displays.len() - 1].id;
    bench
        .studio
        .configure(&format!("[placement]\nauto-tile = {id}"))?;
    let start = scattered(area);
    let mut windows = open(bench, &start[..1], true)?;
    expect_cover(bench, "tek pencere", &windows, area);
    for frame in &start[1..] {
        windows.add(&window(*frame))?;
        let count = windows.ids.len();
        expect_cover(bench, &format!("{count} pencere"), &windows, area);
    }
    windows.close(1)?;
    expect_cover(bench, "biri kapandı", &windows, area);
    windows.close(0)?;
    expect_cover(bench, "biri daha kapandı", &windows, area);

    // Making a window wider takes the room from the other one.
    let widths =
        |windows: &Fixture| -> Vec<f64> { frames(windows).iter().map(|frame| frame.w).collect() };
    let before = widths(&windows);
    bench.run(&format!("on {} wider", windows.pid));
    let changed = wait(|| widths(&windows) != before && cover(&frames(&windows), area));
    bench.check(
        "genişlet",
        if changed {
            Ok(())
        } else {
            Err("pay değişmedi".into())
        },
    );

    // A window with a place of its own leaves the tiling until it returns.
    bench.run(&format!("on {} center-half", windows.pid));
    let alone = wait(|| frames(&windows).iter().any(|frame| near(*frame, area)));
    bench.check(
        "elle yerleştirilen pencere",
        if alone {
            Ok(())
        } else {
            Err("kalan pencere yayılmadı".into())
        },
    );
    bench.run(&format!("on {} restore", windows.pid));
    expect_cover(bench, "geri dönen pencere", &windows, area);

    // Another arrangement applies at once.
    bench.studio.configure(&format!(
        "[placement]\nauto-tile = {id}\nauto-layout = rows"
    ))?;
    let seen = wait(|| {
        let list = frames(&windows);
        cover(&list, area) && list.iter().all(|frame| (frame.w - area.w).abs() <= 1.5)
    });
    bench.check(
        "satır düzeni",
        if seen {
            Ok(())
        } else {
            Err("uygulanmadı".into())
        },
    );
    Ok(())
}

/// Two windows side by side on a display that is kept tiled. The second one is
/// in front.
pub(crate) fn tiled_pair(bench: &mut Bench) -> Result<Fixture> {
    let area = bench.area();
    let id = bench.displays[bench.displays.len() - 1].id;
    bench.studio.configure(&format!(
        "[placement]\nassist = off\nauto-tile = {id}\nauto-layout = columns"
    ))?;
    let start = scattered(area);
    let mut windows = open(bench, &start[..1], true)?;
    // Windows that open at the same time are tiled in any order.
    bench.expect("ilk pencere", &windows, 0, area);
    windows.add(&window(start[1]))?;
    Ok(windows)
}

/// Check both windows, now and once more after a moment in which nothing may
/// pull them away again.
pub(crate) fn expect_pair(bench: &mut Bench, what: &str, windows: &Fixture, frames: [Rect; 2]) {
    for (index, frame) in frames.into_iter().enumerate() {
        bench.expect(what, windows, index, frame);
    }
    pause(120);
    for (index, frame) in frames.into_iter().enumerate() {
        bench.expect(&format!("{what}, kalıcı"), windows, index, frame);
    }
}

/// Undoing on a display that is kept tiled, where a window that is moved
/// alone would only be pulled back.
pub(crate) fn retraced(bench: &mut Bench) -> Result<()> {
    let area = bench.area();
    let windows = tiled_pair(bench)?;
    let halves = [0, 1].map(|x| part(area, [2, 1, x, 0, 1, 1]));
    let [left, right] = halves;
    let rows = [0, 1].map(|y| part(area, [1, 2, 0, y, 1, 1]));
    let third = part(area, [3, 1, 2, 0, 1, 1]);
    expect_pair(bench, "iki pencere", &windows, halves);
    let mut after = |line: &str, frames: [Rect; 2]| {
        bench.run(&format!("on {} {line}", windows.pid));
        expect_pair(bench, line, &windows, frames);
    };
    for (line, changed) in [
        ("swap-left", [right, left]),
        ("last-third", [area, third]),
        // Leaving the tiling is a change even if the window does not move.
        ("right-half", [area, right]),
        ("tile-rows", rows),
        ("mirror", [right, left]),
    ] {
        after(line, changed);
        after("undo", halves);
        after("redo", changed);
        after("undo", halves);
    }
    // One step after the other.
    after("last-third", [area, third]);
    after("first-third", [area, part(area, [3, 1, 0, 0, 1, 1])]);
    after("undo", [area, third]);
    // The window beside it takes its place outside the tiling.
    after("swap-left", [third, area]);
    after("undo", [area, third]);
    // A new arrangement concerns all windows, and undoing it as well.
    after("tile-rows", rows);
    after("undo", [area, third]);
    after("restore", halves);
    after("undo", [area, third]);
    // A saved layout has a place for every window, too.
    bench.run(&format!("on {} save-layout", windows.pid));
    bench.run(&format!("on {} undo", windows.pid));
    expect_pair(bench, "undo", &windows, halves);
    bench.run("layout Layout 1");
    expect_pair(bench, "layout", &windows, [area, third]);
    let mut after = |line: &str, frames: [Rect; 2]| {
        bench.run(&format!("on {} {line}", windows.pid));
        expect_pair(bench, line, &windows, frames);
    };
    after("undo", halves);
    // What was undone before another command is over.
    after("swap-left", [right, left]);
    after("undo", halves);
    after("last-third", [area, third]);
    after("undo", halves);
    after("redo", [area, third]);
    let refused = bench.studio.run(&format!("on {} redo", windows.pid));
    bench.check(
        "yinelenecek adım kalmadı",
        match refused {
            Err(_) => Ok(()),
            Ok(_) => Err("komut kabul edildi".into()),
        },
    );
    Ok(())
}

/// Windows that come to a tiled display from another one, and leave it again.
pub(crate) fn arrivals(bench: &mut Bench) -> Result<()> {
    if bench.displays.len() < 2 {
        return Ok(());
    }
    let (area, other) = (bench.area(), bench.displays[0].visible);
    let mut windows = tiled_pair(bench)?;
    let halves = [0, 1].map(|x| part(area, [2, 1, x, 0, 1, 1]));
    expect_pair(bench, "iki pencere", &windows, halves);
    let away = inside(other, 200.0, 200.0, 600.0, 400.0);
    windows.add(&window(away))?;
    bench.expect("öteki ekranda", &windows, 2, away);
    let send = format!("display-{}", bench.displays.len());
    for (line, together) in [
        (send.as_str(), true),
        ("undo", false),
        ("redo", true),
        ("undo", false),
        // From here on, a window that stays where it is gives the command.
        ("focus-right", false),
        ("gather", true),
        ("undo", false),
    ] {
        bench.run(&format!("on {} {line}", windows.pid));
        if together {
            expect_cover(bench, line, &windows, area);
        } else {
            bench.expect(line, &windows, 2, away);
            expect_pair(bench, line, &windows, halves);
        }
    }
    let seen = front(&windows);
    bench.check(
        "komutu veren pencere",
        match seen {
            Some(0 | 1) => Ok(()),
            _ => Err(format!("{seen:?} önde")),
        },
    );
    Ok(())
}
