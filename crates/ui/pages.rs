//! The pages of the settings window.

mod about;
mod apps;
mod general;
mod layouts;
mod placement;
mod shortcuts;
mod snapping;
mod zones;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use crate::event::Page;
use crate::form::Form;
use crate::kit::Surface;
use crate::recorder;

/// Forget what belongs to one visit of a page, such as the search text.
pub(crate) fn start_over() {
    shortcuts::start_over();
    zones::start_over();
}

/// Build the open page again after a change to the list it shows.
fn refresh() {
    crate::with(|ui| ui.preferences.refresh());
}

/// Show the current shortcuts on the open page.
pub(crate) fn shortcuts_changed() {
    recorder::update_all();
    shortcuts::update_shown();
}

/// Build a page from the current settings.
pub(crate) fn build(mtm: MainThreadMarker, page: Page) -> Retained<Surface> {
    let mut form = Form::new(mtm);
    match page {
        Page::General => general::build(&mut form),
        Page::Shortcuts => shortcuts::build(&mut form),
        Page::Snapping => snapping::build(&mut form),
        Page::Placement => placement::build(&mut form),
        Page::Zones => zones::build(&mut form),
        Page::Layouts => layouts::build(&mut form),
        Page::Apps => apps::build(&mut form),
        Page::About => about::build(&mut form),
    }
    form.finish()
}
