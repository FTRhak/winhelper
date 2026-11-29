//! UI-thread state shared by the panel, close-button, tooltip and flyout window procedures.
//!
//! Access goes through `with`, which never holds the borrow across a call that
//! can re-enter a window procedure (SetWindowPos, ShowWindow, TrackPopupMenu, ...):
//! callers copy what they need out, release the borrow, then call Win32.

use std::cell::RefCell;
use std::time::Instant;

use windows::Win32::Foundation::HWND;

use super::layout::DetailRow;
use super::paint::Fonts;
use super::theme::Theme;
use super::view::PanelView;
use crate::metrics::Sampler;
use crate::net::Lookup;

pub struct Ui {
    pub panel: HWND,
    pub close: HWND,
    /// Detail tooltip popup.
    pub tip: HWND,
    pub dpi: u32,
    pub theme: Theme,
    pub fonts: Fonts,
    pub view: PanelView,
    /// Cursor is over the panel (or its close button): hover border + close shown.
    pub hovered: bool,
    /// When the current hover started; `None` while not hovered or while the
    /// context menu is open (the tooltip waits for a fresh hover delay).
    pub hover_since: Option<Instant>,
    /// The tooltip is visible.
    pub tip_shown: bool,
    /// Details flyout popup (top apps by CPU or memory), opened from a
    /// tooltip detail row.
    pub flyout: HWND,
    /// The row whose flyout is open; `None` while it is hidden.
    pub flyout_row: Option<DetailRow>,
    /// The detail row the cursor rests on and since when; `None` while on none.
    pub row_since: Option<(DetailRow, Instant)>,
    /// Last poll that found the cursor on a detail row or the flyout.
    pub flyout_last_inside: Option<Instant>,
    /// The row the tooltip highlights (hovered, else the open flyout's row).
    pub hot_row: Option<DetailRow>,
    /// Files flyout popup (top files of one app), opened from an app row of
    /// the Disk flyout.
    pub files: HWND,
    /// The app it shows (lowercase image name) and the row index it opened
    /// at, which fixes its position; `None` while it is hidden.
    pub files_app: Option<(String, usize)>,
    /// The Disk flyout app row the cursor rests on and since when.
    pub proc_since: Option<(usize, Instant)>,
    /// Last poll that found the cursor on an app row or the Files flyout.
    pub files_last_inside: Option<Instant>,
    /// The app row the Disk flyout highlights (hovered, else the Files
    /// flyout's app).
    pub hot_proc: Option<usize>,
    /// Cursor is over the close button itself.
    pub close_hovered: bool,
    /// The panel is the active (foreground) window.
    pub focused: bool,
    /// CPU / RAM / GPU sampler thread; `None` in demo mode or if it failed to start.
    pub sampler: Option<Sampler>,
    /// Public / LAN IP lookup thread; `None` in demo mode or if it failed to start.
    pub net: Option<Lookup>,
    pub topmost: bool,
    /// Window opacity in percent.
    pub opacity: u8,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

pub fn init(ui: Ui) {
    UI.with(|cell| *cell.borrow_mut() = Some(ui));
}

/// Drops the state (fonts) once the panel is destroyed.
pub fn clear() {
    UI.with(|cell| cell.borrow_mut().take());
}

/// Runs `f` on the state. Returns `None` before `init` or if re-entered.
pub fn with<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    UI.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    })
}
