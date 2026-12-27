//! Colours and sizes on top of CPUI's theme.
//!
//! The window is one flat colour: covers are the only large shapes on it, square like sleeves and
//! without frames, and lists are divided by thin lines. Hover, selection and lines are derived
//! from the style's base colours by laying ink (white on dark, black on light) over it.

use crate::preset::ThemePreset;
use cpui::{Color, Theme};

/// Space around the page; none, it fills the window.
pub const ISLAND_GAP: f32 = 0.0;
/// Corner radius of the page.
pub const RADIUS_ISLAND: f32 = 0.0;
/// Corner radius of rows, buttons and inputs.
pub const RADIUS_ROW: f32 = 3.0;
/// Corner radius of popups, tabs and groups.
pub const RADIUS_GROUP: f32 = 4.0;
/// Height of the top bar.
pub const TOP_BAR: f32 = 56.0;
/// Height of the status bar.
pub const STATUS_BAR: f32 = 26.0;
/// Width taken beside the page; pages are chosen in the top bar.
#[cfg(test)]
pub const SIDEBAR: f32 = 0.0;
/// Height of a regular button or input.
pub const CONTROL: f32 = 30.0;
/// Height of a small (toolbar) button.
pub const CONTROL_SMALL: f32 = 24.0;
/// Height of a row inside a group.
pub const ROW: f32 = 40.0;
/// Height of a tall row (title and description).
pub const ROW_TALL: f32 = 54.0;
/// Side of the cover or icon at the start of a list row.
pub const LEAD: f32 = 44.0;
/// Page padding inside the main island.
pub const PAGE_PAD: f32 = 28.0;
/// The widest a page's content gets; wider windows leave space on both sides.
pub const PAGE_MAX: f32 = 1480.0;
/// Space above the content of a page.
pub const PAGE_TOP: f32 = 16.0;
/// Body text size.
pub const FONT: f32 = 13.0;
/// Small text size.
pub const FONT_SMALL: f32 = 12.0;
/// The window's minimum size.
pub const MIN_WINDOW: (f32, f32) = (1024.0, 600.0);

/// The base colours of one palette.
#[derive(Clone, Copy)]
struct Tokens {
    dark: bool,
    card: u32,
    popup: u32,
    text: u32,
    text_muted: u32,
    text_dim: u32,
    /// Lines, links and marks.
    accent: u32,
    /// Buttons, and the text on them.
    fill: u32,
    on_fill: u32,
    error: u32,
    warning: u32,
    success: u32,
}

const DARK: Tokens = Tokens { dark: true, card: 0, popup: 0, text: 0, text_muted: 0, text_dim: 0, accent: 0, fill: 0, on_fill: 0, error: 0xFF8A80, warning: 0xFFC46B, success: 0x8FD6A4 };
const LIGHT: Tokens = Tokens { dark: false, error: 0xB3261E, warning: 0x855000, success: 0x1B6B43, ..DARK };

const BLACK_GARLIC: Tokens = Tokens { card: 0x000000, popup: 0x1A1A1A, text: 0xFFFFFF, text_muted: 0xA8A8A8, text_dim: 0x757575, accent: 0xFF7FAE, fill: 0xFF7FAE, on_fill: 0x000000, ..DARK };
const BLACK_GARLIC_LIGHT: Tokens = Tokens { card: 0xFFFFFF, popup: 0xFFFFFF, text: 0x000000, text_muted: 0x565656, text_dim: 0x767676, accent: 0xC4175A, fill: 0x000000, on_fill: 0xFFFFFF, ..LIGHT };
/// Soy broth and a marinated egg.
const SHOYU: Tokens = Tokens { card: 0x2B170C, popup: 0x3D2314, text: 0xFFEBCF, text_muted: 0xCFAB86, text_dim: 0x9C7B5B, accent: 0xFFB238, fill: 0xFFB238, on_fill: 0x2B170C, ..DARK };
const SHOYU_LIGHT: Tokens = Tokens { card: 0xF2C879, popup: 0xFADFA6, text: 0x2B1405, text_muted: 0x5E3A14, text_dim: 0x7A5426, accent: 0x8A2B00, fill: 0x2B1405, on_fill: 0xFFE7B5, error: 0x9C1410, warning: 0x6B3A00, success: 0x155233, ..LIGHT };
/// Chilli red with noodle yellow.
const SPICY_MISO: Tokens = Tokens { card: 0x6E0F14, popup: 0x861A1F, text: 0xFFF0DC, text_muted: 0xF0B9A6, text_dim: 0xD18C80, accent: 0xFFD04A, fill: 0xFFD04A, on_fill: 0x4A070B, error: 0xFFB9A8, warning: 0xFFD98A, success: 0xB6E8B0, ..DARK };
/// Milky pork broth with spring onion.
const TONKOTSU: Tokens = Tokens { card: 0x353430, popup: 0x45443F, text: 0xF5F4EF, text_muted: 0xBDBBB2, text_dim: 0x918F86, accent: 0xB4DC8A, fill: 0xB4DC8A, on_fill: 0x1F2B14, ..DARK };
const TONKOTSU_LIGHT: Tokens = Tokens { card: 0xE6E5DF, popup: 0xF6F5F1, text: 0x1E1F1A, text_muted: 0x54564C, text_dim: 0x6E7065, accent: 0x2F6B1C, fill: 0x2F6B1C, on_fill: 0xFFFFFF, ..LIGHT };
/// Seaweed with salmon roe.
const NORI: Tokens = Tokens { card: 0x0B2A24, popup: 0x143B33, text: 0xE9F5EE, text_muted: 0x9FC2B4, text_dim: 0x6F9486, accent: 0xFF8557, fill: 0xFF8557, on_fill: 0x241005, ..DARK };
const NORI_LIGHT: Tokens = Tokens { card: 0xBFDCCB, popup: 0xE0EFE6, text: 0x08231D, text_muted: 0x2F5548, text_dim: 0x486D60, accent: 0xA33408, fill: 0x0B3A30, on_fill: 0xFFFFFF, error: 0x9C1410, warning: 0x6B3A00, success: 0x0E5534, ..LIGHT };
/// The pink and white fish cake on the icon.
const NARUTOMAKI: Tokens = Tokens { card: 0x3A0F26, popup: 0x501A37, text: 0xFFEEF4, text_muted: 0xDDA3BC, text_dim: 0xAD7590, accent: 0xFF7FAE, fill: 0xFF7FAE, on_fill: 0x3A0F26, ..DARK };
const NARUTOMAKI_LIGHT: Tokens = Tokens { card: 0xFFC2D8, popup: 0xFFE4EE, text: 0x33071B, text_muted: 0x732F4E, text_dim: 0x8C4A67, accent: 0xB00B50, fill: 0xB00B50, on_fill: 0xFFFFFF, error: 0x9C1410, warning: 0x6B3A00, success: 0x155233, ..LIGHT };
/// Sea salt and lemon.
const SHIO: Tokens = Tokens { card: 0x12304A, popup: 0x1D4263, text: 0xEEF6FB, text_muted: 0xA6C3D8, text_dim: 0x7696AE, accent: 0xF7E07A, fill: 0xF7E07A, on_fill: 0x12304A, ..DARK };
const SHIO_LIGHT: Tokens = Tokens { card: 0xC9E1EF, popup: 0xE8F3F9, text: 0x0A2233, text_muted: 0x345469, text_dim: 0x4D6D82, accent: 0x0B558A, fill: 0x0B558A, on_fill: 0xFFFFFF, error: 0x9C1410, warning: 0x6B3A00, success: 0x0E5534, ..LIGHT };

fn tokens(preset: ThemePreset, dark: bool) -> Tokens {
    match (preset, dark || preset.always_dark()) {
        (ThemePreset::BlackGarlic, true) => BLACK_GARLIC,
        (ThemePreset::BlackGarlic, false) => BLACK_GARLIC_LIGHT,
        (ThemePreset::Shoyu, true) => SHOYU,
        (ThemePreset::Shoyu, false) => SHOYU_LIGHT,
        (ThemePreset::SpicyMiso, _) => SPICY_MISO,
        (ThemePreset::Tonkotsu, true) => TONKOTSU,
        (ThemePreset::Tonkotsu, false) => TONKOTSU_LIGHT,
        (ThemePreset::Nori, true) => NORI,
        (ThemePreset::Nori, false) => NORI_LIGHT,
        (ThemePreset::Narutomaki, true) => NARUTOMAKI,
        (ThemePreset::Narutomaki, false) => NARUTOMAKI_LIGHT,
        (ThemePreset::Shio, true) => SHIO,
        (ThemePreset::Shio, false) => SHIO_LIGHT,
    }
}

/// `over` laid over `base` at `amount` (0–1).
fn over(over: Color, base: Color, amount: f32) -> Color {
    base.mix(over, amount)
}

/// The colours the interface draws with, beyond CPUI's own theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// The window behind the islands.
    pub frame: Color,
    /// Islands: sidebar, page and status bar.
    pub card: Color,
    /// Menus, dialogs and toasts.
    pub popup: Color,
    /// A group of rows inside an island.
    pub group: Color,
    /// Borders of groups and inputs.
    pub border: Color,
    /// Lines between the rows of a group.
    pub separator: Color,
    /// A row under the pointer.
    pub hover: Color,
    /// A button, tab or other control under the pointer: stronger than `hover`, so it shows what
    /// can be pressed even on a row that is highlighted too.
    pub press: Color,
    /// The selected row or navigation item.
    pub selected: Color,
    /// The current tab's fill and edge.
    pub tab_fill: Color,
    pub tab_edge: Color,
    pub text: Color,
    pub text_muted: Color,
    pub text_dim: Color,
    /// Lines, icons and links in the accent colour.
    pub accent: Color,
    /// Areas filled with the accent colour, and the text on them.
    pub accent_fill: Color,
    pub on_accent: Color,
    pub error: Color,
    pub warning: Color,
    pub success: Color,
    /// Behind modal dialogs.
    pub scrim: Color,
}

impl Palette {
    /// `hover` drawn over `base`, solid. An element with a solid fill fades to this under the
    /// pointer: a fade from a solid fill to the translucent `hover` passes through a light grey.
    pub fn hover_over(&self, base: Color) -> Color {
        base.mix(self.hover.alpha(1.0), self.hover.a)
    }

    /// `press` drawn over `base`, solid, for controls with a solid fill (see [`Self::hover_over`]).
    pub fn press_over(&self, base: Color) -> Color {
        base.mix(self.press.alpha(1.0), self.press.a)
    }

    pub fn new(preset: ThemePreset, dark: bool) -> Palette {
        let t = tokens(preset, dark);
        let dark = t.dark;
        let ink = if dark { Color::hex(0xFFFFFF) } else { Color::hex(0x000000) };
        let card = Color::hex(t.card);
        let accent_fill = Color::hex(t.fill);
        let (fill, edge) = if dark { (0.24, 0.6) } else { (0.1, 0.45) };
        Palette {
            dark,
            frame: card,
            card,
            popup: Color::hex(t.popup),
            group: card,
            border: over(ink, card, if dark { 0.2 } else { 0.24 }),
            separator: ink.alpha(if dark { 0.13 } else { 0.14 }),
            hover: ink.alpha(if dark { 0.08 } else { 0.06 }),
            press: ink.alpha(if dark { 0.12 } else { 0.1 }),
            selected: over(Color::hex(t.accent), card, if dark { 0.24 } else { 0.18 }),
            tab_fill: over(accent_fill, card, fill),
            tab_edge: over(accent_fill, card, edge),
            text: Color::hex(t.text),
            text_muted: Color::hex(t.text_muted),
            text_dim: Color::hex(t.text_dim),
            accent: Color::hex(t.accent),
            accent_fill,
            on_accent: Color::hex(t.on_fill),
            error: Color::hex(t.error),
            warning: Color::hex(t.warning),
            success: Color::hex(t.success),
            scrim: Color::hex(0x000000).alpha(if dark { 0.55 } else { 0.3 }),
        }
    }

    /// CPUI's theme with these colours, so built-in widgets match the islands.
    pub fn theme(&self) -> Theme {
        let base = if self.dark { Theme::dark() } else { Theme::light() };
        let ink = if self.dark { Color::hex(0xFFFFFF) } else { Color::hex(0x000000) };
        let white = Color::hex(0xFFFFFF);
        let danger_fill = self.error;
        Theme {
            background: self.card,
            foreground: self.text,
            surface: over(ink, self.card, if self.dark { 0.07 } else { 0.05 }),
            // The fill of outline and ghost buttons under the pointer.
            muted: self.press_over(self.group),
            muted_foreground: self.text_muted,
            border: self.border,
            border_strong: over(ink, self.card, if self.dark { 0.16 } else { 0.2 }),
            accent: self.accent_fill,
            accent_hover: self.accent_fill.mix(white, 0.2),
            accent_active: self.accent_fill.mix(Color::hex(0x000000), 0.12),
            accent_foreground: self.on_accent,
            secondary: over(ink, self.card, if self.dark { 0.08 } else { 0.06 }),
            secondary_foreground: self.text,
            danger: danger_fill,
            danger_hover: danger_fill.mix(white, 0.2),
            danger_active: danger_fill.mix(Color::hex(0x000000), 0.12),
            danger_foreground: if self.dark { Color::hex(0x2A0505) } else { white },
            success: self.success,
            success_foreground: white,
            warning: self.warning,
            warning_foreground: if self.dark { Color::hex(0x1B1E24) } else { white },
            ring: self.accent.alpha(if self.dark { 0.45 } else { 0.32 }),
            shadow: Color::hex(0x000000).alpha(if self.dark { 0.5 } else { 0.14 }),
            scrim: self.scrim,
            tooltip: self.popup,
            tooltip_foreground: self.text,
            selection: self.accent_fill.alpha(if self.dark { 0.45 } else { 0.25 }),
            font_size: FONT,
            font_size_sm: FONT_SMALL,
            font_size_heading: 16.0,
            font_size_title: 24.0,
            radius_sm: 4.0,
            radius: RADIUS_ROW,
            radius_lg: RADIUS_GROUP,
            control_height_sm: CONTROL_SMALL,
            control_height: CONTROL,
            control_height_lg: 34.0,
            row_height: 28.0,
            ..base
        }
    }
}
