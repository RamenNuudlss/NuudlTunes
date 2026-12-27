//! Lucide 0.577.0 icons (https://github.com/lucide-icons/lucide/tree/0.577.0/icons), ISC license
//! (assets/licenses/Lucide-LICENSE.txt). Each is rasterised once per colour and size into a
//! bitmap, so icons follow the theme like CPUI's own.

use cpui::{Bitmap, Color, Ui};
use std::{cell::RefCell, collections::HashMap};

/// One Lucide icon: its name and the SVG elements inside its 24 × 24 view box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Lucide {
    pub name: &'static str,
    body: &'static str,
}

impl Lucide {
    /// An icon from its Lucide name and SVG elements (without the outer `<svg>`), for icons
    /// a page needs that are not listed here.
    pub const fn new(name: &'static str, body: &'static str) -> Lucide {
        Lucide { name, body }
    }
}

macro_rules! lucide {
    ($constant:ident, $name:literal, $body:literal) => {
        pub const $constant: Lucide = Lucide { name: $name, body: $body };
    };
}

lucide!(ACTIVITY, "activity", r#"<path d="M22 12h-4l-3 9L9 3l-3 9H2"/>"#);
lucide!(LOCATE_FIXED, "locate-fixed", r#"<line x1="2" x2="5" y1="12" y2="12"/><line x1="19" x2="22" y1="12" y2="12"/><line x1="12" x2="12" y1="2" y2="5"/><line x1="12" x2="12" y1="19" y2="22"/><circle cx="12" cy="12" r="7"/><circle cx="12" cy="12" r="3"/>"#);
lucide!(MAXIMIZE_2, "maximize-2", r#"<path d="M15 3h6v6"/><path d="m21 3-7 7"/><path d="m3 21 7-7"/><path d="M9 21H3v-6"/>"#);
lucide!(MINIMIZE_2, "minimize-2", r#"<path d="m14 10 7-7"/><path d="M20 10h-6V4"/><path d="m3 21 7-7"/><path d="M4 14h6v6"/>"#);
lucide!(MINUS, "minus", r#"<path d="M5 12h14"/>"#);
lucide!(ARROW_RIGHT, "arrow-right", r#"<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>"#);
lucide!(ARROW_UP, "arrow-up", r#"<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>"#);
lucide!(CHECK, "check", r#"<path d="M20 6 9 17l-5-5"/>"#);
lucide!(CHEVRON_DOWN, "chevron-down", r#"<path d="m6 9 6 6 6-6"/>"#);
lucide!(CHEVRON_LEFT, "chevron-left", r#"<path d="m15 18-6-6 6-6"/>"#);
lucide!(CHEVRON_RIGHT, "chevron-right", r#"<path d="m9 18 6-6-6-6"/>"#);
lucide!(CHEVRONS_UP_DOWN, "chevrons-up-down", r#"<path d="m7 15 5 5 5-5"/><path d="m7 9 5-5 5 5"/>"#);
lucide!(CIRCLE_CHECK, "circle-check", r#"<circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/>"#);
lucide!(CIRCLE_INFO, "circle-info", r#"<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>"#);
lucide!(CIRCLE_X, "circle-x", r#"<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>"#);
lucide!(CLOCK, "clock", r#"<circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/>"#);
lucide!(CLOUD_DOWNLOAD, "cloud-download", r#"<path d="M12 13v8l-4-4"/><path d="m12 21 4-4"/><path d="M4.393 15.269A7 7 0 1 1 15.71 8h1.79a4.5 4.5 0 0 1 2.436 8.284"/>"#);
lucide!(COFFEE, "coffee", r#"<path d="M10 2v2"/><path d="M14 2v2"/><path d="M16 8a1 1 0 0 1 1 1v8a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V9a1 1 0 0 1 1-1h14a4 4 0 1 1 0 8h-1"/><path d="M6 2v2"/>"#);
lucide!(COPY, "copy", r#"<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#);
lucide!(DISC, "disc", r#"<circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="2"/>"#);
lucide!(DOWNLOAD, "download", r#"<path d="M12 15V3"/><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/>"#);
lucide!(ELLIPSIS, "ellipsis", r#"<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>"#);
lucide!(FILE_UP, "file-up", r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M12 12v6"/><path d="m15 15-3-3-3 3"/>"#);
lucide!(FOLDER, "folder", r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#);
lucide!(LIBRARY, "library", r#"<path d="m16 6 4 14"/><path d="M12 6v14"/><path d="M8 8v12"/><path d="M4 4v16"/>"#);
lucide!(LINK, "link", r#"<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>"#);
lucide!(LIST_CHECKS, "list-checks", r#"<path d="m3 17 2 2 4-4"/><path d="m3 7 2 2 4-4"/><path d="M13 6h8"/><path d="M13 12h8"/><path d="M13 18h8"/>"#);
lucide!(LIST_MUSIC, "list-music", r#"<path d="M16 5H3"/><path d="M11 12H3"/><path d="M11 19H3"/><path d="M21 16V5"/><circle cx="18" cy="16" r="3"/>"#);
lucide!(MIC_VOCAL, "mic-vocal", r#"<path d="m11 7.601-5.994 8.19a1 1 0 0 0 .1 1.298l.817.818a1 1 0 0 0 1.314.087L15.09 12"/><path d="M16.5 21.174C15.5 20.5 14.372 20 13 20c-2.058 0-3.928 2.356-6 2-2.072-.356-2.775-3.369-1.5-4.5"/><circle cx="16" cy="7" r="5"/>"#);
lucide!(MUSIC, "music", r#"<path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/>"#);
lucide!(PAUSE, "pause", r#"<rect x="14" y="3" width="5" height="18" rx="1"/><rect x="5" y="3" width="5" height="18" rx="1"/>"#);
lucide!(PLAY, "play", r#"<path d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"/>"#);
lucide!(PLUS, "plus", r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#);
lucide!(PUZZLE, "puzzle", r#"<path d="M15.39 4.39a1 1 0 0 0 1.68-.474 2.5 2.5 0 1 1 3.014 3.015 1 1 0 0 0-.474 1.68l1.683 1.682a2.414 2.414 0 0 1 0 3.414L19.61 15.39a1 1 0 0 1-1.68-.474 2.5 2.5 0 1 0-3.014 3.015 1 1 0 0 1 .474 1.68l-1.683 1.682a2.414 2.414 0 0 1-3.414 0L8.61 19.61a1 1 0 0 0-1.68.474 2.5 2.5 0 1 1-3.014-3.015 1 1 0 0 0 .474-1.68l-1.683-1.682a2.414 2.414 0 0 1 0-3.414L4.39 8.61a1 1 0 0 1 1.68.474 2.5 2.5 0 1 0 3.014-3.015 1 1 0 0 1-.474-1.68l1.683-1.682a2.414 2.414 0 0 1 3.414 0z"/>"#);
lucide!(REFRESH_CW, "refresh-cw", r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>"#);
lucide!(ROTATE_CCW, "rotate-ccw", r#"<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/>"#);
lucide!(SEARCH, "search", r#"<path d="m21 21-4.34-4.34"/><circle cx="11" cy="11" r="8"/>"#);
lucide!(SETTINGS, "settings", r#"<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/><circle cx="12" cy="12" r="3"/>"#);
lucide!(SHARE_2, "share-2", r#"<circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><line x1="8.59" x2="15.42" y1="13.51" y2="17.49"/><line x1="15.41" x2="8.59" y1="6.51" y2="10.49"/>"#);
lucide!(SKIP_BACK, "skip-back", r#"<path d="M17.971 4.285A2 2 0 0 1 21 6v12a2 2 0 0 1-3.029 1.715l-9.997-5.998a2 2 0 0 1-.003-3.432z"/><path d="M3 20V4"/>"#);
lucide!(SKIP_FORWARD, "skip-forward", r#"<path d="M21 4v16"/><path d="M6.029 4.285A2 2 0 0 0 3 6v12a2 2 0 0 0 3.029 1.715l9.997-5.998a2 2 0 0 0 .003-3.432z"/>"#);
lucide!(VOLUME_2, "volume-2", r#"<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/><path d="M19.364 18.364a9 9 0 0 0 0-12.728"/>"#);
lucide!(VOLUME_X, "volume-x", r#"<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="m22 9-6 6"/><path d="m16 9 6 6"/>"#);
lucide!(SQUARE_ARROW_UP_RIGHT, "square-arrow-up-right", r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M8 8h8v8"/><path d="m8 16 8-8"/>"#);
lucide!(TAG, "tag", r#"<path d="M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z"/><circle cx="7.5" cy="7.5" r=".5" fill="currentColor"/>"#);
lucide!(TRASH_2, "trash-2", r#"<path d="M10 11v6"/><path d="M14 11v6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M3 6h18"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>"#);
lucide!(TRIANGLE_ALERT, "triangle-alert", r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#);
lucide!(X, "x", r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#);

lucide!(EXTERNAL_LINK, "external-link", r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#);
lucide!(IMAGE_PLUS, "image-plus", r#"<path d="M16 5h6"/><path d="M19 2v6"/><path d="M21 11.5V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h7.5"/><path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"/><circle cx="9" cy="9" r="2"/>"#);
lucide!(IMAGE_DOWN, "image-down", r#"<path d="M10.3 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v10l-3.1-3.1a2 2 0 0 0-2.814.014L6 21"/><path d="m14 19 3 3v-5.5"/><path d="m17 22 3-3"/><circle cx="9" cy="9" r="2"/>"#);
lucide!(WIFI, "wifi", r#"<path d="M12 20h.01"/><path d="M2 8.82a15 15 0 0 1 20 0"/><path d="M5 12.859a10 10 0 0 1 14 0"/><path d="M8.5 16.429a5 5 0 0 1 7 0"/>"#);
lucide!(COLUMNS_2, "columns-2", r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M12 3v18"/>"#);
lucide!(USER_ROUND, "user-round", r#"<circle cx="12" cy="8" r="5"/><path d="M20 21a8 8 0 0 0-16 0"/>"#);
lucide!(FILE_MUSIC, "file-music", r#"<path d="M11.65 22H18a2 2 0 0 0 2-2V8a2.4 2.4 0 0 0-.706-1.706l-3.588-3.588A2.4 2.4 0 0 0 14 2H6a2 2 0 0 0-2 2v10.35"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M8 20v-7l3 1.474"/><circle cx="6" cy="20" r="2"/>"#);
lucide!(BOOKMARK, "bookmark", r#"<path d="M17 3a2 2 0 0 1 2 2v15a1 1 0 0 1-1.496.868l-4.512-2.578a2 2 0 0 0-1.984 0l-4.512 2.578A1 1 0 0 1 5 20V5a2 2 0 0 1 2-2z"/>"#);
// A track or collection that is saved.
lucide!(BOOKMARK_FILLED, "bookmark-filled", r#"<path fill="currentColor" d="M17 3a2 2 0 0 1 2 2v15a1 1 0 0 1-1.496.868l-4.512-2.578a2 2 0 0 0-1.984 0l-4.512 2.578A1 1 0 0 1 5 20V5a2 2 0 0 1 2-2z"/>"#);
lucide!(HEART, "heart", r#"<path d="M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5"/>"#);
lucide!(CIRCLE_STOP, "circle-stop", r#"<circle cx="12" cy="12" r="10"/><rect x="9" y="9" width="6" height="6" rx="1"/>"#);
lucide!(ARROW_UP_TO_LINE, "arrow-up-to-line", r#"<path d="M5 3h14"/><path d="m18 13-6-6-6 6"/><path d="M12 7v14"/>"#);
lucide!(ARCHIVE, "archive", r#"<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>"#);
lucide!(PACKAGE_PLUS, "package-plus", r#"<path d="M16 16h6"/><path d="M19 13v6"/><path d="M21 10V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l2-1.14"/><path d="m7.5 4.27 9 5.15"/><path d="M3.29 7 12 12l8.71-5"/><path d="M12 22V12"/>"#);
lucide!(HARD_DRIVE, "hard-drive", r#"<path d="M10 16h.01"/><path d="M2.212 11.577a2 2 0 0 0-.212.896V18a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-5.527a2 2 0 0 0-.212-.896L18.55 5.11A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/><path d="M21.946 12.013H2.054"/><path d="M6 16h.01"/>"#);

/// The fish cake of the app's icon, in lines: what stands in for a missing cover.
pub const NARUTOMAKI: Lucide = Lucide { name: "narutomaki", body: r#"<path d="M22.1 12.0 L22.0 12.5 L21.7 12.9 L21.3 13.4 L21.0 13.8 L20.8 14.2 L20.8 14.6 L20.9 15.1 L21.0 15.7 L21.1 16.2 L21.0 16.7 L20.7 17.1 L20.2 17.4 L19.6 17.5 L19.1 17.7 L18.8 18.0 L18.6 18.4 L18.4 18.9 L18.3 19.5 L18.1 20.0 L17.8 20.4 L17.3 20.5 L16.7 20.5 L16.2 20.5 L15.7 20.4 L15.2 20.5 L14.8 20.7 L14.5 21.1 L14.1 21.5 L13.7 21.9 L13.2 22.1 L12.7 22.0 L12.2 21.8 L11.8 21.4 L11.3 21.1 L10.9 21.0 L10.5 21.0 L10.0 21.2 L9.4 21.4 L8.9 21.6 L8.4 21.5 L8.0 21.2 L7.7 20.8 L7.4 20.2 L7.2 19.8 L6.9 19.4 L6.4 19.3 L5.9 19.2 L5.3 19.2 L4.8 19.0 L4.4 18.7 L4.2 18.3 L4.1 17.7 L4.1 17.2 L4.1 16.6 L4.0 16.2 L3.7 15.9 L3.3 15.6 L2.8 15.2 L2.4 14.9 L2.1 14.4 L2.1 13.9 L2.3 13.4 L2.6 12.9 L2.9 12.4 L3.0 12.0 L2.9 11.6 L2.6 11.1 L2.3 10.6 L2.1 10.1 L2.1 9.6 L2.4 9.1 L2.8 8.8 L3.3 8.4 L3.7 8.1 L4.0 7.8 L4.1 7.4 L4.1 6.8 L4.1 6.3 L4.2 5.7 L4.4 5.3 L4.8 5.0 L5.3 4.8 L5.9 4.8 L6.4 4.7 L6.9 4.6 L7.2 4.2 L7.4 3.8 L7.7 3.2 L8.0 2.8 L8.4 2.5 L8.9 2.4 L9.4 2.6 L10.0 2.8 L10.5 3.0 L10.9 3.0 L11.3 2.9 L11.8 2.6 L12.2 2.2 L12.7 2.0 L13.2 1.9 L13.7 2.1 L14.1 2.5 L14.5 2.9 L14.8 3.3 L15.2 3.5 L15.7 3.6 L16.2 3.5 L16.7 3.5 L17.3 3.5 L17.8 3.6 L18.1 4.0 L18.3 4.5 L18.4 5.1 L18.6 5.6 L18.8 6.0 L19.1 6.3 L19.6 6.5 L20.2 6.6 L20.7 6.9 L21.0 7.3 L21.1 7.8 L21.0 8.3 L20.9 8.9 L20.8 9.4 L20.8 9.8 L21.0 10.2 L21.3 10.6 L21.7 11.1 L22.0 11.5Z"/><path d="M12.61 11.66 L12.76 11.78 L12.88 11.95 L12.96 12.15 L12.98 12.39 L12.95 12.65 L12.85 12.91 L12.67 13.15 L12.44 13.35 L12.14 13.50 L11.80 13.59 L11.42 13.59 L11.04 13.50 L10.67 13.32 L10.34 13.05 L10.07 12.69 L9.88 12.26 L9.78 11.78 L9.80 11.28 L9.93 10.77 L10.18 10.28 L10.55 9.85 L11.02 9.51 L11.57 9.26 L12.19 9.15 L12.83 9.17 L13.47 9.34 L14.08 9.66 L14.61 10.11 L15.04 10.69 L15.34 11.37 L15.49 12.12 L15.47 12.90 L15.27 13.67 L14.89 14.40 L14.35 15.05 L13.67 15.57 L12.87 15.94 L11.99 16.12 L11.07 16.11 L10.16 15.89 L9.30 15.46 L8.54 14.85 L7.92 14.06 L7.48 13.15 L7.25 12.14 L7.25 11.08 L7.48 10.03 L7.95 9.04 L8.63 8.16 L9.51 7.44 L10.54 6.92 L11.68 6.63 L12.87 6.60 L14.06 6.84 L15.19 7.34 L16.19 8.08 L17.03 9.05 L17.64 10.19 L17.98 11.45 L18.05 12.78"/>"# };

thread_local! {
    static NOODLES: RefCell<HashMap<(u32, u32, u32), Bitmap>> = RefCell::new(HashMap::new());
    static CACHE: RefCell<HashMap<(&'static str, u32, u32), Bitmap>> = RefCell::new(HashMap::new());
}

fn pack(color: Color) -> u32 {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (c(color.r) << 24) | (c(color.g) << 16) | (c(color.b) << 8) | c(color.a)
}

/// The icon as a bitmap `px` physical pixels wide, in `color`.
pub fn bitmap(icon: Lucide, color: Color, px: u32) -> Bitmap {
    let px = px.clamp(8, 256);
    let key = (icon.name, pack(color), px);
    if let Some(found) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return found;
    }
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><g fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</g></svg>"#,
        icon.body.replace("currentColor", "black")
    );
    let mask = crate::compat::render_svg(svg.as_bytes(), px).ok();
    let (r, g, b) = ((color.r * 255.0).round() as u8, (color.g * 255.0).round() as u8, (color.b * 255.0).round() as u8);
    let alpha = color.a.clamp(0.0, 1.0);
    let rgba: Vec<u8> = match &mask {
        Some(mask) => mask_alpha(mask).iter().flat_map(|a| [r, g, b, (f32::from(*a) * alpha).round() as u8]).collect(),
        None => vec![0; (px * px * 4) as usize],
    };
    let bitmap = Bitmap::from_rgba(px, px, rgba).expect("icon size");
    CACHE.with(|c| c.borrow_mut().insert(key, bitmap.clone()));
    bitmap
}

fn mask_alpha(mask: &Bitmap) -> Vec<u8> {
    mask.rgba().as_chunks::<4>().0.iter().map(|p| p[3]).collect()
}

/// The icon at `size` logical pixels for the window's scale.
pub fn sized(ui: &Ui<'_>, icon: Lucide, color: Color, size: f32) -> Bitmap {
    bitmap(icon, color, (size * ui.scale_factor().max(1.0)).ceil() as u32)
}

/// A noodle: a wavy line `width` by `height` logical pixels, which marks the open page and fills
/// up as progress.
pub fn noodle(ui: &Ui<'_>, width: f32, height: f32, color: Color) -> Bitmap {
    use resvg::{tiny_skia, usvg};
    let scale = ui.scale_factor().max(1.0);
    let (w, h) = ((width * scale).ceil().clamp(4.0, 8000.0) as u32, (height * scale).ceil().clamp(2.0, 200.0) as u32);
    let key = (w, h, pack(color));
    if let Some(found) = NOODLES.with(|c| c.borrow().get(&key).cloned()) {
        return found;
    }
    let (fw, fh) = (w as f32, h as f32);
    let stroke = fh * 0.36;
    let (middle, swing) = (fh / 2.0, (fh - stroke) / 2.0 * 1.3);
    // Whole waves only, so the noodle ends as it begins.
    let waves = ((fw - stroke) / (fh * 1.05)).round().max(1.0);
    let half = (fw - stroke) / waves;
    let mut path = format!("M{} {middle}", stroke / 2.0);
    let (mut x, mut up) = (stroke / 2.0, true);
    for _ in 0..waves as usize {
        let next = x + half;
        path.push_str(&format!(" Q{} {} {next} {middle}", (x + next) / 2.0, if up { middle - swing * 1.5 } else { middle + swing * 1.5 }));
        (x, up) = (next, !up);
    }
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><path d="{path}" fill="none" stroke="black" stroke-width="{stroke}" stroke-linecap="round"/></svg>"#);
    let mut pixmap = tiny_skia::Pixmap::new(w, h).expect("noodle size");
    if let Ok(tree) = usvg::Tree::from_data(svg.as_bytes(), &usvg::Options::default()) {
        resvg::render(&tree, tiny_skia::Transform::identity(), &mut pixmap.as_mut());
    }
    let [r, g, b] = [color.r, color.g, color.b].map(|v| (v * 255.0).round() as u8);
    let rgba: Vec<u8> = pixmap.data().as_chunks::<4>().0.iter().flat_map(|px| [r, g, b, (f32::from(px[3]) * color.a).round() as u8]).collect();
    let bitmap = Bitmap::from_rgba(w, h, rgba).expect("noodle size");
    NOODLES.with(|c| {
        let mut cache = c.borrow_mut();
        // Resizing a window asks for many widths.
        if cache.len() > 64 {
            cache.clear();
        }
        cache.insert(key, bitmap.clone());
    });
    bitmap
}
