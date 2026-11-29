//! System load sampling on a background thread (PLAN.md §4, §5.1–5.3, §5.6).
//!
//! The sampler reads CPU, RAM, GPU and disk load, CPU / GPU temperature,
//! network throughput and internet connectivity, stores the latest
//! `MetricsSnapshot` in shared state and posts `WM_APP_METRICS` to the panel.
//! It samples every `FAST_INTERVAL` while the panel is active (focused or
//! hovered) and every `SLOW_INTERVAL` otherwise. While the detail tooltip is
//! open (`Sampler::set_detail`) it also ranks apps by CPU, memory and I/O for
//! the details flyout.

mod connectivity;
mod cpu;
mod disk;
mod filetrace;
mod gpu;
mod memory;
mod pdh;
mod process;
mod thermal;
mod traffic;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::win::Event;
pub use disk::Disk;
pub use filetrace::{FileUsage, Files};
// Built directly only by the debug-only demo data.
#[cfg(debug_assertions)]
pub use filetrace::FileList;
pub use memory::Memory;
#[cfg(debug_assertions)]
pub use process::ProcessList;
pub use process::{AppUsage, Processes, TopList};
pub use traffic::Traffic;

/// Posted to the panel when a new snapshot is ready; fetch it with `Sampler::take_latest`.
pub const WM_APP_METRICS: u32 = WM_APP + 3;

/// Sampling period while the panel is focused or hovered.
pub const FAST_INTERVAL: Duration = Duration::from_secs(1);
/// Sampling period otherwise.
pub const SLOW_INTERVAL: Duration = Duration::from_secs(10);

/// One reading of every metric; `None` means unavailable.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetricsSnapshot {
    pub cpu: Option<f32>,
    pub ram: Option<Memory>,
    pub gpu: Option<f32>,
    /// °C; `None` when no sensor is readable.
    pub cpu_temp: Option<f32>,
    pub gpu_temp: Option<f32>,
    /// Disk activity since the previous sample.
    pub disk: Option<Disk>,
    /// Throughput averaged since the previous sample.
    pub traffic: Option<Traffic>,
    /// Internet access per Windows; `None` when unknown.
    pub online: Option<bool>,
    /// Top apps by CPU, memory and I/O; `Off` unless the detail tooltip is open.
    pub processes: Processes,
    /// Top files of the Files flyout's app; `Off` unless that flyout is open.
    pub files: Files,
}

struct Shared {
    latest: Mutex<Option<MetricsSnapshot>>,
    active: AtomicBool,
    /// The detail tooltip is open: rank processes too.
    detail: AtomicBool,
    /// The app (lowercase image name) whose files to trace; `None` = no tracing.
    files_target: Mutex<Option<String>>,
    stop: AtomicBool,
    /// Set on stop and on becoming active, to cut the current wait short.
    wake: Event,
}

/// Handle to the sampler thread. Dropping it stops and joins the thread.
pub struct Sampler {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Sampler {
    /// Starts sampling for `panel`. `None` if the thread cannot be started, in
    /// which case the panel simply keeps showing N/A.
    pub fn start(panel: HWND) -> Option<Self> {
        let shared = Arc::new(Shared {
            latest: Mutex::new(None),
            active: AtomicBool::new(false),
            detail: AtomicBool::new(false),
            files_target: Mutex::new(None),
            stop: AtomicBool::new(false),
            wake: Event::new().ok()?,
        });
        // HWND is not Send; window handles are global, so pass the raw value.
        let panel = panel.0 as isize;
        let worker = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("metrics".into())
            .spawn(move || run(&worker, panel))
            .ok()?;
        Some(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Switches between the fast and slow interval. Becoming active samples
    /// right away if the last sample is at least `FAST_INTERVAL` old.
    pub fn set_active(&self, active: bool) {
        let was = self.shared.active.swap(active, Ordering::Relaxed);
        if active && !was {
            self.shared.wake.set();
        }
    }

    /// Starts or stops ranking processes (only while the detail tooltip is
    /// open). Starting wakes the thread so it takes a baseline reading at once.
    pub fn set_detail(&self, detail: bool) {
        let was = self.shared.detail.swap(detail, Ordering::Relaxed);
        if detail != was {
            self.shared.wake.set();
        }
    }

    /// Starts tracing the files of app `key` (lowercase image name), switches
    /// to another app, or stops with `None`. A change wakes the thread.
    pub fn set_files_target(&self, key: Option<&str>) {
        let Ok(mut target) = self.shared.files_target.lock() else {
            return;
        };
        if target.as_deref() != key {
            *target = key.map(str::to_owned);
            drop(target);
            self.shared.wake.set();
        }
    }

    pub fn take_latest(&self) -> Option<MetricsSnapshot> {
        self.shared.latest.lock().ok()?.take()
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.wake.set();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Shown as "Measuring…" this long after tracing starts or switches app: the
/// session delivers its first events after about 2 s.
const FILES_WARMUP: Duration = Duration::from_secs(3);

/// The file tracer's lifecycle on the metrics thread.
#[derive(Default)]
struct FileWatch {
    tracer: Option<filetrace::FileTracer>,
    /// The app being traced and since when.
    key: Option<String>,
    since: Option<Instant>,
    /// `StartTraceW` was refused: not elevated. Elevation cannot change while
    /// the process runs, so it is not retried.
    denied: bool,
    /// Another start failure; retried once the Files flyout closes.
    failed: bool,
}

impl FileWatch {
    fn sample(&mut self, key: Option<&str>, pids: &[u32]) -> Files {
        let Some(key) = key else {
            // Dropping the tracer stops the session.
            self.tracer = None;
            self.key = None;
            self.failed = false;
            return Files::Off;
        };
        if self.denied {
            return Files::Denied;
        }
        if self.failed {
            return Files::Unavailable;
        }
        let switched = self.key.as_deref() != Some(key);
        if switched {
            self.key = Some(key.to_owned());
            self.since = Some(Instant::now());
        }
        let Some(tracer) = self.tracer.as_mut() else {
            match filetrace::FileTracer::start(pids) {
                Ok(t) => self.tracer = Some(t),
                Err(filetrace::StartError::Denied) => {
                    self.denied = true;
                    return Files::Denied;
                }
                Err(filetrace::StartError::Failed) => {
                    self.failed = true;
                    return Files::Unavailable;
                }
            }
            return Files::Measuring;
        };
        tracer.set_pids(pids, switched);
        if switched {
            return Files::Measuring;
        }
        let warming = self.since.is_some_and(|t| t.elapsed() < FILES_WARMUP);
        match tracer.take() {
            Some(list) if !(warming && list.top.is_empty()) => Files::Ready(list),
            _ => Files::Measuring,
        }
    }
}

/// Time left until the next sample is due, or `None` if it is due now.
fn remaining(last: Instant, now: Instant, interval: Duration) -> Option<Duration> {
    (last + interval)
        .checked_duration_since(now)
        .filter(|d| !d.is_zero())
}

fn run(shared: &Shared, panel: isize) {
    let mut cpu = cpu::CpuSampler::new();
    let mut gpu = gpu::GpuSampler::open();
    let gpu_temp = gpu::GpuTemp::open();
    let mut cpu_temp = thermal::CpuTemp::open();
    let mut disk = disk::DiskSampler::open();
    let mut traffic = traffic::TrafficSampler::new();
    let connectivity = connectivity::Connectivity::new();
    let mut processes = process::ProcSampler::open();
    let mut files = FileWatch::default();
    let mut last = Instant::now();
    // The first sample comes after FAST_INTERVAL even when inactive, so the panel
    // does not show N/A for a whole slow period after startup.
    let mut first = true;

    while !shared.stop.load(Ordering::Relaxed) {
        let detail = shared.detail.load(Ordering::Relaxed);
        // The baseline is taken as soon as the tooltip opens, so the flyout has
        // a delta by the next regular sample.
        if let Some(p) = processes.as_mut() {
            if detail {
                p.baseline();
            } else {
                p.reset();
            }
        }
        let interval = if first || shared.active.load(Ordering::Relaxed) {
            FAST_INTERVAL
        } else {
            SLOW_INTERVAL
        };
        let now = Instant::now();
        if let Some(wait) = remaining(last, now, interval) {
            // Woken early on stop or activation; either way re-evaluate.
            shared.wake.wait(wait);
            continue;
        }
        first = false;
        last = now;

        let procs = match (detail, processes.as_mut()) {
            (false, _) => Processes::Off,
            (true, Some(p)) => p.sample(),
            (true, None) => Processes::Unavailable,
        };
        // Files are traced only while the tooltip (and so the flyout) is open.
        let target = detail
            .then(|| shared.files_target.lock().ok().and_then(|t| t.clone()))
            .flatten();
        let pids = match (&target, processes.as_ref()) {
            (Some(key), Some(p)) => p.pids_of(key),
            _ => Vec::new(),
        };
        let files_state = files.sample(target.as_deref(), &pids);

        let snapshot = MetricsSnapshot {
            cpu: cpu.sample(),
            ram: memory::read(),
            gpu: gpu.as_mut().and_then(gpu::GpuSampler::sample),
            cpu_temp: cpu_temp.as_mut().and_then(thermal::CpuTemp::sample),
            gpu_temp: gpu_temp.as_ref().and_then(gpu::GpuTemp::sample),
            disk: disk.as_mut().and_then(disk::DiskSampler::sample),
            traffic: traffic.sample(),
            online: connectivity.online(),
            processes: procs,
            files: files_state,
        };
        if let Ok(mut latest) = shared.latest.lock() {
            *latest = Some(snapshot);
        }
        // SAFETY: posting to a window of another thread is allowed; it fails
        // harmlessly once the window is gone.
        unsafe {
            let _ = PostMessageW(HWND(panel as *mut _), WM_APP_METRICS, WPARAM(0), LPARAM(0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaining_until_due() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        assert_eq!(remaining(t0, t0, s(1)), Some(s(1)));
        assert_eq!(remaining(t0, t0 + s(4), s(10)), Some(s(6)));
        assert_eq!(remaining(t0, t0 + s(1), s(1)), None);
        // Switching from slow to fast after 4 s: due immediately.
        assert_eq!(remaining(t0, t0 + s(4), FAST_INTERVAL), None);
    }
}

/// Reads the real counters on this machine: `cargo test -- --ignored --nocapture`.
#[cfg(test)]
mod live {
    #[test]
    #[ignore = "reads live system counters"]
    fn samples_real_counters() {
        let mut cpu = super::cpu::CpuSampler::new();
        let mut gpu = super::gpu::GpuSampler::open();
        let mut traffic = super::traffic::TrafficSampler::new();
        let mut disk = super::disk::DiskSampler::open();
        std::thread::sleep(super::FAST_INTERVAL);
        let cpu = cpu.sample();
        let ram = super::memory::read();
        let gpu = gpu.as_mut().and_then(super::gpu::GpuSampler::sample);
        let traffic = traffic.sample();
        let disk = disk.as_mut().and_then(super::disk::DiskSampler::sample);
        let cpu_temp = super::thermal::CpuTemp::open().and_then(|mut t| t.sample());
        let gpu_temp = super::gpu::GpuTemp::open().and_then(|t| t.sample());
        let online = super::connectivity::Connectivity::new().online();
        println!("cpu {cpu:?}  ram {ram:?}  gpu {gpu:?}  traffic {traffic:?}  online {online:?}");
        println!("disk {disk:?}  cpu temp {cpu_temp:?}  gpu temp {gpu_temp:?}");
        assert!(cpu.is_some_and(|v| (0.0..=100.0).contains(&v)));
        assert!(ram.is_some_and(|m| m.used <= m.total && m.total > 0));
        assert!(traffic.is_some());
    }
}
