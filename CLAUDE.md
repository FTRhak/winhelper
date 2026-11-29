# CLAUDE.md

Guidance for Claude Code when working in this repository.

## Project

WinHelper is a tiny native Windows 10/11 desktop strip (Rust + raw Win32 via the `windows` crate) showing CPU / RAM / GPU / disk load, CPU / GPU temperature, internet status and download / upload speed, with public IP, LAN IP, geo-location and RAM detail in a hover tooltip.

The full design lives in [docs/PLAN.md](docs/PLAN.md). Read it before making architectural decisions, and keep it in sync if a decision changes.

**Code map:** [docs/project-index.md](docs/project-index.md) indexes every file, key type, message ID and test. Check it first to find where a change goes, then read only the files and line ranges it points to. Update it in the same change whenever modules, public items, messages, menu commands or tests change.

**Status:** M0 (skeleton) done. The minimalist design from `design/WinHelper.bl` (board "WinHelper · Minimal") is implemented: a one-line strip (icon + value for CPU / RAM / GPU, internet status, download / upload per second) and a detail tooltip on 400 ms hover, in dark/light (follows `AppsUseLightTheme`), with load colors, N/A and offline states, hover border and close button, a tray icon (double-click toggles), and the themed context menu with always-on-top and opacity. Its data comes from `ui::view::PanelView`. The metrics thread (`src/metrics/`) fills CPU / RAM / GPU (M1 + M2 code done), disk active time + read / write rates (PDH), CPU temperature (PDH thermal zones, constant placeholder zones ignored) and GPU temperature (D3DKMT), hiding a temperature and its strip slot when no sensor reports; throughput (`GetIfTable2`) and internet status (`GetNetworkConnectivityHint`); going from offline to online triggers an IP lookup. The network thread (`src/net/`) fills public IP, location and LAN IP 1 s after startup (once the panel is shown) and on "Refresh IP now" (M3 partly done). The tooltip stays open while hovered; resting on its CPU row opens the CPU details flyout (`src/ui/flyout.rs`) with the top 5 apps by CPU from `src/metrics/process.rs`, sampled only while the tooltip is open (spec: [docs/plans/cpu-details.md](docs/plans/cpu-details.md); real app icons not done). Resting on the RAM row opens the same flyout lined up with that row, listing the top 5 apps by private working set; with the flyout open, resting on the other row switches it (spec: [docs/plans/ram-details.md](docs/plans/ram-details.md)). Resting on the Disk row opens a wider (300 px) flyout lined up with it, listing the 20 busiest apps by read + write bytes/s, ordered by name, with an "R · W" split, from the same query's I/O transfer counters (file I/O, not physical disk traffic; spec: [docs/plans/disk-details.md](docs/plans/disk-details.md)). Resting on an app row of the Disk flyout opens the Files flyout (a second popup) with that app's top 5 files, traced by a Kernel-File ETW session (`src/metrics/filetrace.rs`) that runs only while it is open and needs admin rights ("Needs administrator rights" otherwise); files opened before the session are named through the system handle table (spec: [docs/plans/disk-files-details.md](docs/plans/disk-files-details.md)). Debug builds accept `WINHELPER_DEMO=normal|high|offline` and `WINHELPER_THEME=dark|light` to preview design states. Not done yet: for M3, the 10 min refresh, `NotifyIpInterfaceChange` notifications, the lookup error detail in the tooltip and Copy IP; for M4, autostart, settings persistence and the setting that turns off the public IP lookup. Still open for M1/M2: the manual Task Manager comparison (PLAN.md §9). Next: finish M3. Follow the milestones in PLAN.md §8.

## Commands

```sh
cargo build                      # debug build
cargo build --release            # size-optimized release build
cargo run                        # launch the panel
cargo test                       # unit tests (pure logic only)
cargo fmt --check
cargo clippy -- -D warnings
```

CI runs fmt, clippy (`-D warnings`), test and release build on `windows-latest`. Code must pass all four before a change is done.

Primary target: `x86_64-pc-windows-msvc`. Optional: `aarch64-pc-windows-msvc`.

## Hard constraints

- **No GUI frameworks, web views, or async runtimes.** Win32 + GDI only. No `tokio`, `reqwest`, `winit`, `egui`, etc. HTTP goes through WinHTTP.
- **Footprint budget:** release binary < 1 MB, RAM < 10 MB, idle CPU < 0.5 %. Think twice before adding any dependency; current allowed set is `windows`, `serde`, `serde_json`, and `embed-resource` 3.x (build). `serde_json` is in (geo parsing via `Value`); add `serde` with `derive` when settings land.
- Enable only the `windows` crate features actually used (keeps compile time down). Add new features to `Cargo.toml` explicitly when needed.
- Edition 2021, stable Rust.

## Architecture (summary)

- **UI thread** owns the window, message loop, painting, tray and menu. It never blocks on I/O.
- **Metrics thread** samples CPU/RAM/GPU, throughput and connectivity every 3 s while the panel is focused or hovered (10 s otherwise), writes `MetricsSnapshot` into `Arc<Mutex<...>>`, posts `WM_APP_METRICS`.
- **Network thread** refreshes public IP + geo shortly after startup (once the panel is shown), every 10 min, on network change (debounced ~2 s) or manual refresh; posts `WM_APP_NETINFO`.
- Shutdown: shared `AtomicBool` stop flag + wake event (`win::Event`); workers joined in `WM_DESTROY`.

Planned module layout: `src/{main,app,config}.rs`, `src/ui/{window,tooltip,paint,tray,menu}.rs`, `src/metrics/{mod,cpu,memory,gpu,traffic,connectivity}.rs`, `src/net/{mod,http,geo,local}.rs`, plus `build.rs` and `res/` (manifest, icon). See PLAN.md §4.

## Coding conventions

- Keep `unsafe` confined to thin wrapper modules. Wrap Win32 handles (HQUERY, HINTERNET, HDC, HFONT, HKEY, …) in RAII types that release them in `Drop`.
- Separate pure logic from Win32 calls so it can be unit tested without the OS: CPU delta math, GPU instance-name parsing/aggregation, geo JSON parsing, settings round-trip.
- Degrade, don't crash: missing GPU counters → `N/A`; network failure → keep last values grayed out with the error in the tooltip; corrupt settings → defaults.
- Use English PDH counter names (`PdhAddEnglishCounterW`) so localized Windows works.
- Use wide-string (`W`) Win32 APIs throughout.
- Scale all pixel metrics by DPI (`GetDpiForWindow`); handle `WM_DPICHANGED`.
- Public IP lookup sends the user's IP to a third party: it must stay disableable via settings and documented in the README.

## Environment notes

- Development is on Windows; the shell may be PowerShell or Git Bash.
- Manual verification (Task Manager comparison, multi-monitor DPI, VPN/Wi-Fi switching, offline mode) is listed in PLAN.md §9. Mention which of these a change still needs when it can't be covered by unit tests.
