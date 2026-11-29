//! Details flyout: a popup owned by the strip, shown beside the detail tooltip
//! after the cursor rests on one of the tooltip's detail rows for `DELAY`. It
//! lists the top apps by CPU (CPU row, docs/plans/cpu-details.md), by memory
//! (RAM row, docs/plans/ram-details.md) or by I/O (Disk row,
//! docs/plans/disk-details.md), lined up with that row; the Disk kind is wider
//! and taller (20 apps, by name).
//! Like the tooltip it never activates; it takes the mouse so the cursor can
//! rest on it.
//!
//! A second window of the same class is the Files flyout: resting on an app row
//! of the Disk flyout opens it beside that flyout with the app's top files
//! (docs/plans/disk-files-details.md).

use std::time::Duration;

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, ERROR_CLASS_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetWindowRect, LoadCursorW, RegisterClassExW,
    SetLayeredWindowAttributes, SetWindowPos, ShowWindow, CS_DROPSHADOW, IDC_ARROW, LWA_ALPHA,
    MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WM_CONTEXTMENU,
    WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_PAINT, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP,
};

use super::gdi::{BackBuffer, PaintGuard};
use super::layout::{
    files_origin, files_top_offset, flyout_height, flyout_origin, flyout_top_offset, flyout_width,
    DetailRow, FILES_HEIGHT, FILES_WIDTH, FLY_GAP,
};
use super::paint::{FilesPaint, FlyoutPaint};
use super::{scale, state, window};

const CLASS_NAME: PCWSTR = w!("WinHelper.Flyout");

/// Rest time on a detail row before the flyout opens (or switches to it).
pub const DELAY: Duration = Duration::from_millis(300);
/// Time outside the detail rows and the flyout before it closes, so a
/// diagonal move from a row to the flyout does not close it.
pub const GRACE: Duration = Duration::from_millis(200);

/// Creates a flyout window (the details flyout, then the Files flyout); the
/// class is registered on the first call.
pub fn create(instance: HINSTANCE, owner: HWND) -> Result<HWND> {
    // SAFETY: standard window creation on the UI thread.
    unsafe {
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            let err = windows::core::Error::from_win32();
            if err.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
                return Err(err);
            }
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            CLASS_NAME,
            w!("WinHelper details"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            owner,
            None,
            instance,
            None,
        )?;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
        window::round_corners(hwnd, false);
        Ok(hwnd)
    }
}

fn size(row: DetailRow, dpi: u32) -> (i32, i32) {
    (
        scale(flyout_width(row), dpi),
        scale(flyout_height(row), dpi),
    )
}

fn rect_of(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    // SAFETY: the window belongs to this thread.
    unsafe { GetWindowRect(hwnd, &mut r) }.ok().map(|_| r)
}

/// Work area of the monitor `hwnd` is on.
fn work_area(hwnd: HWND) -> RECT {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: plain FFI with a valid out pointer.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    info.rcWork
}

/// Moves `popup` to `(x, y, w, h)`, repaints and shows it.
fn place(popup: HWND, x: i32, y: i32, w: i32, h: i32) {
    // SAFETY: the window belongs to this thread.
    unsafe {
        let _ = SetWindowPos(popup, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = InvalidateRect(popup, None, false);
        let _ = ShowWindow(popup, SW_SHOWNOACTIVATE);
    }
}

/// Places the flyout beside the tooltip, lined up with `row` and sized for its
/// content, and shows it (or just moves, resizes and repaints it).
pub fn show_beside(flyout: HWND, tip: HWND, row: DetailRow, dpi: u32) {
    let (w, h) = size(row, dpi);
    let Some(tip_rect) = rect_of(tip) else {
        return;
    };
    let pt = flyout_origin(
        &tip_rect,
        &work_area(tip),
        w,
        h,
        scale(FLY_GAP, dpi),
        scale(flyout_top_offset(row), dpi),
    );
    place(flyout, pt.x, pt.y, w, h);
}

/// Places the Files flyout beside the Disk flyout, lined up with its app row
/// `index`, and shows it (or just moves and repaints it).
pub fn show_files_beside(files: HWND, flyout: HWND, tip: HWND, index: usize, dpi: u32) {
    let (Some(tip_rect), Some(fly_rect)) = (rect_of(tip), rect_of(flyout)) else {
        return;
    };
    let (w, h) = (scale(FILES_WIDTH, dpi), scale(FILES_HEIGHT, dpi));
    let pt = files_origin(
        &tip_rect,
        &fly_rect,
        &work_area(flyout),
        w,
        h,
        scale(FLY_GAP, dpi),
        scale(files_top_offset(index), dpi),
    );
    place(files, pt.x, pt.y, w, h);
}

pub fn hide(flyout: HWND) {
    // SAFETY: the window belongs to this thread.
    unsafe {
        let _ = ShowWindow(flyout, SW_HIDE);
    }
}

fn on_paint(hwnd: HWND) {
    let guard = PaintGuard::begin(hwnd);
    if guard.hdc.is_invalid() {
        return;
    }
    state::with(|ui| {
        if hwnd == ui.files {
            let Some((key, _)) = &ui.files_app else {
                return;
            };
            let (width, height) = (scale(FILES_WIDTH, ui.dpi), scale(FILES_HEIGHT, ui.dpi));
            let Some(buffer) = BackBuffer::new(guard.hdc, width, height) else {
                return;
            };
            let app = ui
                .view
                .io_list()
                .and_then(|l| l.top.iter().find(|a| &a.key == key));
            FilesPaint {
                width,
                height,
                dpi: ui.dpi,
                palette: ui.theme.palette(),
                fonts: &ui.fonts,
                app,
                files: &ui.view.files,
            }
            .draw(buffer.dc);
            buffer.blit(guard.hdc);
            return;
        }
        let Some(row) = ui.flyout_row else {
            return;
        };
        let (width, height) = size(row, ui.dpi);
        let Some(buffer) = BackBuffer::new(guard.hdc, width, height) else {
            return;
        };
        FlyoutPaint {
            width,
            height,
            dpi: ui.dpi,
            palette: ui.theme.palette(),
            fonts: &ui.fonts,
            row,
            processes: &ui.view.processes,
            ram_total: ui.view.ram.map(|m| m.total),
            hot_proc: ui.hot_proc.filter(|_| row == DetailRow::Disk),
        }
        .draw(buffer.dc);
        buffer.blit(guard.hdc);
    });
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: called by the system on the UI thread with valid parameters for `msg`.
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // DefWindowProc turns a right-click into WM_CONTEXTMENU (screen coordinates).
            WM_CONTEXTMENU => {
                window::post_context_menu(lparam);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                on_paint(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
