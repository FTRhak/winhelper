# Spec: Disk details flyout (top 5 apps by disk I/O)

Status: **implemented** (P1–P6). Where the code differs from this spec:

- `RawEntry` covers the record up to `WriteTransferCount` (248 bytes); the fields in
  between are `_unused` / `_operation_counts` padding.
- Zero groups are dropped from `top` after ranking (they sort last, so this equals
  dropping them before taking the top N, and they add nothing to `others`).
- `AppUsage.split` is filled through `ProcSampler::named_io`; `rank_io` is skipped while
  `prev` is empty.
- The bar share uses a new pure `view::io_share(value, total)` (tested), with the
  total computed once per paint in `FlyoutPaint::draw`.
- Demo data: "high" lists a 114.5 MB/s "Shader Compiler"; "offline" shows the idle
  state.
- Release binary: 309,760 → 314,368 bytes.
- **Changed after release:** the flyout lists the **20** busiest apps (`IO_TOP_N`) instead of
  5, **ordered by name** (case-insensitive) rather than by rate; `others` is still the sum
  of the rest. The list grows to fit them with a tighter row gap (`FLY_ROW_GAP_DISK` 4, row
  step 26, highlight margin 2), so the flyout is 300 × 624 (936 px tall at 150 %, inside a
  1080p work area). Footer: "Top 20 by read + write, by name · every 3 s" (the active sampling interval
  `FAST_INTERVAL` went from 1 s to 3 s at the same time). CPU and RAM
  flyouts are unchanged (5 rows, by use). §1, §3.3 and §3.5 below describe the original
  5-row version.

Design: `design/WinHelper.bl`, board "WinHelper · Minimal", section **"Disk details"**
(the dark tooltip with the Disk row hovered, and the flyout "Disk flyout / Dark") ·
Builds on: [cpu-details.md](cpu-details.md), [ram-details.md](ram-details.md) (both built) ·
Related: [PLAN.md](../PLAN.md) §2, §4, §5, §9

## 1. Goal

When the cursor rests on the **Disk row of the detail tooltip**, the flyout opens
beside the tooltip and lists the 5 apps reading and writing the most bytes per
second, grouped by app as in the CPU and RAM flyouts. It refreshes every second
while it is open.

```
┌ tooltip ─────────────────────┐
│ SYSTEM                       │
│ ▣ CPU          58 °C  42 %   │
│ ▤ RAM   10.1 / 16.0 GB  63 % │   ┌ flyout ─────────────────────────────────────┐
│ ▥ GPU          51 °C  18 %   │   │ TOP PROCESSES        by disk I/O · 214 running│
│┌────────────────────────────┐│ ─▶│ ▢ Microsoft Edge ×14  R 1.6 · W 0.1  1.7 MB/s │
││▦ Disk R 4.1 · W 0.3 MB/s 12%││   │ ▔▔▔▔▔▔▔▔                                     │
││███░░░░░░░░░░░░░░░░░░░░░░░  ││   │ ▢ Visual Studio Code ×9 R 0.9 · W 0.3 1.2 MB/s│
│└────────────────────────────┘│   │ … 3 more rows (0.8 / 0.4 / 0.2 MB/s) …       │
│ NETWORK                      │   │──────────────────────────────────────────────│
│ …                            │   │ Other processes                     0.1 MB/s │
                                   │ Read + write per process · updates every 1 s │
                                   └──────────────────────────────────────────────┘
```

This is **the same popup as the CPU and RAM flyouts with a third kind of content**.
The `DetailRow` / `FlyoutKind` generalization from ram-details.md §5 does most of
the work. What is new:

- per-process I/O counters from the process query the flyout already makes,
- a dim read / write split before each value,
- a wider flyout for this kind, so the split fits.

Out of scope: per-disk or per-file breakdown, true physical-disk attribution (§4.1),
network I/O, I/O history, opening or killing a process, GPU flyout.

## 2. What exists today

| Piece | Where | Today |
|---|---|---|
| Process query | `metrics/process.rs` `ProcSampler::read` / `parse` | One `NtQuerySystemInformation(SystemProcessInformation)` per sample while the tooltip is open. `RawEntry` declares the fields only up to `unique_process_id` (offset 80). The I/O counters sit later in the same record (§4.1). |
| Ranking | `process.rs` `group_rank` (shared), `rank` (CPU delta), `rank_memory` | `group_rank` sums one `u64` per group, sorts largest first with ties by name, top N + others. |
| Data model | `ProcessList { cpu: Option<TopList>, memory: TopList, running }`, `AppUsage { name, count, value }` | CPU and memory. |
| Detail rows | `layout::DetailRow { Cpu, Ram }`, `DETAIL_ROWS`, `index()`, `top()`, `flyout_top_offset`, `detail_row_rect`, `HoverSpot::Row` | Two rows. The hover, switching and grace rules are already generic over `DetailRow`. |
| Window | `ui/flyout.rs` `size(dpi)` uses `FLY_WIDTH` (248) for every kind | One width. |
| Paint | `paint::FlyoutKind { by, footer, widest_value }`, `FlyoutPaint::value`, `row()` | One value text per row. `Load` colors the value and bar. |
| Tooltip Disk row | `paint.rs` (`glyph::DISK`, `disk_rates_text`), `metrics/disk.rs` (PDH `PhysicalDisk(_Total)`) | Shows active time and read / write rates. It is not a detail row. |

## 3. Behavior

### 3.1 Hover

The Disk row becomes the third **detail row**. All rules of ram-details.md §3.1
apply unchanged:

- rest on it for `flyout::DELAY` (300 ms) to open or switch,
- switching from CPU / RAM to Disk (or back) does not hide the flyout,
- the flyout closes `flyout::GRACE` (200 ms) after the cursor leaves all detail
  rows, the bridge and the flyout,
- the hovered row (or else the open flyout's row) is highlighted.

GPU stays a plain row. It sits between RAM and Disk, so moving from RAM down to
Disk crosses it. That works because the grace timer only runs outside detail rows
and GPU is crossed in well under 200 ms. While the cursor rests on GPU, the open
flyout keeps its content and closes after the grace period, as it does today.

The Disk row is a detail row even when the PDH disk counters are missing (row shows
N/A). The per-process data does not depend on them.

### 3.2 Flyout placement

`flyout_top_offset(row) = row.top() − FLY_ALIGN`, unchanged:

```
TIP_METRIC0 + index * TIP_METRIC_STEP − FLY_ALIGN
= 24 (CPU) · 55 (RAM) · 117 (Disk)      // 96-DPI px; Disk matches the design p(270,117)
```

The Disk flyout's bottom sits about 5 px below the tooltip's bottom. The existing
vertical clamp keeps it inside the work area, as it does when the tooltip opens
above the strip.

### 3.3 Disk flyout content (96-DPI px)

It has the same frame and vertical geometry as the other kinds: height 254
(`FLY_HEIGHT`), 5 rows of 22 with gap 9, divider, others line, footer. It is
**wider**: 300 instead of 248, because each row carries a second number.

| Part | RAM (today) | Disk |
|---|---|---|
| Width | 248 | **300** (`FLY_WIDTH_WIDE`) |
| Header right | "by memory · N running" | "by disk I/O · N running" |
| Row detail (new) | – | `io_split_text`: "R 1.6 · W 0.1", Consolas 10, `stale_value`, right-aligned before the value with `FLY_COUNT_GAP` (6) |
| Row value | `memory_size_text` "2.14 GB" | `rate_text(read + write)` "1.7 MB/s" |
| Value slot (name ellipsis limit) | width of "00.00 GB" | width of "999 KB/s" + gap + width of "R 999 · W 999" |
| Bar fill | app bytes / installed RAM | app I/O / all I/O in the window (top + others) |
| Value + bar color | `Load::of(share)` | **always `Load::Normal`** (§3.4) |
| Others | sum of the rest, `memory_size_text` | sum of the rest, `rate_text` |
| Footer | "Private working set · updates every 1 s" | "Read + write per process · updates every 1 s" |
| Icon | generic app glyph `ECAA` | same |

Name space with the wide flyout: inner width 272 − icon offset 19 − value about 53
− gap 8 − split about 72 − gap 6 leaves about 114 px for the name and "×N". That fits
"Visual Studio Code ×9", as in the design. Longer names are cut with an ellipsis, as
today.

Number format:

- **Value:** `rate_text` (binary units, one decimal below 10, at most "999 KB/s"
  wide), the same function the strip uses for network speed.
- **Split:** new `io_split_text(read: f64, write: f64) -> String` gives "R 1.6 · W 0.1",
  both numbers in the **unit of the total** (`rate_parts(read + write)`) and without
  the unit, so the split reads as parts of the value beside it. Share the
  unit-scaling code with `disk_rates_text` rather than copying it. At most 13
  characters: "R 999 · W 999".

### 3.4 Why no load colors

CPU and RAM shares are shares of a machine resource, so an app at 90 % is worth a
red flag. An app's share of *all I/O in the last second* is relative: on a quiet
machine one app doing 50 KB/s is "100 %". Coloring it would flag normal use. The
bars stay the normal bar color and the values stay the normal value color. The
tooltip's Disk row (active time) keeps its own `Load` colors.

### 3.5 States

- **Ready:** the list as above. Only apps with **non-zero** I/O in the window are
  listed, so an idle machine does not show five alphabetical "0 B/s" rows.
- **Idle** (Ready, but no app did any I/O): "No disk activity" centered in the list
  area. Header stays "by disk I/O · N running", others line blank.
- **Off / Measuring** (no two readings yet): "Measuring…". This is the CPU code path:
  rates need a delta, like CPU shares. The tooltip opens about 400 ms before a row
  can open the flyout, so this is rarely visible.
- **Unavailable:** "Process list unavailable".
- **Demo** (`WINHELPER_DEMO`, debug builds): the design's data (Edge ×14 R 1.6 · W 0.1,
  Visual Studio Code ×9 R 0.9 · W 0.3, Antimalware Service R 0.8 · W 0.0, Search
  Indexer R 0.3 · W 0.1, System R 0.1 · W 0.1, others 0.1 MB/s, 214 running). The
  "offline" demo state uses the idle list.

## 4. Data: per-process I/O

### 4.1 Source

`SYSTEM_PROCESS_INFORMATION` already carries cumulative I/O counters per process
(64-bit layout, after the fields `RawEntry` reads today):

| Offset | Field | Used |
|---|---|---|
| 208 | `ReadOperationCount` | no |
| 216 | `WriteOperationCount` | no |
| 224 | `OtherOperationCount` | no |
| 232 | `ReadTransferCount` | **yes**: bytes read |
| 240 | `WriteTransferCount` | **yes**: bytes written |
| 248 | `OtherTransferCount` | no |

The record is 256 bytes before its thread array. The layout is the same on
aarch64 (both are 64-bit). Rates are the deltas between two readings divided by
the time between them.

**What these counters measure:** bytes passed through `ReadFile` / `WriteFile` (and
the kernel equivalents) by the process, the figure Process Explorer shows as "I/O".
That is not the same as physical disk traffic:

- reads served from the file cache count, though they never touch the disk,
- I/O on pipes and some devices counts,
- paging I/O (memory-mapped files, page faults) and lazy-writer flushes do **not**
  count, and neither does the System process's write-behind on behalf of others.

So the flyout's sum will not match the tooltip's `R · W` (PDH `PhysicalDisk`),
and it can be higher or lower. Task Manager's per-process Disk column uses kernel
ETW disk events instead, which a non-elevated process cannot start (§10.1).

| Option | Verdict |
|---|---|
| **Transfer counts from the existing query** | **Chosen.** Free: same buffer, same call, every process including protected ones. No handles, no rights. |
| `GetProcessIoCounters` per process | Same numbers, one `OpenProcess` per process per second, fails on protected processes. Rejected, as for CPU and RAM. |
| PDH `Process(*)\IO Read Bytes/sec` | Same counters underneath, plus PDH's process-instance overhead and name collisions (`msedge#3`). Rejected. |
| ETW kernel `DiskIo` events | True per-process disk bytes, as Task Manager shows, but the kernel logger needs admin (or "Performance Log Users") and a trace session thread. Rejected for v1 (§10.1). |

### 4.2 Model changes (`metrics/process.rs`)

- `RawEntry` gains the fields up to `write_transfer_count` (offset 240). `parse` must
  then require `offset + size_of::<RawEntry>() <= buf.len()` for the larger struct,
  which it already does generically.
- `Entry` gets `read: u64`, `write: u64` (cumulative bytes).
- `ProcSampler.prev` stores `(time, read, write)` per `Key` instead of `time`, and
  `store` records `taken` as today.
- `group_rank`'s value closure returns `[u64; 2]` and groups sum both parts. Ranking
  is by the sum of the two. CPU and memory pass `[v, 0]`, so their behavior and
  tests are unchanged. `Ranked` carries both scaled parts.
- `AppUsage` gets `split: Option<(f64, f64)>`: `Some((read, write))` in bytes/s in an
  I/O list, `None` in CPU and memory lists. `value` stays the sum (read + write).
- New pure `rank_io(prev, now, secs: f64, n) -> Option<Ranking>`:
  - delta per process = counter now − counter in `prev` for the same `Key`. New
    processes count from their second reading and a counter going backwards counts
    as zero, as in `rank`.
  - groups with a zero sum are dropped **before** taking the top `n` (§3.5).
  - `others` = sum of the remaining non-zero groups.
  - `None` when `secs` is not positive. Otherwise `Some`, possibly with an empty
    `top` (the idle state).
- `ProcessList` gets `io: Option<TopList>`, `None` until two readings exist, like
  `cpu`.
- `sample()` computes `secs` from `taken` before `store`, then
  `rank_io(&self.prev, &entries, secs, TOP_N)` beside `rank` and `rank_memory`.
  Inside `MIN_WINDOW` it returns `io: None`, like `cpu`.

Cost: two more `u64` reads per record and a second ranking pass over about 200
groups, only while the tooltip is open. Negligible next to the query.

### 4.3 Plumbing

- `metrics/mod.rs`: doc line "ranks apps by CPU, memory and I/O". No new
  re-exports (the types already are).
- `ui/view.rs`: new `io_split_text(read, write)`; `rate_text` / `rate_parts`
  unchanged. Factor the "number in a given unit" helper out of `disk_rates_text`.
- `ui/demo.rs`: each demo state fills `io`.

## 5. UI implementation

### 5.1 Detail rows (`ui/layout.rs`)

```rust
pub enum DetailRow { Cpu, Ram, Disk }                 // index(): 0, 1, 3 (GPU is 2)
pub const DETAIL_ROWS: [DetailRow; 3] = [DetailRow::Cpu, DetailRow::Ram, DetailRow::Disk];

pub const FLY_WIDTH_WIDE: i32 = 300;
pub fn flyout_width(row: DetailRow) -> i32            // 248, or 300 for Disk
```

`index()` maps to the tooltip's metric order, so `Disk => 3`, not 2. The Disk hot
rect does not touch any other detail rect (GPU lies between it and RAM), so the
check order does not matter for it.

### 5.2 Window (`ui/flyout.rs`)

- `size(dpi)` becomes `size(row, dpi)` using `flyout_width(row)`. `show_beside`
  already gets the row. `on_paint` uses `ui.flyout_row`.
- Switching between a 248 and a 300 px kind resizes the window in the same
  `SetWindowPos` that moves it. When the flyout is flipped to the left of the
  tooltip, `flyout_origin` already uses the new width, so the flyout's right edge
  stays at the tooltip.
- Module doc: the flyout serves CPU, RAM and Disk.

### 5.3 Painting (`ui/paint.rs`)

- `FlyoutKind` gets `width: i32`, `colored: bool` (`false` for Disk) and
  `widest_split: Option<&'static str>` (`Some("R 999 · W 999")` for Disk).
  `FlyoutKind::of(DetailRow::Disk)`: by "disk I/O", footer as §3.3, widest value
  "999 KB/s".
- `draw` and `row` use `kind.width` for `inner` instead of `FLY_WIDTH`.
- `FlyoutPaint::value` for Disk: `(rate_text(v), share)` with
  `share = v / (sum of top values + others) * 100`, and 0 when the total is 0.
  `draw` computes the total once and passes it in.
- `row()`:
  1. Draw the value right-aligned, as today.
  2. If `app.split` is `Some` and the kind has `widest_split`, draw
     `io_split_text` right-aligned in the slot that ends `FLY_COUNT_GAP` left of
     the widest value, in `fonts.unit` and `stale_value`.
  3. The name / count space ends `FLY_VALUE_GAP` left of the widest split slot.
- Colors: `if kind.colored { Load::of(share) } else { Load::Normal }` for the value
  and bar.
- Idle (§3.5): when the list is `Some` with an empty `top`, draw "No disk activity"
  where "Measuring…" goes, and skip the others line.
- `TipPaint` already highlights `hot_row` by `index()`, so the Disk highlight needs
  no change.

### 5.4 Theme

No new colors. The split uses `stale_value` like "×N". The highlight uses
`row_hover` / `row_hover_border`.

## 6. Constraints check

| Constraint | How it is met |
|---|---|
| No new crates / `windows` features | The counters come from the query already made. |
| Binary < 1 MB | A few hundred lines. Measure the release size in P5. |
| RAM < 10 MB | One more `TopList` of at most 5 entries, and 16 more bytes per process in `prev` (about 3 KB for 200 processes). |
| Idle CPU < 0.5 % | Sampling still runs only while the tooltip is open. One more ranking pass. |
| `unsafe` confined | No new `unsafe`. `parse` reads more fields of the same record with the same bounds check. |
| Degrade, don't crash | Query failure → "Process list unavailable". No I/O → "No disk activity". Missing PDH disk counters do not affect the flyout. |
| DPI | `FLY_WIDTH_WIDE` and all offsets go through `scale`. |

## 7. Implementation phases

Each phase builds and passes fmt / clippy `-D warnings` / test on its own.

| Phase | Work | Tests |
|---|---|---|
| **P1 Data** | `RawEntry` up to `write_transfer_count`, `Entry.read/write`, `prev` with I/O, `group_rank` over `[u64; 2]`, `AppUsage.split`, `rank_io`, `ProcessList.io`, `sample` filling it. Update the `#[ignore]` live test to print the I/O list. Update callers (paint, demo) mechanically, with CPU / RAM behavior unchanged. | `offset_of!` for `read_transfer_count` 232, `write_transfer_count` 240, `size_of::<RawEntry>() <= 256`; `parse` copies read / write (extend the synthetic record test); `rank_io`: rates over `secs`, grouping ignoring case, new / reused / backwards processes add nothing, zero groups dropped before top N, `others` of non-zero groups only, all-idle gives `Some` with empty `top`, `secs <= 0` gives `None`, split sums to value; existing `rank` / `rank_memory` tests unchanged |
| **P2 View** | `io_split_text`, shared unit helper with `disk_rates_text`, demo data for I/O. | `io_split_text`: unit taken from the total (R 1.6 · W 0.1 for 1.7 MB/s; R 512 · W 84 for 596 KB/s), zero, NaN / negative clamp to 0, max width 13 chars; `disk_rates_text` tests still pass |
| **P3 Layout** | `DetailRow::Disk` (`index` 3), `DETAIL_ROWS` of 3, `FLY_WIDTH_WIDE`, `flyout_width`. | `flyout_top_offset(Disk) == 117`; `detail_row_rect(Disk)` at 100 / 150 %; `hover_spot` gives `Row(Disk)` on the Disk row, `Tip` on the GPU row; `flyout_width` per row; `flyout_origin` flipped left with the wide width |
| **P4 Window** | `size(row, dpi)`, `show_beside` / `on_paint` with the row's width. | – (Win32; covered by §9) |
| **P5 Paint** | `FlyoutKind { width, colored, widest_split }`, split drawing in `row()`, Disk value / share, idle message. Measure the release binary. | – |
| **P6 Docs** | PLAN.md §2 (Disk row opens the flyout), §5.7 (I/O source and what it measures), §9 (checks below); project-index.md (`DetailRow::Disk`, `FLY_WIDTH_WIDE`, `flyout_width`, `rank_io`, `AppUsage.split`, `ProcessList.io`, `io_split_text`, tests); CLAUDE.md status line; mark this spec built; ram-details.md §10 Q4 answered. | – |

## 8. Design follow-ups

- Light version of the Disk flyout and highlight.
- The idle state ("No disk activity").
- The design draws the Disk highlight by insetting the row content; the code draws it
  behind the row, as for CPU and RAM (ram-details.md §8).
- The design's footer reads "Read + write per process". If §10.1 keeps the I/O
  counters, consider "File I/O per process" so the difference from the tooltip's
  physical-disk rates is not a surprise.

## 9. Manual verification (add to PLAN.md §9)

- Copy a large file in Explorer: Explorer (or "System") climbs to the top with
  matching R and W. Compare with Process Explorer's I/O columns (same source),
  not Task Manager's Disk column (§4.1).
- Read the same large file twice: the second read shows in the flyout but hardly in
  the tooltip's `R` (served from cache). This is expected (§10.1).
- With the tooltip open, move CPU → RAM → Disk and back: the flyout switches
  content, moves, and widens / narrows without closing or flickering. Rest on GPU:
  it closes after about 200 ms.
- Move diagonally from the Disk row to the flyout: it stays open.
- Idle machine: "No disk activity" instead of empty rows.
- Strip at the bottom edge (tooltip above it) and at the right edge (flyout flipped
  left): the Disk flyout stays on screen and its right edge meets the tooltip.
- 100 % / 150 % DPI and dragging between monitors with the Disk flyout open.

## 10. Open questions

1. **I/O vs. physical disk:** the counters include cache hits and leave out paging
   I/O (§4.1). Accept that for v1 (chosen: free and needs no rights), or go to ETW
   `DiskIo` events, which need admin and a trace thread? If accepted, should the
   header read "by I/O" instead of "by disk I/O"?
2. **Bar meaning:** share of all I/O in the window (chosen, matches the design) or a
   fixed scale (e.g. share of the busiest app, or of a nominal 100 MB/s)?
3. **Smoothing:** 1 s rates jump around. Show them raw (chosen, like the CPU flyout)
   or average over 2–3 readings?
4. **Other I/O:** `OtherTransferCount` (device-control traffic) is ignored. Leave it
   out (chosen) or add it to the total?
