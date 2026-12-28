//! The opening of the app: a noodle comes in as a sound wave, rolls itself up into the
//! swirl of the fish cake, which rolls aside for the name, and both take their place in the top
//! bar as a noodle's edge uncovers the window. Until that is in front, the noodle plays on. A click,
//! Escape, Enter or Space skips it.

use super::theme::Palette;
use crate::app::App;
use cpui::{Color, FillRule, Font, FontKind, Key, LineCap, LineJoin, Painter, Path, Place, Rect, StrokeStyle, Ui};
use std::f32::consts::{PI, TAU};
use std::time::Duration;

const NAME: &str = "NuudlTunes";

/// When each part begins and ends, in seconds.
const ENTER: (f32, f32) = (0.1, 0.6);
const BEATS: (f32, f32) = (0.34, 0.74);
const ROLL: (f32, f32) = (1.05, 1.95);
const POP: f32 = 1.84;
const SLIDE: (f32, f32) = (2.25, 2.85);
const LETTERS: f32 = 2.4;
const STAGGER: f32 = 0.035;
/// From here on the window draws beneath, in the pause, so its first frame holds nothing up.
const UNDER: f32 = 3.1;
const UNCOVER: (f32, f32) = (3.4, 4.0);

/// The app's icon, of 1024 units: a spiral of radius `IN + OUT * angle`, on a cake with 13 lobes.
/// `assets/appicon.svg` has the same shapes.
const IN: f32 = 35.278;
const OUT: f32 = 18.557;
const SWIRL: (f32, f32) = (-0.5, 14.265_5);
const NOODLE: f32 = 82.0;
const CAKE: f32 = 444.0;
const LOBES: (f32, f32) = (13.0, 26.0);
const RIM: f32 = 40.0;
const PINK: Color = Color::hex(0xf0447f);
const DOUGH: Color = Color::hex(0xfff4ec);
const CRUST: Color = Color::hex(0x2a0f1c);

/// The logo and the name in the top bar: their size, and the gap between them.
pub(super) const LOGO: f32 = 32.0;
pub(super) const TITLE: f32 = 17.0;
pub(super) const GAP: f32 = 9.0;

/// Until the window is in front, the noodle plays on here, for so long at most.
const WAIT: f32 = 0.95;
const PATIENCE: f32 = 30.0;
/// The time between beats, which go on while it waits.
const BEAT: f32 = 0.4;
/// A click or a key this soon was not meant for the opening.
const SKIPPABLE: f32 = 0.5;
/// How much has to have played in front to have been seen.
const ENOUGH: f32 = 1.5;

/// What became of the opening at a start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Played {
    /// It has not played yet.
    #[default]
    Never,
    /// It played while another window was in front, so it plays again at the next start.
    Unseen,
    Skipped,
    Through,
}

impl Played {
    const ALL: [Played; 4] = [Played::Never, Played::Unseen, Played::Skipped, Played::Through];

    pub fn key(self) -> &'static str {
        match self {
            Played::Never => "never",
            Played::Unseen => "unseen",
            Played::Skipped => "skipped",
            Played::Through => "through",
        }
    }

    pub fn from_key(key: &str) -> Played {
        Played::ALL.into_iter().find(|played| played.key() == key).unwrap_or_default()
    }

    fn was_seen(self) -> bool {
        matches!(self, Played::Skipped | Played::Through)
    }
}

/// How far the opening is.
pub(super) struct Intro {
    at: f32,
    /// The time of the last frame.
    clock: Option<Duration>,
    /// Whether it opens the app, rather than being played from the settings.
    start: bool,
    /// How long it has waited for the window to be in front, and whether that is over.
    waited: f32,
    ready: bool,
    /// How long it has played since then, and how much of that in front.
    played: f32,
    seen: f32,
    /// When it was skipped: what shows then fades as the window is uncovered.
    skipped: Option<f32>,
    /// For pictures of a moment.
    held: bool,
}

impl Intro {
    fn new(start: bool) -> Intro {
        Intro { at: 0.0, clock: None, start, waited: 0.0, ready: false, played: 0.0, seen: 0.0, skipped: None, held: false }
    }

    /// Moves on by `step` seconds in a window that is in front or not, and with the user asking
    /// for it to end or not.
    fn go(&mut self, step: f32, front: bool, asked: bool) {
        if self.held {
            return;
        }
        // The click that brings the window to the front is no wish to skip.
        self.ready |= front || asked || self.waited >= PATIENCE;
        if self.ready {
            if asked && self.played >= SKIPPABLE && self.uncovered() == 0.0 && self.skipped.is_none() {
                self.skipped = Some(self.at);
            }
            self.at += step;
            self.played += step;
            self.seen += if front { step } else { 0.0 };
        } else {
            let on = step.min((WAIT - self.at).max(0.0));
            self.at += on;
            self.waited += step - on;
        }
    }

    fn ended(&self) -> Option<Played> {
        (self.uncovered() >= 1.0).then_some(if self.skipped.is_some() {
            Played::Skipped
        } else if self.seen >= ENOUGH {
            Played::Through
        } else {
            Played::Unseen
        })
    }

    /// How much of the window is uncovered.
    fn uncovered(&self) -> f32 {
        let from = self.skipped.unwrap_or(UNCOVER.0);
        span(self.at, from, from + UNCOVER.1 - UNCOVER.0)
    }

    /// Whether nothing of the window shows, nor is about to.
    pub(super) fn covers(&self) -> bool {
        self.skipped.is_none() && self.at < UNDER
    }

    /// Whether the logo is on its way to the top bar, which then keeps its place free.
    pub(super) fn has_logo(&self) -> bool {
        self.skipped.is_none()
    }
}

/// Has the opening play, unless the user wants it only once and has seen it.
pub fn start(s: &mut App) {
    // In the user's colours, which are read again with everything else.
    let settings = crate::store::load_settings(&s.paths);
    s.settings.theme = settings.theme;
    s.settings.theme_preset = settings.theme_preset;
    s.settings.intro = settings.intro;
    s.settings.intro_always = settings.intro_always;
    started(s);
}

/// The same with the settings at hand.
pub(super) fn started(s: &mut App) {
    if s.settings.intro_always || !s.settings.intro.was_seen() {
        s.shell.intro = Some(Intro::new(true));
    }
}

pub(super) fn play(s: &mut App) {
    s.shell.intro = Some(Intro::new(false));
}

/// Holds the opening at a moment, for a picture.
pub fn hold(s: &mut App, at: f32) {
    s.shell.intro = Some(Intro { at, held: true, ..Intro::new(false) });
}

/// Moves the opening on with a frame, and ends it.
pub(super) fn tick(s: &mut App, ui: &mut Ui<'_>) {
    if let Some(intro) = &mut s.shell.intro {
        let now = ui.elapsed();
        // A slow frame, or a while without any, is not to swallow a part.
        let step = intro.clock.map_or(0.0, |last| now.saturating_sub(last).as_secs_f32().min(0.05));
        intro.clock = Some(now);
        let input = ui.input();
        let asked = input.pressed || input.keys.iter().any(|key| matches!(key, Key::Escape | Key::Enter | Key::Space));
        intro.go(step, ui.window_focused(), asked);
        // A question comes first.
        let ended = intro.ended().or(s.confirm_action.is_some().then_some(Played::Unseen));
        if let Some(played) = ended {
            if intro.start {
                s.shell.intro_ended = Some(played);
            }
            s.shell.intro = None;
        } else {
            ui.request_repaint();
        }
    }
    // Not before the settings were read, which this would write over.
    if s.loaded && let Some(played) = s.shell.intro_ended.take() && !s.settings.intro.was_seen() {
        s.settings.intro = played;
        s.save_settings();
    }
}

/// Draws the opening over everything.
pub(super) fn draw(s: &App, ui: &mut Ui<'_>, palette: &Palette) {
    let Some(intro) = &s.shell.intro else { return };
    let (w, h) = ui.window_size();
    let title = title(TITLE);
    let width = ui.font_system().measure(title, NAME);
    let line = |size: f32| {
        let metrics = ui.font_system().metrics(self::title(size));
        metrics.ascent + metrics.descent
    };
    let lines = (line(100.0) / 100.0, line(TITLE));
    let scene = Scene { t: intro.skipped.unwrap_or(intro.at), waited: intro.waited, w, h, width, line: lines, places: s.shell.mark, text: palette.text };
    let (uncovered, at, skipped) = (intro.uncovered(), intro.at, intro.skipped);
    let cover = palette.frame;
    ui.overlay(Place::Fill).children(|ui| {
        ui.canvas(w, h).aria_label(NAME).paint(|p| {
            curtain(p, (w, h), cover, uncovered, at);
            match skipped {
                None => scene.draw(p, uncovered, 1.0),
                Some(from) => scene.draw(p, 0.0, 1.0 - span(at, from, from + 0.18)),
            }
        });
    });
}

/// The cover, drawn up by a noodle at its lower edge.
fn curtain(p: &mut Painter<'_>, (w, h): (f32, f32), cover: Color, uncovered: f32, t: f32) {
    if uncovered <= 0.0 {
        p.rect(Rect::new(0.0, 0.0, w, h), cover);
        return;
    }
    let edge = mix(h + 30.0, -30.0, in_out(uncovered));
    let y = |x: f32| edge + 11.0 * (x * TAU / 78.0 + t * 9.0).sin();
    let mut noodle = Path::new();
    noodle.move_to(-12.0, y(-12.0));
    let mut area = Path::new();
    area.move_to(-12.0, -40.0).line_to(-12.0, y(-12.0));
    let mut x = -12.0;
    while x < w + 12.0 {
        x += 4.0;
        noodle.line_to(x, y(x));
        area.line_to(x, y(x));
    }
    area.line_to(x, -40.0).close();
    p.fill_path(&area, FillRule::NonZero, cover);
    p.stroke_path(&noodle, noodle_style(10.0), PINK);
}

/// What the moment `t` looks like in a window of `w` by `h`.
struct Scene {
    t: f32,
    /// How long the noodle played on, waiting.
    waited: f32,
    w: f32,
    h: f32,
    /// The width of the name in the top bar.
    width: f32,
    /// The height of a line of the name: per unit of its size, and in the top bar.
    line: (f32, f32),
    /// Where the top bar has the logo and the name.
    places: Option<(Rect, Rect)>,
    text: Color,
}

/// Where the logo is, how large, and how it is turned.
#[derive(Clone, Copy)]
struct Pose {
    x: f32,
    y: f32,
    size: f32,
    turn: f32,
}

impl Scene {
    fn draw(&self, p: &mut Painter<'_>, flown: f32, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let t = self.t;
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        let large = (self.w * 0.24).min(self.h * 0.42).min(340.0);
        if t < ROLL.1 {
            let (noodle, pose) = self.roll(large);
            if t >= POP {
                cake(p, pose, t - POP, alpha);
            }
            p.stroke_path(&noodle, noodle_style(NOODLE * large / 1024.0), PINK.alpha(alpha));
            return;
        }

        // Side by side as in the top bar, only larger.
        let zoom = (large * 0.62 / LOGO).min(self.w * 0.7 / (LOGO + GAP + self.width));
        let left = cx - (LOGO + GAP + self.width) * zoom / 2.0;
        let rolls = |t: f32| {
            let slide = in_out(span(t, SLIDE.0, SLIDE.1));
            Pose {
                x: mix(cx, left + LOGO * zoom / 2.0, slide),
                y: cy,
                size: mix(large, LOGO * zoom, slide),
                // Rolls to the left once around, and ends as the icon has it.
                turn: mix(turned(SWIRL.1), -3.0 * TAU, slide),
            }
        };
        let mut pose = rolls(t);
        let mut name = Rect::new(left + (LOGO + GAP) * zoom, cy - self.line.0 * TITLE * zoom / 2.0, self.width * zoom, TITLE * zoom);
        if let Some((logo, title)) = self.places {
            let fly = in_out(flown);
            pose.x = mix(pose.x, logo.x + logo.w / 2.0, fly);
            pose.y = mix(pose.y, logo.y + logo.h / 2.0, fly);
            pose.size = mix(pose.size, logo.w, fly);
            name = Rect::new(mix(name.x, title.x, fly), mix(name.y, title.y + (title.h - self.line.1) / 2.0, fly), 0.0, mix(name.h, TITLE, fly));
        }
        let font = title(name.h);
        if flown > 0.0 {
            p.text(font, (name.x, name.y), NAME, self.text.alpha(alpha));
        } else {
            for (n, (at, letter)) in NAME.char_indices().enumerate() {
                let x = name.x + p.measure(font, &NAME[..at]);
                // Not before the cake has rolled off its place.
                let free = (0..=36).map(|step| mix(SLIDE.0, SLIDE.1, step as f32 / 36.0)).find(|t| rolls(*t).x <= x);
                let since = t - (LETTERS + n as f32 * STAGGER).max(free.unwrap_or(SLIDE.1));
                if since > 0.0 {
                    let y = name.y + name.h * 0.55 * settle(since, 9.0, 15.0);
                    p.text(font, (x, y), letter, self.text.alpha(alpha * (since / 0.1).min(1.0)));
                }
            }
        }
        cake(p, pose, t - POP, alpha);
        let mut noodle = Path::new();
        swirl(&mut noodle, pose, SWIRL.1, true);
        p.stroke_path(&noodle, noodle_style(NOODLE * pose.size / 1024.0), PINK.alpha(alpha));
    }

    /// The noodle on its way in and while it rolls up, and the logo it becomes.
    fn roll(&self, size: f32) -> (Path, Pose) {
        let t = self.t;
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        let unit = size / 1024.0;
        // It is rolled up from its right end, at the pace of its length.
        let length = length(SWIRL.1) * unit;
        let start = (length * 0.75).min(self.w * 0.36);
        let rolled = length * in_out(span(t, ROLL.0, ROLL.1));
        let outer = angle(rolled / unit);
        // It rolls along until it is in the middle, and pulls in the rest there.
        let soft = |d: f32| (d + d.hypot(26.0)) / 2.0;
        let x = cx + soft(start - rolled) - soft(start - length) * rolled / length;
        let touch = |outer: f32| {
            let (radius, at) = ((IN + OUT * outer) * unit, outer + turned(outer));
            (radius * at.cos(), radius * at.sin())
        };
        let ground = cy + touch(SWIRL.1).1 * in_out(span(t, 0.85, 1.35));
        let pose = Pose { x, y: ground - touch(outer).1, size, turn: turned(outer) };
        let end = (x + touch(outer).0, ground);

        let head = mix(-60.0, end.0, out(span(t, ENTER.0, ENTER.1)));
        let tail = mix(-60.0, end.0, span(t, mix(ROLL.0, ROLL.1, 0.45), ROLL.1).powi(3));
        // The song's own time, which goes on while the rest waits.
        let sung = t + self.waited;
        let last = ((BEATS.1 + self.waited - BEATS.0) / BEAT + 0.01).floor();
        let beat: f32 = (0..6)
            .map(|back| sung - (BEATS.0 + (last - back as f32) * BEAT))
            .filter(|since| (0.0..sung - BEATS.0 + 0.001).contains(since))
            .map(|since| (since / 0.05).min(1.0) * (-since * 4.5).exp())
            .sum();
        let loud = (0.22 + beat) * mix(1.0, 0.3, span(t, 0.95, 1.4)) * (self.h * 0.17).min(130.0);
        let wave = size * 0.3;
        let y = |x: f32| {
            let near = span(head - x, 0.0, wave * 1.6);
            let along = x - sung * 210.0;
            // Loud and quiet places pass by, as in a song.
            let song = 0.25 + 0.75 * ((along / wave * 0.83).sin() * (along / wave * 1.37 + 0.6).sin()).hypot(0.2);
            ground + loud * song * near * near * (3.0 - 2.0 * near) * (x / wave * TAU + sung * 5.0).sin()
        };
        let mut noodle = Path::new();
        noodle.move_to(tail, y(tail));
        let mut x = tail;
        while x + 3.0 < head {
            x += 3.0;
            noodle.line_to(x, y(x));
        }
        noodle.line_to(head, ground);
        if rolled > 0.0 {
            swirl(&mut noodle, pose, outer, false);
        }
        (noodle, pose)
    }
}

/// Adds the spiral of the logo from its outer end at `outer` to its middle.
fn swirl(path: &mut Path, pose: Pose, outer: f32, first: bool) {
    let steps = ((outer - SWIRL.0) / 0.07).ceil().max(1.0) as usize;
    for step in 0..=steps {
        let angle = mix(outer, SWIRL.0, step as f32 / steps as f32);
        let radius = (IN + OUT * angle) * pose.size / 1024.0;
        let (sin, cos) = (angle + pose.turn).sin_cos();
        let (x, y) = (pose.x + radius * cos, pose.y + radius * sin);
        if step == 0 && first {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
}

/// The fish cake behind the swirl, `since` seconds after it popped up.
fn cake(p: &mut Painter<'_>, pose: Pose, since: f32, alpha: f32) {
    let unit = pose.size / 1024.0;
    let radius = CAKE * (1.0 - 0.36 * settle(since, 9.0, 14.0)) * unit;
    let lobes = LOBES.1 * (1.0 - settle(since, 5.0, 17.0)) * unit;
    let mut rim = Path::new();
    let steps = 260;
    for step in 0..steps {
        let angle = step as f32 / steps as f32 * TAU;
        let radius = radius + lobes * (LOBES.0 * angle).cos();
        let (sin, cos) = (angle + pose.turn).sin_cos();
        let (x, y) = (pose.x + radius * cos, pose.y + radius * sin);
        if step == 0 {
            rim.move_to(x, y);
        } else {
            rim.line_to(x, y);
        }
    }
    rim.close();
    let alpha = alpha * (since / 0.08).clamp(0.0, 1.0);
    p.fill_path(&rim, FillRule::NonZero, DOUGH.alpha(alpha));
    p.stroke_path(&rim, StrokeStyle::new(RIM * unit).join(LineJoin::Round), CRUST.alpha(alpha));
}

/// How the swirl is turned for its outer end at `outer` to lie flat on the ground, to the left.
fn turned(outer: f32) -> f32 {
    PI - outer - (IN + OUT * outer).atan2(OUT)
}

/// The length of the swirl up to `outer`, and the reverse.
fn length(outer: f32) -> f32 {
    let from = SWIRL.0;
    IN * (outer - from) + OUT * (outer * outer - from * from) / 2.0
}

fn angle(length: f32) -> f32 {
    let from = SWIRL.0;
    let c = length + IN * from + OUT * from * from / 2.0;
    ((IN * IN + 2.0 * OUT * c).sqrt() - IN) / OUT
}

fn title(size: f32) -> Font {
    let mut font = Font::ui(size);
    font.kind = FontKind::Custom(0);
    font
}

fn noodle_style(width: f32) -> StrokeStyle<'static> {
    StrokeStyle::new(width).cap(LineCap::Round).join(LineJoin::Round)
}

fn mix(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

/// How much of the time from `from` to `to` has gone by at `t`.
fn span(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}

fn in_out(part: f32) -> f32 {
    if part < 0.5 { 4.0 * part * part * part } else { 1.0 - (2.0 - 2.0 * part).powi(3) / 2.0 }
}

fn out(part: f32) -> f32 {
    1.0 - (1.0 - part).powi(3)
}

/// From 1 to 0 with a swing past it.
fn settle(since: f32, damping: f32, swing: f32) -> f32 {
    let since = since.max(0.0);
    (-damping * since).exp() * (swing * since).cos()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use crate::ui::tests::support::{click_key, harness, has_key};
    use cpui_test::{Harness, Role};

    fn seconds(harness: &mut Harness<App>, seconds: f32) {
        harness.advance(Duration::from_secs_f32(seconds));
    }

    /// The first start, in front or behind another window.
    fn starting(front: bool) -> Harness<App> {
        let mut harness = harness(fixtures::queue);
        harness.app.loaded = true;
        harness.ctx.set_window_focused(front);
        started(&mut harness.app);
        harness.frame();
        harness
    }

    #[test]
    fn it_plays_through_and_leaves_the_window_as_it_was() {
        let mut harness = starting(true);
        seconds(&mut harness, 2.0);
        assert!(!has_key(&mut harness, "nav-library"), "nothing beneath is in reach");
        seconds(&mut harness, 1.3);
        assert!(harness.app.shell.opening() && has_key(&mut harness, "nav-library"));
        seconds(&mut harness, 1.0);
        assert!(!harness.app.shell.opening());
        assert_eq!(harness.app.settings.intro, Played::Through);
        click_key(&mut harness, "nav-library");
        assert!(harness.app.page == crate::app::Page::Library);
    }

    #[test]
    fn a_click_or_a_key_skips_it() {
        for key in [None, Some(Key::Escape), Some(Key::Enter), Some(Key::Space)] {
            let mut harness = starting(true);
            seconds(&mut harness, 0.8);
            match key {
                Some(key) => harness.key(key),
                None => harness.click_at((300.0, 300.0)),
            };
            seconds(&mut harness, 0.1);
            assert!(harness.app.shell.opening(), "it is uncovered, not cut");
            seconds(&mut harness, 0.7);
            assert!(!harness.app.shell.opening());
            assert_eq!(harness.app.settings.intro, Played::Skipped);
        }
    }

    #[test]
    fn what_was_not_meant_for_it_does_not_skip_it() {
        let mut harness = starting(true);
        seconds(&mut harness, 0.2);
        // The rest of a double click, or the Enter that started the app.
        harness.click_at((300.0, 300.0));
        harness.key(Key::Enter);
        seconds(&mut harness, 1.0);
        harness.key(Key::Down);
        harness.type_text("a");
        seconds(&mut harness, 1.0);
        assert!(harness.app.shell.opening());
        seconds(&mut harness, 2.5);
        assert_eq!(harness.app.settings.intro, Played::Through);
    }

    #[test]
    fn it_waits_for_the_window_to_be_in_front() {
        let mut harness = starting(false);
        seconds(&mut harness, 12.0);
        let intro = harness.app.shell.intro.as_ref().unwrap();
        assert!((intro.at - WAIT).abs() < 0.001 && intro.waited > 10.0);
        // The click that brings it there is no wish to skip.
        harness.ctx.set_window_focused(true);
        harness.click_at((300.0, 300.0));
        seconds(&mut harness, 2.0);
        assert!(harness.app.shell.opening() && harness.app.shell.intro.as_ref().unwrap().skipped.is_none());
        seconds(&mut harness, 1.5);
        assert!(!harness.app.shell.opening());
        assert_eq!(harness.app.settings.intro, Played::Through);
    }

    #[test]
    fn what_nobody_saw_plays_again_at_the_next_start() {
        let mut harness = starting(false);
        seconds(&mut harness, PATIENCE + 5.0);
        assert!(!harness.app.shell.opening(), "it does not wait for ever");
        assert_eq!(harness.app.settings.intro, Played::Unseen);
        started(&mut harness.app);
        assert!(harness.app.shell.opening());
    }

    #[test]
    fn it_plays_at_the_first_start_or_at_every_one() {
        let home = tempfile::tempdir().unwrap();
        let mut app = fixtures::app();
        app.paths.root = home.path().into();
        start(&mut app);
        assert!(app.shell.opening());
        for (saved, plays) in [
            (r#"{"intro":"through"}"#, true),
            (r#"{"intro":"through","intro_every_start":true}"#, true),
            (r#"{"intro":"through","intro_every_start":false}"#, false),
            (r#"{"intro":"skipped","intro_every_start":false}"#, false),
            (r#"{"intro":"unseen","intro_every_start":false}"#, true),
            // As 1.7.0 has it, where it was off unless one turned it on.
            (r#"{"intro":"through","intro_always":false}"#, true),
            // As 1.5.0 has it, which counted what nobody saw.
            (r#"{"theme":"light","intro_seen":true}"#, true),
        ] {
            std::fs::write(home.path().join("settings.json"), saved).unwrap();
            app.shell.intro = None;
            start(&mut app);
            assert_eq!(app.shell.opening(), plays, "{saved}");
        }
        assert!(app.settings.theme == crate::store::Theme::Light, "in the user's colours");
        for played in Played::ALL {
            assert_eq!(Played::from_key(played.key()), played);
        }
    }

    #[test]
    fn playing_it_from_the_settings_is_no_start() {
        let mut harness = harness(fixtures::queue);
        harness.app.loaded = true;
        play(&mut harness.app);
        seconds(&mut harness, 5.0);
        assert!(!harness.app.shell.opening());
        assert_eq!(harness.app.settings.intro, Played::Never);
    }

    #[test]
    fn it_is_not_marked_as_seen_over_settings_that_are_not_read_yet() {
        let mut harness = starting(true);
        harness.app.loaded = false;
        seconds(&mut harness, 5.0);
        assert!(!harness.app.shell.opening());
        assert_eq!(harness.app.settings.intro, Played::Never);
        harness.app.loaded = true;
        harness.frame();
        assert_eq!(harness.app.settings.intro, Played::Through);
    }

    #[test]
    fn a_question_ends_it() {
        let mut harness = starting(true);
        seconds(&mut harness, 0.5);
        assert!(!crate::ui::close_request(&mut harness.app));
        harness.frame();
        seconds(&mut harness, 0.5);
        assert!(harness.find(Role::Button, "Run in Background").is_some());
    }

    /// The points of the paths in the icon, whose shapes are drawn here in motion.
    #[test]
    fn it_ends_as_the_icon() {
        let svg = include_str!("../../assets/appicon.svg");
        let paths: Vec<Vec<(f32, f32)>> = svg
            .split(" d=\"")
            .skip(1)
            .map(|path| {
                let numbers: Vec<f32> = path[..path.find('"').unwrap()].split(['M', 'L', 'Z', ' ']).filter_map(|n| n.parse().ok()).collect();
                numbers.as_chunks::<2>().0.iter().map(|[x, y]| (x - 512.0, y - 512.0)).collect()
            })
            .collect();
        let (cake, swirl) = (&paths[0], &paths[1]);
        for (x, y) in cake {
            let radius = CAKE + LOBES.1 * (LOBES.0 * y.atan2(*x)).cos();
            assert!((radius - x.hypot(*y)).abs() < 0.3);
        }
        for (n, (x, y)) in swirl.iter().enumerate() {
            let angle = mix(SWIRL.0, SWIRL.1, n as f32 / (swirl.len() - 1) as f32);
            let radius = IN + OUT * angle;
            assert!((radius * angle.cos() - x).hypot(radius * angle.sin() - y) < 0.3);
        }
    }

    #[test]
    fn the_swirl_is_as_long_as_what_was_rolled_up() {
        for outer in [SWIRL.0, 1.0, 7.5, SWIRL.1] {
            assert!((angle(length(outer)) - outer).abs() < 0.01);
        }
    }
}
