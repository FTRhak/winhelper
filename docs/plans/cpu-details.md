# Spec: CPU details flyout (top 5 apps by CPU)

Status: **implemented** (P1–P5, P7), except P6 (real app icons; a generic glyph is drawn).
Where the code differs from this spec:

- The view carries one `Processes { Off, Measuring, Ready(ProcessList), Unavailable }`
  enum (in `metrics/process.rs`) instead of `processes` + `processes_state`.
- `HoverRects` has no `cpu_row` field: `hover_spot` derives the row from the tooltip
  rect via `cpu_row_rect`.
- Display names: up to 3 PIDs per group are tried for the exe path, and protected
  system processes that cannot be opened (`dwm.exe`, `MsMpEng.exe`, `csrss.exe`, …)
  get a built-in Task Manager name (`KNOWN`) before the ".exe"-stripped fallback.
- A sample less than 250 ms after the baseline returns `Measuring` and keeps the
  baseline, so the first shares are never computed over a near-zero window.
- The header's right text uses the caption font (10 px semibold, dim); there is no
  10 px regular font.

Design: `design/WinHelper.bl`, board "WinHelper · Minimal",
section **"CPU details"** (dark tooltip with the CPU row hovered, plus the flyout
"CPU flyout / Dark") · Related: [PLAN.md](../PLAN.md) §2, §4, §5, §9

## 1. Goal

When the cursor rests on the **CPU row of the detail tooltip**, a second popup
(the *flyout*) opens beside the tooltip. It lists the 5 apps using the most CPU
right now, grouped by app the way Task Manager's Processes tab groups them, with
each app's share of total CPU. It refreshes every second while it is open.

```
┌ tooltip ─────────────────────┐   ┌ flyout ──────────────────────────────┐
│ SYSTEM                       │   │ TOP PROCESSES   by CPU · 214 running │
│┌────────────────────────────┐│   │ ▢ Microsoft Edge ×14         9.8 %   │
││▣ CPU          58 °C  42 %  ││ ─▶│ ▔▔▔▔▔                                │
││████████░░░░░░░░░░░░░░░░░░░ ││   │ ▢ Visual Studio Code ×9      7.1 %   │
│└────────────────────────────┘│   │ … 3 more rows …                      │
│ ▤ RAM   10.1 / 16.0 GB 63 %  │   │──────────────────────────────────────│
│ …                            │   │ Other processes             14.9 %   │
                                    │ Grouped by app · updates every 1 s   │
                                    └──────────────────────────────────────┘
```

Out of scope (later ideas): the same flyout for RAM / GPU / Disk, killing or
opening a process, per-service splitting of `svchost.exe`, history graphs.

## 2. Current state and the blocker

- The tooltip (`src/ui/tooltip.rs`) is created with `WS_EX_TRANSPARENT` and
  answers `WM_NCHITTEST` with `HTTRANSPARENT`, so mouse input passes through it.
- `window::on_hover_timer` polls the cursor every 100 ms and calls `end_hover`
  as soon as the cursor is outside the strip, the close button and the bridge
  between them (`layout::in_hover_zone`). `end_hover` hides the tooltip.

So moving the cursor from the strip down to the tooltip closes the tooltip
before the CPU row can be reached. **The tooltip has to become "sticky"**: it
stays open while the cursor is on it. This is the main behavior change in this
feature, and PLAN.md §2 has to be updated to describe it.

## 3. Behavior

### 3.1 Hover model

The hover zone is everything the cursor can be on without the popups closing:

| Zone | When it counts |
|---|---|
| Strip, close button, strip ↔ close bridge | always (today's `in_hover_zone`) |
| Tooltip rect | while the tooltip is shown |
| Strip ↔ tooltip bridge (the 6 px `TIP_GAP`, over the horizontal overlap of strip and tooltip) | while the tooltip is shown |
| Flyout rect | while the flyout is shown |
| Tooltip ↔ flyout bridge (the 6 px `FLY_GAP`, over the vertical overlap of tooltip and flyout) | while the flyout is shown |

- When the cursor leaves the whole zone, `end_hover` runs as today and also hides
  the flyout.
- **Opening:** the cursor enters the *CPU row hot rect* of the shown tooltip
  (§4.3) → `cpu_row_since = now`. After `FLYOUT_DELAY` = **300 ms** inside it, the
  flyout opens. Leaving the hot rect before then resets the timer.
- **Staying open:** the flyout stays open while the cursor is in the CPU row hot
  rect, the tooltip ↔ flyout bridge or the flyout.
- **Closing:** once the cursor has been outside those three for
  `FLYOUT_GRACE` = **200 ms** (2 polls), the flyout closes. This allows a
  diagonal move from the row to the flyout. Moving onto RAM / GPU / Disk closes
  it after the grace period. The tooltip stays open.
- The context menu (strip, tray, or right-click on the tooltip or flyout) hides
  both popups, as `show_menu` already does for the tooltip.
- Dragging the strip: `follow_strip` moves the tooltip and then the flyout.
- Theme change, `WM_DPICHANGED`: repaint and resize the flyout like the tooltip.

All of this stays in the existing 100 ms `HOVER_TIMER` poll. No new timer and no
`TrackMouseEvent`.

### 3.2 Tooltip changes

- **Hit-testable:** drop `WS_EX_TRANSPARENT` and answer `HTCLIENT` instead of
  `HTTRANSPARENT`. Keep `WS_EX_NOACTIVATE` and `MA_NOACTIVATE`, so a click never
  takes focus from the user's app. Clicks on the tooltip do nothing. A right-click
  (`WM_RBUTTONUP`) opens the panel's context menu, as the tooltip footer
  ("right-click for menu") already promises.
- **CPU row highlight** while the cursor is in the hot rect or the flyout is
  open: a rounded rect (radius 4) filled with `palette.row_hover` and a 1 px
  border in `palette.row_hover_border`. It is drawn *behind* the row and extends
  6 px left / right and 5 px up / down past the row's content box. The row
  content does not move. (The design inset the content instead. Update the design
  to match this when the light version is added, §8.)

### 3.3 Flyout placement

- To the **right** of the tooltip, `FLY_GAP` = 6 px away. Top =
  `tooltip.top + TIP_METRIC0 − FLY_ALIGN` (`FLY_ALIGN` = 9), so the list header
  sits level with the CPU row, as in the design.
- If it would leave the work area on the right, it flips to the **left** of the
  tooltip. If it still does not fit, it is clamped inside the work area.
- Vertically clamped into the work area (this matters when the tooltip has
  flipped above the strip near the bottom edge).
- Pure function: `layout::flyout_origin(tip: &RECT, work: &RECT, w, h, gap, align) -> POINT`.

### 3.4 Flyout content (96-DPI px, from the design)

| Part | Spec |
|---|---|
| Panel | width `FLY_WIDTH` 248, padding 12 / 14, radius 8, `tip_bg`, border `tip_border`, drop shadow like the tooltip |
| Header (13) | left "TOP PROCESSES" (caption font, `secondary`); right "by CPU · N running" (caption, `stale_label`-like dim) |
| List | 5 rows, gap 9. Row = line 16 + gap 4 + bar 2 = 22 |
| Row line | icon 13 · gap 6 · name (Segoe UI 12, `value`, end-ellipsis) · gap 6 · "×N" (Consolas 10, dim, only if N > 1) · right: "9.8 %" (Consolas 12) |
| Row bar | full width, 2 px, track `track`, fill = app % of 100 % total, color `Load::of(app %).bar_color` |
| Value color | `Load::of(app %).text_color` (an app above 60 % of the whole machine turns amber / red) |
| Divider | 1 px `track`, 10 above and below |
| Others (15) | "Other processes" (Segoe UI 11, `secondary`), right "14.9 %" (Consolas 11, `secondary`) |
| Footer (15) | "Grouped by app · updates every 1 s" (Segoe UI 11, dim) |

Height: 12 + 13 + 10 + 146 + 10 + 1 + 10 + 15 + 10 + 15 + 12 = **254**. The
height stays fixed with fewer than 5 apps (empty rows are left blank), so the
popup never jumps.

States:

- **Measuring:** no delta yet (§5.3). The list area shows "Measuring…" centered,
  the header shows "by CPU", and Others / the footer are blank.
- **Unavailable:** the process query failed. The list shows "Process list
  unavailable".
- **Demo** (`WINHELPER_DEMO`, debug builds): the design's data (Edge ×14 9.8,
  Visual Studio Code ×9 7.1, System 4.2, Antimalware Service 3.6, Desktop Window
  Manager 2.4, Others 14.9, 214 running).

Number format: one decimal place, clamped to 0.0–100.0, NaN → 0.0, so
`"9.8 %"`, `"42.0 %"` and `"0.0 %"`.

Icons: phase 1 draws a generic Segoe MDL2 app glyph (e.g. `ECAA` AppIconDefault)
in `label` color. Phase 2 (§7, P6) draws the exe's real small icon.

## 4. UI implementation

### 4.1 New window: `src/ui/flyout.rs`

The same pattern as `tooltip.rs`: class `WinHelper.Flyout`, `CS_DROPSHADOW`,
`WS_POPUP`, `WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE` (not
transparent), owned by the panel, `round_corners(hwnd, false)`, full opacity.
Public API: `create`, `show_beside(flyout, tip, dpi)`, `hide`. `wnd_proc`:
`WM_NCHITTEST` → `HTCLIENT`, `WM_MOUSEACTIVATE` → `MA_NOACTIVATE`,
`WM_RBUTTONUP` → panel menu, `WM_ERASEBKGND`, `WM_PAINT` (`BackBuffer` +
`FlyoutPaint`).

### 4.2 State (`src/ui/state.rs`)

Add to `Ui`:

```rust
pub flyout: HWND,
pub flyout_shown: bool,
/// Cursor entered the CPU row hot rect; `None` when outside.
pub cpu_row_since: Option<Instant>,
/// Last poll at which the cursor was on the row / bridge / flyout.
pub flyout_last_inside: Option<Instant>,
```

`update_border` gets a `flyout` branch (`tip_border`).

### 4.3 Hover logic (`src/ui/layout.rs`, pure + tested)

Replace the boolean `in_hover_zone` with a classifier the timer can act on:

```rust
pub struct HoverRects { strip: RECT, close: RECT, tip: Option<RECT>, flyout: Option<RECT>, cpu_row: Option<RECT> }
pub enum HoverSpot { Outside, Strip, Tip, CpuRow, Flyout }   // bridges map to the side they lead to
pub fn hover_spot(pt: POINT, r: &HoverRects) -> HoverSpot
pub fn cpu_row_rect(tip: &RECT, dpi: u32) -> RECT          // screen rect of the row incl. the 6/5 px highlight margin
```

The strip ↔ tooltip bridge maps to `Tip` and the tooltip ↔ flyout bridge to
`Flyout`. `window::on_hover_timer` builds `HoverRects` from `GetWindowRect`,
asks `hover_spot`, then:

1. `Outside` → `end_hover` (also hides the flyout and resets the flyout state).
2. Tooltip delay as today.
3. `CpuRow` → set `cpu_row_since` if `None`. Open the flyout when
   `FLYOUT_DELAY` has passed. Repaint the tooltip when the highlight changes.
4. `CpuRow | Flyout` → `flyout_last_inside = now`. Anything else while the
   flyout is shown → hide it once `FLYOUT_GRACE` has passed since
   `flyout_last_inside`.
5. Call `Sampler::set_detail(tip_shown)` whenever `tip_shown` changes (§5.4).

Keep the `state::with` rule: compute inside, call `ShowWindow` / `SetWindowPos`
outside.

### 4.4 Painting (`src/ui/paint.rs`)

- `TipPaint` gets `cpu_row_hot: bool` and draws the highlight before the CPU row.
- New `FlyoutPaint { width, height, dpi, palette, fonts, procs: Option<&ProcessList>, measuring: bool }`
  with helpers `header`, `row`, `others`, `footer`. Reuse `Fonts`: `caption`,
  `text`, `small`, `value`, `detail`, `unit`, `tip_icon`. No new fonts.
- `gdi::text` already takes `DT_END_ELLIPSIS`. The name rect = row width − icon −
  gaps − count width − value slot (measure "100.0 %" once with `text_width`).

### 4.5 Theme (`src/ui/theme/mod.rs`)

Add `row_hover` and `row_hover_border` to `Palette`: dark `#363636` / `#4A4A4A`
(from the design), light `#F1F3F6` / `#DADDE2` (to confirm with the light design,
§8).

### 4.6 Messages and window wiring

- `window::create`: create the flyout after the tooltip.
- `on_metrics`: when the snapshot carries a process list, copy it into the view
  and invalidate the flyout (only when it is shown).
- `show_menu`, `end_hover`, `follow_strip`, `on_theme_change`, `WM_DPICHANGED`:
  include the flyout.
- No new `WM_APP_*` message. Process data rides on `WM_APP_METRICS`.

## 5. Data: per-process CPU

### 5.1 Source: `NtQuerySystemInformation(SystemProcessInformation)`

| Option | Verdict |
|---|---|
| **`NtQuerySystemInformation(SystemProcessInformation = 5)`** | **Chosen.** One call returns every process with PID, image name, create / user / kernel time. No per-process handles, no admin, works for protected processes. About 1–3 ms per call. |
| PDH `\Process(*)\% Processor Time` | Instance names like `chrome#3` without PIDs that shift as processes exit; enumerating the Process object is known to be slow and CPU-heavy. |
| Toolhelp32 + `OpenProcess` + `GetProcessTimes` | 200+ handle opens per second; fails on some protected processes. |

Resolve it with `GetProcAddress(ntdll, "NtQuerySystemInformation")`, the same way
`connectivity.rs` resolves its API. That avoids a new `windows` feature and the
`Wdk` struct definitions. Define our own `#[repr(C)]` header struct with the
well-known x64 / ARM64 layout and read only what we need:

| Offset | Field |
|---|---|
| 0 | `NextEntryOffset: u32` |
| 32 | `CreateTime: i64` |
| 40 | `UserTime: i64` (100 ns) |
| 48 | `KernelTime: i64` (100 ns) |
| 56 | `ImageName: UNICODE_STRING` (len u16, max u16, pad, ptr) |
| 80 | `UniqueProcessId: usize` |

Pin the layout with `std::mem::offset_of!` assertions in a test (stable Rust
1.77+). The target is 64-bit only (PLAN.md targets x64 and ARM64).

Buffer: keep a `Vec<u8>` in the sampler and reuse it every sample. It starts at
512 KB. On `STATUS_INFO_LENGTH_MISMATCH` (0xC0000004), grow it to the returned
length + 64 KB and retry, at most 3 times, with a 4 MB cap. Above the cap the
list is `Unavailable`. Walk the entries with `NextEntryOffset`, bounds-checked
against the returned length. The walk is the only `unsafe` code.

### 5.2 Math (pure, tested)

- Key each process by `(pid, create_time)`, so a reused PID is never mixed with
  its predecessor. Value = `user + kernel` (100 ns).
- Delta = this sample − previous sample, only for keys present in both. New
  processes start counting from their second sample. Exited ones drop out. A
  negative delta counts as 0.
- **Denominator = the sum of all deltas, including the Idle process (PID 0)**,
  whose times are the idle time of all CPUs. That gives "share of total machine
  CPU" without querying the CPU count, and it matches Task Manager's Processes
  tab. (DPC / interrupt time belongs to no process. It is small and ignored.)
- Group by lowercase image name, excluding PID 0. Group % = Σ deltas / denominator
  × 100. Group count = number of live processes with that name.
- Sort by % descending, ties broken by name. Top 5 → `top`. `others` = Σ of the
  remaining groups. `running` = number of processes excluding PID 0.

```rust
// src/metrics/process.rs
pub struct AppCpu { pub name: String, pub count: u32, pub cpu: f32 }   // cpu in %
pub struct ProcessList { pub top: Vec<AppCpu>, pub others: f32, pub running: u32 }
pub struct ProcSample { key: (u32, i64), image: String, time: u64 }    // parsed entry
pub fn top_apps(prev: &HashMap<(u32, i64), u64>, now: &[ProcSample], n: usize) -> Option<ProcessList>
```

`top_apps` returns `None` when the denominator is 0 (first sample, or two samples
in the same tick).

### 5.3 Display names

The design shows "Microsoft Edge" instead of `msedge.exe`. Name resolution
happens on the metrics thread and is cached per image name:

1. `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` on one PID of the group →
   `QueryFullProcessImageNameW` → path.
2. `GetFileVersionInfoSizeW` / `GetFileVersionInfoW` / `VerQueryValueW`
   `\StringFileInfo\<lang><cp>\FileDescription` (first translation from
   `\VarFileInfo\Translation`).
3. Fallback: the image name without `.exe` (`"msedge"`). Special cases with no
   file: `System`, `Registry`, `Memory Compression`, `Secure System` are shown
   as is.

Cache: `HashMap<String, String>` (image → display name). Drop entries not seen
for 60 samples so it cannot grow without bound. A failed lookup is cached as the
fallback and is not retried every second.

New `windows` feature: `Win32_Storage_FileSystem` (version APIs, `version.dll`).
`OpenProcess` / `QueryFullProcessImageNameW` are in `Win32_System_Threading`,
which is already enabled. Check the release binary size after adding it (budget
< 1 MB).

### 5.4 When it runs

Process sampling costs a few ms and allocates, so it runs **only while the
tooltip is shown**. The flyout is not visible yet then, but data is ready by the
time it opens:

- `Sampler::set_detail(bool)` sets a new `detail: AtomicBool` in `Shared` and
  wakes the thread on false → true, like `set_active`.
- In `run`: when `detail` is set, each tick (always `FAST_INTERVAL`, since hover
  makes the sampler active) also calls `ProcSampler::sample()`. When `detail`
  becomes false, drop the previous-sample map (the next opening starts fresh with
  "Measuring…") and shrink the buffer if it is above 1 MB.
- Timeline: the tooltip opens at about 400 ms (baseline taken), the flyout opens
  no earlier than about 700 ms, and the first real list arrives about 1 s after
  the tooltip opened. The flyout may show "Measuring…" for up to about 0.7 s on
  a fast move.

### 5.5 Plumbing

- `MetricsSnapshot` gets `processes: Option<ProcessList>`. That struct holds
  `String`s, so `MetricsSnapshot` loses `Copy` (keep `Clone`). Check its uses;
  `take_latest` already moves it out.
- `PanelView` gets `processes: Option<ProcessList>` plus `processes_state:
  ProcState { Off, Measuring, Ready, Unavailable }`. Avoid repainting the flyout
  when it is hidden.
- `ui::view` gets the formatters `process_percent(f32) -> String`,
  `count_text(u32) -> Option<String>` ("×14", `None` for 1) and
  `running_text(u32) -> String` ("by CPU · 214 running").

## 6. Constraints check

| Constraint | How it is met |
|---|---|
| No new crates | Only std + `windows`. |
| Binary < 1 MB | One more `windows` feature (version APIs), a small module. Measure in P2. |
| RAM < 10 MB | Process buffer 0.5–1 MB, only while the tooltip is open; name cache of about 200 short strings. |
| Idle CPU < 0.5 % | Process sampling never runs while the tooltip is closed. |
| `unsafe` confined | The `NtQuerySystemInformation` walk and version-info calls in `metrics/process.rs`; the window procedure in `ui/flyout.rs`. RAII: the process handle in an `OwnedHandle`. |
| Degrade, don't crash | API missing / failing → "Process list unavailable"; name lookup failing → exe name. |
| Localized Windows | No PDH counters; `FileDescription` is localized, which is what Task Manager shows too. |
| DPI | All flyout metrics through `scale`; recomputed on `WM_DPICHANGED`. |

## 7. Implementation phases

Each phase builds and passes fmt / clippy `-D warnings` / test on its own.

| Phase | Work | Tests |
|---|---|---|
| **P1 Data** | `metrics/process.rs`: struct layout, buffer + walk, `top_apps`, display-name cache. `#[ignore]` live test that prints the top 5. | layout offsets; deltas (PID reuse, exited, new, negative); idle as denominator; grouping + counts; top-n order and ties; `others`; `None` on zero denominator; display-name fallback rules |
| **P2 Plumbing** | `set_detail`, `detail` flag in `run`, snapshot / view fields, `ProcState`, formatters, demo data. Measure release size. | `remaining` unchanged; formatters (`process_percent` clamp / NaN, `count_text`, `running_text`) |
| **P3 Sticky tooltip** | Tooltip hit-testable, `HoverRects` / `hover_spot` / bridges, `on_hover_timer` rewrite, right-click on the tooltip opens the menu. No flyout yet: the tooltip just stays open while hovered. | `hover_spot` for each zone, both bridges, tooltip above / below the strip, hidden tooltip / flyout ignored |
| **P4 Flyout window** | `ui/flyout.rs`, `flyout_origin`, `FLY_*` constants, `FlyoutPaint`, open / grace / close logic, `follow_strip` / theme / DPI / menu. | `flyout_origin` right / flip left / clamp / vertical clamp; `FLY_HEIGHT == 254`; `cpu_row_rect` |
| **P5 Highlight + palette** | `row_hover*` palette fields, the highlight in `TipPaint`, light colors. | palette fields present in `DARK` / `LIGHT` (if the theme tests cover fields) |
| **P6 Real icons (optional)** | `SHGetFileInfoW(path, SHGFI_ICON \| SHGFI_SMALLICON)` on the metrics thread, cached per image path in an RAII `Icon` (`DestroyIcon`), shared with the UI through `Arc`; `DrawIconEx` at 13 × 13 scaled px. Fallback: glyph. Watch binary size and GDI handle count (≤ about 50 cached icons, evict with the name cache). | – (Win32 only) |
| **P7 Docs** | PLAN.md §2 (sticky tooltip, flyout behavior), §4 (detail sampling), §5 (new §5.7 per-process CPU), §9 (manual checks below); project-index.md (files, `Ui` fields, `HoverSpot`, palette fields, tests, the `WinHelper.Flyout` class); CLAUDE.md status line. | – |

## 8. Design follow-ups

- Add the light version of the flyout and of the CPU-row highlight to the board.
- Redraw the CPU-row highlight to match §3.2 (drawn behind the row, content not
  moved).
- Draw the "Measuring…" and "Process list unavailable" states, and a
  high-load row (amber / red value and bar).

## 9. Manual verification (add to PLAN.md §9)

- Compare the top apps and their percentages with Task Manager → Processes (CPU
  column, grouped by app) under a load such as a browser video plus a compile.
  Expect the same order and values within about 1–2 points.
- Move strip → tooltip → CPU row → flyout, including diagonally. Nothing closes
  on the way. Moving to the RAM row closes the flyout after about 200 ms; leaving
  everything closes both popups.
- Place the strip at the right screen edge (the flyout flips left) and at the
  bottom edge (the tooltip opens above, the flyout stays on screen).
- Right-click the tooltip and the flyout: the context menu opens and both popups
  close.
- Run 100 % / 150 % DPI and drag between monitors with the flyout open.
- Check idle CPU and RAM with the tooltip closed for a minute (no process
  sampling), and with the flyout open (about 1 % CPU at most on a typical
  machine).
- Run a non-elevated WinHelper and check that elevated / protected processes
  (`MsMpEng`, `System`) still appear with sensible names.

## 10. Open questions

1. **Sticky tooltip:** making the tooltip hover-sticky changes how it feels
   everywhere, not only for CPU: it no longer vanishes when the cursor leaves the
   strip downward. The alternative is to open the flyout from the CPU item **on
   the strip**, which keeps the tooltip click-through but does not match the
   design. This spec assumes the sticky tooltip.
2. **svchost grouping:** all `svchost.exe` processes merge into one "Host
   Process for Windows Services ×80" row. Task Manager splits them by service.
   This is acceptable for v1; a split needs service enumeration per PID.
3. Should the same flyout come to RAM (top by private working set) later? If so,
   keep `FlyoutPaint` generic over a "metric" label and value formatter from the
   start. **Answered:** yes, built as [ram-details.md](ram-details.md); the flyout
   is now generic over `DetailRow`, and `AppCpu` became `AppUsage`.
