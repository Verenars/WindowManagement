//! Icons that show what an action does. Regions are drawn from their real
//! geometry, so new regions get an icon for free.

use std::cell::RefCell;
use std::collections::HashMap;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_app_kit::{NSBezierPath, NSColor, NSImage};
use objc2_foundation::{NSRect, NSSize};
use window_core::{Action, Arrangement, Direction, Kind, Rect, Region, Resize, arrange};

use crate::event::settings;
use crate::kit::{rect, symbol};

/// Size of a drawn icon in a menu.
const SIZE: (f64, f64) = (19.0, 14.0);

/// What a drawn icon consists of, in shares of the display.
#[derive(Clone, Debug, PartialEq)]
enum Drawing {
    /// Filled blocks inside one display.
    Blocks(Vec<[f64; 4]>),
    /// Two displays side by side, one of them filled.
    Displays { second: bool },
}

/// The icon of an action as a template image, which the system colors.
pub(crate) fn action_image(action: Action) -> Option<Retained<NSImage>> {
    thread_local! {
        static CACHE: RefCell<HashMap<Action, Retained<NSImage>>> = RefCell::default();
    }
    if let Kind::Zone(index) = action.kind() {
        // Zones change, so their icons are not kept.
        return settings()
            .zones
            .get(usize::from(index))
            .map(|zone| region_image(*zone, SIZE));
    }
    if let Some(image) = CACHE.with_borrow(|cache| cache.get(&action).cloned()) {
        return Some(image);
    }
    let image = match drawing(action.kind()) {
        Some(drawing) => draw(drawing, SIZE),
        None => symbol(symbol_name(action.kind())?, 13.0)?,
    };
    CACHE.with_borrow_mut(|cache| cache.insert(action, image.clone()));
    Some(image)
}

/// The icon of any region.
pub(crate) fn region_image(region: Region, size: (f64, f64)) -> Retained<NSImage> {
    draw(Drawing::Blocks(vec![blocks(region)]), size)
}

/// The icon of several regions together.
pub(crate) fn regions_image(regions: &[Region], size: (f64, f64)) -> Retained<NSImage> {
    draw(
        Drawing::Blocks(regions.iter().copied().map(blocks).collect()),
        size,
    )
}

/// The icon in the menu bar: one large window and two small ones.
pub(crate) fn menu_bar_image(paused: bool) -> Retained<NSImage> {
    let blocks = if paused {
        Vec::new()
    } else {
        vec![
            [0.0, 0.0, 0.56, 1.0],
            [0.56, 0.0, 0.44, 0.5],
            [0.56, 0.5, 0.44, 0.5],
        ]
    };
    draw(Drawing::Blocks(blocks), (20.0, 15.0))
}

fn blocks(region: Region) -> [f64; 4] {
    let (cols, rows) = region.grid();
    let (x, y, w, h) = region.cells();
    let share = |cell: u8, count: u8| f64::from(cell) / f64::from(count);
    [
        share(x, cols),
        share(y, rows),
        share(w, cols),
        share(h, rows),
    ]
}

fn drawing(kind: Kind) -> Option<Drawing> {
    let one = |x: f64, y: f64, w: f64, h: f64| Some(Drawing::Blocks(vec![[x, y, w, h]]));
    if let Some(region) = kind.region(true) {
        return Some(Drawing::Blocks(vec![blocks(region)]));
    }
    match kind {
        Kind::AlmostMaximize => one(0.1, 0.1, 0.8, 0.8),
        Kind::Stretch(Resize::Width) => one(0.0, 0.3, 1.0, 0.4),
        Kind::Stretch(_) => one(0.32, 0.0, 0.36, 1.0),
        Kind::Center { raised: false } => one(0.26, 0.24, 0.48, 0.52),
        Kind::Center { raised: true } => one(0.26, 0.08, 0.48, 0.52),
        Kind::Push(Direction::Left) => one(0.0, 0.24, 0.45, 0.52),
        Kind::Push(Direction::Right) => one(0.55, 0.24, 0.45, 0.52),
        Kind::Push(Direction::Up) => one(0.27, 0.0, 0.46, 0.5),
        Kind::Push(Direction::Down) => one(0.27, 0.5, 0.46, 0.5),
        Kind::CycleDisplay { forward } => Some(Drawing::Displays { second: forward }),
        Kind::Arrange { layout, app_only } => {
            let count = match (layout, app_only) {
                (Arrangement::Grid, false) => 4,
                (Arrangement::Grid, true) => 2,
                (Arrangement::Spiral, _) => 4,
                (Arrangement::Cascade, _) => return None,
                _ => 3,
            };
            let area = Rect::new(0.0, 0.0, 1000.0, 1000.0);
            let list = arrange(layout, count, area, 0.0, 0.56)
                .into_iter()
                .map(|tile| {
                    [
                        tile.x / 1000.0,
                        tile.y / 1000.0,
                        tile.w / 1000.0,
                        tile.h / 1000.0,
                    ]
                })
                .collect();
            Some(Drawing::Blocks(list))
        }
        _ => None,
    }
}

/// Symbols for actions that have no geometry of their own.
fn symbol_name(kind: Kind) -> Option<&'static str> {
    Some(match kind {
        Kind::Grow(Resize::Both) => "plus.magnifyingglass",
        Kind::Shrink(Resize::Both) => "minus.magnifyingglass",
        Kind::Grow(Resize::Width) => "arrow.left.and.right",
        Kind::Shrink(Resize::Width) => "arrow.right.and.line.vertical.and.arrow.left",
        Kind::Grow(Resize::Height) => "arrow.up.and.down",
        Kind::Shrink(Resize::Height) => "arrow.down.and.line.horizontal.and.arrow.up",
        Kind::Restore => "arrow.counterclockwise",
        Kind::FullScreen => "arrow.up.left.and.arrow.down.right",
        Kind::Display(index) => {
            const NUMBERS: [&str; 6] = [
                "1.square", "2.square", "3.square", "4.square", "5.square", "6.square",
            ];
            return NUMBERS.get(usize::from(index)).copied();
        }
        Kind::Arrange { .. } => "square.on.square",
        Kind::Mirror => "arrow.left.arrow.right.square",
        Kind::Gather => "square.stack.3d.down.right",
        Kind::Focus(Direction::Left) => "arrow.left",
        Kind::Focus(Direction::Right) => "arrow.right",
        Kind::Focus(Direction::Up) => "arrow.up",
        Kind::Focus(Direction::Down) => "arrow.down",
        Kind::Swap(Direction::Left | Direction::Right) => "arrow.left.arrow.right",
        Kind::Swap(_) => "arrow.up.arrow.down",
        Kind::FocusStack => "square.stack",
        Kind::Layout(_) => "rectangle.3.group",
        Kind::SaveLayout => "square.and.arrow.down",
        Kind::Grid => "squareshape.split.3x3",
        Kind::Undo => "arrow.uturn.backward",
        Kind::Redo => "arrow.uturn.forward",
        Kind::ToggleSnapping => "cursorarrow.and.square.on.square.dashed",
        Kind::ToggleAutoTile => "square.grid.2x2",
        Kind::ToggleIgnore => "nosign",
        _ => return None,
    })
}

fn draw(drawing: Drawing, size: (f64, f64)) -> Retained<NSImage> {
    let (width, height) = size;
    let paint = RcBlock::new(move |_: NSRect| {
        NSColor::blackColor().set();
        match &drawing {
            Drawing::Blocks(blocks) => display(rect(0.0, 0.0, width, height), blocks),
            Drawing::Displays { second } => {
                let half = (width - 1.5) / 2.0;
                let full = [[0.0, 0.0, 1.0, 1.0]];
                let height = (height * 0.72).round();
                for (index, x) in [0.0, half + 1.5].into_iter().enumerate() {
                    let filled = (index == 1) == *second;
                    display(rect(x, 2.0, half, height), if filled { &full } else { &[] });
                }
            }
        }
        Bool::YES
    });
    let image =
        NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(width, height), true, &paint);
    image.setTemplate(true);
    image
}

/// Outline a display and fill the blocks inside it.
fn display(frame: NSRect, blocks: &[[f64; 4]]) {
    const LINE: f64 = 1.25;
    const PADDING: f64 = LINE + 1.25;
    const GAP: f64 = 1.0;
    let (x, y, w, h) = (
        frame.origin.x,
        frame.origin.y,
        frame.size.width,
        frame.size.height,
    );
    let outline = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        rect(x + LINE / 2.0, y + LINE / 2.0, w - LINE, h - LINE),
        2.75,
        2.75,
    );
    outline.setLineWidth(LINE);
    outline.stroke();
    let (inner_w, inner_h) = (w - 2.0 * PADDING, h - 2.0 * PADDING);
    for [left, top, width, height] in blocks {
        // Neighbouring blocks share a thin gap; the outer edges stay put.
        let trim = |start: f64, length: f64, space: f64| {
            let from = start * space + if start > 0.001 { GAP / 2.0 } else { 0.0 };
            let end = start + length;
            let to = end * space - if end < 0.999 { GAP / 2.0 } else { 0.0 };
            (from, (to - from).max(1.0))
        };
        let (left, width) = trim(*left, *width, inner_w);
        let (top, height) = trim(*top, *height, inner_h);
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            rect(x + PADDING + left, y + PADDING + top, width, height),
            0.9,
            0.9,
        )
        .fill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_an_icon() {
        for action in Action::ALL {
            let kind = action.kind();
            if matches!(kind, Kind::Zone(_)) {
                continue;
            }
            let found = drawing(kind).is_some()
                || symbol_name(kind).is_some_and(|name| symbol(name, 13.0).is_some());
            assert!(found, "{}", action.id());
        }
    }
}
