//! Rebuild the application icon with `cargo icon-studio`.
//!
//! All drawing is done in Rust. macOS supplies PNG encoding, downsampling and
//! ICNS packaging. None of these tools run in the application.
#![forbid(unsafe_code)]

use std::path::Path;
use std::process::Command;
use std::{env, fs, io};

type Color = [f32; 3];

fn rgb(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    [r, g, b].map(f32::from)
}

fn mix([a, b, c]: Color, [x, y, z]: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    [a + (x - a) * t, b + (y - b) * t, c + (z - c) * t]
}

/// Signed distance to a rounded rectangle around the origin, on a canvas of
/// 1024 points. An exponent above 2 makes the corners start more softly.
fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32, exponent: f32) -> f32 {
    let a = x.abs() - w * 0.5 + radius;
    let b = y.abs() - h * 0.5 + radius;
    if a <= 0.0 || b <= 0.0 {
        a.max(b) - radius
    } else {
        (a.powf(exponent) + b.powf(exponent)).powf(1.0 / exponent) - radius
    }
}

fn shadow(distance: f32, blur: f32) -> f32 {
    (-0.5 * (distance.max(0.0) / blur).powi(2)).exp()
}

/// One window in the picture.
struct Pane {
    center: (f32, f32),
    size: (f32, f32),
    /// Colors at the top left and at the bottom right.
    colors: (u32, u32),
    /// The window that has just been put in its place.
    active: bool,
}

const LEFT: f32 = 214.0;
const TOP: f32 = 214.0;
const SIDE: f32 = 596.0;
const GAP: f32 = 30.0;
const MAIN: f32 = 322.0;
const REST: f32 = SIDE - MAIN - GAP;
const HALF: f32 = (SIDE - GAP) / 2.0;
const RADIUS: f32 = 58.0;

const PANES: [Pane; 3] = [
    Pane {
        center: (LEFT + MAIN + GAP + REST / 2.0, TOP + HALF / 2.0),
        size: (REST, HALF),
        colors: (0xb49cff, 0x5a4fe0),
        active: false,
    },
    Pane {
        center: (
            LEFT + MAIN + GAP + REST / 2.0,
            TOP + HALF + GAP + HALF / 2.0,
        ),
        size: (REST, HALF),
        colors: (0x7a78f0, 0x3b37b8),
        active: false,
    },
    Pane {
        center: (LEFT + MAIN / 2.0, TOP + SIDE / 2.0),
        size: (MAIN, SIDE),
        colors: (0xb7fff0, 0x16b4b6),
        active: true,
    },
];

impl Pane {
    fn paint(&self, below: Color, x: f32, y: f32) -> Color {
        let (w, h) = self.size;
        let (x, y) = (x - self.center.0, y - self.center.1);
        let distance = |y| rounded(x, y, w, h, RADIUS, 2.25);
        let d = distance(y);
        if d > 0.0 {
            let strength = if self.active { 0.55 } else { 0.35 };
            return mix(
                below,
                rgb(0x020820),
                strength * shadow(distance(y - 13.0), 17.0),
            );
        }
        // The light comes from the top left.
        let t = 0.5 + 0.5 * (0.35 * x / (w * 0.5) + 0.65 * y / (h * 0.5));
        let surface = mix(rgb(self.colors.0), rgb(self.colors.1), t);
        let surface = mix(
            surface,
            rgb(0xffffff),
            (1.0 - t) * (d + 5.0).max(0.0) * 0.16,
        );
        if !self.active {
            return surface;
        }
        let (left, top) = (-w * 0.5, -h * 0.5);
        if [58.0, 104.0, 150.0]
            .iter()
            .any(|dot| (x - left - dot).hypot(y - top - 62.0) < 15.0)
        {
            return rgb(0x0b3a44);
        }
        surface
    }
}

fn pixel(x: f32, y: f32) -> [u8; 4] {
    let tile = |y: f32| rounded(x - 512.0, y - 512.0, 824.0, 824.0, 224.0, 2.4);
    let d = tile(y);
    if d > 0.0 {
        return [0, 0, 0, (62.0 * shadow(tile(y - 18.0), 20.0)) as u8];
    }
    let t = (0.32 * x + 0.68 * y - 100.0) / 824.0;
    let ink = mix(rgb(0x35466e), rgb(0x060e21), t * 1.18);
    let rim = (1.0 - t) * (d + 5.0).max(0.0) * 0.095;
    let base = mix(ink, rgb(0xd8ebff), rim);
    let painted = PANES
        .iter()
        .fold(base, |below, pane| pane.paint(below, x, y));
    let [r, g, b] = painted.map(|value| value.round() as u8);
    [b, g, r, 255]
}

/// Draw once at twice the size, as an uncompressed 32-bit Targa image.
fn render() -> Vec<u8> {
    const SIZE: u16 = 2048;
    let mut bytes = Vec::with_capacity(18 + 4 * usize::from(SIZE).pow(2));
    bytes.extend_from_slice(&[0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    bytes.extend_from_slice(&SIZE.to_le_bytes());
    bytes.extend_from_slice(&SIZE.to_le_bytes());
    bytes.extend_from_slice(&[32, 0x28]);
    let point = |pixel: u16| (f32::from(pixel) + 0.5) * 1024.0 / f32::from(SIZE);
    for y in 0..SIZE {
        for x in 0..SIZE {
            bytes.extend_from_slice(&pixel(point(x), point(y)));
        }
    }
    bytes
}

fn run(command: &mut Command) -> io::Result<()> {
    let result = command.output()?;
    if result.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{command:?} başarısız oldu: {}",
        String::from_utf8_lossy(&result.stderr)
    )))
}

fn package(folder: &Path) -> io::Result<()> {
    let image = folder.join("master.tga");
    let icons = folder.join("WindowStudio.iconset");
    fs::create_dir(&icons)?;
    fs::write(&image, render())?;
    for size in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let pixels = (size * scale).to_string();
            let name = format!("icon_{size}x{size}{suffix}.png");
            run(Command::new("/usr/bin/sips")
                .args(["-s", "format", "png", "-z", &pixels, &pixels])
                .arg(&image)
                .arg("--out")
                .arg(icons.join(name)))?;
        }
    }
    fs::create_dir_all("assets")?;
    run(Command::new("/usr/bin/iconutil")
        .args(["-c", "icns", "-o", "assets/WindowStudio.icns"])
        .arg(icons))
}

fn main() -> io::Result<()> {
    env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))?;
    let folder = env::temp_dir().join(format!("window-studio-icon-{}", std::process::id()));
    fs::create_dir(&folder)?;
    let result = package(&folder);
    let cleanup = fs::remove_dir_all(folder);
    result.and(cleanup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_margin_is_clear_and_the_shadow_translucent() {
        for (x, y) in [(0.0, 512.0), (1024.0, 512.0), (512.0, 0.0), (512.0, 1024.0)] {
            assert_eq!(pixel(x, y), [0, 0, 0, 0]);
        }
        let [_, _, _, alpha] = pixel(512.0, 935.0);
        assert!((1..255).contains(&alpha));
    }

    #[test]
    fn the_active_window_is_teal_and_the_others_violet() {
        let [b, g, r, alpha] = pixel(LEFT + 160.0, 600.0);
        assert!(g > r && g > 150 && b > r && alpha == 255);
        for y in [360.0, 670.0] {
            let [b, g, r, _] = pixel(700.0, y);
            assert!(b > r && b > g);
        }
    }

    #[test]
    fn the_panes_leave_equal_margins() {
        let edge = LEFT + SIDE;
        assert_eq!(1024.0 - edge, LEFT);
        for pane in &PANES {
            assert!(pane.center.0 + pane.size.0 / 2.0 <= edge + 0.01);
            assert!(pane.center.1 + pane.size.1 / 2.0 <= edge + 0.01);
        }
    }
}
