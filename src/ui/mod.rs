//! The window in Winc's layout: a frame with a top bar, a sidebar island and a page island side
//! by side, and a status bar along the bottom. Pages live in their own modules.

mod background;
mod catalog;
mod checker;
pub mod chrome;
mod downloads;
mod extensions;
mod import;
pub mod intro;
pub mod icons;
pub mod kit;
mod library;
mod settings;
pub mod theme;
mod now_playing;
mod plex;
mod update;
mod traffic_lights;
pub mod tray;

use crate::app::{App, ConfirmAction, NotificationKind, Page, Step};
use crate::compat::{self, DialogKind, Effect, FileDialogOptions, Tx};
use crate::jobs::Status;
use crate::store;
use cpui::{Appearance, FileDialog, FileDialogOutcome, Keymap, Place, Ui};
use icons::Lucide;
use kit::{As, Tone, Variant, pal};
use std::collections::BTreeMap;
use std::time::Duration;
use theme::Palette;

cpui::actions! {
    /// Window-wide commands and their keys.
    pub enum Command {
        Downloads = "downloads",
        Catalog = "catalog",
        Library = "library",
        Extensions = "extensions",
        Settings = "settings",
        Verifier = "verifier",
        Artists = "artists",
        PasteLink = "paste-link",
        Search = "search",
        Undo = "undo",
        Back = "back",
        Next = "next",
        Dismiss = "dismiss",
    }
}

pub fn keymap() -> Keymap {
    Keymap::new()
        .bind("mod-1", Command::Downloads)
        .bind("mod-2", Command::Catalog)
        .bind("mod-3", Command::Library)
        .bind("mod-4", Command::Extensions)
        .bind("mod-5", Command::Settings)
        .bind("mod-6", Command::Verifier)
        .bind("mod-7", Command::Artists)
        .bind("mod-l", Command::PasteLink)
        .bind("mod-f", Command::Search)
        .bind("mod-z", Command::Undo)
        .bind("alt-left", Command::Back)
        .bind("alt-right", Command::Next)
        .bind("escape", Command::Dismiss)
}

/// Interface state that the application logic never reads.
#[derive(Default)]
pub struct Shell {
    started: bool,
    themes: Option<(crate::preset::ThemePreset, store::Theme)>,
    dialogs: Vec<(u64, Pending)>,
    next_dialog: u64,
    /// The jobs of the last frame, and whether each had failed.
    failed: BTreeMap<u64, bool>,
    /// The time of the first frame, for the logic's clock.
    epoch: Option<std::time::Instant>,
    /// The window's size, kept for the next launch; not in headless runs.
    window: Option<crate::window_state::Memory>,
    /// Wakes the app for what is due while no frames are drawn; not in headless runs.
    alarm: Option<background::Alarm>,
    /// What was asked of the window between frames.
    effects: Vec<Effect>,
    /// The opening, while it plays, and how it ended at a start.
    intro: Option<intro::Intro>,
    intro_ended: Option<intro::Played>,
    /// Whether to bring the window to the front with the next update.
    front: bool,
    /// Where the top bar has the logo and the name.
    mark: Option<(cpui::Rect, cpui::Rect)>,
    tray: Option<tray::Tray>,
    /// Whether to hide the window with the next update.
    hide: bool,
    /// Whether the window is hidden and only the icon in the tray shows.
    hidden: bool,
    /// Hears of further launches; not in headless runs.
    instance: Option<cpui_desktop::SingleInstance>,
}

impl Shell {
    /// Whether the opening plays.
    pub fn opening(&self) -> bool {
        self.intro.is_some()
    }

    /// Has the window come to the front once it is there, if `front`.
    pub fn come_to_front(&mut self, front: bool) {
        self.front = front;
    }

    /// Saves the window's size for the next launch.
    pub fn keep_window(&mut self, paths: &store::Paths) {
        if let Some(memory) = &mut self.window {
            memory.flush(paths);
        }
    }
}

enum Pending {
    One(compat::DialogCallback),
    Many(compat::FilesCallback),
}

thread_local! {
    /// Answers a `--script` or a test gives to file dialogs, oldest first: chosen paths, or `None` to cancel.
    static SCRIPTED_DIALOGS: std::cell::RefCell<Vec<Option<Vec<std::path::PathBuf>>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Answers the oldest open file dialog in a `--script` run, where no system dialog shows.
pub fn answer_file_dialog(paths: Option<Vec<std::path::PathBuf>>) {
    SCRIPTED_DIALOGS.with(|d| d.borrow_mut().push(paths));
}

/// Whether file dialogs are answered by [`answer_file_dialog`] and none is shown.
fn answers_dialogs() -> bool {
    crate::scripted() || cfg!(test)
}

/// Whether a file dialog waits for an answer.
pub fn file_dialog_open(s: &App) -> bool {
    !s.shell.dialogs.is_empty()
}

impl cpui::App for App {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        frame(self, ui);
    }

    fn update(&mut self, app: &mut cpui::AppControl<'_>) {
        background::update(self, app);
    }

    fn close_requested(&mut self, _window: cpui::Window) -> bool {
        tray::close_requested(self)
    }
}

/// Whether the window may close now; otherwise asks first.
pub fn close_request(s: &mut App) -> bool {
    if s.active_jobs() > 0 || s.queue_error.is_some() || !s.pending_writes.is_empty() || s.is_finishing() {
        s.confirm_action = Some(ConfirmAction::Exit);
        false
    } else if s.link.is_some() && let Err(error) = s.save_queue_before_exit() {
        s.queue_error = Some(error);
        s.confirm_action = Some(ConfirmAction::Exit);
        false
    } else {
        s.shell.keep_window(&s.paths);
        true
    }
}

fn clock(s: &mut App) -> f64 {
    s.shell.epoch.get_or_insert_with(std::time::Instant::now).elapsed().as_secs_f64()
}

fn frame(s: &mut App, ui: &mut Ui<'_>) {
    if !s.shell.started {
        s.shell.started = true;
        let waker = compat::waker(ui.waker());
        s.images(waker.clone());
        s.waker = Some(waker.clone());
        // Tests stay offline even where the variable is set for a scripted run.
        if !crate::headless() || !cfg!(test) && std::env::var("FLACORA_HEADLESS_LIVE").is_ok_and(|v| v == "1") {
            s.connect(waker);
        }
    }
    if !crate::headless() {
        if s.shell.alarm.is_none() {
            s.shell.alarm = Some(background::Alarm::new(compat::waker(ui.waker())));
        }
        let memory = s.shell.window.get_or_insert_with(|| {
            crate::window_state::Memory::new(crate::window_state::WindowState::load(&s.paths))
        });
        let now = std::time::Instant::now();
        if let Some(wait) = memory.track(&s.paths, ui.window_size(), ui.window_maximized(), now) {
            ui.request_repaint_after(wait);
        }
    }
    let now = clock(s);
    let mut tx = Tx::new();
    tx.effects.append(&mut s.shell.effects);

    finish_dialogs(s, ui, &mut tx);
    background::work(s, now, &mut tx);
    // A drag is saved once, as it ends.
    if s.volume_unsaved && !ui.input().down {
        s.volume_unsaved = false;
        s.save_settings();
    }
    s.tick_notifications(now, &mut tx);

    apply_theme(s, ui);
    let palette = Palette::new(s.settings.theme_preset, ui.theme().is_dark());
    kit::set_palette(palette);

    intro::tick(s, ui);
    if s.shell.intro.as_ref().is_some_and(intro::Intro::covers) {
        ui.column().fill().bg(palette.frame).children(|_| {});
        intro::draw(s, ui, &palette);
        // What concerns the window's contents waits for them.
        let (now_due, later) = tx.effects.into_iter().partition(|effect| matches!(effect, Effect::CloseWindow));
        s.shell.effects = later;
        tx.effects = now_due;
        apply(s, ui, tx, now);
        announce(s, ui);
        kit::end_frame(ui);
        return;
    }

    commands(s, ui, &mut tx);
    files(s, ui);
    s.record_place();

    ui.column().fill().bg(palette.frame).children(|ui| {
        top_bar(s, ui);
        if s.player_full && s.player.is_some() {
            ui.row().fill().px(theme::ISLAND_GAP).children(|ui| {
                ui.stack().fill().children(|ui| {
                    ui.column().fill().bg(palette.card).rounded(theme::RADIUS_ISLAND).overflow_hidden().children(|ui| now_playing::view(s, ui));
                    toasts(s, ui);
                });
            });
        } else {
            ui.row().fill().px(theme::ISLAND_GAP).gap(theme::ISLAND_GAP).children(|ui| {
                main_island(s, ui, &mut tx);
            });
        }
        status_bar(s, ui);
    });
    // An empty Verifier or Extensions page has its own place to drop files.
    if s.page == Page::FlacChecker {
        if s.flac_drop_over && !s.flac_checker.entries.is_empty() {
            drop_overlay(ui, icons::FILE_UP, checker::DROP, "FLAC Files");
        }
    } else if s.list_drop_over {
        drop_overlay(ui, icons::FILE_UP, "Drop to Import", "A CSV List of Songs");
    } else if s.drop_over && !(s.loaded && s.installed.is_empty()) {
        drop_overlay(ui, icons::PACKAGE_PLUS, "Drop to Install", &format!("Flacora Extension Packages (.{})", store::PACKAGE));
    }
    plex::dialogs(s, ui);
    update::dialog(s, ui, &mut tx);
    exit_dialog(s, ui, &mut tx);
    intro::draw(s, ui, &palette);

    apply(s, ui, tx, now);
    announce(s, ui);
    kit::end_frame(ui);
}

/// Has screen readers say new notices, and the downloads that failed since the last frame.
fn announce(s: &mut App, ui: &mut Ui<'_>) {
    for (urgent, text) in std::mem::take(&mut s.unsaid) {
        kit::say(ui, urgent, &text);
    }
    let failed: BTreeMap<u64, bool> = s.jobs.iter().map(|job| (job.id, matches!(job.status, Status::Failed(_)))).collect();
    for job in &s.jobs {
        if let Status::Failed(error) = &job.status
            && s.shell.failed.get(&job.id) == Some(&false)
        {
            let title = job.title.as_deref().unwrap_or("A download");
            kit::say(ui, true, &format!("{title} failed. {error}"));
        }
    }
    s.shell.failed = failed;
}

fn apply_theme(s: &mut App, ui: &mut Ui<'_>) {
    let key = (s.settings.theme_preset, s.settings.theme);
    if s.shell.themes == Some(key) {
        return;
    }
    s.shell.themes = Some(key);
    let preset = s.settings.theme_preset;
    ui.set_themes(Palette::new(preset, false).theme(), Palette::new(preset, true).theme());
    ui.set_appearance(match s.settings.theme {
        store::Theme::System => Appearance::System,
        store::Theme::Light => Appearance::Light,
        store::Theme::Dark => Appearance::Dark,
    });
}

/// Applies what the frame's actions asked for.
fn apply(s: &mut App, ui: &mut Ui<'_>, tx: Tx, now: f64) {
    for effect in tx.effects {
        match effect {
            Effect::Dialog(kind, options, done) => {
                let id = s.shell.next_dialog;
                s.shell.next_dialog += 1;
                if !answers_dialogs() {
                    ui.show_file_dialog(("file", id), dialog(kind, &options));
                }
                s.shell.dialogs.push((id, Pending::One(done)));
            }
            Effect::Files(options, done) => {
                let id = s.shell.next_dialog;
                s.shell.next_dialog += 1;
                if !answers_dialogs() {
                    ui.show_file_dialog(("file", id), dialog(DialogKind::OpenFiles, &options));
                }
                s.shell.dialogs.push((id, Pending::Many(done)));
            }
            Effect::Focus(key) => kit::request_focus(key),
            Effect::CloseWindow => ui.quit(),
        }
    }
    if let Some(at) = tx.wake {
        ui.request_repaint_after(Duration::from_secs_f64((at - now).clamp(0.0, 3600.0)));
    }
    if s.active_jobs() > 0 || s.importing > 0 || s.scanning || s.catalog.busy() {
        // Keep progress, spinners and elapsed times moving.
        ui.request_repaint_after(Duration::from_millis(500));
    }
    s.shell.ring_after_frame(tx.wake, now);
}

fn dialog(kind: DialogKind, options: &FileDialogOptions) -> FileDialog {
    let mut dialog = match kind {
        DialogKind::OpenFile => FileDialog::open_file(),
        DialogKind::OpenFiles => FileDialog::open_files(),
        DialogKind::OpenFolder => FileDialog::open_folder(),
        DialogKind::SaveFile => FileDialog::save_file(),
    };
    if !options.title.is_empty() {
        dialog = dialog.title(options.title.clone());
    }
    if let Some(directory) = &options.directory {
        dialog = dialog.directory(directory.clone());
    }
    if let Some(name) = &options.file_name {
        dialog = dialog.file_name(name.clone());
    }
    for (name, extensions) in &options.filters {
        let extensions: Vec<&str> = extensions.iter().map(String::as_str).collect();
        dialog = dialog.filter(name.clone(), &extensions);
    }
    dialog
}

fn finish_dialogs(s: &mut App, ui: &mut Ui<'_>, tx: &mut Tx) {
    let mut finished = Vec::new();
    if answers_dialogs() && !s.shell.dialogs.is_empty() {
        let answer = SCRIPTED_DIALOGS.with(|d| {
            let mut d = d.borrow_mut();
            (!d.is_empty()).then(|| d.remove(0))
        });
        if let Some(answer) = answer {
            finished.push((0, Ok(answer.unwrap_or_default())));
        }
    }
    for (i, (id, _)) in s.shell.dialogs.iter().enumerate().filter(|_| !answers_dialogs()) {
        let outcome = match ui.file_dialog_outcome(("file", *id)) {
            Some(FileDialogOutcome::Chosen(paths)) => Some(Ok(paths.to_vec())),
            Some(FileDialogOutcome::Cancelled) => Some(Ok(Vec::new())),
            Some(_) => Some(Err("The system file dialog is unavailable.".to_owned())),
            None => None,
        };
        if let Some(outcome) = outcome {
            finished.push((i, outcome));
        }
    }
    for (i, outcome) in finished.into_iter().rev() {
        let (_, pending) = s.shell.dialogs.remove(i);
        match pending {
            Pending::One(done) => done(s, outcome.map(|paths| paths.into_iter().next()), tx),
            Pending::Many(done) => {
                let files = outcome.unwrap_or_else(|error| {
                    s.error(error);
                    Vec::new()
                });
                if files.is_empty() {
                    s.browsing_packages = false;
                } else {
                    done(s, files);
                }
            }
        }
    }
}

fn go(s: &mut App, page: Page) {
    match page {
        Page::Catalog => {
            s.catalog.shelf.open = false;
            s.show_catalog();
        }
        Page::Settings => s.show_settings(),
        _ => {
            s.page = page;
            s.dismiss_page_overlays();
            if page == Page::Library {
                s.refresh_library_files();
            }
        }
    }
}

fn commands(s: &mut App, ui: &mut Ui<'_>, tx: &mut Tx) {
    for (command, page) in [
        (Command::Downloads, Page::Downloads),
        (Command::Catalog, Page::Catalog),
        (Command::Library, Page::Library),
        (Command::Extensions, Page::Extensions),
        (Command::Settings, Page::Settings),
        (Command::Verifier, Page::FlacChecker),
        (Command::Artists, Page::Artists),
    ] {
        if ui.action(command) {
            go(s, page);
        }
    }
    if ui.action(Command::PasteLink) {
        s.player_full = false;
        go(s, Page::Downloads);
        tx.focus_when_shown("url", false);
    }
    if ui.action(Command::Search) {
        s.dismiss_page_overlays();
        // What covers the search.
        s.player_full = false;
        s.catalog.shelf.open = false;
        if s.page == Page::Library && !s.history.is_empty() {
            tx.focus_when_shown("search", false);
        } else if s.catalog_providers().next().is_some() {
            s.page = Page::Catalog;
            s.load_catalog_home_if_idle();
            tx.focus_when_shown("catalog-input", false);
        } else if !s.history.is_empty() {
            go(s, Page::Library);
            tx.focus_when_shown("search", false);
        } else {
            go(s, Page::Downloads);
            tx.focus_when_shown("url", false);
        }
    }
    ui.set_action_enabled(Command::Undo, s.undo.is_some() && !s.url.focused && !s.search.focused && !s.catalog.input.focused);
    if ui.action(Command::Undo) {
        s.undo_last();
    }
    for (command, step) in [(Command::Back, Step::Back), (Command::Next, Step::Next)] {
        ui.set_action_enabled(command, s.can_step(step));
        if ui.action(command) {
            s.step(step);
        }
    }
    if ui.action(Command::Dismiss) {
        dismiss(s);
    }
}

/// Escape: closes the innermost panel, selection or mode.
fn dismiss(s: &mut App) {
    if std::mem::take(&mut s.player_full) || std::mem::take(&mut s.queue_menu_open) || s.quality_menu.take().is_some() || s.library_menu.take().is_some() || s.confirm_action.take().is_some() {
        return;
    }
    if s.track_inspector.take().is_some() || s.lookup_picker.take().is_some() || s.lookup_details.take().is_some() || s.extension_settings.take().is_some() {
        return;
    }
    if s.page == Page::Library && std::mem::take(&mut s.library_batch_lookup_open) {
        return;
    }
    if s.page == Page::Library && s.library_select_mode {
        s.library_select_mode = false;
        s.library_selected.clear();
        return;
    }
    if s.page == Page::Catalog && !s.catalog.selected.is_empty() {
        s.catalog.selected.clear();
    }
}

/// Files dropped on the window: Extensions installs packages, the Verifier checks FLACs and
/// Downloads imports lists of songs. The other pages, and the full player over any of them, take
/// none and say where the files go.
fn files(s: &mut App, ui: &mut Ui<'_>) {
    let hovering = ui.files_hovering();
    let covered = s.player_full && s.player.is_some();
    let extensions = s.page == Page::Extensions && !covered;
    let verifier = s.page == Page::FlacChecker && !covered;
    let downloads = s.page == Page::Downloads && !covered && s.loaded && !s.installed.is_empty();
    // Headless scenes set the hover flags themselves; scripts drag files like a window does.
    if !crate::headless() || crate::scripted() {
        s.drop_over = hovering && extensions;
        s.flac_drop_over = hovering && verifier;
        s.list_drop_over = hovering && downloads;
    }
    let dropped = ui.dropped_files().to_vec();
    if dropped.is_empty() {
        return;
    }
    s.drop_over = false;
    s.flac_drop_over = false;
    s.list_drop_over = false;
    let (packages, other): (Vec<_>, Vec<_>) = dropped
        .into_iter()
        .partition(|f| f.extension().is_some_and(|e| store::PACKAGE_EXTENSIONS.iter().any(|ext| e.eq_ignore_ascii_case(ext))));
    if extensions {
        if !packages.is_empty() {
            s.install_files(&packages);
        }
        if !other.is_empty() {
            s.reject_files(&other);
        }
        return;
    }
    if verifier && !other.is_empty() {
        checker::drop_files(s, other.clone());
    } else if other.iter().any(|file| checker::is_flac(file)) {
        s.warn("Open the Verifier to check FLAC files.");
    }
    if !packages.is_empty() {
        s.warn("Open Extensions to install packages.");
    }
    if let Some(list) = other.iter().find(|file| crate::catalog::import::is_list(file)) {
        if downloads {
            s.import_list(list.clone());
        } else if !verifier {
            s.warn("Open Downloads to import a list of songs.");
        }
    }
}

fn top_bar(s: &mut App, ui: &mut Ui<'_>) {
    let p = pal();
    let mac = cfg!(target_os = "macos");
    if mac {
        traffic_lights::place(theme::TOP_BAR);
    }
    let inset = if mac { ui.title_bar_insets().left.max(72.0) } else { 0.0 };
    // Window buttons sit 12 px from the window's edge, as in Winc.
    let edge = 12.0;
    let layout = if mac { chrome::Layout { left: Vec::new(), right: Vec::new() } } else { chrome::layout() };
    let covered = s.player_full && s.player.is_some();
    // The name gives way to the pages in a narrow window.
    let named = ui.window_size().0 >= 900.0;
    let pl = if layout.left.is_empty() { 10.0 + inset } else { edge };
    let pr = if layout.right.is_empty() { 10.0 } else { edge };
    ui.row().w_fill().h(theme::TOP_BAR).pl(pl).pr(pr).gap(8).items_center().drag_window().children(|ui| {
        if !layout.left.is_empty() {
            chrome::buttons(ui, &layout.left);
            ui.row().w(4.0).children(|_| {});
        }
        // The opening brings them here itself.
        let coming = s.shell.intro.as_ref().is_some_and(intro::Intro::has_logo);
        ui.row().gap(intro::GAP).items_center().opacity(if coming { 0.0 } else { 1.0 }).children(|ui| {
            let logo = ui.row().size(intro::LOGO, intro::LOGO).center().children_with_response(|ui| {
                if !kit::logo(ui, s.logo.as_ref(), intro::LOGO) {
                    kit::icon(ui, icons::NARUTOMAKI, 30.0, p.accent);
                }
            });
            if named {
                let name = ui.row().items_center().children_with_response(|ui| kit::display(ui, "NuudlTunes", intro::TITLE, p.text));
                s.shell.mark = Some((logo.1.rect(), name.1.rect()));
            } else {
                s.shell.mark = None;
            }
        });
        let mut taken = None;
        ui.row().gap(2).items_center().children(|ui| {
            let modifier = if mac { "⌥" } else { "Alt+" };
            for (step, key, glyph, label, arrow) in [
                (Step::Back, "go-back", icons::CHEVRON_LEFT, "Back", "←"),
                (Step::Next, "go-next", icons::CHEVRON_RIGHT, "Next", "→"),
            ] {
                if kit::icon_button_if(ui, key, glyph, &format!("{label} ({modifier}{arrow})"), p.text_muted, s.can_step(step)).clicked() {
                    taken = Some(step);
                }
            }
        });
        if let Some(step) = taken {
            s.step(step);
        }
        if covered {
            ui.text("Now Playing").text_color(p.text_muted);
            ui.spacer();
        } else {
            navigation(s, ui);
        }
        chrome::buttons(ui, &layout.right);
    });
}

/// The pages of the top bar: those for music by name, the others by icon at its end.
fn navigation(s: &mut App, ui: &mut Ui<'_>) {
    let p = pal();
    let active = s.downloads().filter(|j| !j.is_finished()).count();
    let artists = s.settings.saved.artists.len();
    let modifier = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
    let mut current = s.page;
    // Only the noodle marks the open page.
    ui.row().h_fill().gap(14).items_center().children(|ui| {
        // The width of each name is that of its bold letters, so opening a page moves nothing.
        for (page, key, label, digit, count, name) in [
            (Page::Catalog, "nav-catalog", "Browse", "2", 0, 57.0),
            (Page::Library, "nav-library", "Library", "3", s.history.len(), 57.0),
            (Page::Artists, "nav-artists", "Artists", "7", artists, 56.0),
            (Page::Downloads, "nav-downloads", "Downloads", "1", active, 86.0),
        ] {
            let on = current == page;
            let badge = (count > 0).then(|| count.to_string());
            let line = name + badge.as_ref().map_or(0.0, |badge| badge.len() as f32 * 8.0 + 16.0);
            // The room for a count is kept by the link even without one.
            let width = line + if badge.is_some() { 16.0 } else { 24.0 };
            let theme = cpui::Theme { muted: p.card, foreground: if on { p.text } else { p.text_muted }, muted_foreground: if on { p.accent } else { p.text_dim }, font_size: 15.0, ..ui.theme() };
            ui.column().w(width).h_fill().justify_center().font_weight(cpui::FontWeight(if on { 700 } else { 500 })).children(|ui| {
                ui.with_theme(theme, |ui| {
                    let response = kit::keyed(ui, key, |ui| {
                        let mut item = ui.sidebar_item(&mut current, page, label);
                        if let Some(badge) = &badge {
                            item = item.badge(badge);
                        }
                        let response = item.response();
                        kit::tip(ui, &response, format!("{label} ({modifier}{digit})"));
                        response
                    });
                    if response.clicked() && page == s.page {
                        s.dismiss_page_overlays();
                        s.catalog.shelf.open = false;
                    }
                });
                if on {
                    let noodle = icons::noodle(ui, line, 8.0, p.accent);
                    ui.row().absolute().left(8).bottom(5).size(line, 8).children(|ui| {
                        ui.image(&noodle).size(line, 8);
                    });
                }
            });
        }
    });
    ui.spacer();
    ui.row().gap(2).items_center().children(|ui| {
        for (page, key, glyph, label, digit) in [
            (Page::Extensions, "nav-extensions", icons::PUZZLE, "Extensions", "4"),
            (Page::FlacChecker, "nav-verifier", icons::ACTIVITY, "Verifier", "6"),
            (Page::Settings, "nav-settings", icons::SETTINGS, "Settings", "5"),
        ] {
            let on = current == page;
            // The link lies over the icon, its own label unseen, so the whole square is pressed.
            let link = cpui::Theme { muted: p.card.alpha(0.0), foreground: p.card.alpha(0.0), font_size: 1.0, row_height: 36.0, ..ui.theme() };
            let response = ui.row().size(36, 36).center().rounded(theme::RADIUS_ROW).hover(|st| st.bg(p.press)).children(|ui| {
                kit::icon(ui, glyph, 18.0, if on { p.accent } else { p.text_muted });
                ui.row().absolute().inset(0).children(|ui| ui.with_theme(link, |ui| kit::keyed(ui, key, |ui| ui.sidebar_item(&mut current, page, label).response())))
            });
            kit::tip(ui, &response, format!("{label} ({modifier}{digit})"));
            if response.clicked() && on {
                s.dismiss_page_overlays();
            }
        }
    });
    if current != s.page {
        go(s, current);
    }
}

pub(crate) fn open_url(s: &mut App, tx: &mut Tx, url: &str) {
    if let Err(error) = tx.open_url(url) {
        s.error(format!("Could not open website: {error}"));
    }
}

fn main_island(s: &mut App, ui: &mut Ui<'_>, tx: &mut Tx) {
    let p = pal();
    ui.stack().fill().children(|ui| {
        ui.column().fill().bg(p.card).rounded(theme::RADIUS_ISLAND).overflow_hidden().children(|ui| {
            ui.row().fill().children(|ui| {
                ui.column().fill().children(|ui| match s.page {
                    Page::Downloads => downloads::page(s, ui, tx),
                    Page::Catalog => catalog::page(s, ui, tx),
                    Page::Library => library::page(s, ui, tx),
                    Page::Extensions => extensions::page(s, ui, tx),
                    Page::Settings => settings::page(s, ui, tx),
                    Page::Artists => catalog::artists::page(s, ui),
                    Page::FlacChecker => checker::page(s, ui, tx),
                });
                if s.player.is_some() && s.player_queue {
                    now_playing::side_queue(s, ui);
                }
            });
            if s.player.is_some() {
                now_playing::bar(s, ui);
            }
        });
        toasts(s, ui);
    });
}

fn toasts(s: &mut App, ui: &mut Ui<'_>) {
    let notes: Vec<(&'static str, String, NotificationKind, bool)> = [
        s.notice.as_ref().map(|n| ("notice", n.message.clone(), n.kind, false)),
        s.info.as_ref().map(|n| ("info", n.message.clone(), n.kind, s.undo.is_some())),
    ]
    .into_iter()
    .flatten()
    .collect();
    if notes.is_empty() {
        return;
    }
    ui.column().absolute().right(14).bottom(if s.player_full && s.player.is_some() { 118 } else if s.player.is_some() { 88 } else { 14 }).w(360).gap(8).children(|ui| {
        for (key, message, kind, undo) in notes {
            let response = toast(ui, key, &message, kind, undo, s);
            let hovered = response.hovered();
            if key == "notice" {
                s.notice_hovered = hovered;
            } else {
                s.info_hovered = hovered;
            }
        }
    });
}

fn toast(ui: &mut Ui<'_>, key: &str, message: &str, kind: NotificationKind, undo: bool, s: &mut App) -> cpui::Response {
    let p = pal();
    let (tone, glyph, name) = match kind {
        NotificationKind::Success => (Tone::Success, icons::CIRCLE_CHECK, "Success"),
        NotificationKind::Warning => (Tone::Warning, icons::TRIANGLE_ALERT, "Warning"),
        NotificationKind::Error => (Tone::Error, icons::CIRCLE_X, "Error"),
    };
    ui.key(key, |ui| {
        let (_, response) = ui
            .row()
            .w_fill()
            .px(12)
            .py(10)
            .gap(10)
            .items_center()
            .bg(p.popup)
            .border(1, p.border)
            .rounded(theme::RADIUS_GROUP)
            .shadow(16, 4, cpui::Color::hex(0).alpha(if p.dark { 0.45 } else { 0.14 }))
            .children_with_response(|ui| {
                kit::alert(ui, format_args!("{name}: {message}"));
                kit::icon(ui, glyph, 16.0, tone.color());
                ui.text(message).w_fill().text_color(p.text);
                if undo && kit::button(ui, "undo", "Undo", None, Variant::Outline).clicked() {
                    s.undo_last();
                }
                if kit::icon_button(ui, "dismiss", icons::X, "Dismiss").clicked() {
                    if key == "notice" {
                        s.notice = None;
                        s.notice_hovered = false;
                    } else {
                        s.info_hovered = false;
                        s.dismiss_info();
                    }
                }
            });
        response
    })
}

/// "850 MB", "3.42 GB" or "218 GB": two decimals only while they matter.
fn size_label(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    match mb {
        ..1024.0 => format!("{mb:.0} MB"),
        ..102_400.0 => format!("{:.2} GB", mb / 1024.0),
        ..1_048_576.0 => format!("{:.0} GB", mb / 1024.0),
        _ => format!("{:.2} TB", mb / 1_048_576.0),
    }
}

/// The space the Library's audio files take, its tracks, and the free space beside them; each
/// size shows once it has been looked up.
pub(super) fn library_storage(s: &App) -> String {
    let count = s.history.len();
    let known = s.loaded && (!s.library_files.is_empty() || s.history.is_empty());
    let used = known.then(|| size_label(s.library_files.values().map(|info| info.size).sum()));
    let tracks = format!("{count} Track{}", if count == 1 { "" } else { "s" });
    let free = s.free_space.map(|free| format!("{} Free", size_label(free)));
    [used, s.loaded.then_some(tracks), free].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// The Library's storage on the left, the app's version on the right.
fn status_bar(s: &mut App, ui: &mut Ui<'_>) {
    let p = pal();
    ui.row().w_fill().h(theme::STATUS_BAR).px(12).gap(16).items_center().text_sm().children(|ui| {
        let sizes = library_storage(s);
        if !sizes.is_empty() {
            let (_, storage) = ui.key("library-storage", |ui| {
                ui.row().gap(6).items_center().children_with_response(|ui| {
                    kit::icon(ui, icons::HARD_DRIVE, 13.0, p.text_muted);
                    ui.text(&sizes).tabular_nums(true).text_color(p.text_muted);
                })
            });
            crate::ui::kit::tip(ui, &storage, "Library Storage");
        }
        ui.spacer();
        if let Some(label) = update::label(s)
            && kit::keyed(ui, "status-update", |ui| ui.button(label).link().small().response()).clicked()
        {
            s.open_update();
        }
        let label = if s.checking_app_update { "Checking…".to_owned() } else { format!("v{}", env!("CARGO_PKG_VERSION")) };
        let check = kit::keyed(ui, "sidebar-version", |ui| {
            let area = ui.row().h(20).px(6).rounded(theme::RADIUS_ROW).items_center().hover(|st| st.bg(p.press));
            kit::press(area, As::Button, theme::RADIUS_ROW, format_args!("Check for NuudlTunes Updates ({label})"), |ui| {
                ui.text(&label).text_color(p.text_muted);
            })
        });
        crate::ui::kit::tip(ui, &check, "Check for NuudlTunes Updates");
        if check.clicked() {
            s.recheck_app_update();
        }
    });
}

fn drop_overlay(ui: &mut Ui<'_>, glyph: Lucide, title: &str, detail: &str) {
    let p = pal();
    // Over an open dialog too.
    ui.overlay(Place::Fill).p(18).bg(p.scrim).children(|ui| {
        ui.column().fill().center().gap(8).rounded(theme::RADIUS_ISLAND).bg(p.popup).border(2, p.accent).border_dashed().children(|ui| {
            kit::emblem(ui, Some(glyph), p.group, p.accent);
            ui.text(title).text_size(15).font_semibold().text_color(p.text);
            ui.text(detail).text_sm().text_color(p.text_muted);
        });
    });
}

fn exit_dialog(s: &mut App, ui: &mut Ui<'_>, tx: &mut Tx) {
    const KEY: &str = "exit";
    let open = s.confirm_action == Some(ConfirmAction::Exit);
    kit::sync_dialog(ui, KEY, open);
    // A queue that cannot be saved is not to be left out of sight.
    let hides = s.queue_error.is_none();
    let (mut stay, mut exit, mut hide) = (false, false, false);
    let (title, detail) = if hides {
        ("NuudlTunes isn't done yet", "It can go on in the background, in the tray by the clock. If you exit, unfinished downloads stay in the queue, and some start over.")
    } else {
        ("Save queue and exit?", "Unfinished downloads stay in the queue, and some start over.")
    };
    ui.dialog(KEY).title(title).children(|ui| {
        ui.column().w_fill().gap(16).children(|ui| {
            ui.text(detail).w_fill().text_sm().text_color(pal().text_muted);
            ui.row().w_fill().gap(8).justify_end().children(|ui| {
                stay = kit::button(ui, "exit-stay", "Keep App Open", None, Variant::Outline).clicked();
                exit = kit::button(ui, "exit-save", "Save and Exit", None, if hides { Variant::Outline } else { Variant::Primary }).clicked();
                hide = hides && kit::button(ui, "exit-hide", "Run in Background", None, Variant::Primary).clicked();
            });
        });
    });
    if !open {
        return;
    }
    if exit {
        s.confirm_action = None;
        if s.link.is_none() {
            return;
        }
        match s.save_queue_before_exit() {
            Ok(()) => tx.close_window(),
            Err(error) => s.error(format!("Could not save the queue: {error}")),
        }
    } else if hide {
        s.confirm_action = None;
        tray::hide(s);
    } else if stay || ui.dialog_dismissed(KEY) {
        s.confirm_action = None;
    }
}

#[cfg(test)]
mod tests;
