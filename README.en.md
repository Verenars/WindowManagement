# Window Studio

**A window manager for macOS** · Apple Silicon · macOS 26+ · Rust 2024 · [MIT](LICENSE) · [Türkçe](README.md)

Place windows with shortcuts, by dragging them to the edge of the display, or from the menu bar. **⌃⌥←** moves the front window to the left half, **⌃⌥↩︎** makes it fill the display. The default shortcuts are the same as in Magnet.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/menu-en-dark.png">
    <img src="docs/menu-en.png" width="26%" align="middle" alt="The Window Studio menu: halves, corners, thirds, moving between displays, and their shortcuts">
  </picture>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/zones-dark.png">
    <img src="docs/zones.png" width="69%" align="middle" alt="The zone editor: a display divided into three zones, with ready-made zones and the shortcut of each zone below">
  </picture>
</p>

[User guide (Turkish)](docs/kullanim.md) · [Development (Turkish)](docs/gelistirme.md) · [Performance (Turkish)](docs/performans.md) · [Changelog](CHANGELOG.md)

The interface is available in Turkish and English and follows the system language.

## What it does

- **Shortcuts.** Halves, quarters, thirds, fourths and smaller parts. Press the same shortcut again to reach the next display or another size. **⌃⌥Z** undoes a placement.
- **Drag to snap.** Drag a window to an edge or corner, see where it will go, and let go. The other windows are offered for the space that is left. A snapped window gets its old size back when it is dragged away.
- **Your own zones.** Divide a wide display as you like and hold **⇧** while dragging to use the zones. **⌃⌥A** opens a grid to pick any area.
- **All windows at once.** Grid, columns, rows, main and stack, spiral or cascade. A display can also stay tiled automatically.
- **Layouts.** Save which window belongs on which display and bring everything back with one shortcut. Windows return to their place when a display is connected again.
- **Scripting.** Every action works from the command line and with `windowstudio://` links.

## Try it

You need Apple Silicon, macOS 26 or later, a current Xcode and [Rustup](https://rustup.rs/).

```sh
git clone https://github.com/Verenars/WindowManagement.git
cd WindowManagement
rustup update stable
cargo pack-studio
open "dist/adhoc/Window Studio.app"
```

To keep using it, move the application to your **Applications** folder and open it there. The package is built for your own Mac; the repository has no prebuilt application and no notarized download.

1. Allow Accessibility access with **Allow…** in the welcome window. macOS lets an application move windows only with this permission.
2. If the edge tiling of macOS is on, turn it off in the same window. With both of them on, two previews appear while dragging.
3. Choose a window and press **⌃⌥←**. Quit Magnet or Rectangle first, they use the same shortcuts.

## Command line

```sh
alias window-studio='"/Applications/Window Studio.app/Contents/MacOS/window-studio"'
window-studio actions
window-studio right-half
window-studio region 3x2:0,0,2,1
window-studio on com.apple.Safari left-half
open "windowstudio://maximize"
```

`window-studio --help` lists everything else.

## Privacy

Window Studio makes no network connections, does not record the screen and does not read your keystrokes. Settings are kept in one text file, and window titles are never stored. Only public macOS interfaces are used. [Reporting a security issue](SECURITY.md)

## Contributing and license

The application is written entirely in Rust; its five crates are in [crates](crates). Everything about positions and sizes lives in the [core](crates/core/lib.rs), which has no dependencies and is tested without macOS. [Contributing](CONTRIBUTING.md) · [MIT License](LICENSE) · [Third-party notices](THIRD_PARTY.md)
