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
}

/// Where the cursor is, for the hover logic. The gap between the strip and the
/// tooltip counts as the tooltip, the gap between tooltip and flyout as the flyout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverSpot {
    Outside,
    Strip,
    Tip,
    /// A tooltip detail row (opens the flyout for that row).
    Row(DetailRow),
    Flyout,
}

pub fn hover_spot(pt: POINT, r: &HoverRects, dpi: u32) -> HoverSpot {
    if let (Some(tip), Some(flyout)) = (&r.tip, &r.flyout) {
        if contains(flyout, pt) || contains(&h_bridge(tip, flyout), pt) {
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
