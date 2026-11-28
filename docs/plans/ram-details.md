# Spec: RAM details flyout (top 5 apps by memory)

Status: **implemented** (P1–P6). Where the code differs from this spec:

- `memory_share` takes the app's bytes as `f64` (the type of `AppUsage::value`), not `u64`.
- `memory_size_text` decides on the rounded MiB value, so 1023.6 MB reads "1.00 GB"; above
  9999.95 GB it prints whole GB, so no value exceeds 9 characters.
- `FlyoutPaint::value` maps a list value to its text and bar share per row; `FlyoutKind`
  holds only the texts (`by`, `footer`, `widest_value`).
- Demo data: "high" lists a 10 GB "Shader Compiler" (amber RAM row), "offline" a short
  two-app list.
- Release binary: 305,664 → 309,760 bytes.

Design: `design/WinHelper.bl`, board "WinHelper · Minimal", section **"RAM details"**
(the dark tooltip with the RAM row hovered, and the flyout "RAM flyout / Dark") ·
Builds on: [cpu-details.md](cpu-details.md) (built) · Related: [PLAN.md](../PLAN.md) §2, §4, §5, §9

## 1. Goal

When the cursor rests on the **RAM row of the detail tooltip**, the flyout opens
beside the tooltip and lists the 5 apps using the most memory, grouped by app the
way the CPU flyout groups them. It refreshes every second while it is open.

```
┌ tooltip ─────────────────────┐
│ SYSTEM                       │   ┌ flyout ───────────────────────────────┐
│ ▣ CPU          58 °C  42 %   │   │ TOP PROCESSES  by memory · 214 running│
│ ███████░░░░░░░░░░░░░░░░░░    │   │ ▢ Microsoft Edge ×14         2.14 GB  │
│┌────────────────────────────┐│ ─▶│ ▔▔▔                                   │
││▤ RAM   10.1 / 16.0 GB  63 % ││   │ ▢ Visual Studio Code ×9      1.38 GB  │
││██████████████░░░░░░░░░░░░  ││   │ … 3 more rows (412 / 286 / 178 MB) …  │
│└────────────────────────────┘│   │───────────────────────────────────────│
│ ▥ GPU          51 °C  18 %   │   │ Other processes               4.60 GB │
│ …                            │   │ Private working set · updates every 1 s│
                                   └───────────────────────────────────────┘
```

This is **the same popup as the CPU flyout with different content**. The plan
generalizes the CPU flyout code rather than adding a second window. The
"Measuring…" state goes away for RAM, because memory needs no delta between two
readings.

Out of scope: GPU / Disk flyouts (the generalization below leaves room for them),
killing or opening a process, per-service splitting of `svchost.exe`, commit
size, memory history.

## 2. What exists today (from the CPU flyout)

| Piece | Where | Today |
|---|---|---|
| Process query | `metrics/process.rs` `ProcSampler::read` / `parse` | One `NtQuerySystemInformation(SystemProcessInformation)` call per sample while the tooltip is open. `RawEntry` **already declares `working_set_private_size` at offset 8**, but `parse` does not copy it into `Entry`. |
| Ranking | `process.rs` `rank` | CPU deltas only. Groups by lowercase image, top N + others, `running`. |
| Data model | `Processes { Off, Measuring, Ready(ProcessList), Unavailable }`, `ProcessList { top: Vec<AppCpu>, others: f32, running }` | CPU only. |
| Hover | `layout::hover_spot` → `HoverSpot::CpuRow`; `cpu_row_rect` | One hot row. |
| UI state | `Ui.flyout_shown`, `cpu_row_since`, `flyout_last_inside`, `cpu_row_hot` | One flyout kind. |
| Window | `ui/flyout.rs` `show_beside` (top = `TIP_METRIC0 − FLY_ALIGN`) | Aligned to the CPU row only. |
| Paint | `paint::FlyoutPaint` / `row`; `TipPaint.cpu_row_hot` | CPU strings and percent values hard-coded. |

## 3. Behavior

### 3.1 Hover model (changes to cpu-details.md §3.1)

The CPU row and the RAM row are both **detail rows**. Each has a hot rect: the row
plus the `ROW_HOT_X` / `ROW_HOT_Y` highlight margin, as `cpu_row_rect` has today.

- **Opening:** the cursor rests in a detail row's hot rect for `flyout::DELAY`
  (300 ms) → the flyout opens with that row's content, aligned with that row.
- **Switching:** while the flyout is open, the cursor rests on the *other* detail
  row for `DELAY` → the flyout changes kind and moves to line up with the new row.
  It does **not** hide in between, so nothing flickers. Until the switch happens
  the flyout keeps its current content.
- **Staying open:** the cursor is in *any* detail row's hot rect, in the tooltip ↔
  flyout bridge or in the flyout. (Counting any detail row keeps the grace timer
  from closing the CPU flyout while the cursor moves down to RAM.)
- **Closing:** outside all of those for `flyout::GRACE` (200 ms), as today. GPU,
  Disk and the network rows close it after the grace period.
- **Highlight:** the hovered detail row is highlighted. When no detail row is
  hovered, the row the open flyout belongs to stays highlighted (today's
  `cpu_row_hot` rule, made per row).

Unchanged: the tooltip delay, the tooltip staying open while hovered, right-click
→ menu, `follow_strip`, theme and DPI handling.

### 3.2 Flyout placement

`flyout_origin` is unchanged. Only the vertical offset depends on the row:

```
top_offset(row) = TIP_METRIC0 + row.index() * TIP_METRIC_STEP − FLY_ALIGN
                = 24 (CPU) · 55 (RAM)        // 96-DPI px; RAM matches the design p(270,55)
```

The existing vertical clamp keeps it on screen when the tooltip has opened above
the strip.

### 3.3 RAM flyout content (96-DPI px)

It has the same frame and geometry as the CPU flyout: `FLY_WIDTH` 248, height 254
(`FLY_HEIGHT`), 5 rows of 22 with gap 9, divider, others line, footer. Only the
texts and values change:

| Part | CPU (today) | RAM |
|---|---|---|
| Header right | "by CPU · N running" | "by memory · N running" |
| Row value | `process_percent` "9.8 %" | `memory_size_text` "2.14 GB" / "412 MB" |
| Value slot (name ellipsis limit) | width of "100.0 %" | width of "00.00 GB" |
| Bar fill | app % of all CPU | app bytes / installed RAM (`view.ram.total`) |
| Value + bar color | `Load::of(app %)` | `Load::of(app share of RAM %)`: an app holding > 60 % of RAM turns amber, > 85 % red |
| Others | sum of the remaining apps' % | sum of the remaining apps' bytes, `memory_size_text` |
| Footer | "Grouped by app · updates every 1 s" | "Private working set · updates every 1 s" |
| Icon | generic app glyph `ECAA` | same (real icons are still CPU P6 and would serve both) |

Number format, `memory_size_text(bytes: u64) -> String`, binary units like
`memory_text`:

| Bytes | Text |
|---|---|
| < 1 GiB | whole MiB: "412 MB", "0 MB" |
| 1 GiB to < 10 GiB | two decimals: "2.14 GB" |
| ≥ 10 GiB | one decimal: "12.3 GB" |

So at most 7 characters, which fits the "00.00 GB" slot. *Design follow-up:* the
board shows Others as "4.6 GB". With this rule it is "4.60 GB". Update the design
to match (§8).

States:

- **Ready:** the list as above. RAM is ready from the **first** process reading,
  the baseline taken when the tooltip opens (§4.3), so the RAM flyout never shows
  "Measuring…" in practice.
- **Off / Measuring** (no reading yet): "Measuring…" centered, header "by memory",
  others and footer left blank. This is the CPU flyout's code path.
- **Unavailable:** "Process list unavailable".
- **Bar without a total:** when `view.ram` is `None`, the bars stay empty and the
  values are still shown.
- **Demo** (`WINHELPER_DEMO`, debug builds): the design's data (Edge ×14 2.14 GB,
  Visual Studio Code ×9 1.38 GB, Antimalware Service 412 MB, Desktop Window
  Manager 286 MB, Windows Explorer 178 MB, others 4.60 GB, 214 running).

## 4. Data: per-process memory

### 4.1 Source

The process query is the same `SystemProcessInformation` call the CPU flyout
already makes. `SYSTEM_PROCESS_INFORMATION.WorkingSetPrivateSize` (offset 8,
already in `RawEntry`) is the process's **private working set** in bytes. It is
the per-process figure Task Manager's Processes tab shows in its Memory column,
and it needs no extra handles, rights or calls.

| Option | Verdict |
|---|---|
| **`WorkingSetPrivateSize` from the existing query** | **Chosen.** Free: same buffer, same call, every process including protected ones. |
| `PrivatePageCount` (commit) from the same struct | Later fields of the struct. Commit is not what Task Manager's main view shows and confuses users ("Chrome uses 9 GB"). Not used. |
| `K32GetProcessMemoryInfo` per process | One `OpenProcess` per process per second, fails on protected processes. Rejected, for the same reasons as for CPU. |

### 4.2 Model changes (`metrics/process.rs`)

`Entry` gets `private: u64` (`working_set_private_size.max(0) as u64`).

Rankings become generic over the measured value, and `ProcessList` carries both:

```rust
/// One app in a top list (all processes with the same image name).
pub struct AppUsage { pub name: String, pub count: u32, pub value: f64 }   // replaces AppCpu
/// `value` is % of all CPU in `cpu`, bytes of private working set in `memory`.
pub struct TopList { pub top: Vec<AppUsage>, pub others: f64 }
pub struct ProcessList {
    /// `None` until two readings at least `MIN_WINDOW` apart exist.
    pub cpu: Option<TopList>,
    pub memory: TopList,
    pub running: u32,
}
```

- `rank` stays the CPU ranking (delta math unchanged). It returns its groups'
  deltas in the shared `Ranked` shape.
- New pure `rank_memory(now: &[Entry], n: usize) -> Ranking`: group by lowercase
  image excluding PID 0, sum `private` per group, sort by bytes descending with
  ties by name, top `n`, `others` = sum of the rest. No `prev` and no `None` case.
- Factor out the grouping both share (`group(now, |e| value)`), so the two
  rankings cannot drift apart in how they group, count or tie-break.
- `ProcSampler::sample` builds both rankings from one `read()`. Display names go
  through the existing cache (`display_name`). An app in both top lists is looked
  up once.

Kernel pseudo-processes ("System", "Registry", "Memory Compression", "Secure
System") are ranked like any other group. "Memory Compression" can rank high on
a machine under memory pressure. That is real, but Task Manager hides it from its
Processes tab (open question §10.2).

### 4.3 Sampler timing

`sample()` currently returns `Measuring` without reading when it is called less
than `MIN_WINDOW` after the baseline. Change this:

- `baseline()` also keeps the memory ranking of its reading (`self.last_memory`).
- Inside `MIN_WINDOW`, `sample()` returns `Ready(ProcessList { cpu: None, memory:
  last_memory, running })`, so the RAM flyout has data on the first snapshot after
  the tooltip opens.
- After `MIN_WINDOW`: one `read()`, `cpu = rank(...)` (still `None` on a zero
  denominator), `memory = rank_memory(...)`.
- `Processes::Measuring` stays for "detail on, no successful reading yet".

Sampling runs only while the tooltip is open (`set_detail`), as today. Memory
ranking adds a hash-map pass and a sort over about 200 groups. The extra cost is
negligible next to the query itself.

### 4.4 Plumbing

- `metrics/mod.rs` re-exports `AppUsage` / `TopList` instead of `AppCpu`.
  `MetricsSnapshot` is unchanged (it already carries `processes`).
- `ui/view.rs`:
  - re-exports the new types.
  - `running_text(label: &str, running: Option<u32>)` gives "by memory · 214
    running" or "by memory".
  - new `memory_size_text(u64)`.
  - new `memory_share(bytes: u64, total: u64) -> f32` gives 0–100, and 0 for a
    zero total.
- `ui/demo.rs`: each demo state fills both lists.

## 5. UI implementation

### 5.1 Detail rows (`ui/layout.rs`, pure + tested)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailRow { Cpu, Ram }                       // index(): 0, 1 (tooltip metric order)
pub const DETAIL_ROWS: [DetailRow; 2] = [DetailRow::Cpu, DetailRow::Ram];

pub fn detail_row_rect(tip: &RECT, row: DetailRow, dpi: u32) -> RECT   // replaces cpu_row_rect
pub fn flyout_top_offset(row: DetailRow) -> i32                        // §3.2, 96-DPI px
pub enum HoverSpot { Outside, Strip, Tip, Row(DetailRow), Flyout }     // CpuRow → Row(Cpu)
```

`hover_spot` checks the flyout and its bridge first, as today, then each
`DETAIL_ROWS` hot rect, then the tooltip. The CPU and RAM hot rects do not
overlap: the CPU rect ends 5 px below the CPU bar and the RAM rect starts 5 px
above the RAM row, and `TIP_METRIC_GAP` 8 < 5 + 5, so a cursor between them is in
one of the two. If the 2 px overlap ever matters, CPU wins because it is checked
first. Add a test for the boundary.

### 5.2 State (`ui/state.rs`)

Replace the CPU-specific fields:

| Today | New |
|---|---|
| `flyout_shown: bool` | `flyout_row: Option<DetailRow>`: which flyout is open |
| `cpu_row_since: Option<Instant>` | `row_since: Option<(DetailRow, Instant)>`: resting on that row since |
| `flyout_last_inside: Option<Instant>` | unchanged |
| `cpu_row_hot: bool` | `hot_row: Option<DetailRow>` |

### 5.3 Hover timer (`ui/window.rs` `on_hover_timer`)

Per poll, inside `state::with`:

1. `Outside` → `end_hover` (resets the flyout state, as now).
2. Tooltip delay, as now.
3. `Row(r)`: if `row_since` is not on `r`, set it to `(r, now)`.
   Any other spot sets `row_since = None`.
4. `Row(_) | Flyout` → `flyout_last_inside = now`.
5. If `row_since = (r, t)` with `now − t ≥ DELAY` and `flyout_row != Some(r)`, set
   `flyout_row = Some(r)` and `a.show_flyout = Some(r)`. This covers both opening
   and switching.
6. Otherwise, if the flyout is open and `flyout_last_inside` is older than `GRACE`,
   reset and hide it.
7. `hot = match spot { Row(r) => Some(r), _ => flyout_row }`. When it changes,
   repaint the tooltip.

Outside the borrow: `flyout::show_beside(fly, tip, row, dpi)`, which moves the
flyout, invalidates it and shows it. Showing a window that is already visible
just moves and repaints it.

`follow_strip`, `on_theme_change`, `WM_DPICHANGED` and `show_menu` pass the open
`flyout_row`, or hide the flyout as today. `on_metrics` already invalidates the
flyout when it is shown. It now tests `flyout_row.is_some()`.

### 5.4 Window (`ui/flyout.rs`)

- `show_beside(flyout, tip, row: DetailRow, dpi)` uses
  `scale(flyout_top_offset(row), dpi)` instead of `TIP_METRIC0 − FLY_ALIGN`.
- The window title becomes "WinHelper details". The class name is unchanged.
- `on_paint` passes `row: ui.flyout_row` (nothing to paint when `None`) and
  `ram_total: ui.view.ram.map(|m| m.total)` to `FlyoutPaint`.
- Update the module doc: the flyout serves CPU and RAM.

### 5.5 Painting (`ui/paint.rs`)

- `TipPaint.cpu_row_hot: bool` becomes `hot_row: Option<DetailRow>`. The highlight
  top is `TIP_METRIC0 + row.index() * TIP_METRIC_STEP − ROW_HOT_Y`, and the drawing
  code is unchanged. The highlight is still drawn behind the row, so the row
  content does not move (cpu-details.md §3.2).
- `FlyoutPaint` gets `row: DetailRow` and `ram_total: Option<u64>`. A small
  per-kind description keeps `draw` / `row` generic:

```rust
struct FlyoutKind {
    by: &'static str,          // "CPU" | "memory"
    footer: &'static str,
    widest_value: &'static str, // "100.0 %" | "00.00 GB"
}
// list:  cpu → processes.cpu (None ⇒ "Measuring…"), memory → Some(&processes.memory)
// value: cpu → process_percent(v), share = v
//        ram → memory_size_text(v), share = ram_total.map_or(0, |t| memory_share(v, t))
```

- `row()` takes `(name, count, value_text, share)` instead of `&AppCpu`. The name /
  count / ellipsis math stays the same, but measures `widest_value` instead of the
  hard-coded "100.0 %".

### 5.6 Theme

No new colors. The RAM row highlight uses `row_hover` / `row_hover_border`, and
values and bars use `Load` as the CPU flyout does.

## 6. Constraints check

| Constraint | How it is met |
|---|---|
| No new crates / `windows` features | Only existing code paths. The memory value comes from the query already made. |
| Binary < 1 MB | A few hundred lines of logic. Check the release size in P5. |
| RAM < 10 MB | One more `Vec` of at most 5 entries + others. No new buffers. |
| Idle CPU < 0.5 % | Sampling still runs only while the tooltip is open. Memory ranking is one extra pass over the parsed entries. |
| `unsafe` confined | No new `unsafe`. `parse` reads one more field of the existing record. |
| Degrade, don't crash | Query failure → "Process list unavailable". Unknown RAM total → empty bars, values still shown. |
| DPI | All offsets through `scale`. `flyout_top_offset` is in 96-DPI px like the other constants. |

## 7. Implementation phases

Each phase builds and passes fmt / clippy `-D warnings` / test on its own.

| Phase | Work | Tests |
|---|---|---|
| **P1 Data** | `Entry.private`, the shared grouping helper, `rank_memory`, `AppUsage` / `TopList` / new `ProcessList`, `sample` returning both lists (memory from the baseline inside `MIN_WINDOW`). Update the `#[ignore]` live test to print both lists. Update existing callers (paint, demo) mechanically so everything still builds, with CPU behavior unchanged. | `offset_of!(RawEntry, working_set_private_size) == 8`; `parse` copies `private` (extend the synthetic two-record test); `rank_memory`: grouping ignoring case, counts, Idle (PID 0) excluded, order + name tie-break, `others`, empty input; existing `rank` tests still pass on the shared helper |
| **P2 View** | `memory_size_text`, `memory_share`, `running_text(label, …)`, demo data for RAM. | `memory_size_text`: 0, 1 MiB − 1, 412 MiB, 1 GiB boundary, 2.14 GiB, 9.999 GiB rounding, 12.3 GiB, `u64::MAX` stays ≤ 8 chars; `memory_share`: zero total, over 100 % clamped; `running_text` with both labels |
| **P3 Layout** | `DetailRow`, `detail_row_rect` (replaces `cpu_row_rect`), `flyout_top_offset`, `HoverSpot::Row`. | `detail_row_rect` CPU (same values as today's `cpu_row_rect` test) and RAM at 100 / 150 %; `flyout_top_offset` 24 / 55; `hover_spot` returns `Row(Ram)` on the RAM row and `Row(Cpu)` on the CPU row, the boundary between them, the bridge still `Flyout` |
| **P4 Hover + window** | `Ui` field changes, the `on_hover_timer` rules of §5.3 (open, switch without hiding, grace across rows, highlight), `show_beside(row)`, `follow_strip` / theme / DPI / menu / `on_metrics` with `flyout_row`. | – (Win32 timing; covered by §9 manual checks) |
| **P5 Paint** | `TipPaint.hot_row`, `FlyoutPaint { row, ram_total }`, `FlyoutKind`, generic `row()`. Measure the release binary. | – |
| **P6 Docs** | PLAN.md §2 (RAM row opens the flyout; switching rows), §5.7 (memory source: private working set), §9 (checks below); project-index.md (`DetailRow`, `HoverSpot::Row`, `detail_row_rect`, `flyout_top_offset`, `Ui` fields, `AppUsage` / `TopList`, `memory_size_text`, `memory_share`, tests, flyout row in §1); CLAUDE.md status line; mark this spec built; cpu-details.md §10 Q3 answered. | – |

## 8. Design follow-ups

- Others in the design: "4.6 GB" → "4.60 GB" (§3.3 number format).
- The RAM highlight in the design insets the row content, like the CPU one did.
  The code draws it behind the row, so the content does not move. Redraw both to
  match (cpu-details.md §8).
- Light version of the RAM flyout and highlight.
- A high-memory row (an app > 60 % of RAM: amber value and bar).

## 9. Manual verification (add to PLAN.md §9)

- Compare the top apps and sizes with Task Manager → Processes, Memory column, with
  rows grouped by app. Expect the same order and values within a few percent
  (Task Manager groups some apps across several exe names, which we do not).
- With the tooltip open, move CPU row → RAM row: the flyout switches content and
  moves down about 31 px without closing or flickering. Move RAM → CPU: it
  switches back. Move RAM → GPU: it closes after about 200 ms.
- Move diagonally from the RAM row to the flyout: it stays open.
- Open the tooltip and go straight to the RAM row: the list appears at once (no
  "Measuring…").
- With the strip at the bottom edge (tooltip opens above it), the RAM flyout
  stays on screen.
- Allocate memory in a test app (e.g. a 2 GB buffer) and watch it climb to the top
  of the list. Past 60 % of RAM its value and bar turn amber.
- 100 % / 150 % DPI and dragging between monitors with the RAM flyout open.

## 10. Open questions

1. **Units:** absolute sizes (chosen, as in the design and Task Manager) or % of
   RAM like the CPU flyout? The bar already shows the share.
2. **Memory Compression:** rank it like other processes (chosen; it is real use)
   or hide it as Task Manager's Processes tab does?
3. **Suspended UWP apps:** Task Manager shows "active private working set", which
   leaves out the pages of suspended apps. Ours includes them, so a suspended app
   can rank higher here than in Task Manager. This is acceptable for v1.
4. **Generic flyout:** with `DetailRow` and `FlyoutKind` in place, GPU (per-process
   GPU engine use) and Disk (per-process I/O bytes, which the same struct also has)
   flyouts become mostly data work. Keep them out of scope until asked.
   **Answered:** Disk built as [disk-details.md](disk-details.md); GPU still open.
