//! The quality of new downloads, of one track in the queue and of all that wait.

use super::*;
use crate::extensions::AudioQuality;
use crate::jobs::Job;
use crate::quality::{self, CHOICES};
use cpui::Response;

type Goal = Option<AudioQuality>;

/// The choice for new downloads, beside the link box.
pub(super) fn default(s: &mut App, ui: &mut Ui<'_>) {
    let items: Vec<(usize, &str)> = CHOICES.iter().enumerate().map(|(at, goal)| (at, quality::label(*goal))).collect();
    let mut at = CHOICES.iter().position(|goal| *goal == s.settings.quality).unwrap_or(0);
    ui.row().gap(6).items_center().children(|ui| {
        if ui.window_size().0 >= ROOMY {
            muted(ui, "Quality");
        }
        let response = kit::keyed(ui, "quality", |ui| ui.select(&mut at, &items).small().aria_label("Quality of New Downloads").response());
        kit::tip(ui, &response, format!("New Downloads: {}", quality::help(s.settings.quality)));
        if response.changed() {
            s.set_quality(CHOICES[at]);
        }
    });
}

/// What a press in a menu of qualities asks for.
pub(super) enum Picked {
    Toggle,
    Close,
    Set(Goal),
}

/// A track's quality as a small button that opens a menu of the others.
pub(super) fn of_job(ui: &mut Ui<'_>, job: &Job, open: bool) -> Option<Picked> {
    let p = pal();
    let id = job.id;
    let text = quality::label(job.control.goal);
    let help = "Change This Song's Quality";
    let trigger = kit::keyed(ui, format!("quality-{id}"), |ui| {
        let area = ui.row().h(theme::CONTROL_SMALL).px(6).gap(3).rounded(theme::RADIUS_ROW).items_center().hover(|st| st.bg(p.press));
        kit::press(area, As::Button, theme::RADIUS_ROW, format_args!("{help} ({text})"), |ui| {
            ui.text(text).text_sm().text_color(p.text_muted);
            kit::icon(ui, icons::CHEVRON_DOWN, 12.0, p.text_dim);
        })
    });
    if !open {
        kit::tip(ui, &trigger, help);
    }
    menu(ui, &format!("quality-menu-{id}"), &trigger, trigger.clicked(), open, Some(job.control.goal))
}

/// A button that changes every track that waits.
pub(super) fn of_queue(s: &mut App, ui: &mut Ui<'_>) {
    let waiting = s.waiting_downloads().count();
    if waiting < 2 {
        return;
    }
    let open = s.quality_menu == Some(0);
    let help = format!("Change the Quality of All {waiting} Waiting Songs");
    let trigger = if ui.window_size().0 < 1000.0 {
        kit::icon_button(ui, "queue-quality", icons::DISC, &help)
    } else {
        let trigger = kit::button(ui, "queue-quality", "Change Quality", Some(icons::DISC), Variant::Outline);
        if !open {
            kit::tip(ui, &trigger, help);
        }
        trigger
    };
    let first = s.waiting_downloads().next().map(|job| job.control.goal);
    let current = first.filter(|goal| s.waiting_downloads().all(|job| job.control.goal == *goal));
    match menu(ui, "queue-quality-menu", &trigger, trigger.clicked(), open, current) {
        Some(Picked::Toggle) => s.quality_menu = if open { None } else { Some(0) },
        Some(Picked::Close) => s.quality_menu = None,
        Some(Picked::Set(goal)) => {
            s.quality_menu = None;
            s.set_queue_quality(goal);
        }
        None => {}
    }
}

/// The menu under `trigger` while `open`, with `current` checked.
fn menu(ui: &mut Ui<'_>, key: &str, trigger: &Response, clicked: bool, open: bool, current: Option<Goal>) -> Option<Picked> {
    if clicked {
        return Some(Picked::Toggle);
    }
    if !open {
        return None;
    }
    let mut picked = None;
    let outside = kit::popup_menu(ui, key, trigger, trigger, 260.0, |ui| {
        for (at, goal) in CHOICES.iter().enumerate() {
            if kit::menu_choice(ui, format!("{key}-{at}"), quality::label(*goal), quality::help(*goal), current == Some(*goal)) {
                picked = Some(Picked::Set(*goal));
            }
        }
    });
    if outside { Some(Picked::Close) } else { picked }
}
