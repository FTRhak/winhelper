# WinHelper — Implementation Plan

## 1. Goal

WinHelper is a small, always-available desktop panel for Windows 10/11 that shows at a glance:

- **System load**: CPU usage, memory usage, GPU usage, disk activity (active time, read / write rates), CPU and GPU temperature
- **Network**: internet status, download / upload speed, current public IP, local (LAN) IP, and the approximate geographic location of the public IP

Non-goals for v1: historical logging, per-process breakdown, alerts, multi-GPU detail views, cross-platform support.

### Guiding principles

- **Native and lightweight**: Rust + raw Win32 API (via the `windows` crate). No web view, no GUI framework.
- **Small footprint**: target release binary < 1 MB, RAM < 10 MB, CPU < 0.5 % at idle.
- **Unobtrusive**: borderless, compact, draggable, optional always-on-top, lives in the tray.

---

## 2. UI concept

The visual spec (exact sizes, colors, all states, close button, menu) lives in `design/WinHelper.bl` (Brilliant), board **"WinHelper · Minimal"**. The older multi-row panel design on the same canvas is superseded.

The panel is a minimalist one-line strip, 30 px tall at 96 DPI (scaled for DPI) and 452 px wide, plus 26 px for each temperature sensor that reports (504 px with both). Each item is only an icon and a value; CPU and GPU add a dim temperature:

```
┌──────────────────────────────────────────────────────────────────────────┐
│ ▣ 42% 58°  ▤ 63%  ▭ 18% 51°  ▬ 12%  │  ◍ •  ↓ 1.2 MB/s  ↑  84 KB/s      │
└──────────────────────────────────────────────────────────────────────────┘
  CPU        RAM    GPU        Disk      internet   download   upload
```

Everything else lives in a **detail tooltip** (264 × 356 px) that opens below the strip after the cursor rests on it for 400 ms:

```
┌──────────────────────────────────┐
│ SYSTEM                           │
│ ▣ CPU               58 °C  42 %  │
│ ████████░░░░░░░░░░░░░░░░░░░░░░░  │
│ ▤ RAM        10.1 / 16.0 GB 63 % │
│ ████████████░░░░░░░░░░░░░░░░░░░  │
│ ▭ GPU               51 °C  18 %  │
│ ███░░░░░░░░░░░░░░░░░░░░░░░░░░░░  │
│ ▬ Disk  R 4.1 · W 0.3 MB/s 12 %  │
│ ██░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  │
│──────────────────────────────────│
│ NETWORK                ● Online  │
│ Public IP          203.0.113.42  │
│ Location       Kyiv, Ukraine UA  │
│ LAN IP             192.168.1.15  │
│ ↓ Download             1.2 MB/s  │
│ ↑ Upload                84 KB/s  │
│──────────────────────────────────│
│ IP updated 14:02 · right-click…  │
└──────────────────────────────────┘
```

Behavior:

- Drag anywhere to move. Position is saved and restored on next launch.
- Hovering the strip lightens its border and shows a 22 px close button 6 px beside it, vertically centered (flipped to the left near the work-area edge). Clicking it hides the strip to the tray; Exit stays in the menu.
- The tooltip opens after 400 ms of hover, below the strip (above it near the bottom of the work area, shifted to stay inside it horizontally). It follows the strip when dragged and refreshes live while open. It stays open while the cursor is on it (the 6 px gap to the strip counts too), never takes focus, and right-clicking it opens the context menu. It closes when the cursor leaves the strip, close button, tooltip and flyout, or when the context menu opens.
- **CPU details flyout** (spec: [plans/cpu-details.md](plans/cpu-details.md)): resting 300 ms on the tooltip's CPU row highlights the row and opens a 248 × 254 flyout beside the tooltip (right of it, flipped left near the work-area edge). It lists the top 5 apps by CPU, grouped by app like Task Manager's Processes tab (name, ×N process count, share of total CPU with a load-colored bar), the sum of all other apps and the number of running processes, refreshed every second. It closes 200 ms after the cursor leaves the detail rows (CPU, RAM) and the flyout.
- **RAM details flyout** (spec: [plans/ram-details.md](plans/ram-details.md)): the same popup, opened from the RAM row and lined up with it (55 px below the tooltip top instead of 24). It lists the top 5 apps by private working set ("2.14 GB", "412 MB"; bar = share of installed RAM, load-colored) and the other apps' total. Its list is ready as soon as the tooltip opens (no "Measuring…"). With the flyout open, resting 300 ms on the other detail row switches it to that row without closing it.
- **Disk details flyout** (spec: [plans/disk-details.md](plans/disk-details.md)): the same popup, opened from the Disk row and lined up with it (117 px below the tooltip top), 300 px wide instead of 248. It lists the top 5 apps by bytes read + written per second ("1.7 MB/s", with a dim "R 1.6 · W 0.1" split; bar = share of all I/O in the last second, never load-colored), the other apps' total, or "No disk activity". Like CPU it needs two readings ("Measuring…" until then). CPU, RAM and Disk switch among each other the same way.
- **Files flyout** (spec: [plans/disk-files-details.md](plans/disk-files-details.md)): resting 300 ms on an app row of the Disk flyout highlights the row and opens a second popup (320 × 329) beside the Disk flyout, on the side it already extends to, lined up with that row. It lists the app's top 5 files by read + write per second: name, folder shortened in the middle, "R · W" split, rate, and a bar (share of the app's file I/O), plus "Other files". It follows the app, not the row, as the list re-sorts, switches apps without flicker, and closes 200 ms after the cursor leaves the app rows and the popup, or at once when the Disk flyout closes or changes row. Tracing needs administrator rights; otherwise it says "Needs administrator rights".
- Icons are Segoe MDL2 Assets glyphs (also in Segoe Fluent Icons): CPU `E950`, RAM `E964`, GPU `E7F4`, disk `EDA2`, globe `E774`, arrows `E74B` / `E74A`. Numbers sit in fixed-width slots so the strip never shifts.
- Temperatures (°C) follow the CPU / GPU percentage, dimmed like a unit: amber at 75–89 °C, red at 90 °C and up. Without a readable sensor the temperature and its slot are left out; the strip resizes (keeping its right edge) when a sensor appears or disappears.
- Disk shows active time with the same load colors; the tooltip adds read / write per second over all physical disks, both in the unit of the larger rate.
- Internet status: green dot when online, red globe and dot when offline, gray while unknown. The transfer rates gray out while offline.
- Right-click (panel or tray icon) opens a context menu:
  - Always on top (toggle)
  - Opacity: 100 % / 85 % / 70 %
  - Refresh IP now
  - Copy IP to clipboard
  - Start with Windows (toggle)
  - Exit
- Double-click the tray icon to show or hide the panel.
- Load colors: on the strip the value stays neutral below 60 %, turns amber from 60 to 85 % and red above 85 % (the icon turns red too). Tooltip bars are green / amber / red at the same thresholds.
- Follows the system light/dark theme (read `AppsUseLightTheme` from the registry).

---

## 3. Technology stack

| Concern | Choice | Notes |
|---|---|---|
| Language | Rust (stable, edition 2021) | |
| Win32 bindings | [`windows`](https://crates.io/crates/windows) crate | Enable only the needed features to keep compile time down |
| Window and rendering | Win32 `CreateWindowExW` + GDI | Double-buffered painting into a memory DC |
| CPU and RAM | `GetSystemTimes`, `GlobalMemoryStatusEx` | Optionally PDH for Task Manager parity |
| GPU | PDH (Performance Data Helper) counters | `\GPU Engine(*)\Utilization Percentage` |
| Disk | PDH | `\PhysicalDisk(_Total)\% Idle Time`, `Disk Read / Write Bytes/sec` |
| CPU temperature | PDH | `\Thermal Zone Information(*)\High Precision Temperature` (ACPI zones, no admin) |
| GPU temperature | D3DKMT (`Wdk_Graphics_Direct3D`) | `D3DKMTQueryAdapterInfo(KMTQAITYPE_ADAPTERPERFDATA)`, WDDM 2.4+ |
| HTTP | WinHTTP (`WinHttpOpen`/`WinHttpSendRequest`…) | Avoids `reqwest`/`tokio` and their binary size |
| JSON | `serde_json` + `serde` (or a tiny manual parser) | Responses are small and flat |
| Local IP | `GetAdaptersAddresses` (IP Helper) | |
| Throughput | `GetIfTable2` (IP Helper) | Byte-counter deltas of physical interfaces |
| Internet status | `GetNetworkConnectivityHint` (IP Helper, Win10 2004+) | Looked up at run time; falls back to the IP lookup result |
| Network change events | `NotifyIpInterfaceChange` | Triggers an IP refresh |
| Tray icon | `Shell_NotifyIconW` | |
| Settings | INI/TOML file in `%APPDATA%\WinHelper\` | Or registry `HKCU\Software\WinHelper` |
| Autostart | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` | |
| Manifest/resources | `embed-resource` or `winres` build dependency | DPI awareness, icon, version info |

---

## 4. Architecture

```
┌────────────────────┐   WM_APP_METRICS    ┌─────────────────────┐
│  Metrics thread    │ ──────────────────▶ │                     │
│  (1 s / 10 s)      │   PostMessageW      │   UI thread         │
│  CPU / RAM / GPU,  │                     │   (message loop,    │
│  traffic, online   │                     │                     │
└────────────────────┘                     │    painting, tray,  │
┌────────────────────┐   WM_APP_NETINFO    │    context menu)    │
│  Network thread    │ ──────────────────▶ │                     │
│  public IP + geo   │                     └─────────────────────┘
│  (on demand, every │            ▲
│  10 min, on change)│            │ shared state: Arc<Mutex<Snapshot>>
└────────────────────┘
```

- **UI thread** owns the window and only paints. It never blocks on I/O.
- **Metrics thread** samples CPU / RAM / GPU, network throughput and internet connectivity every 1 s while the panel is focused or hovered and every 10 s otherwise (the first sample always comes after 1 s). While the tooltip is open (`Sampler::set_detail`) it also ranks processes by CPU and by memory for the details flyout (§5.7), and never otherwise. When Windows reports internet access again after being offline, the UI asks the network thread for a new IP lookup. It writes a `MetricsSnapshot` into shared state, then posts `WM_APP_METRICS`, which leads to `InvalidateRect`. The UI flips the rate via `Sampler::set_active`; becoming active wakes the thread so it samples at once if the last sample is ≥ 1 s old. Samples are never closer than 1 s, so CPU/GPU deltas stay meaningful.
- **Network thread** waits on a channel or event (startup, timer, network change callback, or "Refresh" menu command), performs the HTTP lookup with a timeout, and posts `WM_APP_NETINFO`.
- Shutdown: a shared `AtomicBool` stop flag plus an event to wake the workers. The threads are joined in `WM_DESTROY`.

### Module layout

```
winhelper/
├─ Cargo.toml
├─ build.rs                 # embeds manifest + icon + version info
├─ res/
│  ├─ app.manifest          # PerMonitorV2 DPI, Common Controls v6
│  └─ winhelper.ico
└─ src/
   ├─ main.rs               # entry, #![windows_subsystem = "windows"]
   ├─ win.rs                # RAII handle wrappers, single-instance mutex, error box
   ├─ app.rs                # App state, startup/shutdown orchestration
   ├─ ui/
   │  ├─ window.rs          # strip class, WndProc, drag, hover, DPI, theme changes
   │  ├─ close_button.rs    # hover close popup owned by the strip
   │  ├─ tooltip.rs         # detail tooltip popup owned by the strip
   │  ├─ flyout.rs          # details flyout (top apps by CPU, memory or I/O) and Files flyout beside the tooltip
   │  ├─ state.rs           # UI-thread state shared by the window procedures
   │  ├─ view.rs            # PanelView model + value formatting
   │  ├─ layout.rs          # design metrics, popup placement and hover-zone math
   │  ├─ theme/mod.rs       # dark/light palettes, load thresholds, menu theming
   │  ├─ paint.rs           # strip, tooltip, flyout and close-button drawing
   │  ├─ gdi.rs             # GDI RAII wrappers and draw helpers
   │  ├─ demo.rs            # debug-only sample data (WINHELPER_DEMO / WINHELPER_THEME)
   │  ├─ tray.rs            # Shell_NotifyIcon
   │  └─ menu.rs            # context menu (panel and tray)
   ├─ metrics/
   │  ├─ mod.rs             # MetricsSnapshot, sampler loop
   │  ├─ cpu.rs
   │  ├─ memory.rs
   │  ├─ gpu.rs             # PDH-based GPU utilization, D3DKMT GPU temperature
   │  ├─ disk.rs            # PDH PhysicalDisk active time and read / write rates
   │  ├─ thermal.rs         # PDH thermal zones → CPU temperature
   │  ├─ pdh.rs             # PDH query RAII + value / array helpers
   │  ├─ process.rs         # top apps by CPU / memory / I/O (NtQuerySystemInformation), display names
   │  ├─ filetrace.rs       # top files of one app: Kernel-File ETW session + handle-table names (admin)
   │  ├─ traffic.rs         # GetIfTable2 byte-counter rates
   │  └─ connectivity.rs    # GetNetworkConnectivityHint (loaded at run time)
   ├─ net/
   │  ├─ mod.rs             # NetInfo, refresh loop
   │  ├─ http.rs            # minimal WinHTTP GET wrapper
   │  ├─ geo.rs             # provider(s) + JSON parsing + fallback
   │  └─ local.rs           # GetAdaptersAddresses, change notifications
   └─ config.rs             # load/save settings, autostart toggle
```

---

## 5. Data sources in detail

### 5.1 Memory

- `GlobalMemoryStatusEx` → `dwMemoryLoad` (%), `ullTotalPhys`, `ullAvailPhys`.
- Display the percentage and "used / total GB".

### 5.2 CPU

- **Option A (simple)**: call `GetSystemTimes` twice. Then
  `usage = 1 − Δidle / (Δkernel + Δuser)` (kernel time includes idle).
- **Option B (Task Manager parity)**: PDH counter
  `\Processor Information(_Total)\% Processor Utility`, which accounts for turbo/frequency scaling the way Task Manager does.
- Plan: start with A, add B behind a setting if the numbers visibly differ from Task Manager.

### 5.3 GPU

Windows exposes GPU load via PDH (WDDM 2.0+, Windows 10 1709+):

1. `PdhOpenQueryW`
2. `PdhAddEnglishCounterW(query, "\\GPU Engine(*)\\Utilization Percentage")`. Use the *English* variant so the code works on localized Windows.
3. Call `PdhCollectQueryData` once on init, then every tick.
4. `PdhGetFormattedCounterArrayW(PDH_FMT_DOUBLE)` → instances named like
   `pid_1234_luid_0x..._phys_0_eng_3_engtype_3D`.
5. Aggregate as Task Manager does:
   - group by engine (`luid` + `phys` + `eng` index), **summing** across processes. Grouping by `engtype` instead would merge, and so overcount, two engines of the same type (e.g. two Copy engines);
   - per adapter, take the **max** over its engines (3D, Compute, VideoDecode, Copy, …);
   - show the busiest adapter. Preferring the discrete adapter on hybrid iGPU + dGPU systems is not implemented.
6. Clamp to 0–100 %.

Optional extra: VRAM usage via `\GPU Adapter Memory(*)\Dedicated Usage`, with the adapter total from DXGI `IDXGIAdapter3::QueryVideoMemoryInfo`. Adapter names come from DXGI (`EnumAdapters1` → `DXGI_ADAPTER_DESC1`, matched by LUID).

If the counters are unavailable (old driver, RDP session, VM), show `GPU  N/A` instead of failing.

**Temperature**: adapters from `D3DKMTEnumAdapters2` (handles opened once, closed on drop), then `D3DKMTQueryAdapterInfo(KMTQAITYPE_ADAPTERPERFDATA)` per adapter; `Temperature` is in tenths of °C. Adapters reading 0 (no sensor, e.g. Microsoft Basic Render Driver) or outside 1–150 °C are skipped; the hottest one is shown. None left → the temperature is hidden.

### 5.3a Disk

- PDH `\PhysicalDisk(_Total)\% Idle Time`, `\Disk Read Bytes/sec`, `\Disk Write Bytes/sec` in one query (baseline collection at open, rates averaged over the sampling interval).
- Active time = 100 − idle, clamped to 0–100 % (Task Manager's "Active time"; `_Total` averages the disks). Missing counters (`diskperf -N`) → Disk `N/A`.

### 5.3b CPU temperature

Windows has no documented per-core sensor API. The ACPI thermal zones are readable without admin through PDH `\Thermal Zone Information(*)\High Precision Temperature` (tenths of a kelvin; falls back to `Temperature` in kelvin). The hottest zone is shown. Caveats:

- On many desktops a zone is a motherboard or package sensor, not the hottest core, so it reads lower than vendor tools.
- Many boards expose placeholder zones stuck at a constant value (typically 301 K = 27.85 °C). A zone only counts once its reading has changed, so the temperature appears a few samples after start, and never on machines with only placeholder zones.
- WMI `MSAcpi_ThermalZoneTemperature` needs admin and reads the same zones; vendor drivers (e.g. a ring-0 MSR reader) are out of scope.

### 5.4 Local IP

- `GetAdaptersAddresses(AF_INET, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_INCLUDE_GATEWAYS)`.
- Choose the adapter with `OperStatus == IfOperStatusUp`, not loopback, preferring one with a default gateway, then the lowest `Ipv4Metric`. APIPA (169.254/16) addresses are skipped. IPv4 only for now; showing IPv6 in the tooltip needs an `AF_UNSPEC` query.
- `NotifyIpInterfaceChange` notifies the network thread on Wi-Fi switch, VPN connect, and similar events. Debounce for about 2 s before refreshing.

### 5.5 Public IP and location

A single HTTPS request returns both the IP and the location:

| Provider | Endpoint | Notes |
|---|---|---|
| **Primary**: ipwho.is | `https://ipwho.is/` | `ip`, `city`, `country`, `country_code`, `connection.isp`; `success: false` on errors |
| **Fallback**: ipinfo.io | `https://ipinfo.io/json` | `ip`, `city`, `region`, `country`, `org`; free tier without a token, rate limited. `country` is only the code, so the location shows just the city |
| IP-only fallback | `https://api.ipify.org` | Used when both geo providers fail, so at least the IP is shown |

ipwho.is is primary because it returns the country name, which the "City, Country" row needs; ipinfo.io returns only the code.

- Refresh triggers: app start (1 s after the panel is shown, so startup never waits on the network), every 10 minutes, a network change event, or the manual "Refresh IP" command. Implemented so far: app start, offline → online and the manual command.
- Timeouts: 5 s each for resolve, connect, send and receive (`WinHttpSetTimeouts`). The system proxy is used (`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`).
- Shutdown does not wait for a lookup that is mid-request; the thread is detached and ends with the process.
- On failure, keep the last known values, gray them out, and show the error in the tooltip.
- Make the provider list configurable in settings.
- **Privacy**: the request reveals the user's IP to the third-party provider. State this in the README and add a setting to disable the public IP and location lookup.

### 5.6 Throughput and internet status

- **Throughput**: `GetIfTable2` each sample; sum the `InOctets` / `OutOctets` deltas of interfaces that are up, have `HardwareInterface` set, are not filter interfaces and are not loopback, then divide by the elapsed time. Filter and virtual interfaces (WFP filters, Hyper-V vEthernet, VPN adapters) would count the same bytes again; VPN traffic is still counted once, on the physical adapter that carries it. Interfaces are matched by LUID; one that is new or whose counters went backwards (adapter reset) adds nothing for that sample. The rate is an average over the sampling interval, so it is per 1 s while the strip is active and a 10 s average otherwise.
- Display: binary units (1 KB = 1024 B) `B/s`, `KB/s`, `MB/s`, `GB/s`; one decimal below 10, so a number is at most 4 characters and fits its fixed slot.
- **Internet status**: `GetNetworkConnectivityHint` → `InternetAccess` / `ConstrainedInternetAccess` = online, `None` / `LocalAccess` = offline, `Unknown` / `Hidden` = unknown. The function exists from Windows 10 2004, so it is resolved with `GetProcAddress`; when it is missing or the level is unknown, the status falls back to the last IP lookup (stale = offline, a known IP = online).
- The offline → online transition triggers a public IP lookup (a cheap stand-in for the planned `NotifyIpInterfaceChange` trigger).

### 5.7 Top apps by CPU, memory and I/O (details flyout)

Full specs: [plans/cpu-details.md](plans/cpu-details.md), [plans/ram-details.md](plans/ram-details.md), [plans/disk-details.md](plans/disk-details.md), [plans/disk-files-details.md](plans/disk-files-details.md) (files).

- `NtQuerySystemInformation(SystemProcessInformation)`, resolved from ntdll at run time: one call returns every process with PID, image name, create time and user + kernel time. No per-process handles, no admin. PDH `\Process(*)` was rejected (PID-less `name#N` instances, slow enumeration).
- Processes are keyed by PID + create time (a reused PID is not mixed up). An app's share = its user + kernel time delta / the sum of all deltas **including the Idle process**, which equals the CPU time of all logical processors; this matches Task Manager's Processes tab. New processes count from their second sample.
- Grouped by lowercase image name (`svchost.exe` is one "Service Host" row; Task Manager splits it by service). Display name = the exe's `FileDescription` (`QueryFullProcessImageNameW` + version resource, cached per image), else a built-in name for protected system processes (`dwm.exe` → "Desktop Window Manager"), else the image without ".exe".
- Memory: the same call's `WorkingSetPrivateSize` (private working set, Task Manager's Memory column), summed per app group the same way; no delta, so the baseline reading already gives the RAM list. Commit size and per-process `K32GetProcessMemoryInfo` were rejected (not what Task Manager shows; a handle per process). Kernel pseudo-processes such as "Memory Compression" are listed like any other.
- I/O: the same call's `ReadTransferCount` / `WriteTransferCount` (offsets 232 / 240), deltas over the time between two readings, summed per app group. These count bytes through file reads and writes (Process Explorer's "I/O"): file-cache hits count, paging I/O does not, so the flyout does not add up to the tooltip's PhysicalDisk `R · W` and differs from Task Manager's Disk column (kernel ETW, needs admin). Apps without I/O in the window are left out; an idle machine shows "No disk activity". `GetProcessIoCounters` per process and PDH `\Process(*)\IO …` were rejected (handles / same counters with more overhead).
- Files (per app): `metrics/filetrace.rs` runs a private real-time ETW session "WinHelper File IO" on `Microsoft-Windows-Kernel-File` (keywords CREATE | READ | WRITE; kernel PID filter for ≤ 8 PIDs, else filtered in the callback) only while the Files flyout is open; `StartTraceW` needs admin (`ERROR_ACCESS_DENIED` → "Needs administrator rights", not retried). Read / Write v1 give FileObject + IOSize, Create v1 gives FileObject → NT path (converted with `QueryDosDeviceW`). Files opened before the session (no rundown exists) are named by looking their FileObject up in the system handle table (`SystemExtendedHandleInformation`, ≈ 8 MB buffer, at most every 5 s, freed at once) + `DuplicateHandle` + `GetFinalPathNameByHandleW` on a helper thread with a 1 s timeout. P0 measured: ETW sees 87–100 % of the app bytes the transfer counters see; Create + handle lookup named 100 % of app bytes; 0.2–0.9 % CPU. System's lazy writer / paging I/O (PID 4) is never attributed to an app.
- Runs only while the tooltip is open: a baseline is taken when it opens, so the flyout usually has data on the first regular sample. The buffer (512 KB, grows up to 4 MB) is freed above 1 MB when the tooltip closes.

---

## 6. Window implementation notes

- Window styles: `WS_POPUP` plus `WS_EX_TOOLWINDOW` (no taskbar button), `WS_EX_LAYERED` (opacity via `SetLayeredWindowAttributes`), and optionally `WS_EX_TOPMOST`.
- Dragging: return `HTCAPTION` from `WM_NCHITTEST` for the client area.
- DPI: declare PerMonitorV2 in the manifest, handle `WM_DPICHANGED`, and scale all metrics via `GetDpiForWindow`.
- Painting: in `WM_PAINT`, draw into a compatible memory bitmap and `BitBlt` it to the window. Return 1 from `WM_ERASEBKGND` to avoid flicker.
- Font: `Segoe UI` for labels, `Consolas` for numbers and `Segoe MDL2 Assets` for icons, created once per DPI. The status dot is the `●` text glyph, because GDI shapes are not anti-aliased.
- Tooltip: a separate `WS_POPUP` owned by the strip with `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE` (click-through, never activates) and `CS_DROPSHADOW`. It is shown from the 100 ms hover poll timer once the hover is 400 ms old.
- Rounded corners on Win11: `DwmSetWindowAttribute(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND)`.
- Single instance: a named mutex `Local\WinHelper.SingleInstance`. If it already exists, bring the existing window to the front and exit.
- Restore the saved position. If it is off-screen (for example, a monitor was disconnected), clamp it to the nearest monitor via `MonitorFromPoint`.

---

## 7. Build configuration

```toml
[package]
name = "winhelper"
version = "0.1.0"
edition = "2021"

[dependencies]
windows = { version = "0.58", features = [
  "Win32_Foundation",
  "Win32_UI_WindowsAndMessaging",
  "Win32_UI_Shell",
  "Win32_UI_HiDpi",
  "Win32_Graphics_Gdi",
  "Win32_Graphics_Dwm",
  "Win32_Graphics_Dxgi",
  "Win32_System_Performance",
  "Win32_System_SystemInformation",
  "Win32_System_Threading",
  "Win32_System_Registry",
  "Win32_System_DataExchange",   # clipboard
  "Win32_NetworkManagement_IpHelper",
  "Win32_NetworkManagement_Ndis",
  "Win32_Networking_WinHttp",
  "Win32_Networking_WinSock",
] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[build-dependencies]
embed-resource = "3"

[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true
```

Targets: `x86_64-pc-windows-msvc` (primary) and `aarch64-pc-windows-msvc` (optional).

---

## 8. Milestones

| # | Milestone | Deliverable |
|---|---|---|
| M0 | Project skeleton | `cargo new`, `windows` crate, manifest/icon embedding, empty borderless draggable window, single instance |
| M1 | CPU and RAM | Metrics thread, snapshot posting, GDI bars and text, 1 s refresh when active / 10 s otherwise |
| M2 | GPU | PDH wildcard query, per-adapter aggregation, N/A fallback; verified against Task Manager |
| M3 | Network | WinHTTP wrapper, provider and fallback chain, local IP, change notifications, manual refresh |
| M4 | Shell integration | Tray icon, context menu, always-on-top, opacity, copy IP, autostart, settings persistence |
| M5 | Polish | DPI scaling, dark/light theme, Win11 rounded corners, tooltips, color thresholds |
| M6 | Release | Size optimization, README with screenshots, GitHub Actions build that publishes a signed (optional) `.exe` |

---

## 9. Testing strategy

- **Unit tests** (pure logic, no Win32):
  - CPU delta math from fixed `FILETIME` inputs
  - GPU instance-name parsing and aggregation (sum per engine, max per adapter)
  - JSON parsing for each geo provider, including missing fields
  - Settings load/save round-trip and defaults when the file is corrupt
- **Integration and manual checks**:
  - Compare CPU, RAM, and GPU values against Task Manager under load (e.g. a stress tool or a game)
  - Compare disk active time and read / write rates with Task Manager's Disk graphs during a large file copy; compare the GPU temperature with Task Manager's GPU page and the CPU temperature with a vendor tool (expect the ACPI zone to read lower); on a machine without sensors the temperature slots stay hidden
  - Switch Wi-Fi ↔ Ethernet and connect/disconnect a VPN; the IP and location should update within about 5 s
  - Run offline; the app should keep running and show stale or N/A values, a red globe and grayed rates; reconnecting should turn the dot green and refresh the IP
  - Compare download / upload speed with Task Manager's Ethernet / Wi-Fi graphs during a large download, also with a VPN connected (no double counting)
  - Hover the strip near each screen edge: the tooltip opens after ~400 ms, flips above at the bottom edge, stays on screen, follows a drag, and hides when the cursor leaves or the menu opens
  - CPU flyout: move strip → tooltip → CPU row → flyout, also diagonally; nothing closes on the way. Moving to the GPU row closes the flyout after ~200 ms; leaving everything closes both popups.
  - RAM flyout: resting on the RAM row opens it with data at once, lined up with the row; CPU row ↔ RAM row switches the open flyout (moving ~31 px) without closing or flickering; diagonal RAM row → flyout keeps it open. Compare with Task Manager → Processes (Memory column, grouped) within a few percent; allocate ~2 GB in a test app and watch it climb (amber past 60 % of RAM) With the strip at the right edge the flyout flips left; at the bottom edge (tooltip above) it stays on screen. Right-clicking the tooltip or flyout opens the menu and closes both
  - Disk flyout: resting on the Disk row opens it lined up with the row, 300 px wide; CPU / RAM ↔ Disk switches the open flyout (moving and resizing) without closing or flickering; resting on GPU closes it after ~200 ms; diagonal Disk row → flyout keeps it open. Copy a large file in Explorer: Explorer or System climbs to the top with matching R / W; compare with Process Explorer's I/O columns (same source), not Task Manager's Disk column. Reading the same file twice shows in the flyout but hardly in the tooltip's `R` (cache). An idle machine shows "No disk activity". With the strip at the right edge the wide flyout flips left flush with the tooltip
  - Files flyout: not elevated → "Needs administrator rights" (and `logman query -ets` shows no "WinHelper File IO" session). Elevated: copy a large file with Explorer, rest on Explorer in the Disk flyout → source (R) and target (W) top the list with paths; the session shows in `logman query -ets` and is gone after the flyout closes or WinHelper quits (also after killing it and starting again). Move between app rows (switches without flicker), diagonally into the Files flyout (stays open, and so does the Disk flyout), out to GPU (closes after ~200 ms), Disk flyout to RAM (closes at once). Strip at the right edge (both flyouts flipped left), at the bottom edge, 100 / 150 % DPI. WinHelper CPU with Edge (> 8 processes) traced stays under 2 %; idle CPU / RAM with the flyout closed unchanged
  - Compare the flyout's top apps with Task Manager → Processes (CPU column, grouped) under load: same order, values within ~1–2 points; elevated / protected processes (`MsMpEng`, `System`, `dwm`) appear with sensible names in a non-elevated WinHelper
  - Idle CPU / RAM with the tooltip closed for a minute (no process sampling), and CPU with the flyout open
  - Test multi-monitor and mixed DPI (100 % / 150 %): drag between monitors and check that rendering stays crisp
  - Test with a localized (non-English) Windows UI to confirm the PDH English counter names work
- **CI**: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, `cargo build --release` on `windows-latest`.

---

## 10. Risks and mitigations

| Risk | Mitigation |
|---|---|
| GPU PDH counters missing (old WDDM, VM, RDP) | Detect at startup and show `N/A`; never crash |
| GPU numbers differ from Task Manager | Use the same aggregation (sum per engine, max across engines); document it |
| Geo provider rate limits or outages | Fallback chain, 10 min cache, manual refresh only on demand |
| VPN or proxy affects the result | This is expected (it shows the egress IP); WinHTTP respects the system proxy via `WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY` |
| Antivirus false positives on a small unsigned exe | Optional code signing; avoid packers such as UPX |
| `unsafe` Win32 code bugs | Keep `unsafe` in thin wrapper modules with RAII guards for handles (HQUERY, HINTERNET, HDC, HFONT) |

---

## 11. Future ideas (post-v1)

- Sparkline history (last 60 s) for each metric, in the tooltip
- Disk free space
- Per-core CPU temperature (needs a vendor driver; the ACPI zone reading is what v1 shows)
- Details flyout: real app icons (`SHGetFileInfoW`), per-service split of `svchost.exe`, the same flyout for GPU (`DetailRow` + `FlyoutKind` are ready for more rows), true per-process physical disk bytes via ETW `DiskIo` (needs admin)
- Click-through mode (`WS_EX_TRANSPARENT`) for gaming overlays
