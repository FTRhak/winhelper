//! Details flyout: a popup owned by the strip, shown beside the detail tooltip
//! after the cursor rests on one of the tooltip's detail rows for `DELAY`. It
//! lists the top apps by CPU (CPU row, docs/plans/cpu-details.md), by memory
//! (RAM row, docs/plans/ram-details.md) or by I/O (Disk row,
//! docs/plans/disk-details.md), lined up with that row; the Disk kind is wider.
//! Like the tooltip it never activates; it takes the mouse so the cursor can
//! rest on it.

use std::time::Duration;

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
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
    flyout_origin, flyout_top_offset, flyout_width, DetailRow, FLY_GAP, FLY_HEIGHT,
};
use super::paint::FlyoutPaint;
use super::{scale, state, window};

const CLASS_NAME: PCWSTR = w!("WinHelper.Flyout");

/// Rest time on a detail row before the flyout opens (or switches to it).
pub const DELAY: Duration = Duration::from_millis(300);
/// Time outside the detail rows and the flyout before it closes, so a
/// diagonal move from a row to the flyout does not close it.
pub const GRACE: Duration = Duration::from_millis(200);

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
            return Err(windows::core::Error::from_win32());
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
    (scale(flyout_width(row), dpi), scale(FLY_HEIGHT, dpi))
}

/// Places the flyout beside the tooltip, lined up with `row` and sized for its
/// content, and shows it (or just moves, resizes and repaints it).
pub fn show_beside(flyout: HWND, tip: HWND, row: DetailRow, dpi: u32) {
    let (w, h) = size(row, dpi);
    // SAFETY: both windows belong to this thread.
    unsafe {
        let mut tip_rect = RECT::default();
        if GetWindowRect(tip, &mut tip_rect).is_err() {
            return;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = MonitorFromWindow(tip, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
        let pt = flyout_origin(
            &tip_rect,
            &info.rcWork,
            w,
            h,
            scale(FLY_GAP, dpi),
            scale(flyout_top_offset(row), dpi),
        );
        let _ = SetWindowPos(
            flyout,
            None,
            pt.x,
            pt.y,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = InvalidateRect(flyout, None, false);
        let _ = ShowWindow(flyout, SW_SHOWNOACTIVATE);
    }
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
