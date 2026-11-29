# Spec: Files flyout (top 5 files an app reads / writes)

Status: **implemented** (P0–P6). Where the code differs from this spec:

- Files are keyed by **FileObject** and named by Create events plus the handle-table
  lookup (§4.2, §4.4, §11). There is no NameCreate / FILENAME keyword.
- The handle-table RAM trade-off (§11) was taken as proposed: ≈ 8 MB peak per lookup, at
  most every 5 s, only while the Files flyout is open, freed at once.
- `FileTracer::set_pids(pids, new_app)` re-enables the kernel filter only when the PID set
  changes, and discards the window only on an app switch. `take()` ranks and runs the
  rate-limited lookup in one call.
- `FileWatch` (`metrics/mod.rs`) owns the tracer on the metrics thread: it starts on
  the first target, keeps the session across app switches, drops it when the target is
  `None`, caches `Denied` for the process and `Failed` until the flyout closes, and
  reports "Measuring…" for the first 3 s after start or switch.
- Window: one class, two instances (`flyout::create` tolerates an already registered
  class). `FlyoutPaint.hot_proc` highlights the app row; `FilesPaint` draws the popup.
  `row_highlight` and `share_bar` are shared helpers.
- When the Files flyout switches app, the view shows "Measuring…" until the new app's
  first sample, so the previous app's files never appear under the new name (demo data
  stays).
- Demo: "normal" shows the design's Edge files, "high" shows "Needs administrator
  rights", "offline" shows "No file activity".
- The P0 spike (`filetrace_spike.rs`) is deleted. Its findings are in §11; the live test is
  `metrics::filetrace::live::traces_own_file_io` (elevated).
- Release binary: 314,368 → 367,616 bytes.

Design: `design/WinHelper.bl`, board "WinHelper · Minimal", section **"Disk files details"**
(the tooltip, the Disk flyout with the Microsoft Edge row hovered, "Disk flyout / Dark ·
Edge hover", and the new "Files flyout / Dark") ·
Builds on: [disk-details.md](disk-details.md) (built) · Related: [PLAN.md](../PLAN.md) §2, §4,
§5.7, §9

## 1. Goal

When the cursor rests on an **app row of the Disk flyout**, a second-level flyout opens
beside it. It lists the 5 files that app read and wrote the most bytes to in the last
second, each with its folder, a read / write split and a rate. It refreshes every second
while it is open.

```
 tooltip          Disk flyout                          Files flyout
┌──────────┐     ┌────────────────────────────────┐
│ …        │     │ TOP PROCESSES  by disk I/O · 214│   ┌ FILES     Microsoft Edge ×14 · 38 files ┐
│┌────────┐│ ──▶ │┌──────────────────────────────┐│──▶│ ▢ data_3          R 0.7 · W 0.0 0.7 MB/s│
││ Disk   ││     ││▢ Microsoft Edge ×14  1.7 MB/s││   │   C:\…\Default\Cache\Cache_Data         │
│└────────┘│     │└──────────────────────────────┘│   │ ▔▔▔▔▔▔▔▔▔▔                              │
│ …        │     │ ▢ Visual Studio Code ×9 …      │   │ ▢ History         R 0.4 · W 0.0 0.4 MB/s│
└──────────┘     │ …                              │   │   C:\…\Edge\User Data\Default           │
                 └────────────────────────────────┘   │ … 3 more files …                        │
                                                      │─────────────────────────────────────────│
                                                      │ Other files                    0.1 MB/s │
                                                      │ File reads + writes of this app · 1 s   │
                                                      └─────────────────────────────────────────┘
```

Out of scope: opening a file or its folder, per-file history, files of apps outside
the Disk flyout's top 5, a Files flyout for CPU / RAM rows, network I/O.

## 2. The data problem (read first)

Windows keeps **no per-file I/O counters**. The per-process counters the Disk flyout
uses (`ReadTransferCount` / `WriteTransferCount`) have no file breakdown. Per-file rates
exist only as **events**: the kernel's file I/O instrumentation, consumed through ETW.

| Option | Per-file rates | Admin | Verdict |
|---|---|---|---|
| **ETW real-time session on `Microsoft-Windows-Kernel-File`** | yes | **yes** (or "Performance Log Users") | **Chosen.** The only source of per-file read / write bytes. Runs only while the Files flyout is open. |
| NT Kernel Logger (`EVENT_TRACE_FLAG_FILE_IO_INIT`) | yes | yes | Same data. It is a single system-wide session that other tools (WPR, Process Monitor, Process Explorer) also want, so starting or stopping it would interfere with them. Rejected. |
| Open-handle enumeration (`SystemExtendedHandleInformation` + `DuplicateHandle` + `GetFinalPathNameByHandleW`) | **no**, only which files are open | no, but fails on elevated / protected processes | Doesn't match the design (no rates or bars). Kept as the open question §10.1. |
| Minifilter driver | yes | install a driver | Out of question for this app. |

**Consequence:** only an elevated WinHelper (or a member of the *Performance Log Users*
group) can show this flyout. Everyone else sees the flyout in its **"needs administrator
rights"** state (§3.4). WinHelper's manifest stays `asInvoker`, and it never asks to
elevate itself.

## 3. Behavior

### 3.1 Hover model

The Disk flyout's 5 app rows become **file rows**: hover targets one level below the
tooltip's detail rows. The rules copy the detail-row rules one level down:

- **Opening:** the cursor rests on an app row of the **Disk** flyout (not CPU / RAM) for
  `flyout::DELAY` (300 ms) → the Files flyout opens for that app, aligned with that row.
- **Switching:** with the Files flyout open, resting on another app row for `DELAY`
  switches it to that app without hiding it.
- **Staying open:** the cursor is on any app row, in the Disk flyout ↔ Files flyout
  bridge or in the Files flyout. While the cursor is in the Files flyout, the Disk
  flyout and the tooltip count as hovered too (they stay open).
- **Closing:** outside all of those for `flyout::GRACE` (200 ms). The Files flyout also
  closes when the Disk flyout closes or switches to CPU / RAM, and with the tooltip.
- **Highlight:** the hovered app row is highlighted like a detail row (`row_hover`,
  `row_hover_border`, drawn behind the row). With no app row hovered, the row of the app
  the Files flyout shows stays highlighted.
- **Target is the app, not the row index.** The Disk list re-sorts every second. Once open,
  the Files flyout follows the **app** (lowercase image name) and stays where it opened.
  The highlight moves with the app's current row, and it disappears when the app leaves
  the top 5, while the Files flyout keeps showing that app.

### 3.2 Placement (96-DPI px)

- **Horizontal:** `FLY_GAP` (6) beyond the Disk flyout, **on the same side** the Disk
  flyout sits relative to the tooltip (right of it normally, left of it when the Disk
  flyout was flipped). If that side has no room, it goes to the other side of the
  tooltip + flyout pair. If neither fits, it is clamped into the work area, like
  `flyout_origin`.
- **Vertical:** Disk flyout top + `proc_row_top(i) − FLY_ALIGN`, where
  `proc_row_top(i) = FLY_LIST + i * FLY_ITEM_STEP`. For the first row: 117 + 35 − 9 = 143
  below the tooltip top, which matches the design `p(576,143)`. The vertical clamp keeps
  it in the work area.

### 3.3 Files flyout content

Width **320** (`FILES_WIDTH`). Padding, header, divider, others line and footer are the
same as in the other flyouts. Each item is **two lines**:

| Part | Content | Font / color |
|---|---|---|
| Header left | "FILES" | caption, `secondary` |
| Header right | "Microsoft Edge ×14 · 38 files": the app's display name and count from the Disk list, plus the number of distinct files with I/O in the window | caption, `stale_value` |
| Line 1 left | file icon + **file name** (last path component), ellipsis | MDL2 13 `label` + Segoe 12 `value` |
| Line 1 right | `io_split_text` "R 0.7 · W 0.0" then `rate_text` "0.7 MB/s" (as in the Disk flyout) | Consolas 10 `stale_value` + Consolas 12 `value` |
| Line 2 | **folder** at `FILES_PATH_X` (19), shortened in the middle by GDI (`DT_PATH_ELLIPSIS`): "C:\…\Default\Cache\Cache_Data" | Segoe 10 `stale_value` |
| Bar | file's share of the app's file I/O in the window (top + others), `Load::Normal` | as in the Disk flyout |
| Others | "Other files" + `rate_text` of the rest | small / detail, `secondary` |
| Footer | "File reads + writes of this app · updates every 1 s" | small, `stale_value` |

Geometry: item = line 16 + gap 3 + path 13 + gap 3 + bar 2 = **37**, with gap 9 between items.
Tops: header 12, list 35, list height 5·37 + 4·9 = 221, separator 266, others 277, footer
302, height **329** (`FILES_HEIGHT`). Constants are pinned by a test, as for the other
flyouts.

Files with no name resolved (§4.4) are not listed and add to "Other files".

### 3.4 States

| State | List area | Header right | Others / footer |
|---|---|---|---|
| **Ready** | 5 (or fewer) files | "App ×N · M files" | as §3.3 |
| **Idle** (ready, no file I/O for this app) | "No file activity" | "App ×N" | others blank, footer kept |
| **Measuring** (session started, < 1 window of events) | "Measuring…" | "App ×N" | blank |
| **Denied** (`StartTrace` → `ERROR_ACCESS_DENIED`) | "Needs administrator rights" + second line "Run WinHelper as administrator to see files" | "App ×N" | blank |
| **Unavailable** (any other tracing error) | "File tracing unavailable" | "App ×N" | blank |
| **Demo** (`WINHELPER_DEMO`, debug) | the design's data: Edge's data_3 / History / index / Favicons / Cookies-journal, others 0.1 MB/s, 38 files | | |

`Denied` is cached for the life of the process, so hovering again doesn't retry
`StartTrace` every time. Elevation cannot change while the process runs.

### 3.5 Privacy

File paths stay inside the process. They are never logged, stored or sent. Tracing runs
only while the Files flyout is open, and the session stops when it closes.

## 4. Data: per-file I/O from ETW

### 4.1 Session

New module `src/metrics/filetrace.rs` (all `unsafe` ETW calls live here):

- **Controller:** `StartTraceW` with a private real-time session named
  **"WinHelper File I/O"** (`EVENT_TRACE_REAL_TIME_MODE`, 64 KB buffers, min 4 / max 16,
  flush 1 s), then `EnableTraceEx2` on **Microsoft-Windows-Kernel-File**
  `{EDD08927-9CC4-4E65-B970-C2560FB5C289}`, level 4, keywords **READ** (0x100), **WRITE**
  (0x200) and **FILENAME** (0x10) (values to confirm in P0). If a session with that name is
  still running after a crash, `ControlTraceW(STOP)` it by name and start again.
- **PID scope filter:** `EVENT_FILTER_TYPE_PID` with the target app's PIDs, so the kernel
  only delivers that app's events (the filter takes at most 8 PIDs). For an app with more
  than 8 processes (Edge ×14), enable the provider without the filter and drop other PIDs
  in the callback. When the app's PID set changes, `EnableTraceEx2` is called again with
  the new filter.
- **Keywords (P0):** CREATE (0x80), READ (0x100) and WRITE (0x200). FILENAME isn't
  used: NameCreate named ≈ 0 % of I/O bytes in P0. The provider has no name rundown
  (`CAPTURE_STATE` is accepted but sends nothing). Names of files opened before the
  session come from the handle table (§4.4).
- **Consumer:** `OpenTraceW` (real-time, `PROCESS_TRACE_MODE_EVENT_RECORD`) and
  `ProcessTrace` on a dedicated thread **"filetrace"**. `ProcessTrace` blocks until the
  session stops. The callback only parses and aggregates. It never allocates per event
  beyond a map entry for a new file key.
- **RAII:** `TraceSession` (stops the session in `Drop`) and `TraceConsumer` (`CloseTrace`
  in `Drop`, then joins the thread).

### 4.2 Events used (confirmed in P0, layouts in §11)

| ID | Event | Fields read |
|---|---|---|
| 15 v1 | Read | `FileObject` @16, `IOSize` @36 (+ PID from the event header) |
| 16 v1 | Write | `FileObject` @16, `IOSize` @36 |
| 12 v1 | Create | `FileObject` @8, `FileName` @32 (UTF-16, NUL-terminated) |

Files are keyed by **FileObject**: that's what both Create and the handle table can
name. A file opened through two handles appears twice, merged by path when ranking.
Events from PID 4 (System's lazy writer / paging I/O) are never attributed to an app.

Payloads are decoded with **fixed layouts per event version**. Pointer-sized fields
follow `EVENT_HEADER_FLAG_64_BIT_HEADER`. An unknown version is skipped and counted, and
if nothing decodes, the state becomes Unavailable. TDH (`TdhGetEventInformation`) is
rejected: it allocates and looks up the schema per event, which is too slow at thousands
of events per second. The layouts are pure functions, tested with synthetic buffers.

### 4.3 Aggregation

Inside the callback (one `Mutex`, held for a few hash operations):

```rust
struct Window {
    io: HashMap<u64 /* FileObject */, (u32 /* pid */, u64 /* read */, u64 /* write */)>,  // this window only
}
struct Names { by_object: HashMap<u64, String> }   // NT (Create) or DOS (handle) paths; kept while the session runs
```

- Read / Write of a target PID adds `IOSize` to that FileObject.
- Create of a target PID inserts its name.
- **Caps:** at most 4096 keys in `io` per window (beyond that, bytes go to an "overflow"
  counter that only feeds Others) and 8192 names (oldest dropped first). This keeps RAM
  bounded even for a file-heavy app.

Each metrics sample swaps `Window` out (`take`) and builds the list on the metrics
thread, so the callback lock is never held while ranking.

### 4.4 Paths

Kernel-File reports NT paths (`\Device\HarddiskVolume3\Users\…`). These are converted
to DOS paths with a drive map built from `QueryDosDeviceW` for `A:`–`Z:` (refreshed
when the session starts). Network paths (`\Device\Mup\server\share\…`) become
`\\server\share\…`. A path that matches no drive is shown as is.

**Handle lookup** (for FileObjects with I/O but no Create name; elevated only, which is
always the case here). On the metrics thread, at most once per 5 s and only when such a
FileObject exists:

1. `NtQuerySystemInformation(SystemExtendedHandleInformation = 64)` into a buffer
   allocated for this query and freed right after (≈ 6–8 MB, §11). Entries are 40 bytes:
   object address, PID, handle value, access, type index, attributes.
2. For each unnamed FileObject, find the entry with that object address. Then
   `OpenProcess(PROCESS_DUP_HANDLE)` + `DuplicateHandle` + `GetFinalPathNameByHandleW`
   (`FILE_NAME_NORMALIZED`) gives a DOS path (`\\?\` prefix stripped).
3. `GetFinalPathNameByHandleW` runs on a helper thread with a 1 s timeout, because it can
   block on some handle types. A timed-out object is marked unnamed for the session.

Files still without a name (memory-mapped I/O, closed before the lookup) go to Others
(§3.3).

### 4.5 Ranking and model (`metrics/filetrace.rs`, pure + tested)

```rust
pub struct FileUsage { pub path: String /* DOS path */, pub read: f64, pub write: f64 }  // bytes/s
pub struct FileList {
    pub top: Vec<FileUsage>,   // ≤ 5, by read + write, ties by path
    pub others: f64,           // bytes/s of the rest, unnamed files and overflow included
    pub files: u32,            // distinct files with I/O in the window
}
pub enum Files { Off, Measuring, Ready(FileList), Denied, Unavailable }

fn rank_files(window: &Window, names: &Names, drives: &DriveMap, secs: f64, n: usize) -> Option<FileList>
fn nt_to_dos(path: &str, drives: &DriveMap) -> String
```

The idle state is `Ready` with an empty `top`.

### 4.6 Metrics thread wiring (`metrics/mod.rs`, `process.rs`)

- `AppUsage` gets `key: String` (lowercase image name), so the UI can name its target.
- `ProcSampler` keeps, after each reading, the **PIDs per image key** of the I/O list's top
  apps (the full set, not only `NAME_PIDS`).
- New `Sampler::set_files_target(Option<String>)` (atomic slot + wake, like `set_detail`):
  - `Some(key)`: start a `FileTracer` if none runs and access isn't cached as denied.
    Each sample, pass it the key's current PIDs (`set_pids`), then `take` the window and
    `rank_files`.
  - `None`: drop the tracer (stops the session, joins the thread). `files = Off`.
- `MetricsSnapshot` and `PanelView` get `files: Files`.
- The first sample after start is `Measuring`. The session's 1 s flush means events can
  lag up to a second, so the first ready list comes about 2 s after hovering. That's
  acceptable for a drill-down (§10.4).

## 5. UI implementation

### 5.1 Layout (`ui/layout.rs`, pure + tested)

- `FILES_WIDTH 320`, `FILES_ITEM_H 37`, `FILES_PATH_X 19`, `FILES_LIST_H`, `FILES_SEP`,
  `FILES_OTHERS`, `FILES_FOOTER`, `FILES_HEIGHT 329`.
- `proc_row_rect(flyout: &RECT, i: usize, dpi) -> RECT`: app row *i* of the Disk flyout
  plus the `ROW_HOT_X` / `ROW_HOT_Y` margin.
- `files_origin(tip, flyout, work, w, h, gap, top_offset) -> POINT` (§3.2).
- `HoverRects` gets `files: Option<RECT>` and `proc_rows: usize` (rows listed, 0 unless
  the Disk flyout shows a list). `HoverSpot` gets `ProcRow(usize)` and `Files`. Check
  order: files flyout + its bridge → flyout + its bridge, with `ProcRow` checked inside
  the flyout → detail rows → tooltip → strip.

### 5.2 State (`ui/state.rs`)

| New field | Meaning |
|---|---|
| `files: HWND` | the second popup |
| `files_app: Option<(String, usize)>` | app key shown and the row index it opened at (fixes its position) |
| `proc_since: Option<(usize, Instant)>` | resting on app row *i* since |
| `files_last_inside: Option<Instant>` | last time on an app row, in the bridge or in the Files flyout |
| `hot_proc: Option<usize>` | highlighted app row in the Disk flyout |

### 5.3 Hover timer (`ui/window.rs` `on_hover_timer`)

Added after the detail-row rules, inside the same `state::with`:

1. `ProcRow(i)` (only while `flyout_row == Some(Disk)` and row *i* exists) → set
   `proc_since` if it isn't on *i*. Any other spot → `proc_since = None`.
2. `ProcRow(_) | Files` → `files_last_inside = now`, and also `flyout_last_inside = now`
   (the Disk flyout stays open).
3. Due (`DELAY` on row *i*, and the app at *i* differs from `files_app`) → `files_app =
   (key_i, i)`, `sampler.set_files_target(Some(key_i))`, action `show_files(i)`.
4. Files flyout open and `files_last_inside` older than `GRACE`, or `flyout_row !=
   Some(Disk)` → reset, `set_files_target(None)`, action `hide_files`.
5. `hot_proc = ProcRow(i) ? i : index of files_app's key in the current list`. On change,
   repaint the Disk flyout.

`end_hover`, `reset_flyout`, `follow_strip`, theme change, `WM_DPICHANGED` and
`show_menu` hide or move the Files flyout the same way they treat the Disk flyout.
`on_metrics` invalidates it while it is shown.

### 5.4 Window

Reuse `ui/flyout.rs`: the class `WinHelper.Flyout` gets a second instance created at
startup. `wnd_proc` dispatches paint by comparing `hwnd` with `ui.files`. New
`show_files_beside(files, flyout, tip, row_index, dpi)` and `hide`. It is no-activate,
right-click opens the menu, and it uses rounded corners, like the other popups.

### 5.5 Painting (`ui/paint.rs`)

- `FlyoutPaint` gets `hot_proc: Option<usize>`: for the Disk kind, draw the highlight
  behind row *i* (same code as `TipPaint`'s detail-row highlight).
- New `FilesPaint { width, height, dpi, palette, fonts, app: Option<&AppUsage>, files:
  &Files }`, drawing §3.3 / §3.4. Shared helpers with `FlyoutPaint::row` (icon, name
  ellipsis, split slot, bar) are factored out rather than copied.
- Icon: one MDL2 "Page" glyph (`E7C3`) for every file (§8).

### 5.6 Text helpers (`ui/view.rs`, pure + tested)

- `file_name(path) -> &str` and `folder(path) -> &str` (split at the last `\`; a root
  path keeps its drive).
- `files_header(app, count, files: Option<u32>) -> String`: "Microsoft Edge ×14 · 38
  files", or "Microsoft Edge ×14" before data. The count uses `count_text`.

## 6. Constraints check

| Constraint | How it is met |
|---|---|
| No GUI frameworks / async runtimes | Plain ETW + one OS thread while the flyout is open. |
| No new crates | ETW is in the `windows` crate. **New feature:** `Win32_System_Diagnostics_Etw` (add to `Cargo.toml`). `QueryDosDeviceW` is in `Win32_Storage_FileSystem` (already enabled). |
| Binary < 1 MB | Estimated +15–25 KB (session control, consumer, layouts, paint). Measure in P5. |
| RAM < 10 MB | Session buffers are kernel memory (≤ 1 MB, freed on stop). Process side: ≤ 4096 window keys + ≤ 8192 names (≈ 1–2 MB worst case, only while open). **Handle lookup: ≈ 8 MB peak per query**, at most once per 5 s, freed at once (§11, decision needed). Measure in P1. |
| Idle CPU < 0.5 % | **No session unless the Files flyout is open.** With it open, the PID filter keeps events to the target app. The unfiltered (> 8 PIDs) case is measured in P0 and must stay < 2 % while open. |
| `unsafe` confined | All ETW in `filetrace.rs` behind RAII wrappers. Payload decoding is safe code over `&[u8]`. |
| Degrade, don't crash | Access denied → "Needs administrator rights". Other errors, unknown event versions → "File tracing unavailable". Unnamed files → Others. Lost events (`EventsLost`) are ignored. |
| DPI | All `FILES_*` constants through `scale`. |

## 7. Implementation phases

Each phase builds and passes fmt / clippy `-D warnings` / test on its own.

| Phase | Work | Tests / exit |
|---|---|---|
| **P0 Spike (go / no-go)**: done, GO (§11) | A throwaway `#[ignore]` test (elevated shell) that starts the session, PID-filters on a process copying a large file, and prints decoded events. Confirm: keyword values, event IDs and payload layouts per version, that NameCreate / capture-state rundown provides names for files opened earlier, whether cached reads (fast I/O) raise Read events, CPU of WinHelper with the filter on / off, and the error code without admin. **Stop and revisit §2 if names can't be resolved for already-open files, or if the unfiltered cost exceeds 2 %.** | Findings written into this spec (§4.2, §10), layouts pinned. |
| **P1 Tracer** | `filetrace.rs`: `TraceSession`, `TraceConsumer`, callback, `Window` / `Names` with caps, payload decoders, `DriveMap` + `nt_to_dos`, `rank_files`, `FileTracer { start, set_pids, take, Drop }`. Cargo feature. `#[ignore]` live test. | Decoders on synthetic records (both pointer sizes, unknown version skipped); `nt_to_dos` (volume, `Mup`, no match); `rank_files` (rates over `secs`, top 5 + ties, unnamed → others, overflow → others, empty → empty `top`, `secs ≤ 0` → `None`); caps |
| **P2 Data** | `AppUsage.key`, PIDs per key in `ProcSampler`, `Files` in snapshot / view, `Sampler::set_files_target`, denied caching, demo data. | `ProcSampler` PID map from synthetic entries; `files_header`, `file_name`, `folder` |
| **P3 Layout** | `FILES_*`, `proc_row_rect`, `files_origin`, `HoverSpot::{ProcRow, Files}`, `HoverRects.files / proc_rows`. | Constants vs design (height 329, offset 143 for row 0); `files_origin` right / same side as a flipped flyout / other side / clamp; `hover_spot` on app rows, the bridge, the Files flyout, `ProcRow` only with a Disk list |
| **P4 Window + hover** | Second popup, `Ui` fields, §5.3 rules, follow / theme / DPI / menu / `end_hover`. | – (§9 manual) |
| **P5 Paint** | `FlyoutPaint.hot_proc`, `FilesPaint`, shared row helpers. Measure the release binary. | – |
| **P6 Docs** | PLAN.md §2 (Files flyout + admin note), §5.7 (ETW source), §9; README (admin requirement, what is traced); project-index.md (module, types, `HoverSpot`, `Ui` fields, constants, tests); CLAUDE.md status; mark this spec built. | – |

## 8. Design follow-ups

- Header "38 open" → **"38 files"**: the count is files with I/O in the window. Open
  handles aren't known.
- One file icon for all rows (the design mixes `file` and `database`, but the type of an
  extensionless SQLite file isn't knowable without reading it).
- New states: "Needs administrator rights" (two lines), "No file activity",
  "Measuring…", "File tracing unavailable".
- Light theme versions of the Files flyout and the app-row highlight.
- The app-row highlight is drawn behind the row in code. The design pads the row (as
  for the detail rows).

## 9. Manual verification (add to PLAN.md §9)

- **Not elevated:** hover Edge in the Disk flyout → "Needs administrator rights" after
  300 ms. Hover again → no new `StartTrace` (check with `logman query -ets`: no
  "WinHelper File I/O" session).
- **Elevated:** copy a large file with Explorer, hover Explorer → the source file
  (R) and the target (W) top the list with paths. Rates are in the same range as Resource
  Monitor → Disk → "Disk Activity" for that file.
- Move between app rows → the Files flyout switches without flicker. Move diagonally
  from a row into the Files flyout → it stays open, and so does the Disk flyout.
- Leave the Files flyout to GPU / CPU → it closes after about 200 ms. Switch the Disk
  flyout to RAM → it closes at once.
- `logman query -ets` while open shows the session. After closing, or after quitting
  WinHelper, it is gone. Kill WinHelper while open, restart, open again → works (stale
  session replaced).
- Edge (> 8 processes) and a single-process app: CPU of WinHelper while open stays
  under the P0 limit. Idle CPU with the flyout closed is unchanged.
- Strip at the right edge (both flyouts flipped left), at the bottom edge, at 100 % /
  150 % DPI, and dragging the strip with all three popups open.

## 10. Open questions

1. **Non-admin fallback:** show the app's **open files** (no rates, no bars) when not
   elevated, instead of "Needs administrator rights"? That needs a different row layout
   and handle duplication, which fails on elevated / protected processes. Not planned for
   v1.
2. **Unit of truth:** per-file sums come from ETW and the Disk flyout row comes from
   transfer counters, so the two won't match exactly (cache hits, fast I/O, timing).
   Show them as is (chosen), or scale the files to the row's total?
3. **Names of files opened before the session:** ~~if Kernel-File has no usable rundown,
   long-open files would stay unnamed~~. **Answered in P0:** there is no rundown, but the
   handle-table lookup names them (§11). What's left is the RAM trade-off in §11.
4. **Latency:** about 2 s to the first list (start + 1 s flush). Keep a session warm while
   the Disk flyout is open, to cut it to about 1 s, at the cost of tracing apps the user
   never drills into?
5. **Performance Log Users:** mention it in the "needs administrator rights" text, or
   only in the README?

## 11. P0 findings

Spike: [src/metrics/filetrace_spike.rs](../../src/metrics/filetrace_spike.rs), an `#[ignore]`d
test, deleted once P1 lands. Run it from an elevated terminal:

```text
cargo test spike -- --ignored --nocapture                                     # all processes, TDH decode
$env:SPIKE_PIDS="<pid of explorer>"; cargo test spike -- --ignored --nocapture  # PID filter
$env:SPIKE_MODE="count"; cargo test spike -- --ignored --nocapture              # cost without TDH
```

Settled without admin (2026-11-28, Windows 11 build 26300):

- **Provider manifest** (`wevtutil gp Microsoft-Windows-Kernel-File /ge /gm`): GUID
  `edd08927-9cc4-4e65-b970-c2560fb5c289`. Keywords FILENAME `0x10`, FILEIO `0x20`,
  CREATE `0x80`, READ `0x100`, WRITE `0x200`. Events NameCreate 10 (v0), NameDelete 11
  (v0), Create 12, Read 15, Write 16 (each v0 and v1). §4.2 is correct on IDs and
  keywords.
- **No rundown event.** The manifest has no name-rundown or capture-state event. Names
  come only from NameCreate (when the file system first creates a name for a FileKey) and
  Create (each open). Files opened **before** the session started, such as Edge's
  History, Cookies and cache index, which stay open for the browser's lifetime, will
  probably get **no name**. That is §10.3, the no-go condition in P0, unless the elevated
  run shows otherwise or the fallback below works.
- **Without admin:** `StartTraceW` → `5` (`ERROR_ACCESS_DENIED`), as §3.4 assumes.
- **Build:** `EVENT_TRACE_LOGFILEW` needs the `Win32_System_Time` feature as well as
  `Win32_System_Diagnostics_Etw` in `windows` 0.58. Both are now in `Cargo.toml`. The
  release binary is unchanged (314,368 bytes), because the spike only builds in tests.

Elevated runs (same day, four runs, 15–20 s each, no PID filter, TDH decoding).
The spike also starts a `ProcSampler` over the same window, takes the system handle
table one second before the end, and writes its report to `target/filetrace-spike.txt`.

**Payload layouts** (header flags `0x240` = 64-bit header + processor index):

| Event | Fields (bytes), in order | User data |
|---|---|---|
| 10 NameCreate v0 | FileKey 8, FileName (UTF-16, NUL-terminated) | 8 + name |
| 11 NameDelete v0 | FileKey 8, FileName | 8 + name |
| 12 Create v1 | Irp 8, **FileObject 8** (@8), IssuingThreadId 4, CreateOptions 4, CreateAttributes 4, ShareAccess 4, **FileName** (@32) | 32 + name |
| 15 Read v1 / 16 Write v1 | ByteOffset 8, Irp 8, **FileObject 8** (@16), **FileKey 8** (@24), IssuingThreadId 4, **IOSize 4** (@36), IOFlags 4, ExtraFlags 4 | 48 |

Only v1 of 12 / 15 / 16 arrived on this build. v0 stays "unknown version, skipped".

**Results:**

| Measurement | Result |
|---|---|
| Rates per app | **ETW saw 87–100 % of the bytes the transfer counters saw, under the right app PIDs** (3.0–3.35 GB of PowerShell load). Cached re-reads *are* reported, as few large Read events (e.g. 71 events for many GB). |
| System (PID 4) | Lazy-writer / paging writes arrive under PID 4 with FileObjects that have no handle. They aren't app-attributed, so they stay out of every app's list (fine). |
| Names from NameCreate (by FileKey) | ≈ 0 % of bytes: useless for naming I/O. **Drop the FILENAME keyword** and NameCreate / NameDelete. |
| Names from Create (by FileObject) | Files opened during the trace: 82 % of bytes (open/close-per-loop load). Files opened before: 0 %. |
| **Handle table mid-trace (long-open file)** | A 71 MB file opened before the trace and kept open: **its FileObject matched a handle, and `GetFinalPathNameByHandleW` gave the path. 100 % of app bytes named** (Create + handle). Real files resolved the same way (`WebCacheV01.dat`, `System.evtx`). `SeDebugPrivilege` made no difference. |
| `CAPTURE_STATE` | Accepted (0), no rundown events, as expected. Not used. |
| Cost | 79–312 events/s system-wide. WinHelper CPU **0.23–0.94 %** with the slow TDH decoder and **no** PID filter, so a fixed-layout decoder is well under the 2 % limit. |
| Latency | First events 2–3 s after `StartTraceW` (flush timer + session start). |
| Handle table size | ≈ 161,000 handles × 40 B = **≈ 6.4 MB per query** (8 MB buffer). |

**Decision: GO.** Names come from (1) Create events and (2) for a FileObject with app
I/O but no name yet, a lookup in the system handle table (`SystemExtendedHandleInformation`:
object address → owning PID + handle value), then `DuplicateHandle` +
`GetFinalPathNameByHandleW` on a helper thread with a 1 s timeout. Resolved names are
cached by FileObject while the session runs. FileObjects with no handle (memory-mapped
I/O, already closed) go to Others.

**Decision needed (RAM):** each handle-table query needs an ≈ 8 MB buffer for a moment,
which by itself is close to the 10 MB budget. Proposed limits: query only when an
unnamed FileObject of the target app has I/O, at most once per 5 s, only while the Files
flyout is open (elevated only); allocate the buffer per query and free it at once
(allocations this large are `VirtualAlloc`ed and returned on free). The steady-state
RAM stays in budget, with short 8 MB peaks while the panel is in use. The alternative
is to accept unnamed long-open files (in "Other files"), which would leave Edge's
databases out.
