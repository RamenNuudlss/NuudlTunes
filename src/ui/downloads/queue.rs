//! The queue: its status line, actions and menu, status filters, the bulk service choice and one row per job.

use super::*;
use crate::jobs::{Alternative, Choice, Job};

/// What a press in a job row asks for, applied once the rows are built.
enum Act {
    Retry(u64),
    DespitePlex(u64),
    Choose(u64, usize),
    Cancel(u64),
    Alternative(u64, Alternative),
    Dismiss(u64),
    MoveTop(u64),
    ToggleLog(u64),
    Remove(u64),
    Play(String),
    Reveal(String),
    Earlier,
    Later,
    QualityMenu(Option<u64>),
    Quality(u64, Option<crate::extensions::AudioQuality>),
    /// Loads the picture Browse had for a track, by its link.
    Artwork(String),
    Cover(String),
    SaveCurrent(u64),
    Restart(u64),
    ReviewOptions(String),
    Extensions,
    CopyLog(u64),
    ChooseAll(&'static Service),
}

/// Which servers are down, how many songs wait and when they go on.
fn servers(s: &mut App, ui: &mut Ui<'_>) {
    if !s.settings.keep_trying || s.queue_paused {
        return;
    }
    let (songs, next) = s.waiting_for_servers();
    if songs == 0 {
        return;
    }
    let down: Vec<(String, String)> = s.outages.down().map(|outage| (outage.service.map_or(outage.extension.clone(), |service| service.name.to_owned()), outage.extension.clone())).collect();
    let count = if songs == 1 { "1 song waits".to_owned() } else { format!("{songs} songs wait") };
    let when = next.map_or(String::new(), |next| format!(" The next try is in {}.", crate::fallback::span(next.saturating_sub(crate::jobs::now()).max(1))));
    let breaks = s.breaks();
    let (tone, title) = match down.as_slice() {
        [] => (Tone::Neutral, match breaks.as_slice() {
            [] => "Trying Again Later".to_owned(),
            [name] => format!("{name} Asked for a Break"),
            many => format!("{} Extensions Asked for a Break", many.len()),
        }),
        [(name, _)] => (Tone::Warning, format!("{name} Isn't Answering")),
        many => (Tone::Warning, format!("{} Servers Aren't Answering", many.len())),
    };
    let through = match down.as_slice() {
        [] => String::new(),
        [(name, extension)] if name == extension => String::new(),
        [(_, extension)] => format!("This is the server that {extension} uses. "),
        many => format!("{}. ", many.iter().map(|(name, extension)| if name == extension { name.clone() } else { format!("{name} with {extension}") }).collect::<Vec<_>>().join(", ")),
    };
    let mut now = false;
    kit::banner(ui, "servers-down", tone, &title, &format!("{through}{count} and will go on without you.{when}"), |ui| {
        // It does not cut a break short.
        if breaks.is_empty() || !down.is_empty() {
            now = kit::button(ui, "try-now", "Try Now", Some(icons::REFRESH_CW), Variant::Outline).clicked();
        }
    });
    if now {
        s.try_now();
    }
}

pub(super) fn queue(s: &mut App, ui: &mut Ui<'_>, c: &Counts) {
    let has_failures = c.failed > 0;
    let cancelled = s.downloads().any(|job| job.status == Status::Cancelled && job.control.plex_skip.is_none());
    let retry_label = match (c.failed > 0 || c.interrupted > 0, cancelled) {
        (true, true) => Some("Retry Unfinished & Cancelled"),
        (true, false) => Some("Retry Unfinished"),
        (false, true) => Some("Retry Cancelled"),
        (false, false) => None,
    };
    ui.key("queue", |ui| {
        ui.column().w_fill().gap(10).children(|ui| {
            servers(s, ui);
            ui.row().w_fill().h(theme::CONTROL).gap(8).items_center().children(|ui| {
                let summary = c.summary();
                let status = if summary.is_empty() { format!("{} in the Queue", c.total) } else { summary };
                ui.row().w_fill().min_w(0).layout_priority(0.5).children(|ui| {
                    ui.text(status).font_medium().text_color(pal().text_muted).truncate();
                });
                if let Some(label) = retry_label
                    && kit::button(ui, "retry-failed", label, Some(icons::REFRESH_CW), Variant::Outline).clicked()
                {
                    s.retry_failed_jobs();
                }
                if c.active > 1 && kit::button(ui, "cancel-all", "Cancel All", Some(icons::CIRCLE_STOP), Variant::Outline).clicked() {
                    s.confirm_action = Some(ConfirmAction::CancelAll);
                }
                quality::of_queue(s, ui);
                let waiting = s.downloads().any(|j| j.status == Status::Queued || (s.queue_paused && !j.is_finished()));
                if waiting {
                    let (label, glyph, variant, help) = if s.queue_paused {
                        ("Resume Queue", icons::PLAY, Variant::Primary, "Resume Starting Queued Downloads")
                    } else {
                        ("Pause Queue", icons::PAUSE, Variant::Outline, "Pause Starting the Next Queued Download")
                    };
                    let response = kit::button(ui, "toggle-pause", label, Some(glyph), variant);
                    crate::ui::kit::tip(ui, &response, help);
                    if response.clicked() {
                        s.toggle_queue_pause();
                    }
                }
                // Without filters there is no row below to hold it.
                if buckets(c).len() < 2 {
                    clear_completed(s, ui, c);
                }
                if c.failed + c.interrupted + c.cancelled > 0 {
                    menu(s, ui, has_failures);
                }
            });
            filters(s, ui, c);
            let mut acts = Vec::new();
            if c.choosing > 1 {
                bulk_choose(s, ui, c.choosing, &mut acts);
            }
            rows(s, ui, &mut acts);
            apply(s, ui, acts);
        });
    });
}

fn apply(s: &mut App, ui: &mut Ui<'_>, acts: Vec<Act>) {
    for act in acts {
        match act {
            Act::Retry(id) => s.retry_job(id),
            Act::DespitePlex(id) => s.download_despite_plex(id),
            Act::Choose(id, i) => s.choose(id, i),
            Act::Cancel(id) => s.cancel_job(id),
            Act::Alternative(id, way) => s.try_alternative(id, &way),
            Act::Dismiss(id) => s.dismiss_failure(id),
            Act::MoveTop(id) => s.move_job_to_top(id),
            Act::ToggleLog(id) => s.toggle_log(id),
            Act::Remove(id) => s.remove_job(id),
            Act::Play(file) => s.play_file(&file),
            Act::Reveal(file) => s.reveal(&file),
            Act::Cover(path) => s.request_history_cover(&path),
            Act::QualityMenu(open) => s.quality_menu = open,
            Act::Quality(id, goal) => {
                s.quality_menu = None;
                s.set_job_quality(id, goal);
            }
            Act::Earlier => s.queue_more.0 += 1,
            Act::Later => s.queue_more.1 += 1,
            Act::Artwork(url) => s.request_catalog_artwork(&url),
            Act::SaveCurrent(id) => s.retry_saving_to_current_folder(id),
            Act::Restart(id) => s.restart_transfer(id),
            Act::ReviewOptions(extension) => {
                s.page = Page::Extensions;
                s.extension_settings = Some(extension);
            }
            Act::Extensions => s.page = Page::Extensions,
            Act::CopyLog(id) => {
                if let Some(job) = s.jobs.iter().find(|j| j.id == id) {
                    ui.copy_text(job.log.join("\n"));
                    s.success("Copied job log to clipboard.");
                }
            }
            Act::ChooseAll(service) => s.choose_all_with_service(service),
        }
    }
}

fn clear_completed(s: &mut App, ui: &mut Ui<'_>, c: &Counts) {
    if c.done > 0 && kit::button(ui, "clear-completed", "Clear Completed", Some(icons::TRASH_2), Variant::Ghost).clicked() {
        s.clear_finished();
    }
}

/// The "More" menu for unsuccessful jobs: copy failed links, remove them all.
fn menu(s: &mut App, ui: &mut Ui<'_>, has_failures: bool) {
    let trigger = kit::icon_button(ui, "queue-more", icons::ELLIPSIS, "More Queue Actions");
    if trigger.clicked() {
        s.queue_menu_open = !s.queue_menu_open;
    }
    if !s.queue_menu_open {
        return;
    }
    #[derive(Clone, Copy)]
    enum Pick {
        Copy,
        Remove,
    }
    let mut pick = None;
    let outside = kit::popup_menu(ui, "queue-actions", &trigger, &trigger, 210.0, |ui| {
        if has_failures && kit::menu_item(ui, "copy-failed-links", icons::COPY, "Copy Failed Links", false) {
            pick = Some(Pick::Copy);
        }
        if kit::menu_item(ui, "remove-unsuccessful", icons::CIRCLE_X, "Remove Unsuccessful", true) {
            pick = Some(Pick::Remove);
        }
    });
    if outside {
        s.queue_menu_open = false;
        return;
    }
    match pick {
        Some(Pick::Copy) => {
            s.queue_menu_open = false;
            let urls = s.failed_urls();
            if !urls.is_empty() {
                let count = urls.len();
                ui.copy_text(urls.join("\n"));
                s.success(format!("Copied {count} Failed Link{}", if count == 1 { "" } else { "s" }));
            }
        }
        Some(Pick::Remove) => {
            s.queue_menu_open = false;
            s.confirm_action = Some(ConfirmAction::ClearUnsuccessful);
        }
        None => {}
    }
}

/// The filter the queue shows: the chosen one while it still has jobs, else All.
fn effective_filter(s: &App, present: &[(QueueFilter, &str, &str, usize)]) -> QueueFilter {
    if present.iter().any(|(f, ..)| *f == s.queue_filter) { s.queue_filter } else { QueueFilter::All }
}

fn buckets(c: &Counts) -> Vec<(QueueFilter, &'static str, &'static str, usize)> {
    [
        (QueueFilter::Active, "Active", "active", c.active_work),
        (QueueFilter::Choosing, "Choosing", "choosing", c.choosing),
        (QueueFilter::Failed, "Failed", "failed", c.failed),
        (QueueFilter::Interrupted, "Interrupted", "interrupted", c.interrupted),
        (QueueFilter::Cancelled, "Cancelled", "cancelled", c.cancelled),
        (QueueFilter::Retrying, "Retrying", "retrying", c.retrying),
        (QueueFilter::Done, "Done", "done", c.done),
    ]
    .into_iter()
    .filter(|(.., n)| *n > 0)
    .collect()
}

fn filters(s: &mut App, ui: &mut Ui<'_>, c: &Counts) {
    let present = buckets(c);
    if present.len() < 2 {
        return;
    }
    let current = effective_filter(s, &present);
    let mut pick = None;
    ui.key("queue-filters", |ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            kit::choices(ui, "Show Downloads", |ui| {
                let filters = ui.row().w_fill().min_w(0).gap(4).items_center().flex_wrap().layout_priority(0.5).children_with_response(|ui| {
                    if chip(ui, "queue-filter-all", &format!("All ({})", c.total), None, current == QueueFilter::All) {
                        pick = Some(QueueFilter::All);
                    }
                    for (filter, label, slug, count) in &present {
                        if chip(ui, &format!("queue-filter-{slug}"), &format!("{label} ({count})"), None, current == *filter) {
                            pick = Some(*filter);
                        }
                    }
                });
                filters.1
            });
            clear_completed(s, ui, c);
        });
    });
    if let Some(filter) = pick {
        s.queue_filter = filter;
        s.queue_more = (0, 0);
    }
}

fn bulk_choose(s: &App, ui: &mut Ui<'_>, choosing: usize, acts: &mut Vec<Act>) {
    let p = pal();
    let mut services: Vec<&'static Service> = Vec::new();
    for job in s.jobs.iter().filter(|j| j.status == Status::Choosing) {
        for choice in &job.choices {
            if !services.iter().any(|known| known.key == choice.service.key) {
                services.push(choice.service);
            }
        }
    }
    if services.is_empty() {
        return;
    }
    ui.key("choosing-bulk-bar", |ui| {
        ui.row()
            .w_fill()
            .px(12)
            .py(8)
            .gap(8)
            .items_center()
            .flex_wrap()
            .rounded(theme::RADIUS_GROUP)
            .bg(p.selected.alpha(0.5))
            .border(1, p.tab_edge.alpha(0.5))
            .children(|ui| {
                kit::icon(ui, icons::LIST_CHECKS, 16.0, p.accent);
                ui.text(format!("Use for These Batches ({choosing} Waiting):")).font_medium().text_color(p.text);
                for service in services {
                    let help = format!("Download All Matching Tracks from {}", service.name);
                    if logo_button(ui, &format!("choose-all-{}", service.key), service.name, None, s.provider_logos.get(service.key), icons::DOWNLOAD, &help) {
                        acts.push(Act::ChooseAll(service));
                    }
                }
            });
    });
}

/// Rows shown at once of a long queue, such as an imported list.
const STEP: usize = 100;
/// Finished rows that stay above the first unfinished one.
const BEFORE: usize = 5;

/// Which of the rows to show: all of a short queue, else those from where it is working on, and
/// `more` steps before and after them.
fn window(finished: &[bool], more: (usize, usize)) -> std::ops::Range<usize> {
    if finished.len() <= STEP {
        return 0..finished.len();
    }
    let start = finished.iter().position(|finished| !finished).unwrap_or(0).saturating_sub(BEFORE).min(finished.len() - STEP);
    start.saturating_sub(more.0 * STEP)..finished.len().min(start + (1 + more.1) * STEP)
}

fn rows(s: &App, ui: &mut Ui<'_>, acts: &mut Vec<Act>) {
    let c = Counts::of(s);
    let filter = effective_filter(s, &buckets(&c));
    let first_queued = s.downloads().find(|j| j.status == Status::Queued).map(|j| j.id);
    ui.key("queue-rows", |ui| {
        group(ui, |ui| {
            let jobs: Vec<&Job> = s.downloads().filter(|job| matches_filter(&job.status, filter)).collect();
            let shown = window(&jobs.iter().map(|job| job.is_finished()).collect::<Vec<_>>(), s.queue_more);
            if shown.start > 0 {
                further(ui, "queue-earlier", &format!("Show Earlier ({} Above)", shown.start), Act::Earlier, acts);
                kit::separator(ui);
            }
            for (index, job) in jobs[shown.clone()].iter().enumerate() {
                if index > 0 {
                    kit::separator(ui);
                }
                ui.key(("job-row", job.id), |ui| job_row(s, ui, job, first_queued, index < STEP, acts));
            }
            if shown.end < jobs.len() {
                kit::separator(ui);
                further(ui, "queue-later", &format!("Show More ({} Below)", jobs.len() - shown.end), Act::Later, acts);
            }
        });
    });
}

fn further(ui: &mut Ui<'_>, key: &str, label: &str, act: Act, acts: &mut Vec<Act>) {
    ui.row().w_fill().py(6).justify_center().children(|ui| {
        if kit::button(ui, key, label, None, Variant::Ghost).clicked() {
            acts.push(act);
        }
    });
}

/// `pictured` is whether the row may load a picture; a long queue would load more than are kept.
fn job_row(s: &App, ui: &mut Ui<'_>, job: &Job, first_queued: Option<u64>, pictured: bool, acts: &mut Vec<Act>) {
    let p = pal();
    let title = job.title.clone().unwrap_or_else(|| job.url.clone());
    let mut subtitle: Vec<&str> = [job.artist.as_deref(), job.album.as_deref()].into_iter().flatten().filter(|t| !t.is_empty()).collect();
    let by = handled_by(job);
    if subtitle.is_empty() {
        subtitle.push(&by);
    }
    // The cover of a job restored from an earlier run is read when its row first shows.
    if let Some(path) = job.cover.as_deref().filter(|path| s.image(Some(path)).is_none()) {
        acts.push(Act::Cover(path.to_owned()));
    }
    let artwork = job.artwork.as_deref().filter(|_| job.cover.is_none());
    if let Some(url) = artwork.filter(|_| pictured) {
        acts.push(Act::Artwork(url.to_owned()));
    }
    ui.column().w_fill().px(12).py(7).gap(8).hover(|st| st.bg(p.hover)).children(|ui| {
        ui.row().w_fill().min_h(theme::ROW_TALL - 14.0).gap(12).items_center().children(|ui| {
            kit::cover(ui, s.image(job.cover.as_deref()).or_else(|| s.catalog.artwork(artwork?)), theme::LEAD);
            ui.column().w_fill().min_w(80).gap(2).layout_priority(0.5).children(|ui| {
                ui.text(&title).font_medium().text_color(p.text).truncate();
                ui.text(subtitle.join(" · ")).text_sm().text_color(p.text_muted).truncate();
            });
            if job.status != Status::Done && !job.cancelling && job.control.plex_skip.is_none() {
                match quality::of_job(ui, job, s.quality_menu == Some(job.id)) {
                    Some(quality::Picked::Toggle) => acts.push(Act::QualityMenu((s.quality_menu != Some(job.id)).then_some(job.id))),
                    Some(quality::Picked::Close) => acts.push(Act::QualityMenu(None)),
                    Some(quality::Picked::Set(goal)) => acts.push(Act::Quality(job.id, goal)),
                    None => {}
                }
            }
            source(s, ui, job, &by);
            status(ui, job, s.queue_paused);
            actions(ui, job, first_queued, acts);
        });
        if job.is_running() {
            progress(ui, job);
        }
        if job.status == Status::Choosing {
            choices(s, ui, job, acts);
        }
        if let Status::Failed(reason) = &job.status {
            failure(s, ui, job, reason, acts);
        }
        if job.status == Status::Cancelled && let Some(reason) = &job.control.plex_skip {
            ui.column().w_fill().pl(52).children(|ui| {
                kit::banner(ui, &format!("job-in-plex-{}", job.id), Tone::Warning, "Skipped", reason, |ui| {
                    if kit::button(ui, &format!("despite-plex-{}", job.id), "Download Anyway", Some(icons::DOWNLOAD), Variant::Outline).clicked() {
                        acts.push(Act::DespitePlex(job.id));
                    }
                });
            });
        }
        if job.show_log && !job.log.is_empty() {
            ui.row().w_fill().pl(52).children(|ui| {
                if log(ui, job) {
                    acts.push(Act::CopyLog(job.id));
                }
            });
        }
        if job.status == Status::Interrupted {
            let text = if crate::resume::available(job, &job.extension.manifest).is_some() {
                "The previous run was interrupted. An extension checkpoint is available to resume."
            } else {
                "The previous run was interrupted. This extension restarts the transfer when retried."
            };
            note(ui, icons::PAUSE, p.warning, text);
        }
        if job.status == Status::WaitingRetry {
            let reason = job.control.failure.as_ref().map(|failure| failure.message.as_str()).unwrap_or("Temporary Failure");
            let text = if s.settings.keep_trying { reason.to_owned() } else { format!("{reason} · Attempt {} of {}", job.control.auto_attempts, s.settings.retry_limit) };
            note(ui, icons::CLOCK, p.warning, &text);
        }
    });
}

/// A small icon and a line of muted text, indented under the cover.
fn note(ui: &mut Ui<'_>, glyph: Lucide, color: Color, text: &str) {
    let p = pal();
    ui.row().w_fill().pl(52).gap(6).items_center().children(|ui| {
        kit::icon(ui, glyph, 13.0, color);
        ui.text(text).w_fill().text_sm().text_color(p.text_muted);
    });
}

/// The extensions handling a job: "Apollo", or "Odesli · Apollo" for a resolved link.
fn handled_by(job: &Job) -> String {
    match &job.resolved {
        Some((resolver, _)) => format!("{resolver} · {}", job.extension.manifest.name),
        None => job.extension.manifest.name.clone(),
    }
}

/// The quality and the service logo as in a Library row. The logo's tooltip names the service
/// and the extensions; a resolved link shows both services with an arrow.
fn source(s: &App, ui: &mut Ui<'_>, job: &Job, by: &str) {
    let p = pal();
    let id = job.id;
    // Beside the open queue panel a small window has no room for the quality.
    let queue_open = s.player.is_some() && s.player_queue;
    let roomy = !queue_open || ui.window_size().0 >= 1200.0;
    ui.row().gap(6).items_center().children(|ui| {
        if let Some(quality) = job.quality.as_deref().filter(|_| roomy) {
            kit::pill(ui, quality, Tone::Neutral);
        }
        let name = |service: Option<&'static Service>| service.map_or("Link", |service| service.name);
        let mut label = format!("{} · {by}", name(job.service));
        let (_, response) = ui.key(format!("job-source-{id}"), |ui| {
            ui.row().gap(4).items_center().children_with_response(|ui| {
                let logo = |ui: &mut Ui<'_>, service: Option<&'static Service>| {
                    if !kit::logo(ui, service.and_then(|service| s.provider_logos.get(service.key)), 16.0) {
                        kit::icon(ui, icons::LINK, 14.0, p.text_dim);
                    }
                };
                if let Some((_, from)) = &job.resolved {
                    label = format!("{} to {label}", name(*from));
                    logo(ui, *from);
                    kit::icon(ui, icons::ARROW_RIGHT, 12.0, p.text_dim);
                }
                logo(ui, job.service);
            })
        });
        kit::tip(ui, &response, label);
    });
}

/// The status as a pill, like an extension's.
fn status(ui: &mut Ui<'_>, job: &Job, paused: bool) {
    let p = pal();
    ui.key(format!("status-{}", job.id), |ui| {
        if job.status == Status::WaitingRetry {
            let remaining = job.control.retry_at.unwrap_or_default().saturating_sub(crate::jobs::now());
            kit::pill_icon(ui, icons::CLOCK, &format!("Retry in {}", crate::fallback::span(remaining)), Tone::Warning);
            return;
        }
        let (glyph, label, tone) = match &job.status {
            Status::Queued if paused => (icons::PAUSE, "Paused", Tone::Warning),
            Status::Queued => (icons::CLOCK, "Waiting", Tone::Neutral),
            Status::Choosing => (icons::SHARE_2, "Choose a Service", Tone::Accent),
            Status::Running => {
                ui.row().h(20).gap(5).items_center().children(|ui| {
                    ui.spinner().size(12);
                    ui.text(if job.cancelling { "Cancelling" } else { "Working" }).text_sm().font_medium().text_color(p.accent);
                });
                return;
            }
            Status::Done => (icons::CIRCLE_CHECK, "Saved", Tone::Success),
            Status::Failed(_) => (icons::CIRCLE_X, "Failed", Tone::Error),
            Status::Cancelled if job.control.plex_skip.is_some() => (icons::CIRCLE_CHECK, "In Plex", Tone::Neutral),
            Status::Cancelled => (icons::CIRCLE_X, "Cancelled", Tone::Neutral),
            Status::Interrupted => (icons::TRIANGLE_ALERT, "Interrupted", Tone::Warning),
            Status::WaitingRetry => unreachable!(),
        };
        kit::pill_icon(ui, glyph, label, tone);
    });
}

/// Room for Play, Show in Folder, Details and Remove, which every row has in the same place, and
/// for one more button before them, so the statuses of all rows line up.
const ACTIONS: f32 = 5.0 * theme::CONTROL_SMALL + 4.0 * 2.0;

fn actions(ui: &mut Ui<'_>, job: &Job, first_queued: Option<u64>, acts: &mut Vec<Act>) {
    let p = pal();
    let id = job.id;
    ui.row().w(ACTIONS).gap(2).items_center().justify_end().children(|ui| {
        match &job.status {
            Status::Failed(_) => {
                if act(ui, &format!("dismiss-{id}"), icons::CIRCLE_STOP, "Cancel and Keep in List", p.error, true) {
                    acts.push(Act::Dismiss(id));
                }
            }
            Status::Cancelled if job.control.plex_skip.is_some() => {}
            Status::Cancelled | Status::Interrupted => {
                let label = if crate::resume::available(job, &job.extension.manifest).is_some() { "Resume Transfer" } else { "Restart Attempt" };
                if act(ui, &format!("retry-{id}"), icons::REFRESH_CW, label, p.text_muted, true) {
                    acts.push(Act::Retry(id));
                }
            }
            Status::Queued => {
                if first_queued.is_some_and(|first| first != id)
                    && act(ui, &format!("move-top-{id}"), icons::ARROW_UP_TO_LINE, "Move to Top", p.text_muted, true)
                {
                    acts.push(Act::MoveTop(id));
                }
            }
            Status::Done | Status::Running | Status::Choosing | Status::WaitingRetry => {}
        }
        // Until the file is saved these are disabled instead of missing.
        let file = job.main_file().filter(|_| job.status == Status::Done);
        if act(ui, &format!("play-{id}"), icons::PLAY, "Play", p.text_muted, file.is_some()) {
            acts.extend(file.map(|file| Act::Play(file.to_owned())));
        }
        if act(ui, &format!("reveal-{id}"), icons::FOLDER, "Show in Folder", p.text_muted, file.is_some()) {
            acts.extend(file.map(|file| Act::Reveal(file.to_owned())));
        }
        if job.log.is_empty() {
            act(ui, &format!("log-{id}"), icons::CIRCLE_INFO, "Details", p.text_muted, false);
        } else if kit::toggle_icon_button(ui, &format!("log-{id}"), icons::CIRCLE_INFO, "Details", job.show_log) {
            acts.push(Act::ToggleLog(id));
        }
        // A job is cancelled where it is later removed.
        if job.is_finished() {
            if act(ui, &format!("remove-{id}"), icons::TRASH_2, "Remove from List", p.error, true) {
                acts.push(Act::Remove(id));
            }
        } else if act(ui, &format!("cancel-{id}"), icons::CIRCLE_STOP, "Cancel", p.error, !(job.is_running() && job.handle.is_none())) {
            acts.push(Act::Cancel(id));
        }
    });
}

fn progress(ui: &mut Ui<'_>, job: &Job) {
    let p = pal();
    let label = job.stage.as_deref().map_or_else(|| "Working".into(), title_case_label);
    ui.key(format!("progress-{}", job.id), |ui| {
        ui.column().w_fill().pl(52).gap(5).children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(&label).w_fill().text_sm().text_color(p.text_muted).truncate();
                if let Some(fraction) = job.progress {
                    ui.text(format!("{:.0}%", fraction.clamp(0.0, 1.0) * 100.0)).text_sm().tabular_nums(true).text_color(p.text);
                }
            });
            kit::progress(ui, job.progress);
            if let Some(transfer) = &job.control.transfer {
                let mib = |bytes: u64| format!("{:.1} MiB", bytes as f64 / 1_048_576.0);
                let mut detail = vec![transfer.total.map_or_else(|| mib(transfer.bytes), |total| format!("{} / {}", mib(transfer.bytes), mib(total)))];
                if let Some(speed) = transfer.speed {
                    detail.push(format!("{}/s", mib(speed)));
                }
                if let Some(eta) = transfer.eta {
                    detail.push(format!("{}m {:02}s left", eta / 60, eta % 60));
                }
                ui.key(format!("transfer-{}", job.id), |ui| {
                    ui.text(detail.join(" · ")).text_size(11).tabular_nums(true).text_color(p.text_dim);
                });
            }
        });
    });
}

/// A service and, dimmed beside it, the extension that downloads from it.
fn service_button(s: &App, ui: &mut Ui<'_>, key: &str, choice: &Choice) -> bool {
    let (service, by) = (choice.service.name, choice.downloader_name.as_str());
    let same = service == by;
    let help = if same { format!("Download with {by}") } else { format!("Download from {service} with {by}") };
    logo_button(ui, key, service, (!same).then_some(by), s.provider_logos.get(choice.service.key), icons::DOWNLOAD, &help)
}

/// Download services the track is also on that lack an extension, besides the one its link came
/// from. No extension is coming for other services, so those are not worth a mention.
pub(in crate::ui) fn services_without_extension(job: &Job) -> Vec<&'static str> {
    crate::services::SERVICES[..crate::services::PRIMARY_DOWNLOAD_COUNT]
        .iter()
        .filter(|service| job.links.iter().any(|(name, _)| name == service.name))
        .filter(|service| job.service.is_none_or(|from| from.key != service.key))
        .filter(|service| job.choices.iter().all(|choice| choice.service.key != service.key))
        .map(|service| service.name)
        .collect()
}

/// One button per service the resolver found. The status asks for the choice; a line above the
/// buttons only says what is unusual about it.
fn choices(s: &App, ui: &mut Ui<'_>, job: &Job, acts: &mut Vec<Act>) {
    let p = pal();
    let id = job.id;
    let others = services_without_extension(job);
    let warning = match job.batch_service {
        _ if job.control.ambiguous => Some("The resolver reported conflicting recordings. Review the track and choose a service.".into()),
        None if !job.control.destinations.is_empty() => Some("Your allowed destinations are unavailable. Choose another service for this track.".into()),
        Some(service) if s.importing > 0 && job.choices.iter().any(|choice| choice.service.key == service.key) => {
            Some(format!("Waiting for installation before using {}.", service.name))
        }
        Some(service) => Some(format!("{} is unavailable for this track. Choose a service.", service.name)),
        None if job.choices.is_empty() => Some("No installed extension downloads this track.".into()),
        None => None,
    };
    if let Some(text) = &warning {
        ui.key(format!("choices-heading-{id}"), |ui| note(ui, icons::TRIANGLE_ALERT, p.warning, text));
    }
    ui.key(format!("choices-{id}"), |ui| {
        ui.column().w_fill().pl(52).pb(3).gap(8).children(|ui| {
            ui.row().w_fill().gap(6).items_center().flex_wrap().children(|ui| {
                for (i, choice) in job.choices.iter().enumerate() {
                    if service_button(s, ui, &format!("choose-{id}-{i}"), choice) {
                        acts.push(Act::Choose(id, i));
                    }
                }
                if job.choices.is_empty()
                    && kit::button(ui, &format!("choose-install-{id}"), "Review Extensions", Some(icons::PUZZLE), Variant::Outline).clicked()
                {
                    acts.push(Act::Extensions);
                }
            });
            if !others.is_empty() {
                let (_, response) = ui.key("others", |ui| {
                    ui.row().children_with_response(|ui| {
                        ui.text(format!("Also on {}", others.join(", "))).text_sm().text_color(p.text_dim);
                    })
                });
                kit::tip(ui, &response, "No Installed Extension Downloads from There");
            }
        });
    });
}

/// The other extensions and services a failed track can come from.
fn alternatives(s: &App, ui: &mut Ui<'_>, job: &Job, acts: &mut Vec<Act>) {
    let id = job.id;
    let ways = s.alternatives(job);
    if !ways.is_empty() {
        ui.text("Or Try:").text_sm().text_color(pal().text_muted);
    }
    for (i, way) in ways.into_iter().enumerate() {
        let key = format!("alternative-{id}-{i}");
        let pressed = match &way {
            Alternative::Download(choice) => service_button(s, ui, &key, choice),
            Alternative::Find(_, name) => {
                let label = if job.extension.manifest.kind == crate::extensions::Kind::Resolver { format!("Search with {name}") } else { "Find on Other Services".into() };
                let response = kit::button(ui, &key, &label, Some(icons::SEARCH), Variant::Outline);
                kit::tip(ui, &response, format!("Look for This Track Elsewhere with {name}"));
                response.clicked()
            }
        };
        if pressed {
            acts.push(Act::Alternative(id, way));
        }
    }
    if job.control.failure.as_ref().is_some_and(|failure| failure.code == "missing_extension")
        && kit::button(ui, &format!("choose-install-{id}"), "Review Extensions", Some(icons::PUZZLE), Variant::Outline).clicked()
    {
        acts.push(Act::Extensions);
    }
}

fn failure(s: &App, ui: &mut Ui<'_>, job: &Job, reason: &str, acts: &mut Vec<Act>) {
    let id = job.id;
    let title = match job.extension.manifest.kind {
        _ if job.nobody_has_it() => "No Service Has This Song",
        crate::extensions::Kind::Downloader => "Download Failed",
        crate::extensions::Kind::Resolver => "Link Resolution Failed",
        _ => "Job Failed",
    };
    let retry = if job.options_need_review {
        "Use Current Settings"
    } else if job.control.recovery.is_some() {
        "Retry Saving"
    } else if crate::resume::available(job, &job.extension.manifest).is_some() {
        "Resume Transfer"
    } else {
        "Try Again"
    };
    ui.column().w_fill().pl(52).gap(8).children(|ui| {
        kit::banner(ui, &format!("job-error-{id}"), Tone::Error, title, reason, |ui| {
            if kit::button(ui, &format!("retry-{id}"), retry, Some(icons::REFRESH_CW), Variant::Outline).clicked() {
                acts.push(Act::Retry(id));
            }
        });
        ui.row().w_fill().gap(6).items_center().flex_wrap().children(|ui| {
            if job.options_need_review
                && kit::button(ui, &format!("review-options-{id}"), "Review Extension Settings", Some(icons::SETTINGS), Variant::Outline).clicked()
            {
                acts.push(Act::ReviewOptions(job.extension.manifest.id.clone()));
            }
            if let Some(recovery) = &job.control.recovery {
                if job.output != s.settings.output
                    && kit::button(ui, &format!("save-current-{id}"), "Save to Current Folder", Some(icons::FOLDER), Variant::Outline).clicked()
                {
                    acts.push(Act::SaveCurrent(id));
                }
                if let Some(file) = recovery.files.first()
                    && kit::button(ui, &format!("show-recovery-{id}"), "Show Downloaded Files", Some(icons::FOLDER), Variant::Ghost).clicked()
                {
                    acts.push(Act::Reveal(file.clone()));
                }
                if kit::button(ui, &format!("restart-transfer-{id}"), "Restart Download", Some(icons::REFRESH_CW), Variant::Ghost).clicked() {
                    acts.push(Act::Restart(id));
                }
            } else if job.control.checkpoint.is_some()
                && kit::button(ui, &format!("restart-transfer-{id}"), "Restart Download", Some(icons::REFRESH_CW), Variant::Ghost).clicked()
            {
                acts.push(Act::Restart(id));
            }
            alternatives(s, ui, job, acts);
        });
    });
}

/// What a job's extension reported; returns whether Copy Log was pressed.
pub(in crate::ui) fn log(ui: &mut Ui<'_>, job: &Job) -> bool {
    let p = pal();
    let id = job.id;
    let mut copy = false;
    ui.key(format!("log-view-{id}"), |ui| {
        ui.column()
            .w_fill()
            .rounded(theme::RADIUS_GROUP)
            .bg(p.hover_over(p.card))
            .max_h(1.0e6)
            .overflow_hidden()
            .children(|ui| {
                ui.row().w_fill().pl(12).pr(4).pt(4).items_center().children(|ui| {
                    ui.text(format!("Log ({} Lines)", job.log.len())).w_fill().text_size(11).font_medium().text_color(p.text_dim);
                    let icon = kit::glyph(ui, icons::COPY, p.text_muted);
                    if kit::keyed(ui, format!("copy-log-{id}"), |ui| ui.button("Copy Log").icon(&icon).ghost().small().response()).clicked() {
                        copy = true;
                    }
                });
                ui.key(format!("log-scroll-{id}"), |ui| {
                    ui.scroll().w_fill().max_h(180).stick_to_end().children(|ui| {
                        ui.column().w_fill().px(12).pt(2).pb(10).gap(2).children(|ui| {
                            for line in &job.log {
                                let color = if line.starts_with("Error:") { p.error } else { p.text_muted };
                                ui.text(line).w_fill().text_sm().mono().text_color(color);
                            }
                        });
                    });
                });
            });
    });
    copy
}
