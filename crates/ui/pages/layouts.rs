//! Saved arrangements of windows.

use objc2::MainThreadOnly;
use objc2_app_kit::{NSAccessibility, NSColor, NSTextField};
use window_core::{Action, Kind, MAX_LAYOUTS, clean_name};

use super::refresh;
use crate::event::{Event, change, emit, language, settings, t};
use crate::form::{Form, INNER, MARGIN};
use crate::kit::{REGULAR, about, align_right, button, label, rect, text, tool};
use crate::recorder::{Recorder, SIZE};

pub(super) fn build(form: &mut Form) {
    let settings = settings();
    form.note(t(
        "Bir düzen, açık pencerelerin hangi ekranda ve nerede durduğunu hatırlar. Pencere başlıkları kaydedilmez.",
        "A layout remembers on which display and where the open windows are. Window titles are not saved.",
    ));
    if !settings.layouts.is_empty() {
        form.group(|group| {
            for (index, layout) in settings.layouts.iter().enumerate() {
                group.custom(58.0, |page, top| {
                    let mtm = page.mtm();
                    let field = NSTextField::textFieldWithString(&text(&layout.name), mtm);
                    field.setBordered(false);
                    field.setDrawsBackground(false);
                    field.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(13.0)));
                    field.setFrame(rect(MARGIN + 12.0, top + 10.0, 210.0, 20.0));
                    field
                        .setAccessibilityLabel(Some(&text(t("Düzenin adı", "Name of the layout"))));
                    page.addSubview(&field);
                    let count = layout.slots.len();
                    let detail = match language() {
                        window_core::Language::Turkish => format!("{count} pencere"),
                        window_core::Language::English if count == 1 => "1 window".to_owned(),
                        window_core::Language::English => format!("{count} windows"),
                    };
                    let detail = label(
                        page,
                        rect(MARGIN + 14.0, top + 31.0, 200.0, 15.0),
                        &detail,
                        11.0,
                        REGULAR,
                    );
                    detail.setTextColor(Some(&NSColor::secondaryLabelColor()));

                    let middle = top + 29.0;
                    let mut right = MARGIN + INNER - 12.0;
                    let delete = tool(
                        page,
                        rect(right - 24.0, middle - 12.0, 24.0, 24.0),
                        "trash",
                        (t("Sil", "Delete"), &layout.name),
                        move || {
                            change(|settings| {
                                if index < settings.layouts.len() {
                                    settings.layouts.remove(index);
                                }
                            });
                            refresh();
                        },
                    );
                    right -= 30.0;
                    let renew = t(
                        "Şu anki pencerelerle güncelle",
                        "Update with the current windows",
                    );
                    let update = tool(
                        page,
                        rect(right - 24.0, middle - 12.0, 24.0, 24.0),
                        "arrow.triangle.2.circlepath",
                        (renew, &layout.name),
                        move || emit(Event::CaptureLayout(Some(index))),
                    );
                    right -= 32.0;
                    let apply = button(page, t("Uygula", "Apply"), move || {
                        emit(Event::ApplyLayout(index))
                    });
                    align_right(&apply, right, middle);
                    right -= apply.frame().size.width + 8.0;
                    // Only the first layouts have an action of their own.
                    let action = Action::ALL
                        .iter()
                        .copied()
                        .find(|action| is_layout(*action, index));
                    let recorder = action.map(|action| {
                        let recorder = Recorder::new(mtm, &layout.name, action);
                        recorder.setFrame(rect(
                            right - SIZE.0,
                            middle - SIZE.1 / 2.0,
                            SIZE.0,
                            SIZE.1,
                        ));
                        page.addSubview(&recorder);
                        recorder
                    });

                    // The controls of the row are named after the layout.
                    let named = move |name: &str| {
                        let label = |what| text(&about(what, name));
                        delete.setAccessibilityLabel(Some(&label(t("Sil", "Delete"))));
                        update.setAccessibilityLabel(Some(&label(renew)));
                        apply.setAccessibilityLabel(Some(&label(t("Uygula", "Apply"))));
                        if let Some(recorder) = &recorder {
                            recorder.setAccessibilityLabel(Some(&text(name)));
                        }
                    };
                    named(&layout.name);
                    page.on(&field, move |sender| {
                        let Some(field) = sender.downcast_ref::<NSTextField>() else {
                            return;
                        };
                        let name = clean_name(&field.stringValue().to_string());
                        if !name.is_empty() {
                            change(|settings| {
                                if let Some(layout) = settings.layouts.get_mut(index) {
                                    layout.name = name;
                                }
                            });
                        }
                        // An empty name does not count.
                        if let Some(layout) = crate::event::settings().layouts.get(index) {
                            field.setStringValue(&text(&layout.name));
                            named(&layout.name);
                        }
                    });
                });
            }
        });
    }
    if settings.layouts.len() < MAX_LAYOUTS {
        form.buttons(vec![(
            t("Şu anki pencereleri kaydet", "Save the current windows"),
            Box::new(|| emit(Event::CaptureLayout(None))),
        )]);
    }
    form.note(t(
        "Kısayol, URL ve komut satırıyla da uygulanır: windowstudio://layout/Ad  ·  window-studio layout Ad",
        "Also works with shortcuts, URLs and the command line: windowstudio://layout/Name  ·  window-studio layout Name",
    ));
}

fn is_layout(action: Action, index: usize) -> bool {
    matches!(action.kind(), Kind::Layout(number) if usize::from(number) == index)
}
