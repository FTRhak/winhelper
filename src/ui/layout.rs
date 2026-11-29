//! Strip and tooltip geometry from design/WinHelper.bl ("WinHelper · Minimal"),
//! in 96-DPI pixels, plus the pure placement math for the popups.

use windows::Win32::Foundation::{POINT, RECT};

use super::scale;

// ---- Strip -----------------------------------------------------------------

pub const STRIP_HEIGHT: i32 = 30;
pub const PAD_X: i32 = 12;
/// Space between items (metric, separator, globe, rates).
pub const ITEM_GAP: i32 = 12;

/// Metric icon box and the gap before its value.
pub const ICON: i32 = 14;
pub const ICON_GAP: i32 = 5;
/// Value slot wide enough for "100%" in Consolas 12 px, so the strip never shifts.
pub const PERCENT_SLOT: i32 = 27;

/// Separator between the system and network groups.
pub const SEPARATOR_HEIGHT: i32 = 14;

/// Status dot after the globe.
pub const DOT: i32 = 6;

/// Rate item: arrow, gap, number (right-aligned, "24.8"), gap, unit ("KB/s").
pub const ARROW: i32 = 12;
pub const RATE_GAP: i32 = 3;
pub const RATE_SLOT: i32 = 27;
pub const UNIT_SLOT: i32 = 22;

/// Temperature after the CPU / GPU percentage: gap, then a slot wide enough
/// for "100°" in Consolas 10 px.
pub const TEMP_GAP: i32 = 4;
pub const TEMP_SLOT: i32 = 22;
pub const TEMP_ITEM: i32 = TEMP_GAP + TEMP_SLOT;

pub const METRIC_ITEM: i32 = ICON + ICON_GAP + PERCENT_SLOT;
pub const GLOBE_ITEM: i32 = ICON + ICON_GAP + DOT;
pub const RATE_ITEM: i32 = ARROW + RATE_GAP + RATE_SLOT + RATE_GAP + UNIT_SLOT;

/// CPU, RAM, GPU, Disk | globe, down, up; without temperatures.
pub const BASE_STRIP_WIDTH: i32 =
    2 * PAD_X + 4 * METRIC_ITEM + 1 + GLOBE_ITEM + 2 * RATE_ITEM + 7 * ITEM_GAP;

/// Strip width with a temperature slot for each sensor that reports one.
/// Machines without a sensor do not carry an empty slot.
pub const fn strip_width(cpu_temp: bool, gpu_temp: bool) -> i32 {
    BASE_STRIP_WIDTH + (cpu_temp as i32 + gpu_temp as i32) * TEMP_ITEM
}

// ---- Close button ----------------------------------------------------------

/// Square, outside the strip, vertically centered on it.
pub const CLOSE_SIZE: i32 = 22;
pub const CLOSE_GAP: i32 = 6;
pub const CLOSE_GLYPH: i32 = 11;

// ---- Tooltip ---------------------------------------------------------------

pub const TIP_WIDTH: i32 = 264;
pub const TIP_PAD_X: i32 = 14;
pub const TIP_PAD_Y: i32 = 12;
/// Gap between the strip and the tooltip.
pub const TIP_GAP: i32 = 6;

pub const TIP_HEADER_H: i32 = 13;
pub const TIP_ROW_H: i32 = 16;
pub const TIP_ICON: i32 = 13;
/// Label offset from the icon's left edge.
pub const TIP_LABEL_X: i32 = 19;
pub const TIP_BAR_H: i32 = 3;
pub const TIP_BAR_GAP: i32 = 4;
pub const TIP_METRIC_GAP: i32 = 8;
pub const TIP_NET_ROW_GAP: i32 = 7;
pub const TIP_SECTION_GAP: i32 = 12;
pub const TIP_FOOTER_H: i32 = 14;
/// Gap between the RAM "used / total" detail and its percentage.
pub const TIP_DETAIL_GAP: i32 = 8;
/// Country tag: horizontal padding and gap before it.
pub const TIP_TAG_PAD: i32 = 4;
pub const TIP_TAG_GAP: i32 = 6;
pub const TIP_TAG_H: i32 = 14;

pub const TIP_METRIC_H: i32 = TIP_ROW_H + TIP_BAR_GAP + TIP_BAR_H;
/// CPU, RAM, GPU, Disk.
pub const TIP_METRICS: i32 = 4;
pub const TIP_NET_ROWS: i32 = 5;

/// Row tops relative to the tooltip's top edge.
pub const TIP_SYS_HEADER: i32 = TIP_PAD_Y;
pub const TIP_METRIC0: i32 = TIP_SYS_HEADER + TIP_HEADER_H + TIP_METRIC_GAP;
pub const TIP_METRIC_STEP: i32 = TIP_METRIC_H + TIP_METRIC_GAP;
pub const TIP_SEP1: i32 =
    TIP_METRIC0 + TIP_METRICS * TIP_METRIC_H + (TIP_METRICS - 1) * TIP_METRIC_GAP + TIP_SECTION_GAP;
pub const TIP_NET_HEADER: i32 = TIP_SEP1 + 1 + TIP_SECTION_GAP;
pub const TIP_NET_ROW0: i32 = TIP_NET_HEADER + TIP_ROW_H + TIP_NET_ROW_GAP;
pub const TIP_NET_STEP: i32 = TIP_ROW_H + TIP_NET_ROW_GAP;
pub const TIP_SEP2: i32 = TIP_NET_ROW0
    + TIP_NET_ROWS * TIP_ROW_H
    + (TIP_NET_ROWS - 1) * TIP_NET_ROW_GAP
    + TIP_SECTION_GAP;
pub const TIP_FOOTER: i32 = TIP_SEP2 + 1 + TIP_SECTION_GAP;
pub const TIP_HEIGHT: i32 = TIP_FOOTER + TIP_FOOTER_H + TIP_PAD_Y;

/// Hover highlight of a detail row: how far it reaches past the row's content.
pub const ROW_HOT_X: i32 = 6;
pub const ROW_HOT_Y: i32 = 5;
pub const ROW_HOT_RADIUS: i32 = 4;

/// A tooltip metric row that opens the details flyout when the cursor rests on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailRow {
    Cpu,
    Ram,
    Disk,
}

impl DetailRow {
    /// Position among the tooltip's metric rows (CPU, RAM, GPU, Disk).
    pub fn index(self) -> i32 {
        match self {
            DetailRow::Cpu => 0,
            DetailRow::Ram => 1,
            DetailRow::Disk => 3,
        }
    }

    /// Top of the row's content, relative to the tooltip's top edge.
    pub fn top(self) -> i32 {
        TIP_METRIC0 + self.index() * TIP_METRIC_STEP
    }
}

/// Hover checks run in this order; CPU wins the 2 px where the CPU and RAM hot
/// rects meet. Disk touches neither (GPU lies between).
pub const DETAIL_ROWS: [DetailRow; 3] = [DetailRow::Cpu, DetailRow::Ram, DetailRow::Disk];

// ---- Details flyout ----------------------------------------------------------

pub const FLY_WIDTH: i32 = 248;
/// The Disk flyout: wider so the read / write split fits beside each value.
pub const FLY_WIDTH_WIDE: i32 = 300;
pub const FLY_PAD_X: i32 = 14;
pub const FLY_PAD_Y: i32 = 12;
/// Gap between the tooltip and the flyout.
pub const FLY_GAP: i32 = 6;
/// The flyout's top sits this far above the top of the row it belongs to.
pub const FLY_ALIGN: i32 = 9;
pub const FLY_HEADER_H: i32 = 13;
pub const FLY_SECTION_GAP: i32 = 10;
/// Apps listed; the height stays fixed with fewer.
pub const FLY_ROWS: i32 = 5;
pub const FLY_ROW_H: i32 = 16;
pub const FLY_BAR_GAP: i32 = 4;
pub const FLY_BAR_H: i32 = 2;
pub const FLY_ROW_GAP: i32 = 9;
/// Name offset from the icon's left edge (icon 13 + gap 6).
pub const FLY_NAME_X: i32 = 19;
/// Gap between the name and its "×N" count, and before the value.
pub const FLY_COUNT_GAP: i32 = 6;
pub const FLY_VALUE_GAP: i32 = 8;
/// "Other processes" and footer lines.
pub const FLY_LINE_H: i32 = 15;

pub const FLY_ITEM_H: i32 = FLY_ROW_H + FLY_BAR_GAP + FLY_BAR_H;
pub const FLY_ITEM_STEP: i32 = FLY_ITEM_H + FLY_ROW_GAP;
/// Tops relative to the flyout's top edge.
pub const FLY_LIST: i32 = FLY_PAD_Y + FLY_HEADER_H + FLY_SECTION_GAP;
pub const FLY_LIST_H: i32 = FLY_ROWS * FLY_ITEM_H + (FLY_ROWS - 1) * FLY_ROW_GAP;
pub const FLY_SEP: i32 = FLY_LIST + FLY_LIST_H + FLY_SECTION_GAP;
pub const FLY_OTHERS: i32 = FLY_SEP + 1 + FLY_SECTION_GAP;
pub const FLY_FOOTER: i32 = FLY_OTHERS + FLY_LINE_H + FLY_SECTION_GAP;
pub const FLY_HEIGHT: i32 = FLY_FOOTER + FLY_LINE_H + FLY_PAD_Y;

/// Apps listed in the Disk flyout (matches `metrics::process::IO_TOP_N`); its
/// list grows to fit them, with a tighter gap so the flyout stays on a
/// 1080p screen at 150 %.
pub const FLY_ROWS_DISK: i32 = 20;
pub const FLY_ROW_GAP_DISK: i32 = 4;

/// Apps listed in `row`'s flyout; the height stays fixed with fewer.
pub fn flyout_rows(row: DetailRow) -> i32 {
    match row {
        DetailRow::Cpu | DetailRow::Ram => FLY_ROWS,
        DetailRow::Disk => FLY_ROWS_DISK,
    }
}

/// Distance between the tops of two app rows in `row`'s flyout.
pub fn flyout_item_step(row: DetailRow) -> i32 {
    match row {
        DetailRow::Cpu | DetailRow::Ram => FLY_ITEM_STEP,
        DetailRow::Disk => FLY_ITEM_H + FLY_ROW_GAP_DISK,
    }
}

/// Vertical highlight / hot-zone margin of an app row in `row`'s flyout:
/// `ROW_HOT_Y`, or half the row gap where that is smaller, so the
/// highlights of neighboring rows do not overlap.
pub fn proc_row_hot_y(row: DetailRow) -> i32 {
    ROW_HOT_Y.min((flyout_item_step(row) - FLY_ITEM_H + 1) / 2)
}

/// Height of `row`'s app list.
pub fn flyout_list_h(row: DetailRow) -> i32 {
    flyout_rows(row) * flyout_item_step(row) - (flyout_item_step(row) - FLY_ITEM_H)
}

/// How much taller `row`'s list is than the 5-row list: added to `FLY_SEP`,
/// `FLY_OTHERS`, `FLY_FOOTER` and `FLY_HEIGHT` for that flyout.
pub fn flyout_grow(row: DetailRow) -> i32 {
    flyout_list_h(row) - FLY_LIST_H
}

/// Flyout height for `row`'s content, 96-DPI px.
pub fn flyout_height(row: DetailRow) -> i32 {
    FLY_HEIGHT + flyout_grow(row)
}

// ---- Files flyout (second level, beside the Disk flyout) ---------------------

pub const FILES_WIDTH: i32 = 320;
/// Gap between a file's name line, its folder line and its bar.
pub const FILES_LINE_GAP: i32 = 3;
pub const FILES_PATH_H: i32 = 13;
pub const FILES_ITEM_H: i32 =
    FLY_ROW_H + FILES_LINE_GAP + FILES_PATH_H + FILES_LINE_GAP + FLY_BAR_H;
pub const FILES_ITEM_STEP: i32 = FILES_ITEM_H + FLY_ROW_GAP;
pub const FILES_LIST_H: i32 = FLY_ROWS * FILES_ITEM_H + (FLY_ROWS - 1) * FLY_ROW_GAP;
/// Tops relative to the Files flyout's top edge (header and list as in FLY_*).
pub const FILES_SEP: i32 = FLY_LIST + FILES_LIST_H + FLY_SECTION_GAP;
pub const FILES_OTHERS: i32 = FILES_SEP + 1 + FLY_SECTION_GAP;
pub const FILES_FOOTER: i32 = FILES_OTHERS + FLY_LINE_H + FLY_SECTION_GAP;
pub const FILES_HEIGHT: i32 = FILES_FOOTER + FLY_LINE_H + FLY_PAD_Y;

// ---- Math ------------------------------------------------------------------

/// Filled part of a bar `track` pixels wide at `percent` (0–100).
pub fn bar_fill(track: i32, percent: u32) -> i32 {
    (track as i64 * percent.min(100) as i64 / 100) as i32
}

/// Top-left of the close button: `gap` px right of the strip, or left of it
/// when the right side would leave the monitor's work area; centered vertically.
pub fn close_button_origin(panel: &RECT, work: &RECT, size: i32, gap: i32) -> POINT {
    let right_x = panel.right + gap;
    let x = if right_x + size <= work.right {
        right_x
    } else {
        panel.left - gap - size
    };
    let y = panel.top + (panel.bottom - panel.top - size) / 2;
    POINT { x, y }
}

/// Top-left of the tooltip: below the strip, or above it when it would leave
/// the work area at the bottom; left-aligned with the strip but kept inside
/// the work area horizontally.
pub fn tip_origin(panel: &RECT, work: &RECT, width: i32, height: i32, gap: i32) -> POINT {
    let below = panel.bottom + gap;
    let y = if below + height <= work.bottom {
        below
    } else {
        panel.top - gap - height
    };
    let x = panel.left.min(work.right - width).max(work.left);
    POINT { x, y }
}

/// Flyout top relative to the tooltip top, so its header lines up with `row`.
pub fn flyout_top_offset(row: DetailRow) -> i32 {
    row.top() - FLY_ALIGN
}

/// Flyout width for `row`'s content, 96-DPI px.
pub fn flyout_width(row: DetailRow) -> i32 {
    match row {
        DetailRow::Cpu | DetailRow::Ram => FLY_WIDTH,
        DetailRow::Disk => FLY_WIDTH_WIDE,
    }
}

/// Top of app row `i` of `row`'s flyout, relative to the flyout's top edge.
pub fn proc_row_top(row: DetailRow, i: usize) -> i32 {
    FLY_LIST + i as i32 * flyout_item_step(row)
}

/// Files flyout top relative to the Disk flyout top, lined up with app row `i`.
pub fn files_top_offset(i: usize) -> i32 {
    proc_row_top(DetailRow::Disk, i) - FLY_ALIGN
}

/// Screen rect of app row `i` of the Disk flyout, with the highlight margin
/// (also its hover hot zone).
pub fn proc_row_rect(flyout: &RECT, i: usize, dpi: u32) -> RECT {
    let v = |px| scale(px, dpi);
    let top = proc_row_top(DetailRow::Disk, i);
    let hot_y = proc_row_hot_y(DetailRow::Disk);
    RECT {
        left: flyout.left + v(FLY_PAD_X - ROW_HOT_X),
        top: flyout.top + v(top - hot_y),
        right: flyout.right - v(FLY_PAD_X - ROW_HOT_X),
        bottom: flyout.top + v(top + FLY_ITEM_H + hot_y),
    }
}

/// Top-left of the Files flyout: `gap` px beyond the Disk flyout on the side
/// it already extends to (right of the tooltip, or left when it was flipped);
/// else on the other side of the tooltip + flyout pair; else clamped into the
/// work area. Its top is `top_offset` px below the flyout's top, kept inside.
pub fn files_origin(
    tip: &RECT,
    flyout: &RECT,
    work: &RECT,
    width: i32,
    height: i32,
    gap: i32,
    top_offset: i32,
) -> POINT {
    let to_right = flyout.left >= tip.left;
    let right = tip.right.max(flyout.right) + gap;
    let left = tip.left.min(flyout.left) - gap - width;
    let fits_right = right + width <= work.right;
    let fits_left = left >= work.left;
    let x = match (to_right, fits_right, fits_left) {
        (true, true, _) | (false, true, false) => right,
        (false, _, true) | (true, false, true) => left,
        _ => (work.right - width).max(work.left),
    };
    let y = (flyout.top + top_offset)
        .min(work.bottom - height)
        .max(work.top);
    POINT { x, y }
}

/// Top-left of the details flyout: `gap` px right of the tooltip, its top
/// `top_offset` px below the tooltip's top; flipped to the left of the tooltip
/// when the right side would leave the work area, and kept inside it.
pub fn flyout_origin(
    tip: &RECT,
    work: &RECT,
    width: i32,
    height: i32,
    gap: i32,
    top_offset: i32,
) -> POINT {
    let right = tip.right + gap;
    let left = tip.left - gap - width;
    let x = if right + width <= work.right {
        right
    } else if left >= work.left {
        left
    } else {
        (work.right - width).max(work.left)
    };
    let y = (tip.top + top_offset)
        .min(work.bottom - height)
        .max(work.top);
    POINT { x, y }
}

/// Screen rect of a tooltip detail row, including its hover highlight margin.
pub fn detail_row_rect(tip: &RECT, row: DetailRow, dpi: u32) -> RECT {
    let v = |px| scale(px, dpi);
    let top = row.top();
    RECT {
        left: tip.left + v(TIP_PAD_X - ROW_HOT_X),
        top: tip.top + v(top - ROW_HOT_Y),
        right: tip.left + v(TIP_WIDTH - TIP_PAD_X + ROW_HOT_X),
        bottom: tip.top + v(top + TIP_METRIC_H + ROW_HOT_Y),
    }
}

fn contains(r: &RECT, pt: POINT) -> bool {
    pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

/// The gap between two side-by-side rects, over their vertical overlap.
fn h_bridge(a: &RECT, b: &RECT) -> RECT {
    RECT {
        left: a.right.min(b.right),
        right: a.left.max(b.left),
        top: a.top.max(b.top),
        bottom: a.bottom.min(b.bottom),
    }
}

/// The gap between two stacked rects, over their horizontal overlap.
fn v_bridge(a: &RECT, b: &RECT) -> RECT {
    RECT {
        left: a.left.max(b.left),
        right: a.right.min(b.right),
        top: a.bottom.min(b.bottom),
        bottom: a.top.max(b.top),
    }
}

/// Whether the cursor still counts as "over the strip" for keeping the close
/// button visible: on the strip, on the button, or crossing the gap between them.
pub fn in_hover_zone(pt: POINT, panel: &RECT, button: &RECT) -> bool {
    let bridge = RECT {
        top: button.top,
        bottom: button.bottom,
        ..h_bridge(panel, button)
    };
    contains(panel, pt) || contains(button, pt) || contains(&bridge, pt)
}

/// Screen rects of everything the cursor can rest on; `None` for a hidden popup.
pub struct HoverRects {
    pub strip: RECT,
    pub close: RECT,
    pub tip: Option<RECT>,
    pub flyout: Option<RECT>,
    /// App rows of the flyout that open the Files flyout (Disk flyout only).
    pub proc_rows: usize,
    pub files: Option<RECT>,
}

/// Where the cursor is, for the hover logic. The gap between the strip and the
/// tooltip counts as the tooltip, the gap between tooltip and flyout as the
/// flyout, the gap between flyout and Files flyout as the Files flyout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverSpot {
    Outside,
    Strip,
    Tip,
    /// A tooltip detail row (opens the flyout for that row).
    Row(DetailRow),
    Flyout,
    /// App row `i` of the Disk flyout (opens the Files flyout for that app).
    ProcRow(usize),
    Files,
}

pub fn hover_spot(pt: POINT, r: &HoverRects, dpi: u32) -> HoverSpot {
    if let (Some(flyout), Some(files)) = (&r.flyout, &r.files) {
        let bridge = h_bridge(flyout, files);
        // Only a bridge between neighbors (not across the tooltip).
        let adjacent = bridge.right - bridge.left <= scale(2 * FLY_GAP, dpi);
        if contains(files, pt) || (adjacent && contains(&bridge, pt)) {
            return HoverSpot::Files;
        }
    }
    if let (Some(tip), Some(flyout)) = (&r.tip, &r.flyout) {
        if contains(flyout, pt) {
            // The first row wins the 1 px where neighboring hot rects meet.
            if let Some(i) =
                (0..r.proc_rows).find(|&i| contains(&proc_row_rect(flyout, i, dpi), pt))
            {
                return HoverSpot::ProcRow(i);
            }
            return HoverSpot::Flyout;
        }
        if contains(&h_bridge(tip, flyout), pt) {
            return HoverSpot::Flyout;
        }
    }
    if let Some(tip) = &r.tip {
        if let Some(row) = DETAIL_ROWS
            .into_iter()
            .find(|&row| contains(&detail_row_rect(tip, row, dpi), pt))
        {
            return HoverSpot::Row(row);
        }
        if contains(tip, pt) || contains(&v_bridge(&r.strip, tip), pt) {
            return HoverSpot::Tip;
        }
    }
    if in_hover_zone(pt, &r.strip, &r.close) {
        HoverSpot::Strip
    } else {
        HoverSpot::Outside
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn strip_and_tip_sizes_match_design() {
        assert_eq!(strip_width(false, false), 452);
        assert_eq!(strip_width(true, false), 478);
        assert_eq!(strip_width(true, true), 504);
        assert_eq!(TIP_SEP1, 161);
        assert_eq!(TIP_NET_HEADER, 174);
        assert_eq!(TIP_SEP2, 317);
        assert_eq!(TIP_HEIGHT, 356);
    }

    #[test]
    fn bar_fill_scales_and_clamps() {
        assert_eq!(bar_fill(236, 0), 0);
        assert_eq!(bar_fill(236, 42), 99);
        assert_eq!(bar_fill(236, 100), 236);
        assert_eq!(bar_fill(236, 250), 236);
    }

    #[test]
    fn close_button_goes_right_when_it_fits() {
        let panel = rect(100, 50, 494, 80);
        let work = rect(0, 0, 1920, 1040);
        let pt = close_button_origin(&panel, &work, 22, 6);
        assert_eq!((pt.x, pt.y), (500, 54));
    }

    #[test]
    fn close_button_flips_left_near_screen_edge() {
        let panel = rect(1510, 16, 1904, 46);
        let work = rect(0, 0, 1920, 1040);
        let pt = close_button_origin(&panel, &work, 22, 6);
        assert_eq!((pt.x, pt.y), (1482, 20));
    }

    #[test]
    fn tip_goes_below_then_flips_above() {
        let work = rect(0, 0, 1920, 1040);
        let top = rect(1510, 16, 1904, 46);
        let pt = tip_origin(&top, &work, 264, 325, 6);
        assert_eq!((pt.x, pt.y), (1510, 52));

        let bottom = rect(100, 990, 494, 1020);
        let pt = tip_origin(&bottom, &work, 264, 325, 6);
        assert_eq!((pt.x, pt.y), (100, 659));
    }

    #[test]
    fn tip_stays_inside_work_area_horizontally() {
        let work = rect(0, 0, 1920, 1040);
        let off_right = rect(1800, 16, 2194, 46);
        assert_eq!(tip_origin(&off_right, &work, 264, 325, 6).x, 1656);
        let off_left = rect(-50, 16, 344, 46);
        assert_eq!(tip_origin(&off_left, &work, 264, 325, 6).x, 0);
    }

    #[test]
    fn flyout_matches_design() {
        assert_eq!(FLY_LIST, 35);
        assert_eq!(FLY_LIST_H, 146);
        assert_eq!(FLY_SEP, 191);
        assert_eq!(FLY_OTHERS, 202);
        assert_eq!(FLY_FOOTER, 227);
        assert_eq!(FLY_HEIGHT, 254);
        // Flyout top 24 / 55 / 117 px below the tooltip top, as on the board.
        assert_eq!(flyout_top_offset(DetailRow::Cpu), 24);
        assert_eq!(flyout_top_offset(DetailRow::Ram), 55);
        assert_eq!(flyout_top_offset(DetailRow::Disk), 117);
        assert_eq!(flyout_width(DetailRow::Cpu), 248);
        assert_eq!(flyout_width(DetailRow::Ram), 248);
        assert_eq!(flyout_width(DetailRow::Disk), 300);
        assert_eq!(flyout_height(DetailRow::Cpu), 254);
        assert_eq!(flyout_height(DetailRow::Ram), 254);
    }

    #[test]
    fn disk_flyout_fits_twenty_rows() {
        assert_eq!(flyout_rows(DetailRow::Disk), 20);
        assert_eq!(flyout_item_step(DetailRow::Disk), 26);
        assert_eq!(flyout_list_h(DetailRow::Disk), 516);
        assert_eq!(flyout_height(DetailRow::Disk), 624);
        // 1080p at 150 %: 936 px, inside a 1032 px work area.
        assert!(scale(flyout_height(DetailRow::Disk), 144) <= 1032);
        // CPU / RAM keep the design margin; Disk rows tile without overlap.
        assert_eq!(proc_row_hot_y(DetailRow::Cpu), ROW_HOT_Y);
        assert_eq!(proc_row_hot_y(DetailRow::Disk), 2);
        assert_eq!(proc_row_top(DetailRow::Cpu, 1), 66);
        assert_eq!(proc_row_top(DetailRow::Disk, 19), 529);
    }

    #[test]
    fn wide_flyout_flips_left_flush_with_the_tooltip() {
        let work = rect(0, 0, 1920, 1040);
        let tip = rect(1640, 52, 1904, 408);
        let pt = flyout_origin(&tip, &work, 300, 254, 6, 117);
        assert_eq!((pt.x, pt.y), (1334, 169));
        assert_eq!(pt.x + 300 + 6, tip.left);
    }

    #[test]
    fn flyout_goes_right_then_flips_left_then_clamps() {
        let work = rect(0, 0, 1920, 1040);
        let tip = rect(100, 52, 364, 408);
        let pt = flyout_origin(&tip, &work, 248, 254, 6, 24);
        assert_eq!((pt.x, pt.y), (370, 76));

        let tip = rect(1640, 52, 1904, 408);
        assert_eq!(flyout_origin(&tip, &work, 248, 254, 6, 24).x, 1386);

        // No room on either side: pinned to the right edge of the work area.
        let narrow = rect(0, 0, 500, 1040);
        let tip = rect(118, 52, 382, 408);
        assert_eq!(flyout_origin(&tip, &narrow, 248, 254, 6, 24).x, 252);
    }

    #[test]
    fn flyout_stays_inside_work_area_vertically() {
        let work = rect(0, 0, 1920, 1040);
        let tip = rect(100, 900, 364, 1256);
        assert_eq!(flyout_origin(&tip, &work, 248, 254, 6, 24).y, 786);
        let tip = rect(100, -60, 364, 296);
        assert_eq!(flyout_origin(&tip, &work, 248, 254, 6, 24).y, 0);
    }

    #[test]
    fn detail_row_rects_cover_the_row_and_its_highlight() {
        let tip = rect(100, 52, 364, 408);
        assert_eq!(
            detail_row_rect(&tip, DetailRow::Cpu, 96),
            rect(108, 80, 356, 113)
        );
        assert_eq!(
            detail_row_rect(&tip, DetailRow::Ram, 96),
            rect(108, 111, 356, 144)
        );
        let at_150 = rect(0, 0, 396, 534);
        assert_eq!(
            detail_row_rect(&at_150, DetailRow::Cpu, 144),
            rect(12, 42, 384, 92)
        );
        assert_eq!(
            detail_row_rect(&at_150, DetailRow::Ram, 144),
            rect(12, 89, 384, 138)
        );
        assert_eq!(
            detail_row_rect(&tip, DetailRow::Disk, 96),
            rect(108, 173, 356, 206)
        );
        assert_eq!(
            detail_row_rect(&at_150, DetailRow::Disk, 144),
            rect(12, 182, 384, 231)
        );
    }

    fn spots() -> HoverRects {
        HoverRects {
            strip: rect(100, 16, 552, 46),
            close: rect(558, 20, 580, 42),
            tip: Some(rect(100, 52, 364, 408)),
            flyout: Some(rect(370, 76, 618, 330)),
            proc_rows: 0,
            files: None,
        }
    }

    #[test]
    fn hover_spot_finds_each_zone() {
        let r = spots();
        let at = |x, y| hover_spot(POINT { x, y }, &r, 96);
        assert_eq!(at(200, 30), HoverSpot::Strip);
        assert_eq!(at(565, 30), HoverSpot::Strip); // close button
        assert_eq!(at(200, 49), HoverSpot::Tip); // strip ↔ tooltip gap
        assert_eq!(at(200, 250), HoverSpot::Tip); // network section
        assert_eq!(at(200, 90), HoverSpot::Row(DetailRow::Cpu));
        assert_eq!(at(200, 125), HoverSpot::Row(DetailRow::Ram));
        assert_eq!(at(200, 112), HoverSpot::Row(DetailRow::Cpu)); // hot rects meet: CPU wins
        assert_eq!(at(200, 113), HoverSpot::Row(DetailRow::Ram));
        assert_eq!(at(200, 150), HoverSpot::Tip); // GPU row
        assert_eq!(at(200, 172), HoverSpot::Tip); // just above the Disk highlight
        assert_eq!(at(200, 173), HoverSpot::Row(DetailRow::Disk));
        assert_eq!(at(200, 190), HoverSpot::Row(DetailRow::Disk));
        assert_eq!(at(200, 206), HoverSpot::Tip); // below it: network section
        assert_eq!(at(367, 90), HoverSpot::Flyout); // tooltip ↔ flyout gap
        assert_eq!(at(500, 300), HoverSpot::Flyout);
        assert_eq!(at(367, 60), HoverSpot::Outside); // gap above the flyout
        assert_eq!(at(500, 350), HoverSpot::Outside);
        assert_eq!(at(700, 30), HoverSpot::Outside);
    }

    #[test]
    fn ram_flyout_bridge_follows_its_position() {
        // RAM flyout: 55 px below the tooltip top.
        let r = HoverRects {
            flyout: Some(rect(370, 107, 618, 361)),
            ..spots()
        };
        let at = |x, y| hover_spot(POINT { x, y }, &r, 96);
        assert_eq!(at(367, 120), HoverSpot::Flyout);
        assert_eq!(at(367, 90), HoverSpot::Outside); // above the RAM flyout
        assert_eq!(at(200, 90), HoverSpot::Row(DetailRow::Cpu));
    }

    #[test]
    fn hover_spot_bridges_a_tooltip_above_the_strip() {
        let r = HoverRects {
            strip: rect(100, 990, 552, 1020),
            close: rect(558, 994, 580, 1016),
            tip: Some(rect(100, 628, 364, 984)),
            flyout: None,
            proc_rows: 0,
            files: None,
        };
        assert_eq!(hover_spot(POINT { x: 200, y: 987 }, &r, 96), HoverSpot::Tip);
        assert_eq!(
            hover_spot(POINT { x: 450, y: 987 }, &r, 96),
            HoverSpot::Outside
        );
    }

    #[test]
    fn hidden_popups_do_not_count() {
        let r = HoverRects {
            tip: None,
            flyout: None,
            ..spots()
        };
        assert_eq!(
            hover_spot(POINT { x: 200, y: 90 }, &r, 96),
            HoverSpot::Outside
        );
        let r = HoverRects {
            flyout: None,
            ..spots()
        };
        assert_eq!(
            hover_spot(POINT { x: 500, y: 300 }, &r, 96),
            HoverSpot::Outside
        );
    }

    #[test]
    fn files_flyout_matches_design() {
        assert_eq!(FILES_ITEM_H, 37);
        assert_eq!(FILES_LIST_H, 221);
        assert_eq!(FILES_SEP, 266);
        assert_eq!(FILES_OTHERS, 277);
        assert_eq!(FILES_FOOTER, 302);
        assert_eq!(FILES_HEIGHT, 329);
        // Design: Disk flyout at 117, Files flyout at 143 for the first app row.
        assert_eq!(
            flyout_top_offset(DetailRow::Disk) + files_top_offset(0),
            143
        );
        assert_eq!(files_top_offset(1), 52);
    }

    #[test]
    fn proc_rows_cover_the_row_and_its_highlight() {
        let fly = rect(370, 169, 670, 793); // Disk flyout, 300 wide
        assert_eq!(proc_row_rect(&fly, 0, 96), rect(378, 202, 662, 228));
        assert_eq!(proc_row_rect(&fly, 1, 96), rect(378, 228, 662, 254));
        assert_eq!(proc_row_rect(&fly, 19, 96), rect(378, 696, 662, 722));
    }

    #[test]
    fn files_origin_follows_the_flyout_side() {
        let work = rect(0, 0, 1920, 1040);
        let tip = rect(100, 52, 364, 408);
        let fly = rect(370, 169, 670, 423);
        let pt = files_origin(&tip, &fly, &work, 320, 329, 6, 26);
        assert_eq!((pt.x, pt.y), (676, 195));
        // Flyout flipped left of the tooltip: files further left.
        let tip = rect(1640, 52, 1904, 408);
        let fly = rect(1334, 169, 1634, 423);
        assert_eq!(files_origin(&tip, &fly, &work, 320, 329, 6, 26).x, 1008);
        // No room to the right: the other side of the pair.
        let tip = rect(1300, 52, 1564, 408);
        let fly = rect(1570, 169, 1870, 423);
        assert_eq!(files_origin(&tip, &fly, &work, 320, 329, 6, 26).x, 974);
        // No room anywhere: clamped.
        let narrow = rect(0, 0, 900, 1040);
        let tip = rect(10, 52, 274, 408);
        let fly = rect(280, 169, 580, 423);
        assert_eq!(files_origin(&tip, &fly, &narrow, 320, 329, 6, 26).x, 580);
        // Vertical clamp at the bottom.
        let low = rect(280, 900, 580, 1154);
        assert_eq!(files_origin(&tip, &low, &work, 320, 329, 6, 26).y, 711);
    }

    #[test]
    fn hover_spot_finds_app_rows_and_the_files_flyout() {
        let r = HoverRects {
            flyout: Some(rect(370, 169, 670, 793)),
            proc_rows: 3,
            files: Some(rect(676, 195, 996, 524)),
            ..spots()
        };
        let at = |x, y| hover_spot(POINT { x, y }, &r, 96);
        assert_eq!(at(500, 210), HoverSpot::ProcRow(0));
        assert_eq!(at(500, 227), HoverSpot::ProcRow(0)); // rows tile
        assert_eq!(at(500, 228), HoverSpot::ProcRow(1));
        assert_eq!(at(500, 270), HoverSpot::ProcRow(2));
        assert_eq!(at(500, 300), HoverSpot::Flyout); // below the listed rows
        assert_eq!(at(500, 180), HoverSpot::Flyout); // header
        assert_eq!(at(673, 210), HoverSpot::Files); // flyout ↔ files gap
        assert_eq!(at(800, 400), HoverSpot::Files);
        // Without a list, rows are plain flyout.
        let r = HoverRects { proc_rows: 0, ..r };
        assert_eq!(
            hover_spot(POINT { x: 500, y: 210 }, &r, 96),
            HoverSpot::Flyout
        );
    }

    #[test]
    fn files_bridge_does_not_span_the_tooltip() {
        // Files flyout on the far side of the tooltip from the Disk flyout.
        let r = HoverRects {
            flyout: Some(rect(370, 169, 670, 423)),
            files: Some(rect(0, 195, 94, 524)),
            ..spots()
        };
        assert_eq!(hover_spot(POINT { x: 200, y: 250 }, &r, 96), HoverSpot::Tip);
    }

    #[test]
    fn hover_zone_bridges_gap_on_either_side() {
        let panel = rect(100, 50, 494, 80);
        let right = rect(500, 54, 522, 76);
        assert!(in_hover_zone(POINT { x: 200, y: 70 }, &panel, &right));
        assert!(in_hover_zone(POINT { x: 497, y: 60 }, &panel, &right));
        assert!(in_hover_zone(POINT { x: 510, y: 60 }, &panel, &right));
        assert!(!in_hover_zone(POINT { x: 497, y: 78 }, &panel, &right));
        assert!(!in_hover_zone(POINT { x: 530, y: 60 }, &panel, &right));

        let left = rect(72, 54, 94, 76);
        assert!(in_hover_zone(POINT { x: 97, y: 60 }, &panel, &left));
        assert!(!in_hover_zone(POINT { x: 97, y: 52 }, &panel, &left));
    }
}
