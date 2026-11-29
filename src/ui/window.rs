//! Strip window: class, WndProc, dragging, hover / close button / detail
//! tooltip / details flyout, tray, theme and DPI handling.

use std::time::Instant;

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DWMWCP_ROUNDSMALL,
};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos,
    GetMessageW, GetWindowRect, IsIconic, IsWindowVisible, KillTimer, LoadCursorW, LoadIconW,
    PostMessageW, PostQuitMessage, RegisterClassExW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW,
    TranslateMessage, CS_DBLCLKS, CS_DROPSHADOW, HTCAPTION, HTCLIENT, HWND_NOTOPMOST, HWND_TOPMOST,
    IDC_ARROW, LWA_ALPHA, MSG, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_RESTORE, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    WA_INACTIVE, WM_ACTIVATE, WM_CONTEXTMENU, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_LBUTTONDBLCLK, WM_MOVE, WM_NCHITTEST, WM_NCMOUSEMOVE, WM_NCRBUTTONUP, WM_PAINT,
    WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use super::close_button::{self, WM_APP_HIDE_PANEL};
use super::flyout;
use super::gdi::{BackBuffer, PaintGuard};
use super::layout::{hover_spot, strip_width, DetailRow, HoverRects, HoverSpot, STRIP_HEIGHT};
use super::menu::{self, Command, MenuState};
use super::paint::{Fonts, StripPaint};
use super::scale;
use super::state::{self, Ui};
use super::theme;
use super::tooltip;
use super::tray::{self, WM_APP_TRAY};
use super::view::{Files, PanelView};
use crate::metrics::{Sampler, WM_APP_METRICS};
use crate::net::{Lookup, WM_APP_NETINFO};

const CLASS_NAME: PCWSTR = w!("WinHelper.Panel");
const WINDOW_TITLE: PCWSTR = w!("WinHelper");

/// Margin from the work-area corner on first placement, at 96 DPI.
const SCREEN_MARGIN: i32 = 16;

/// Resource id of the application icon (res/winhelper.rc).
const IDI_APP: u16 = 1;

/// Polls the cursor while the close button is shown, to hide it once the cursor
/// leaves both windows (the gap between them makes leave events unreliable).
const HOVER_TIMER: usize = 1;
const HOVER_POLL_MS: u32 = 100;

/// One-shot timer for the first network lookup. WM_TIMER is only dispatched
/// by the running message loop, so the panel is shown and painted first.
const NET_START_TIMER: usize = 2;
const NET_START_DELAY_MS: u32 = 1000;

/// Brings an already running instance's panel to the front.
pub fn activate_existing() {
    // SAFETY: plain FFI calls on a window owned by another process.
    unsafe {
        if let Ok(hwnd) = FindWindowW(CLASS_NAME, PCWSTR::null()) {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Registers the window classes and creates the (initially shown) panel.
pub fn create() -> Result<HWND> {
    // SAFETY: standard window creation on the UI thread; all pointers outlive the calls.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();

        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS | CS_DROPSHADOW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            hIcon: LoadIconW(instance, PCWSTR(IDI_APP as usize as *const u16))?,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_win32());
        }

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST,
            CLASS_NAME,
            WINDOW_TITLE,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            instance,
            None,
        )?;
        let close = close_button::create(instance, hwnd)?;
        let tip = tooltip::create(instance, hwnd)?;
        let fly = flyout::create(instance, hwnd)?;
        let files = flyout::create(instance, hwnd)?;

        let dpi = GetDpiForWindow(hwnd);
        let theme = theme::system_theme();
        // Demo data stays fixed, so no worker thread overwrites it.
        let (view, sampler, net) = match demo_view() {
            Some(view) => (view, None, None),
            None => (
                PanelView::default(),
                Sampler::start(hwnd),
                Lookup::start(hwnd),
            ),
        };
        state::init(Ui {
            panel: hwnd,
            close,
            tip,
            dpi,
            theme,
            fonts: Fonts::new(dpi),
            view,
            hovered: false,
            hover_since: None,
            tip_shown: false,
            flyout: fly,
            flyout_row: None,
            row_since: None,
            flyout_last_inside: None,
            hot_row: None,
            files,
            files_app: None,
            proc_since: None,
            files_last_inside: None,
            hot_proc: None,
            close_hovered: false,
            focused: false,
            sampler,
            net,
            topmost: true,
            opacity: 100,
        });
        theme::apply_menu_theme(theme);

        set_opacity(100);
        round_corners(hwnd, false);
        update_border(hwnd);
        update_border(close);
        update_border(tip);
        update_border(fly);
        update_border(files);
        tray::add(hwnd, IDI_APP);

        place_initial(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        if state::with(|ui| ui.net.is_some()) == Some(true) {
            SetTimer(hwnd, NET_START_TIMER, NET_START_DELAY_MS, None);
        }
        Ok(hwnd)
    }
}

/// Runs the message loop until WM_QUIT.
pub fn run_message_loop() {
    let mut msg = MSG::default();
    // SAFETY: standard message pump on the thread that owns the window.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn demo_view() -> Option<PanelView> {
    #[cfg(debug_assertions)]
    return super::demo::view();
    #[cfg(not(debug_assertions))]
    None
}

/// Samples every second while the panel is focused or hovered, every ten
/// seconds otherwise; ranks processes while the tooltip is open (the flyout
/// can only open from it) and traces the Files flyout's app while it is open.
/// Safe to call inside `state::with` (no window calls).
fn update_sampling(ui: &Ui) {
    if let Some(sampler) = &ui.sampler {
        sampler.set_active(ui.focused || ui.hovered);
        sampler.set_detail(ui.tip_shown);
        sampler.set_files_target(ui.files_app.as_ref().map(|(key, _)| key.as_str()));
    }
}

/// WM_APP_METRICS: copy the newest snapshot into the view and repaint. When
/// Windows reports internet access again after being offline, the public IP
/// is looked up again (it may have changed).
fn on_metrics(hwnd: HWND) {
    let changed = state::with(|ui| {
        let snap = ui.sampler.as_ref().and_then(Sampler::take_latest)?;
        let v = &mut ui.view;
        let before = v.clone();
        let reconnected = v.online == Some(false) && snap.online == Some(true);
        v.cpu = snap.cpu;
        v.ram = snap.ram;
        v.gpu = snap.gpu;
        v.cpu_temp = snap.cpu_temp;
        v.gpu_temp = snap.gpu_temp;
        v.disk = snap.disk;
        v.traffic = snap.traffic;
        v.online = snap.online;
        v.processes = snap.processes;
        v.files = snap.files;
        if reconnected {
            if let Some(net) = &ui.net {
                net.refresh();
            }
        }
        let resized = (before.cpu_temp.is_some(), before.gpu_temp.is_some())
            != (v.cpu_temp.is_some(), v.gpu_temp.is_some());
        let changed = before != *v;
        let flyout = ui.flyout_row.is_some().then_some(ui.flyout);
        let files = ui.files_app.is_some().then_some(ui.files);
        // The highlighted app row follows its app as the list re-sorts
        // (a row under the cursor keeps its highlight).
        if ui.proc_since.is_none() {
            ui.hot_proc = hot_proc(ui, None);
        }
        changed.then_some((ui.tip, flyout, files, resized))
    });
    if let Some(Some((tip, flyout, files, resized))) = changed {
        if resized {
            fit_to_content(hwnd);
        }
        invalidate(hwnd);
        invalidate(tip);
        for popup in [flyout, files].into_iter().flatten() {
            invalidate(popup);
        }
    }
}

/// WM_APP_NETINFO: merge the finished lookup into the view and repaint.
fn on_netinfo(hwnd: HWND) {
    let changed = state::with(|ui| {
        let info = ui.net.as_ref().and_then(Lookup::take_latest)?;
        let before = ui.view.net.clone();
        ui.view.net.update(info);
        (before != ui.view.net).then_some(ui.tip)
    });
    if let Some(Some(tip)) = changed {
        invalidate(hwnd);
        invalidate(tip);
    }
}

/// Requests Windows 11 rounded corners (8 px, or 4 px when `small`). No-op on Windows 10.
pub fn round_corners(hwnd: HWND, small: bool) {
    let pref = if small {
        DWMWCP_ROUNDSMALL
    } else {
        DWMWCP_ROUND
    };
    // SAFETY: the attribute value is a 4-byte enum, as the API expects.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

/// Matches the Windows 11 DWM border of the strip, close button or tooltip to
/// the current theme and hover state. No-op on Windows 10, where the painted
/// 1 px border is the only one.
pub fn update_border(hwnd: HWND) {
    let Some(color) = state::with(|ui| {
        let p = ui.theme.palette();
        if hwnd == ui.tip || hwnd == ui.flyout || hwnd == ui.files {
            p.tip_border
        } else if hwnd == ui.close {
            if ui.close_hovered {
                p.close_hover
            } else {
                p.close_border
            }
        } else if ui.hovered {
            p.border_hover
        } else {
            p.border
        }
    }) else {
        return;
    };
    // SAFETY: COLORREF is a 4-byte value, as the API expects.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &color as *const COLORREF as *const _,
            std::mem::size_of::<COLORREF>() as u32,
        );
    }
}

/// Strip size in device pixels; temperature slots only for sensors that report.
fn panel_size(dpi: u32, view: &PanelView) -> (i32, i32) {
    let width = strip_width(view.cpu_temp.is_some(), view.gpu_temp.is_some());
    (scale(width, dpi), scale(STRIP_HEIGHT, dpi))
}

/// Current strip size from the UI state (zero before `state::init`).
fn current_panel_size() -> (i32, i32) {
    state::with(|ui| panel_size(ui.dpi, &ui.view)).unwrap_or_default()
}

/// Resizes the strip to its content, keeping the right edge in place (the
/// panel starts in the top-right corner), and moves the close button along.
fn fit_to_content(hwnd: HWND) {
    let (w, h) = current_panel_size();
    let mut r = RECT::default();
    // SAFETY: hwnd is a valid window owned by this thread.
    unsafe {
        if GetWindowRect(hwnd, &mut r).is_err() || r.right - r.left == w {
            return;
        }
        let _ = SetWindowPos(
            hwnd,
            None,
            r.right - w,
            r.top,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    invalidate(hwnd);
    follow_strip(hwnd);
}

/// Sizes the panel for its monitor DPI and puts it in the top-right corner of the
/// primary work area. Saved positions replace this in M4.
fn place_initial(hwnd: HWND) {
    // SAFETY: hwnd is a valid window owned by this thread.
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let (w, h) = current_panel_size();
        let margin = scale(SCREEN_MARGIN, dpi);

        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let x = work.right - w - margin;
        let y = work.top + margin;
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

fn invalidate(hwnd: HWND) {
    // SAFETY: the window belongs to this thread.
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn on_paint(hwnd: HWND) {
    let guard = PaintGuard::begin(hwnd);
    if guard.hdc.is_invalid() {
        return;
    }
    state::with(|ui| {
        let (width, height) = panel_size(ui.dpi, &ui.view);
        let Some(buffer) = BackBuffer::new(guard.hdc, width, height) else {
            return;
        };
        StripPaint {
            width,
            height,
            dpi: ui.dpi,
            palette: ui.theme.palette(),
            fonts: &ui.fonts,
            view: &ui.view,
            hovered: ui.hovered,
        }
        .draw(buffer.dc);
        buffer.blit(guard.hdc);
    });
}

/// Cursor entered the strip: hover border on, close button shown; the hover
/// timer opens the tooltip after `tooltip::DELAY`.
fn on_hover(hwnd: HWND) {
    let Some((close, dpi)) = state::with(|ui| {
        (!ui.hovered).then(|| {
            ui.hovered = true;
            ui.hover_since = Some(Instant::now());
            update_sampling(ui);
            (ui.close, ui.dpi)
        })
    })
    .flatten() else {
        return;
    };
    update_border(hwnd);
    invalidate(hwnd);
    close_button::show_beside(close, hwnd, dpi);
    // SAFETY: the window belongs to this thread.
    unsafe {
        SetTimer(hwnd, HOVER_TIMER, HOVER_POLL_MS, None);
    }
}

/// Forgets the Files flyout state (inside `state::with`); the caller hides it
/// and calls `update_sampling` to stop tracing.
fn reset_files(ui: &mut Ui) {
    ui.files_app = None;
    ui.proc_since = None;
    ui.files_last_inside = None;
    ui.hot_proc = None;
}

/// Forgets the flyout state, Files flyout included (inside `state::with`);
/// the caller hides both.
fn reset_flyout(ui: &mut Ui) {
    ui.flyout_row = None;
    ui.row_since = None;
    ui.flyout_last_inside = None;
    ui.hot_row = None;
    reset_files(ui);
}

/// The app row to highlight in the Disk flyout: the hovered one, else the row
/// of the app the Files flyout shows.
fn hot_proc(ui: &Ui, hovered: Option<usize>) -> Option<usize> {
    if ui.flyout_row != Some(DetailRow::Disk) {
        return None;
    }
    hovered.or_else(|| {
        let (key, _) = ui.files_app.as_ref()?;
        ui.view.io_list()?.top.iter().position(|a| &a.key == key)
    })
}

fn end_hover(hwnd: HWND) {
    let Some((close, tip, fly, files)) = state::with(|ui| {
        ui.hovered = false;
        ui.hover_since = None;
        ui.tip_shown = false;
        reset_flyout(ui);
        update_sampling(ui);
        (ui.close, ui.tip, ui.flyout, ui.files)
    }) else {
        return;
    };
    // SAFETY: the window belongs to this thread.
    unsafe {
        let _ = KillTimer(hwnd, HOVER_TIMER);
    }
    flyout::hide(files);
    flyout::hide(fly);
    tooltip::hide(tip);
    close_button::hide(close);
    update_border(hwnd);
    update_border(close);
    invalidate(hwnd);
}

/// Where the cursor is relative to the strip and its open popups; `None` if
/// a window rect or the cursor cannot be read (treated as still hovering).
fn cursor_spot(hwnd: HWND) -> Option<HoverSpot> {
    let (close, tip, fly, files, proc_rows, dpi) = state::with(|ui| {
        // App rows count only while the Disk flyout lists them.
        let proc_rows = match ui.flyout_row {
            Some(DetailRow::Disk) => ui.view.io_list().map_or(0, |l| l.top.len()),
            _ => 0,
        };
        (
            ui.close,
            ui.tip_shown.then_some(ui.tip),
            ui.flyout_row.is_some().then_some(ui.flyout),
            ui.files_app.is_some().then_some(ui.files),
            proc_rows,
            ui.dpi,
        )
    })?;
    let rect_of = |w: HWND| {
        let mut r = RECT::default();
        // SAFETY: the windows belong to this thread.
        unsafe { GetWindowRect(w, &mut r) }.ok().map(|_| r)
    };
    let mut pt = POINT::default();
    // SAFETY: plain FFI with a valid out pointer.
    unsafe { GetCursorPos(&mut pt) }.ok()?;
    let rects = HoverRects {
        strip: rect_of(hwnd)?,
        close: rect_of(close)?,
        tip: tip.and_then(rect_of),
        flyout: fly.and_then(rect_of),
        proc_rows,
        files: files.and_then(rect_of),
    };
    Some(hover_spot(pt, &rects, dpi))
}

/// What one hover poll decided; applied outside the state borrow.
#[derive(Default)]
struct HoverActions {
    show_tip: bool,
    /// Open the flyout for this row, or switch an open one to it.
    show_flyout: Option<DetailRow>,
    hide_flyout: bool,
    repaint_tip: bool,
    /// Open the Files flyout at this app row, or switch an open one.
    show_files: Option<usize>,
    hide_files: bool,
    repaint_flyout: bool,
}

/// Polls the cursor every `HOVER_POLL_MS`: ends the hover once the cursor has
/// left the strip, close button, tooltip and flyout; opens the tooltip after
/// `tooltip::DELAY` and the flyout after `flyout::DELAY` on a detail row (CPU,
/// RAM), switching an open flyout to another row the same way; closes the
/// flyout `flyout::GRACE` after the cursor left the detail rows and flyout.
fn on_hover_timer(hwnd: HWND) {
    let spot = cursor_spot(hwnd).unwrap_or(HoverSpot::Strip);
    if spot == HoverSpot::Outside {
        end_hover(hwnd);
        return;
    }
    let now = Instant::now();
    let Some((a, tip, fly, files, dpi)) = state::with(|ui| {
        let mut a = HoverActions::default();
        if !ui.tip_shown
            && ui
                .hover_since
                .is_some_and(|t| now.duration_since(t) >= tooltip::DELAY)
        {
            ui.tip_shown = true;
            update_sampling(ui);
            a.show_tip = true;
        }
        match spot {
            HoverSpot::Row(row) => {
                if ui.row_since.is_none_or(|(r, _)| r != row) {
                    ui.row_since = Some((row, now));
                }
            }
            _ => ui.row_since = None,
        }
        // App rows and the Files flyout keep the Disk flyout open too.
        if matches!(
            spot,
            HoverSpot::Row(_) | HoverSpot::Flyout | HoverSpot::ProcRow(_) | HoverSpot::Files
        ) {
            ui.flyout_last_inside = Some(now);
        }
        // Resting on a row opens its flyout, or switches an open one to it
        // without hiding it first.
        let due = ui
            .row_since
            .filter(|&(row, t)| {
                ui.flyout_row != Some(row) && now.duration_since(t) >= flyout::DELAY
            })
            .map(|(row, _)| row);
        if let Some(row) = due {
            ui.flyout_row = Some(row);
            a.show_flyout = Some(row);
        } else if ui.flyout_row.is_some()
            && ui
                .flyout_last_inside
                .is_none_or(|t| now.duration_since(t) >= flyout::GRACE)
        {
            let had_files = ui.files_app.is_some();
            reset_flyout(ui);
            a.hide_flyout = true;
            if had_files {
                a.hide_files = true;
                update_sampling(ui);
            }
        }
        let hot = match spot {
            HoverSpot::Row(row) => Some(row),
            _ => ui.flyout_row,
        };
        if hot != ui.hot_row {
            ui.hot_row = hot;
            a.repaint_tip = true;
        }
        files_hover(ui, spot, now, &mut a);
        (a, ui.tip, ui.flyout, ui.files, ui.dpi)
    }) else {
        return;
    };
    if a.show_tip {
        tooltip::show_near(tip, hwnd, dpi);
    }
    if a.repaint_tip {
        invalidate(tip);
    }
    if a.hide_files {
        flyout::hide(files);
    }
    if let Some(row) = a.show_flyout {
        flyout::show_beside(fly, tip, row, dpi);
    }
    if a.hide_flyout {
        flyout::hide(fly);
    }
    if a.repaint_flyout {
        invalidate(fly);
    }
    if let Some(index) = a.show_files {
        flyout::show_files_beside(files, fly, tip, index, dpi);
    }
}

/// The Files flyout rules, one level below the detail rows (inside
/// `state::with`, after the flyout rules): resting `flyout::DELAY` on an app
/// row of the Disk flyout opens it for that app, or switches it to another
/// app; it closes `flyout::GRACE` after the cursor left the app rows and the
/// Files flyout, or at once when the Disk flyout closes or changes row.
fn files_hover(ui: &mut Ui, spot: HoverSpot, now: Instant, a: &mut HoverActions) {
    let disk_open = ui.flyout_row == Some(DetailRow::Disk);
    match spot {
        HoverSpot::ProcRow(i) if disk_open => {
            if ui.proc_since.is_none_or(|(j, _)| j != i) {
                ui.proc_since = Some((i, now));
            }
        }
        _ => ui.proc_since = None,
    }
    if matches!(spot, HoverSpot::ProcRow(_) | HoverSpot::Files) {
        ui.files_last_inside = Some(now);
    }
    let due = ui
        .proc_since
        .filter(|&(_, t)| disk_open && now.duration_since(t) >= flyout::DELAY)
        .and_then(|(i, _)| Some((ui.view.io_list()?.top.get(i)?.key.clone(), i)))
        .filter(|(key, _)| ui.files_app.as_ref().is_none_or(|(k, _)| k != key));
    if let Some((key, i)) = due {
        ui.files_app = Some((key, i));
        // The last app's files must not show under the new app's name (demo
        // data has no sampler to refill it, so it stays).
        if ui.sampler.is_some() {
            ui.view.files = Files::Measuring;
        }
        a.show_files = Some(i);
        update_sampling(ui);
    } else if ui.files_app.is_some()
        && (!disk_open
            || ui
                .files_last_inside
                .is_none_or(|t| now.duration_since(t) >= flyout::GRACE))
    {
        reset_files(ui);
        a.hide_files = true;
        update_sampling(ui);
    }
    let hovered = match spot {
        HoverSpot::ProcRow(i) => Some(i),
        _ => None,
    };
    let hot = hot_proc(ui, hovered);
    if hot != ui.hot_proc {
        ui.hot_proc = hot;
        a.repaint_flyout = true;
    }
}

/// Opens the panel's context menu from a popup (tooltip, flyout): `lparam`
/// carries the screen point of WM_CONTEXTMENU. Posted, so the menu's modal
/// loop does not run inside the popup's window procedure.
pub fn post_context_menu(lparam: LPARAM) {
    if let Some(panel) = state::with(|ui| ui.panel) {
        // SAFETY: the panel belongs to this thread.
        unsafe {
            let _ = PostMessageW(panel, WM_CONTEXTMENU, WPARAM(panel.0 as usize), lparam);
        }
    }
}

fn set_opacity(percent: u8) {
    let Some((panel, close)) = state::with(|ui| {
        ui.opacity = percent;
        (ui.panel, ui.close)
    }) else {
        return;
    };
    let alpha = (percent.min(100) as u32 * 255 / 100) as u8;
    // SAFETY: both windows are layered and belong to this thread.
    unsafe {
        let _ = SetLayeredWindowAttributes(panel, COLORREF(0), alpha, LWA_ALPHA);
        let _ = SetLayeredWindowAttributes(close, COLORREF(0), alpha, LWA_ALPHA);
    }
}

fn toggle_topmost(hwnd: HWND) {
    let Some(topmost) = state::with(|ui| {
        ui.topmost = !ui.topmost;
        ui.topmost
    }) else {
        return;
    };
    let after = if topmost {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    // SAFETY: the window belongs to this thread.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Hides the panel to the tray, or shows it again.
fn set_visible(hwnd: HWND, visible: bool) {
    if visible {
        // SAFETY: the window belongs to this thread.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    } else {
        end_hover(hwnd);
        // SAFETY: as above.
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

fn show_menu(hwnd: HWND, pt: POINT) {
    // The popups would cover the menu; the tooltip comes back after a fresh
    // hover delay.
    let Some((menu_state, tip, fly, files)) = state::with(|ui| {
        ui.hover_since = None;
        ui.tip_shown = false;
        reset_flyout(ui);
        update_sampling(ui);
        let menu_state = MenuState {
            topmost: ui.topmost,
            opacity: ui.opacity,
            can_refresh_ip: ui.net.is_some(),
        };
        (menu_state, ui.tip, ui.flyout, ui.files)
    }) else {
        return;
    };
    flyout::hide(files);
    flyout::hide(fly);
    tooltip::hide(tip);
    let command = menu::show(hwnd, pt, &menu_state);
    state::with(|ui| {
        if ui.hovered {
            ui.hover_since = Some(Instant::now());
        }
    });
    match command {
        Some(Command::ToggleTopmost) => toggle_topmost(hwnd),
        Some(Command::Opacity(level)) => set_opacity(level),
        Some(Command::RefreshIp) => {
            state::with(|ui| ui.net.as_ref().map(Lookup::refresh));
        }
        Some(Command::Exit) => {
            // SAFETY: the window belongs to this thread.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        None => {}
    }
}

fn on_theme_change(hwnd: HWND) {
    let theme = theme::system_theme();
    let Some((close, tip, fly, files)) = state::with(|ui| {
        ui.theme = theme;
        (ui.close, ui.tip, ui.flyout, ui.files)
    }) else {
        return;
    };
    theme::apply_menu_theme(theme);
    for w in [hwnd, close, tip, fly, files] {
        update_border(w);
        invalidate(w);
    }
}

/// Keeps the close button, an open tooltip, flyout and Files flyout next to
/// the strip after it moved or changed size.
fn follow_strip(hwnd: HWND) {
    let Some((hovered, tip_shown, flyout_row, files_at, close, tip, fly, files, dpi)) =
        state::with(|ui| {
            (
                ui.hovered,
                ui.tip_shown,
                ui.flyout_row,
                ui.files_app.as_ref().map(|(_, i)| *i),
                ui.close,
                ui.tip,
                ui.flyout,
                ui.files,
                ui.dpi,
            )
        })
    else {
        return;
    };
    if hovered {
        close_button::show_beside(close, hwnd, dpi);
    }
    if tip_shown {
        tooltip::show_near(tip, hwnd, dpi);
        if let Some(row) = flyout_row {
            flyout::show_beside(fly, tip, row, dpi);
            if let Some(index) = files_at {
                flyout::show_files_beside(files, fly, tip, index, dpi);
            }
        }
    }
}

/// `lparam` of WM_SETTINGCHANGE names the changed area; theme switches send
/// "ImmersiveColorSet".
fn is_theme_change(lparam: LPARAM) -> bool {
    if lparam.0 == 0 {
        return false;
    }
    // SAFETY: for WM_SETTINGCHANGE a non-null lparam is a NUL-terminated wide string.
    let area = unsafe { PCWSTR(lparam.0 as *const u16).to_string() };
    area.is_ok_and(|s| s == "ImmersiveColorSet")
}

fn point_from_lparam(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam.0 & 0xffff) as i16 as i32,
        y: ((lparam.0 >> 16) & 0xffff) as i16 as i32,
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    thread_local! {
        static TASKBAR_CREATED: u32 = tray::taskbar_created_message();
    }

    // SAFETY: called by the system on the UI thread with valid parameters for `msg`.
    unsafe {
        match msg {
            WM_NCHITTEST => {
                // Let the user drag the panel from anywhere in the client area.
                let hit = DefWindowProcW(hwnd, msg, wparam, lparam);
                if hit.0 as u32 == HTCLIENT {
                    LRESULT(HTCAPTION as isize)
                } else {
                    hit
                }
            }
            // The whole client area reports HTCAPTION, so moves arrive as NC messages.
            WM_NCMOUSEMOVE => {
                on_hover(hwnd);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_TIMER if wparam.0 == HOVER_TIMER => {
                on_hover_timer(hwnd);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == NET_START_TIMER => {
                let _ = KillTimer(hwnd, NET_START_TIMER);
                state::with(|ui| ui.net.as_ref().map(Lookup::refresh));
                LRESULT(0)
            }
            WM_MOVE => {
                follow_strip(hwnd);
                LRESULT(0)
            }
            // Right-clicks on the HTCAPTION client area arrive as NC messages and do not
            // reliably produce WM_CONTEXTMENU, so handle the button-up directly.
            WM_NCRBUTTONUP if wparam.0 as u32 == HTCAPTION => {
                show_menu(hwnd, point_from_lparam(lparam));
                LRESULT(0)
            }
            WM_CONTEXTMENU => {
                show_menu(hwnd, point_from_lparam(lparam));
                LRESULT(0)
            }
            WM_APP_TRAY => {
                match (lparam.0 & 0xffff) as u32 {
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, POINT { x: -1, y: -1 }),
                    WM_LBUTTONDBLCLK => set_visible(hwnd, !IsWindowVisible(hwnd).as_bool()),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_APP_HIDE_PANEL => {
                set_visible(hwnd, false);
                LRESULT(0)
            }
            WM_APP_METRICS => {
                on_metrics(hwnd);
                LRESULT(0)
            }
            WM_APP_NETINFO => {
                on_netinfo(hwnd);
                LRESULT(0)
            }
            WM_ACTIVATE => {
                let focused = (wparam.0 & 0xffff) as u32 != WA_INACTIVE;
                state::with(|ui| {
                    ui.focused = focused;
                    update_sampling(ui);
                });
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SETTINGCHANGE => {
                if is_theme_change(lparam) {
                    on_theme_change(hwnd);
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                on_paint(hwnd);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let dpi = (wparam.0 & 0xffff) as u32;
                state::with(|ui| {
                    ui.dpi = dpi;
                    ui.fonts = Fonts::new(dpi);
                });
                // lparam points to the suggested new window rect; keep its origin
                // and use the exact layout size for the new DPI.
                let r = &*(lparam.0 as *const RECT);
                let (w, h) = current_panel_size();
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                invalidate(hwnd);
                follow_strip(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = KillTimer(hwnd, HOVER_TIMER);
                let _ = KillTimer(hwnd, NET_START_TIMER);
                tray::remove(hwnd);
                // Stop the worker threads (outside the state borrow).
                drop(state::with(|ui| (ui.sampler.take(), ui.net.take())));
                state::clear();
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ if msg != 0 && msg == TASKBAR_CREATED.with(|m| *m) => {
                tray::add(hwnd, IDI_APP);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
