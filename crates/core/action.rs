//! Everything the application can do to a window, in one catalog.
//!
//! The menu, the shortcut settings, the command line and the settings file all
//! read this table, so a new action only has to be described once.

use crate::geometry::Direction;
use crate::region::Region;
use crate::shortcut::{Modifiers, Shortcut};
use crate::text::{Language, Text};

/// Section an action belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    /// Halves of the display.
    Halves,
    /// Quarters in the corners.
    Corners,
    /// Thirds and two-thirds.
    Thirds,
    /// Fourths and three-fourths.
    Fourths,
    /// Sixths.
    Sixths,
    /// Eighths.
    Eighths,
    /// Ninths.
    Ninths,
    /// Maximize, center, resize and restore.
    Size,
    /// Move against an edge without resizing.
    Edges,
    /// Move between displays.
    Displays,
    /// Arrange several windows at once.
    Arrange,
    /// Move focus or swap windows by direction.
    Focus,
    /// User-defined zones.
    Zones,
    /// Saved window layouts.
    Layouts,
    /// Pickers, undo and switches.
    Tools,
}

impl Group {
    /// Every group in display order.
    pub const ALL: [Self; 15] = [
        Self::Halves,
        Self::Corners,
        Self::Thirds,
        Self::Fourths,
        Self::Sixths,
        Self::Eighths,
        Self::Ninths,
        Self::Size,
        Self::Edges,
        Self::Displays,
        Self::Arrange,
        Self::Focus,
        Self::Zones,
        Self::Layouts,
        Self::Tools,
    ];

    /// Section heading.
    pub const fn title(self) -> Text {
        match self {
            Self::Halves => Text::new("Yarımlar", "Halves"),
            Self::Corners => Text::new("Köşeler", "Corners"),
            Self::Thirds => Text::new("Üçte birler", "Thirds"),
            Self::Fourths => Text::new("Dörtte birler", "Fourths"),
            Self::Sixths => Text::new("Altıda birler", "Sixths"),
            Self::Eighths => Text::new("Sekizde birler", "Eighths"),
            Self::Ninths => Text::new("Dokuzda birler", "Ninths"),
            Self::Size => Text::new("Boyut ve konum", "Size and position"),
            Self::Edges => Text::new("Kenara taşı", "Move to edge"),
            Self::Displays => Text::new("Ekranlar", "Displays"),
            Self::Arrange => Text::new("Tüm pencereler", "All windows"),
            Self::Focus => Text::new("Odak ve yer değiştirme", "Focus and swap"),
            Self::Zones => Text::new("Bölgelerim", "My zones"),
            Self::Layouts => Text::new("Düzenlerim", "My layouts"),
            Self::Tools => Text::new("Araçlar", "Tools"),
        }
    }
}

/// How a window changes size around its center.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Resize {
    /// Both axes.
    Both,
    /// Width only.
    Width,
    /// Height only.
    Height,
}

/// How several windows are arranged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Arrangement {
    /// An even grid.
    Grid,
    /// Side by side columns.
    Columns,
    /// Stacked rows.
    Rows,
    /// One main window with the rest stacked beside it.
    Main,
    /// Each window takes half of what is left.
    Spiral,
    /// Overlapping windows with visible title bars.
    Cascade,
}

/// What an action does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Fill one side of the display.
    Side(Direction),
    /// Fill the corner between a horizontal and a vertical side.
    Corner(Direction, Direction),
    /// Fill a region. Portrait displays use the transposed grid if `turns`.
    Region {
        /// The region on a landscape display.
        region: Region,
        /// Swap columns and rows on portrait displays.
        turns: bool,
    },
    /// Fill the display.
    Maximize,
    /// Fill most of the display and stay centered.
    AlmostMaximize,
    /// Fill the display along one axis and keep the other.
    Stretch(Resize),
    /// Center without resizing, optionally a little above the middle.
    Center {
        /// Place the window in the upper part, where the eye rests.
        raised: bool,
    },
    /// Grow one step.
    Grow(Resize),
    /// Shrink one step.
    Shrink(Resize),
    /// Move against an edge without resizing.
    Push(Direction),
    /// Return to the frame from before the first action.
    Restore,
    /// Toggle native full screen.
    FullScreen,
    /// Move to the next or previous display.
    CycleDisplay {
        /// Follow the display order forwards.
        forward: bool,
    },
    /// Move to a display by its position, starting at zero.
    Display(u8),
    /// Arrange windows on the current display.
    Arrange {
        /// The arrangement.
        layout: Arrangement,
        /// Only windows of the active application.
        app_only: bool,
    },
    /// Mirror every window on the display left to right.
    Mirror,
    /// Bring the windows of every display to this one.
    Gather,
    /// Focus the nearest window in a direction.
    Focus(Direction),
    /// Exchange frames with the nearest window in a direction.
    Swap(Direction),
    /// Focus the next window that lies in the same place.
    FocusStack,
    /// Fill a user-defined zone, starting at zero.
    Zone(u8),
    /// Apply a saved layout, starting at zero.
    Layout(u8),
    /// Remember the current windows as a layout.
    SaveLayout,
    /// Open the grid picker.
    Grid,
    /// Undo the last placement of the window.
    Undo,
    /// Redo the last undone placement.
    Redo,
    /// Pause or resume snapping by dragging.
    ToggleSnapping,
    /// Keep the current display tiled automatically.
    ToggleAutoTile,
    /// Ignore or manage the active application.
    ToggleIgnore,
}

impl Kind {
    /// The region this action fills on its first press, if it is a fixed one.
    pub fn region(self, landscape: bool) -> Option<Region> {
        match self {
            Self::Side(side) => Some(side_region(side, 1, 2)),
            Self::Corner(h, v) => Some(corner_region(h, v, 1, 2)),
            Self::Region { region, turns } => Some(if turns && !landscape {
                region.transposed()
            } else {
                region
            }),
            Self::Maximize => Some(Region::FULL),
            _ => None,
        }
    }

    /// Whether the action moves only the focused window to a computed frame.
    pub const fn is_placement(self) -> bool {
        matches!(
            self,
            Self::Side(_)
                | Self::Corner(..)
                | Self::Region { .. }
                | Self::Maximize
                | Self::AlmostMaximize
                | Self::Stretch(_)
                | Self::Center { .. }
                | Self::Grow(_)
                | Self::Shrink(_)
                | Self::Push(_)
                | Self::Restore
                | Self::CycleDisplay { .. }
                | Self::Display(_)
                | Self::Zone(_)
        )
    }
}

/// `part/whole` of the display against one side.
pub(crate) fn side_region(side: Direction, part: u8, whole: u8) -> Region {
    let far = whole.saturating_sub(part);
    match side {
        Direction::Left => Region::fixed(whole, 1, 0, 0, part, 1),
        Direction::Right => Region::fixed(whole, 1, far, 0, part, 1),
        Direction::Up => Region::fixed(1, whole, 0, 0, 1, part),
        Direction::Down => Region::fixed(1, whole, 0, far, 1, part),
    }
}

/// `part/whole` of the width and half of the height, in a corner.
pub(crate) fn corner_region(h: Direction, v: Direction, part: u8, whole: u8) -> Region {
    let x = if h == Direction::Right {
        whole.saturating_sub(part)
    } else {
        0
    };
    Region::fixed(whole, 2, x, u8::from(v == Direction::Down), part, 1)
}

/// The static description of one action.
#[derive(Clone, Copy, Debug)]
pub struct Info {
    /// Stable identifier for settings, URLs and the command line.
    pub id: &'static str,
    /// Name shown to the user.
    pub title: Text,
    /// Section in menus and settings.
    pub group: Group,
    /// What the action does.
    pub kind: Kind,
    /// Shortcut assigned on first launch.
    pub shortcut: Option<Shortcut>,
}

macro_rules! actions {
    ($($(#[$meta:meta])* $name:ident $id:literal $tr:literal $en:literal $group:ident $kind:expr, $shortcut:expr;)*) => {
        /// A window management command.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Action {
            $(
                #[doc = $en]
                $name,
            )*
        }

        impl Action {
            /// Every action in display order.
            pub const ALL: &'static [Self] = &[$(Self::$name),*];

            /// The description of this action.
            pub const fn info(self) -> Info {
                match self {
                    $(Self::$name => Info {
                        id: $id,
                        title: Text::new($tr, $en),
                        group: Group::$group,
                        kind: $kind,
                        shortcut: $shortcut,
                    },)*
                }
            }
        }
    };
}

/// ⌃⌥ and a key.
const fn ca(code: u16) -> Option<Shortcut> {
    Some(Shortcut::code(
        Modifiers::CONTROL.with(Modifiers::OPTION),
        code,
    ))
}

/// ⌃⌥⇧ and a key.
const fn cas(code: u16) -> Option<Shortcut> {
    Some(Shortcut::code(
        Modifiers::CONTROL
            .with(Modifiers::OPTION)
            .with(Modifiers::SHIFT),
        code,
    ))
}

/// ⌃⌥⌘ and a key.
const fn cac(code: u16) -> Option<Shortcut> {
    Some(Shortcut::code(
        Modifiers::CONTROL
            .with(Modifiers::OPTION)
            .with(Modifiers::COMMAND),
        code,
    ))
}

/// A cell block that turns with the display.
const fn turning(cols: u8, rows: u8, x: u8, y: u8, w: u8, h: u8) -> Kind {
    Kind::Region {
        region: Region::fixed(cols, rows, x, y, w, h),
        turns: true,
    }
}

/// A cell block that is the same on every display.
const fn cells(cols: u8, rows: u8, x: u8, y: u8, w: u8, h: u8) -> Kind {
    Kind::Region {
        region: Region::fixed(cols, rows, x, y, w, h),
        turns: false,
    }
}

const fn all(layout: Arrangement) -> Kind {
    Kind::Arrange {
        layout,
        app_only: false,
    }
}

const fn app(layout: Arrangement) -> Kind {
    Kind::Arrange {
        layout,
        app_only: true,
    }
}

use Direction::{Down, Left, Right, Up};

actions! {
    LeftHalf "left-half" "Sol yarı" "Left half" Halves Kind::Side(Left), ca(123);
    RightHalf "right-half" "Sağ yarı" "Right half" Halves Kind::Side(Right), ca(124);
    TopHalf "top-half" "Üst yarı" "Top half" Halves Kind::Side(Up), ca(126);
    BottomHalf "bottom-half" "Alt yarı" "Bottom half" Halves Kind::Side(Down), ca(125);
    CenterHalf "center-half" "Orta yarı" "Center half" Halves turning(4, 1, 1, 0, 2, 1), None;

    TopLeft "top-left" "Sol üst" "Top left" Corners Kind::Corner(Left, Up), ca(32);
    TopRight "top-right" "Sağ üst" "Top right" Corners Kind::Corner(Right, Up), ca(34);
    BottomLeft "bottom-left" "Sol alt" "Bottom left" Corners Kind::Corner(Left, Down), ca(38);
    BottomRight "bottom-right" "Sağ alt" "Bottom right" Corners Kind::Corner(Right, Down), ca(40);

    FirstThird "first-third" "İlk üçte bir" "First third" Thirds turning(3, 1, 0, 0, 1, 1), ca(2);
    FirstTwoThirds "first-two-thirds" "İlk üçte iki" "First two thirds" Thirds turning(3, 1, 0, 0, 2, 1), ca(14);
    CenterThird "center-third" "Orta üçte bir" "Center third" Thirds turning(3, 1, 1, 0, 1, 1), ca(3);
    CenterTwoThirds "center-two-thirds" "Orta üçte iki" "Center two thirds" Thirds turning(6, 1, 1, 0, 4, 1), ca(15);
    LastTwoThirds "last-two-thirds" "Son üçte iki" "Last two thirds" Thirds turning(3, 1, 1, 0, 2, 1), ca(17);
    LastThird "last-third" "Son üçte bir" "Last third" Thirds turning(3, 1, 2, 0, 1, 1), ca(5);
    TopThird "top-third" "Üst üçte bir" "Top third" Thirds cells(1, 3, 0, 0, 1, 1), None;
    MiddleThird "middle-third" "Yatay orta üçte bir" "Middle third" Thirds cells(1, 3, 0, 1, 1, 1), None;
    BottomThird "bottom-third" "Alt üçte bir" "Bottom third" Thirds cells(1, 3, 0, 2, 1, 1), None;
    TopTwoThirds "top-two-thirds" "Üst üçte iki" "Top two thirds" Thirds cells(1, 3, 0, 0, 1, 2), None;
    BottomTwoThirds "bottom-two-thirds" "Alt üçte iki" "Bottom two thirds" Thirds cells(1, 3, 0, 1, 1, 2), None;

    FirstFourth "first-fourth" "1. dörtte bir" "First fourth" Fourths turning(4, 1, 0, 0, 1, 1), None;
    SecondFourth "second-fourth" "2. dörtte bir" "Second fourth" Fourths turning(4, 1, 1, 0, 1, 1), None;
    ThirdFourth "third-fourth" "3. dörtte bir" "Third fourth" Fourths turning(4, 1, 2, 0, 1, 1), None;
    LastFourth "last-fourth" "4. dörtte bir" "Last fourth" Fourths turning(4, 1, 3, 0, 1, 1), None;
    FirstThreeFourths "first-three-fourths" "İlk dörtte üç" "First three fourths" Fourths turning(4, 1, 0, 0, 3, 1), None;
    CenterThreeFourths "center-three-fourths" "Orta dörtte üç" "Center three fourths" Fourths turning(8, 1, 1, 0, 6, 1), None;
    LastThreeFourths "last-three-fourths" "Son dörtte üç" "Last three fourths" Fourths turning(4, 1, 1, 0, 3, 1), None;

    TopLeftSixth "top-left-sixth" "Sol üst altıda bir" "Top left sixth" Sixths turning(3, 2, 0, 0, 1, 1), None;
    TopCenterSixth "top-center-sixth" "Üst orta altıda bir" "Top center sixth" Sixths turning(3, 2, 1, 0, 1, 1), None;
    TopRightSixth "top-right-sixth" "Sağ üst altıda bir" "Top right sixth" Sixths turning(3, 2, 2, 0, 1, 1), None;
    BottomLeftSixth "bottom-left-sixth" "Sol alt altıda bir" "Bottom left sixth" Sixths turning(3, 2, 0, 1, 1, 1), None;
    BottomCenterSixth "bottom-center-sixth" "Alt orta altıda bir" "Bottom center sixth" Sixths turning(3, 2, 1, 1, 1, 1), None;
    BottomRightSixth "bottom-right-sixth" "Sağ alt altıda bir" "Bottom right sixth" Sixths turning(3, 2, 2, 1, 1, 1), None;

    TopFirstEighth "top-first-eighth" "Üst sıra 1. sekizde bir" "Top row first eighth" Eighths turning(4, 2, 0, 0, 1, 1), None;
    TopSecondEighth "top-second-eighth" "Üst sıra 2. sekizde bir" "Top row second eighth" Eighths turning(4, 2, 1, 0, 1, 1), None;
    TopThirdEighth "top-third-eighth" "Üst sıra 3. sekizde bir" "Top row third eighth" Eighths turning(4, 2, 2, 0, 1, 1), None;
    TopLastEighth "top-last-eighth" "Üst sıra 4. sekizde bir" "Top row last eighth" Eighths turning(4, 2, 3, 0, 1, 1), None;
    BottomFirstEighth "bottom-first-eighth" "Alt sıra 1. sekizde bir" "Bottom row first eighth" Eighths turning(4, 2, 0, 1, 1, 1), None;
    BottomSecondEighth "bottom-second-eighth" "Alt sıra 2. sekizde bir" "Bottom row second eighth" Eighths turning(4, 2, 1, 1, 1, 1), None;
    BottomThirdEighth "bottom-third-eighth" "Alt sıra 3. sekizde bir" "Bottom row third eighth" Eighths turning(4, 2, 2, 1, 1, 1), None;
    BottomLastEighth "bottom-last-eighth" "Alt sıra 4. sekizde bir" "Bottom row last eighth" Eighths turning(4, 2, 3, 1, 1, 1), None;

    TopLeftNinth "top-left-ninth" "Sol üst dokuzda bir" "Top left ninth" Ninths cells(3, 3, 0, 0, 1, 1), None;
    TopCenterNinth "top-center-ninth" "Üst orta dokuzda bir" "Top center ninth" Ninths cells(3, 3, 1, 0, 1, 1), None;
    TopRightNinth "top-right-ninth" "Sağ üst dokuzda bir" "Top right ninth" Ninths cells(3, 3, 2, 0, 1, 1), None;
    MiddleLeftNinth "middle-left-ninth" "Sol orta dokuzda bir" "Middle left ninth" Ninths cells(3, 3, 0, 1, 1, 1), None;
    MiddleCenterNinth "middle-center-ninth" "Tam orta dokuzda bir" "Middle center ninth" Ninths cells(3, 3, 1, 1, 1, 1), None;
    MiddleRightNinth "middle-right-ninth" "Sağ orta dokuzda bir" "Middle right ninth" Ninths cells(3, 3, 2, 1, 1, 1), None;
    BottomLeftNinth "bottom-left-ninth" "Sol alt dokuzda bir" "Bottom left ninth" Ninths cells(3, 3, 0, 2, 1, 1), None;
    BottomCenterNinth "bottom-center-ninth" "Alt orta dokuzda bir" "Bottom center ninth" Ninths cells(3, 3, 1, 2, 1, 1), None;
    BottomRightNinth "bottom-right-ninth" "Sağ alt dokuzda bir" "Bottom right ninth" Ninths cells(3, 3, 2, 2, 1, 1), None;

    Maximize "maximize" "Ekranı kapla" "Maximize" Size Kind::Maximize, ca(36);
    AlmostMaximize "almost-maximize" "Neredeyse kapla" "Almost maximize" Size Kind::AlmostMaximize, None;
    MaximizeHeight "maximize-height" "Yüksekliği kapla" "Maximize height" Size Kind::Stretch(Resize::Height), cas(126);
    MaximizeWidth "maximize-width" "Genişliği kapla" "Maximize width" Size Kind::Stretch(Resize::Width), None;
    Center "center" "Ortala" "Center" Size Kind::Center { raised: false }, ca(8);
    CenterRaised "center-raised" "Yukarıda ortala" "Center in upper part" Size Kind::Center { raised: true }, None;
    Larger "larger" "Büyüt" "Make larger" Size Kind::Grow(Resize::Both), ca(24);
    Smaller "smaller" "Küçült" "Make smaller" Size Kind::Shrink(Resize::Both), ca(27);
    Wider "wider" "Genişlet" "Make wider" Size Kind::Grow(Resize::Width), None;
    Narrower "narrower" "Daralt" "Make narrower" Size Kind::Shrink(Resize::Width), None;
    Taller "taller" "Uzat" "Make taller" Size Kind::Grow(Resize::Height), None;
    Shorter "shorter" "Kısalt" "Make shorter" Size Kind::Shrink(Resize::Height), None;
    Restore "restore" "Eski hâline getir" "Restore" Size Kind::Restore, ca(51);
    FullScreen "full-screen" "Tam ekran" "Full screen" Size Kind::FullScreen, None;

    PushLeft "push-left" "Sol kenara" "To left edge" Edges Kind::Push(Left), None;
    PushRight "push-right" "Sağ kenara" "To right edge" Edges Kind::Push(Right), None;
    PushUp "push-up" "Üst kenara" "To top edge" Edges Kind::Push(Up), None;
    PushDown "push-down" "Alt kenara" "To bottom edge" Edges Kind::Push(Down), None;

    NextDisplay "next-display" "Sonraki ekran" "Next display" Displays Kind::CycleDisplay { forward: true }, cac(124);
    PreviousDisplay "previous-display" "Önceki ekran" "Previous display" Displays Kind::CycleDisplay { forward: false }, cac(123);
    Display1 "display-1" "1. ekran" "Display 1" Displays Kind::Display(0), None;
    Display2 "display-2" "2. ekran" "Display 2" Displays Kind::Display(1), None;
    Display3 "display-3" "3. ekran" "Display 3" Displays Kind::Display(2), None;
    Display4 "display-4" "4. ekran" "Display 4" Displays Kind::Display(3), None;
    Display5 "display-5" "5. ekran" "Display 5" Displays Kind::Display(4), None;
    Display6 "display-6" "6. ekran" "Display 6" Displays Kind::Display(5), None;

    TileGrid "tile-grid" "Izgara olarak döşe" "Tile as grid" Arrange all(Arrangement::Grid), None;
    TileColumns "tile-columns" "Sütun olarak döşe" "Tile as columns" Arrange all(Arrangement::Columns), None;
    TileRows "tile-rows" "Satır olarak döşe" "Tile as rows" Arrange all(Arrangement::Rows), None;
    TileMain "tile-main" "Ana pencere ve yığın" "Main and stack" Arrange all(Arrangement::Main), None;
    TileSpiral "tile-spiral" "Sarmal döşe" "Tile as spiral" Arrange all(Arrangement::Spiral), None;
    Cascade "cascade" "Basamakla" "Cascade" Arrange all(Arrangement::Cascade), None;
    TileApp "tile-app" "Bu uygulamayı döşe" "Tile this app" Arrange app(Arrangement::Grid), None;
    CascadeApp "cascade-app" "Bu uygulamayı basamakla" "Cascade this app" Arrange app(Arrangement::Cascade), None;
    Mirror "mirror" "Sağ ve solu değiştir" "Mirror left and right" Arrange Kind::Mirror, None;
    Gather "gather" "Tümünü bu ekrana topla" "Gather on this display" Arrange Kind::Gather, None;

    FocusLeft "focus-left" "Soldaki pencereye geç" "Focus left" Focus Kind::Focus(Left), None;
    FocusRight "focus-right" "Sağdaki pencereye geç" "Focus right" Focus Kind::Focus(Right), None;
    FocusUp "focus-up" "Üstteki pencereye geç" "Focus up" Focus Kind::Focus(Up), None;
    FocusDown "focus-down" "Alttaki pencereye geç" "Focus down" Focus Kind::Focus(Down), None;
    FocusStack "focus-stack" "Üst üste duranlar arasında geç" "Cycle stacked windows" Focus Kind::FocusStack, None;
    SwapLeft "swap-left" "Soldakiyle yer değiştir" "Swap left" Focus Kind::Swap(Left), None;
    SwapRight "swap-right" "Sağdakiyle yer değiştir" "Swap right" Focus Kind::Swap(Right), None;
    SwapUp "swap-up" "Üsttekiyle yer değiştir" "Swap up" Focus Kind::Swap(Up), None;
    SwapDown "swap-down" "Alttakiyle yer değiştir" "Swap down" Focus Kind::Swap(Down), None;

    Zone1 "zone-1" "1. bölge" "Zone 1" Zones Kind::Zone(0), ca(18);
    Zone2 "zone-2" "2. bölge" "Zone 2" Zones Kind::Zone(1), ca(19);
    Zone3 "zone-3" "3. bölge" "Zone 3" Zones Kind::Zone(2), ca(20);
    Zone4 "zone-4" "4. bölge" "Zone 4" Zones Kind::Zone(3), ca(21);
    Zone5 "zone-5" "5. bölge" "Zone 5" Zones Kind::Zone(4), ca(23);
    Zone6 "zone-6" "6. bölge" "Zone 6" Zones Kind::Zone(5), ca(22);
    Zone7 "zone-7" "7. bölge" "Zone 7" Zones Kind::Zone(6), ca(26);
    Zone8 "zone-8" "8. bölge" "Zone 8" Zones Kind::Zone(7), ca(28);
    Zone9 "zone-9" "9. bölge" "Zone 9" Zones Kind::Zone(8), ca(25);

    Layout1 "layout-1" "1. düzen" "Layout 1" Layouts Kind::Layout(0), None;
    Layout2 "layout-2" "2. düzen" "Layout 2" Layouts Kind::Layout(1), None;
    Layout3 "layout-3" "3. düzen" "Layout 3" Layouts Kind::Layout(2), None;
    Layout4 "layout-4" "4. düzen" "Layout 4" Layouts Kind::Layout(3), None;
    Layout5 "layout-5" "5. düzen" "Layout 5" Layouts Kind::Layout(4), None;
    SaveLayout "save-layout" "Şu anki düzeni kaydet" "Save current layout" Layouts Kind::SaveLayout, None;

    Grid "grid" "Izgaradan seç" "Pick on grid" Tools Kind::Grid, ca(0);
    Undo "undo" "Yerleşimi geri al" "Undo placement" Tools Kind::Undo, ca(6);
    Redo "redo" "Yerleşimi yinele" "Redo placement" Tools Kind::Redo, cas(6);
    ToggleSnapping "toggle-snapping" "Sürükleyerek yakalamayı aç/kapat" "Toggle drag to snap" Tools Kind::ToggleSnapping, None;
    ToggleAutoTile "toggle-auto-tile" "Otomatik döşemeyi aç/kapat" "Toggle automatic tiling" Tools Kind::ToggleAutoTile, None;
    ToggleIgnore "toggle-ignore" "Bu uygulamayı yok say" "Ignore this app" Tools Kind::ToggleIgnore, None;
}

impl Action {
    /// Stable identifier for settings, URLs and the command line.
    pub const fn id(self) -> &'static str {
        self.info().id
    }

    /// What the action does.
    pub const fn kind(self) -> Kind {
        self.info().kind
    }

    /// Whether the action goes on while its keys are held down.
    pub const fn repeats(self) -> bool {
        matches!(self.kind(), Kind::Grow(_) | Kind::Shrink(_))
    }

    /// Section in menus and settings.
    pub const fn group(self) -> Group {
        self.info().group
    }

    /// Name shown to the user.
    pub const fn title(self, language: Language) -> &'static str {
        self.info().title.get(language)
    }

    /// Find an action by its identifier.
    pub fn from_id(id: &str) -> Option<Self> {
        let id = id.trim();
        Self::ALL
            .iter()
            .copied()
            .find(|action| action.id().eq_ignore_ascii_case(id))
    }

    /// The action whose first press fills a region.
    pub fn filling(region: Region, landscape: bool) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|action| action.kind().region(landscape) == Some(region))
    }

    /// The action that sends a window to a display by position.
    pub fn for_display(index: usize) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|action| matches!(action.kind(), Kind::Display(display) if usize::from(display) == index))
    }

    /// The actions of one section, in display order.
    pub fn in_group(group: Group) -> impl Iterator<Item = Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(move |action| action.group() == group)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn identifiers_titles_and_shortcuts_are_unique() {
        let (mut ids, mut tr, mut en, mut keys) = (
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
        );
        for action in Action::ALL {
            let info = action.info();
            assert!(ids.insert(info.id), "{}", info.id);
            assert!(tr.insert(info.title.tr), "{}", info.title.tr);
            assert!(en.insert(info.title.en), "{}", info.title.en);
            if let Some(shortcut) = info.shortcut {
                assert!(keys.insert(shortcut), "{shortcut}");
                assert!(shortcut.is_usable());
            }
            assert_eq!(Action::from_id(info.id), Some(*action));
        }
        assert_eq!(Action::from_id("LEFT-HALF"), Some(Action::LeftHalf));
        assert_eq!(Action::from_id("nope"), None);
    }

    #[test]
    fn regions_lead_back_to_their_action() {
        let right = Region::fixed(2, 1, 1, 0, 1, 1);
        assert_eq!(Action::filling(right, true), Some(Action::RightHalf));
        assert_eq!(Action::filling(Region::FULL, true), Some(Action::Maximize));
        let first = Region::fixed(1, 3, 0, 0, 1, 1);
        assert_eq!(Action::filling(first, false), Some(Action::FirstThird));
        assert_eq!(Action::filling(first, true), Some(Action::TopThird));
        assert_eq!(Action::filling(Region::fixed(7, 1, 0, 0, 1, 1), true), None);
        assert_eq!(Action::for_display(1), Some(Action::Display2));
        assert_eq!(Action::for_display(40), None);
    }

    #[test]
    fn groups_cover_the_catalog_in_order() {
        let listed: Vec<_> = Group::ALL.into_iter().flat_map(Action::in_group).collect();
        assert_eq!(listed, Action::ALL);
    }

    #[test]
    fn only_maximize_covers_the_whole_display() {
        // A typo in the catalog would silently fall back to the full region.
        for action in Action::ALL {
            for landscape in [true, false] {
                let full = action.kind().region(landscape) == Some(Region::FULL);
                assert_eq!(full, *action == Action::Maximize, "{action:?}");
            }
        }
    }

    #[test]
    fn magnet_shortcuts_are_the_defaults() {
        for (action, keys) in [
            (Action::LeftHalf, "ctrl+alt+left"),
            (Action::RightHalf, "ctrl+alt+right"),
            (Action::TopHalf, "ctrl+alt+up"),
            (Action::BottomHalf, "ctrl+alt+down"),
            (Action::TopLeft, "ctrl+alt+u"),
            (Action::TopRight, "ctrl+alt+i"),
            (Action::BottomLeft, "ctrl+alt+j"),
            (Action::BottomRight, "ctrl+alt+k"),
            (Action::FirstThird, "ctrl+alt+d"),
            (Action::FirstTwoThirds, "ctrl+alt+e"),
            (Action::CenterThird, "ctrl+alt+f"),
            (Action::CenterTwoThirds, "ctrl+alt+r"),
            (Action::LastTwoThirds, "ctrl+alt+t"),
            (Action::LastThird, "ctrl+alt+g"),
            (Action::NextDisplay, "ctrl+alt+cmd+right"),
            (Action::PreviousDisplay, "ctrl+alt+cmd+left"),
            (Action::Maximize, "ctrl+alt+return"),
            (Action::Center, "ctrl+alt+c"),
            (Action::Restore, "ctrl+alt+delete"),
        ] {
            assert_eq!(action.info().shortcut, keys.parse().ok(), "{action:?}");
        }
    }

    #[test]
    fn regions_turn_with_the_display() {
        let first = Action::FirstThird.kind();
        assert_eq!(first.region(true), Region::new(3, 1, 0, 0, 1, 1));
        assert_eq!(first.region(false), Region::new(1, 3, 0, 0, 1, 1));
        let top = Action::TopThird.kind();
        assert_eq!(top.region(true), top.region(false));
        assert_eq!(Action::Center.kind().region(true), None);
    }
}
