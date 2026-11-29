//! Top apps by CPU, by memory and by I/O for the details flyout
//! (docs/plans/cpu-details.md §5, ram-details.md §4, disk-details.md §4).
//!
//! One `NtQuerySystemInformation(SystemProcessInformation)` call returns every
//! process with its PID, image name, CPU times, private working set and I/O
//! byte counters: no per-process handles and no admin rights. CPU shares are
//! the deltas between two calls, divided by the sum of all deltas including the
//! Idle process (PID 0), which equals the CPU time of all logical processors.
//! Memory is the private working set (Task Manager's Memory column) and needs
//! one call only. I/O rates are the read / write transfer-count deltas over the
//! time between two calls: bytes passed through file reads and writes, cache
//! hits included and paging I/O left out, so not physical disk traffic.
//! Processes are grouped by image name, as Task Manager groups them by app.
//! Display names come from the exe's `FileDescription`.
//!
//! The function is looked up in ntdll at run time, like `connectivity.rs` does;
//! without it the flyout shows "Process list unavailable".

use std::collections::HashMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::core::{s, w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::win::OwnedHandle;

/// Apps listed in the CPU and RAM flyouts.
pub const TOP_N: usize = 5;
/// Apps listed in the Disk flyout: the busiest by I/O, shown by name.
pub const IO_TOP_N: usize = 20;

/// One app in a top list (all processes with the same image name).
#[derive(Clone, Debug, PartialEq)]
pub struct AppUsage {
    pub name: String,
    /// Lowercase image name: identifies the app across samples.
    pub key: String,
    /// Live processes in the group.
    pub count: u32,
    /// % of all CPU (0–100) in a CPU list, bytes of private working set in a
    /// memory list, bytes/s read + written in an I/O list.
    pub value: f64,
    /// `(read, write)` bytes/s in an I/O list (they sum to `value`); `None` in
    /// the other lists.
    pub split: Option<(f64, f64)>,
}

/// The heaviest apps by one measure, plus the sum of the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TopList {
    /// CPU and memory: at most `TOP_N`, heaviest first. I/O: the `IO_TOP_N`
    /// heaviest, ordered by name.
    pub top: Vec<AppUsage>,
    /// Sum of every other app, in the same unit as `AppUsage::value`.
    pub others: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessList {
    /// `None` until two readings far enough apart give a CPU delta.
    pub cpu: Option<TopList>,
    pub memory: TopList,
    /// `None` until two readings far enough apart give a rate. Only apps with
    /// I/O in the window are listed, so `top` is empty on an idle machine.
    pub io: Option<TopList>,
    /// Processes, without the Idle process.
    pub running: u32,
}

/// State of the per-process data shown by the flyout.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Processes {
    /// Not sampled (the tooltip is closed).
    #[default]
    Off,
    /// Sampling started; no reading yet.
    Measuring,
    Ready(ProcessList),
    /// The system query is missing or failed.
    Unavailable,
}

/// Identifies a process across samples; the create time keeps a reused PID apart.
type Key = (u32, i64);

/// Cumulative counters of one process, kept for the next delta.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Counters {
    /// User + kernel time, 100 ns units.
    time: u64,
    /// Bytes read / written.
    read: u64,
    write: u64,
}

/// One parsed process record.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    pid: u32,
    create: i64,
    /// User + kernel time, 100 ns units.
    time: u64,
    /// Private working set, bytes.
    private: u64,
    /// Bytes read / written since the process started.
    read: u64,
    write: u64,
    image: String,
}

impl Entry {
    fn counters(&self) -> Counters {
        Counters {
            time: self.time,
            read: self.read,
            write: self.write,
        }
    }
}

/// One ranked group before display names are resolved.
#[derive(Debug, PartialEq)]
struct Ranked {
    image: String,
    /// Up to `NAME_PIDS` PIDs of the group, tried in turn to find the exe path.
    pids: Vec<u32>,
    count: u32,
    /// Both parts together.
    value: f64,
    /// The two measured parts (read / write for I/O; the second is 0 otherwise).
    parts: [f64; 2],
}

/// PIDs kept per group for the name lookup (some instances may be protected).
const NAME_PIDS: usize = 3;

#[derive(Debug, PartialEq)]
struct Ranking {
    top: Vec<Ranked>,
    others: f64,
    running: u32,
}

/// Groups `now` by lowercase image name (the Idle process, PID 0, left out),
/// sums the two `value` parts per group and ranks the groups by their sum:
/// largest first, ties by name. `scale` turns a sum into the reported unit.
fn group_rank(
    now: &[Entry],
    n: usize,
    value: impl Fn(&Entry) -> [u64; 2],
    scale: impl Fn(u64) -> f64,
) -> Ranking {
    struct Group<'a> {
        image: &'a str,
        pids: Vec<u32>,
        count: u32,
        parts: [u64; 2],
    }
    impl Group<'_> {
        fn sum(&self) -> u64 {
            self.parts[0].saturating_add(self.parts[1])
        }
    }
    let mut running = 0u32;
    let mut groups: HashMap<String, Group> = HashMap::new();
    for e in now.iter().filter(|e| e.pid != 0) {
        running += 1;
        let g = groups
            .entry(e.image.to_lowercase())
            .or_insert_with(|| Group {
                image: &e.image,
                pids: Vec::new(),
                count: 0,
                parts: [0; 2],
            });
        if g.pids.len() < NAME_PIDS {
            g.pids.push(e.pid);
        }
        g.count += 1;
        let [a, b] = value(e);
        g.parts = [g.parts[0].saturating_add(a), g.parts[1].saturating_add(b)];
    }
    let mut list: Vec<(String, Group)> = groups.into_iter().collect();
    list.sort_by(|(ka, a), (kb, b)| b.sum().cmp(&a.sum()).then_with(|| ka.cmp(kb)));
    let rest = list
        .iter()
        .skip(n)
        .fold(0u64, |acc, (_, g)| acc.saturating_add(g.sum()));
    let top = list
        .into_iter()
        .take(n)
        .map(|(_, g)| Ranked {
            image: g.image.to_owned(),
            value: scale(g.sum()),
            parts: g.parts.map(&scale),
            count: g.count,
            pids: g.pids,
        })
        .collect();
    Ranking {
        top,
        others: scale(rest),
        running,
    }
}

/// Ranks apps by the CPU time they used since `prev`, as % of all CPU.
/// `None` when no time passed between the samples (first sample).
fn rank(prev: &HashMap<Key, Counters>, now: &[Entry], n: usize) -> Option<Ranking> {
    // New processes count from their second sample; a counter going
    // backwards counts as zero.
    let delta = |e: &Entry| {
        prev.get(&(e.pid, e.create))
            .map_or(0, |p| e.time.saturating_sub(p.time))
    };
    // The denominator includes the Idle process: all CPU time that passed.
    let total = now.iter().map(delta).fold(0u64, u64::saturating_add);
    if total == 0 {
        return None;
    }
    Some(group_rank(
        now,
        n,
        |e| [delta(e), 0],
        |d| d as f64 * 100.0 / total as f64,
    ))
}

/// Ranks apps by private working set, in bytes.
fn rank_memory(now: &[Entry], n: usize) -> Ranking {
    group_rank(now, n, |e| [e.private, 0], |b| b as f64)
}

/// Ranks apps by the bytes they read and wrote since `prev`, in bytes/s over
/// `secs`. Apps without I/O are left out of `top` (they add nothing to
/// `others` either). `None` when no time passed.
fn rank_io(prev: &HashMap<Key, Counters>, now: &[Entry], secs: f64, n: usize) -> Option<Ranking> {
    if secs.is_nan() || secs <= 0.0 {
        return None;
    }
    // New processes count from their second sample; a counter going
    // backwards counts as zero.
    let delta = |e: &Entry| {
        prev.get(&(e.pid, e.create)).map_or([0, 0], |p| {
            [
                e.read.saturating_sub(p.read),
                e.write.saturating_sub(p.write),
            ]
        })
    };
    let mut ranking = group_rank(now, n, delta, |b| b as f64 / secs);
    // Sorted largest first, so the idle groups are the tail of `top`.
    ranking.top.retain(|r| r.value > 0.0);
    Some(ranking)
}

/// Orders a list by display name, ignoring case; ties by key.
fn sort_by_name(apps: &mut [AppUsage]) {
    apps.sort_by_cached_key(|a| (a.name.to_lowercase(), a.key.clone()));
}

/// PIDs whose lowercase image is `key`.
fn pids_of(processes: &[(u32, String)], key: &str) -> Vec<u32> {
    processes
        .iter()
        .filter(|(_, image)| image == key)
        .map(|(pid, _)| *pid)
        .collect()
}

/// Task Manager names of system processes that a non-elevated process cannot
/// open, so their version resource is out of reach.
const KNOWN: &[(&str, &str)] = &[
    ("audiodg.exe", "Windows Audio Device Graph Isolation"),
    ("csrss.exe", "Client Server Runtime Process"),
    ("dwm.exe", "Desktop Window Manager"),
    ("lsass.exe", "Local Security Authority Process"),
    ("msmpeng.exe", "Antimalware Service Executable"),
    ("services.exe", "Services and Controller app"),
    ("smss.exe", "Windows Session Manager"),
    ("svchost.exe", "Service Host"),
    ("wininit.exe", "Windows Start-Up Application"),
    ("winlogon.exe", "Windows Logon Application"),
    ("wmiprvse.exe", "WMI Provider Host"),
];

/// Name shown when the exe has no readable description: a known system
/// process name, else the image without ".exe" ("msedge"); kernel
/// pseudo-processes ("System", "Registry") stay as they are.
fn fallback_name(image: &str) -> String {
    let lower = image.to_ascii_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|(exe, _)| *exe == lower) {
        return (*name).to_owned();
    }
    if image.len() > 4 && image.to_ascii_lowercase().ends_with(".exe") {
        image[..image.len() - 4].to_owned()
    } else {
        image.to_owned()
    }
}

// ---- SystemProcessInformation layout -----------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
struct UnicodeString {
    /// Bytes, without the terminating NUL.
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

/// Leading part of `SYSTEM_PROCESS_INFORMATION` (64-bit layout), up to the
/// write transfer count; the 256-byte record goes on with
/// `OtherTransferCount` and then the thread array.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawEntry {
    next_entry_offset: u32,
    number_of_threads: u32,
    working_set_private_size: i64,
    hard_fault_count: u32,
    number_of_threads_high_watermark: u32,
    cycle_time: u64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    image_name: UnicodeString,
    base_priority: i32,
    unique_process_id: usize,
    /// InheritedFromUniqueProcessId through PrivatePageCount (offsets 88–207).
    _unused: [usize; 15],
    /// Read, write and other operation counts.
    _operation_counts: [i64; 3],
    read_transfer_count: i64,
    write_transfer_count: i64,
}

/// Image name of an entry; the string must lie inside `buf`, else it is empty.
fn image_name(name: &UnicodeString, buf: &[u8]) -> String {
    let start = buf.as_ptr() as usize;
    let end = start + buf.len();
    let p = name.buffer as usize;
    let len = name.length as usize;
    if p == 0 || len < 2 || !p.is_multiple_of(2) || p < start || p + len > end {
        return String::new();
    }
    // SAFETY: the range was checked to lie inside `buf` and is u16-aligned.
    let units = unsafe { std::slice::from_raw_parts(name.buffer, len / 2) };
    String::from_utf16_lossy(units)
}

/// Walks the records of a filled buffer, bounds-checked against its length.
fn parse(buf: &[u8]) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    while offset + std::mem::size_of::<RawEntry>() <= buf.len() {
        // SAFETY: the record lies inside `buf`; read_unaligned has no alignment needs.
        let raw = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(offset) as *const RawEntry) };
        out.push(Entry {
            pid: raw.unique_process_id as u32,
            create: raw.create_time,
            time: raw.user_time.max(0) as u64 + raw.kernel_time.max(0) as u64,
            private: raw.working_set_private_size.max(0) as u64,
            read: raw.read_transfer_count.max(0) as u64,
            write: raw.write_transfer_count.max(0) as u64,
            image: image_name(&raw.image_name, buf),
        });
        if raw.next_entry_offset == 0 {
            break;
        }
        offset += raw.next_entry_offset as usize;
    }
    out
}

// ---- Sampler ---------------------------------------------------------------

type QueryFn = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;

const SYSTEM_PROCESS_INFORMATION: u32 = 5;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
const INITIAL_BUF: usize = 512 * 1024;
const MAX_BUF: usize = 4 * 1024 * 1024;
/// Larger buffers are released when sampling stops.
const KEEP_BUF: usize = 1024 * 1024;
/// Display names unused for this many samples are forgotten.
const NAME_TTL: u64 = 60;
/// Shortest time between two readings that gives a usable delta.
const MIN_WINDOW: Duration = Duration::from_millis(250);

pub struct ProcSampler {
    query: QueryFn,
    /// u64 elements keep the buffer 8-byte aligned, as the call expects.
    buf: Vec<u64>,
    prev: HashMap<Key, Counters>,
    /// When `prev` was read.
    taken: Instant,
    /// Memory list and process count of the last reading, shown until a CPU
    /// delta is possible.
    last_memory: Option<(TopList, u32)>,
    /// Lowercase image → (display name, last reading it was used).
    names: HashMap<String, (String, u64)>,
    /// (PID, lowercase image) of the last reading, for the Files flyout.
    last_pids: Vec<(u32, String)>,
    tick: u64,
}

impl ProcSampler {
    /// `None` when ntdll does not export the query.
    pub fn open() -> Option<Self> {
        // SAFETY: ntdll is mapped into every process for its lifetime; the export
        // has had this signature since Windows NT.
        let query = unsafe {
            LoadLibraryExW(w!("ntdll.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
                .ok()
                .and_then(|module| GetProcAddress(module, s!("NtQuerySystemInformation")))
                .map(|f| std::mem::transmute::<_, QueryFn>(f))
        }?;
        Some(Self {
            query,
            buf: Vec::new(),
            prev: HashMap::new(),
            taken: Instant::now(),
            last_memory: None,
            names: HashMap::new(),
            last_pids: Vec::new(),
            tick: 0,
        })
    }

    /// PIDs of the app `key` (lowercase image name) in the last reading.
    pub fn pids_of(&self, key: &str) -> Vec<u32> {
        pids_of(&self.last_pids, key)
    }

    /// Takes the first reading if there is none yet, so the next `sample`
    /// already has a CPU delta and the memory list is ready at once.
    pub fn baseline(&mut self) {
        if self.prev.is_empty() {
            if let Some(entries) = self.read() {
                self.tick += 1;
                let memory = rank_memory(&entries, TOP_N);
                let running = memory.running;
                let memory = self.named(memory);
                self.last_memory = Some((memory, running));
                self.store(&entries);
                self.forget_old_names();
            }
        }
    }

    pub fn sample(&mut self) -> Processes {
        // Right after the baseline the window is too short for stable CPU
        // shares (CPU times advance in ~15.6 ms ticks); keep the baseline and
        // show its memory list meanwhile.
        if !self.prev.is_empty() && self.taken.elapsed() < MIN_WINDOW {
            return match &self.last_memory {
                Some((memory, running)) => Processes::Ready(ProcessList {
                    cpu: None,
                    memory: memory.clone(),
                    io: None,
                    running: *running,
                }),
                None => Processes::Measuring,
            };
        }
        let Some(entries) = self.read() else {
            self.reset();
            return Processes::Unavailable;
        };
        self.tick += 1;
        // An empty `prev` (no baseline) gives no I/O delta: `rank_io` lists
        // nothing then, and `cpu` is `None`.
        let secs = self.taken.elapsed().as_secs_f64();
        let cpu = rank(&self.prev, &entries, TOP_N);
        let io = if self.prev.is_empty() {
            None
        } else {
            rank_io(&self.prev, &entries, secs, IO_TOP_N)
        };
        let memory = rank_memory(&entries, TOP_N);
        let running = memory.running;
        self.store(&entries);
        self.last_pids = entries
            .iter()
            .filter(|e| e.pid != 0)
            .map(|e| (e.pid, e.image.to_lowercase()))
            .collect();
        let cpu = cpu.map(|r| self.named(r));
        let io = io.map(|r| {
            let mut list = self.named_io(r);
            sort_by_name(&mut list.top);
            list
        });
        let memory = self.named(memory);
        self.last_memory = Some((memory.clone(), running));
        self.forget_old_names();
        Processes::Ready(ProcessList {
            cpu,
            memory,
            io,
            running,
        })
    }

    /// Resolves the display names of a ranking.
    fn named(&mut self, ranking: Ranking) -> TopList {
        self.named_with(ranking, false)
    }

    /// Like `named`, keeping each app's read / write split.
    fn named_io(&mut self, ranking: Ranking) -> TopList {
        self.named_with(ranking, true)
    }

    fn named_with(&mut self, ranking: Ranking, split: bool) -> TopList {
        let top = ranking
            .top
            .into_iter()
            .map(|r| AppUsage {
                name: self.display_name(&r.image, &r.pids),
                key: r.image.to_lowercase(),
                count: r.count,
                value: r.value,
                split: split.then_some((r.parts[0], r.parts[1])),
            })
            .collect();
        TopList {
            top,
            others: ranking.others,
        }
    }

    fn forget_old_names(&mut self) {
        let tick = self.tick;
        self.names
            .retain(|_, (_, seen)| tick.saturating_sub(*seen) < NAME_TTL);
    }

    /// Forgets the previous reading (the next sample starts over) and frees a
    /// large buffer. Called when the tooltip closes.
    pub fn reset(&mut self) {
        self.prev.clear();
        self.last_memory = None;
        if self.buf.len() * 8 > KEEP_BUF {
            self.buf = Vec::new();
        }
    }

    fn store(&mut self, entries: &[Entry]) {
        self.taken = Instant::now();
        self.prev.clear();
        self.prev
            .extend(entries.iter().map(|e| ((e.pid, e.create), e.counters())));
    }

    /// Runs the query, growing the buffer when it is too small.
    fn read(&mut self) -> Option<Vec<Entry>> {
        if self.buf.len() * 8 < INITIAL_BUF {
            self.buf.resize(INITIAL_BUF / 8, 0);
        }
        for _ in 0..3 {
            let bytes = self.buf.len() * 8;
            let mut needed = 0u32;
            // SAFETY: the buffer is valid for `bytes` bytes and 8-byte aligned.
            let status = unsafe {
                (self.query)(
                    SYSTEM_PROCESS_INFORMATION,
                    self.buf.as_mut_ptr().cast(),
                    bytes as u32,
                    &mut needed,
                )
            };
            if status >= 0 {
                let len = match needed as usize {
                    0 => bytes,
                    n => n.min(bytes),
                };
                // SAFETY: the first `len` bytes of the u64 buffer were written by the call.
                let raw =
                    unsafe { std::slice::from_raw_parts(self.buf.as_ptr().cast::<u8>(), len) };
                return Some(parse(raw));
            }
            if status != STATUS_INFO_LENGTH_MISMATCH {
                return None;
            }
            // Processes may start between calls, so leave some room.
            let want = (needed as usize).max(bytes) + 64 * 1024;
            if want > MAX_BUF {
                return None;
            }
            self.buf.resize(want.div_ceil(8), 0);
        }
        None
    }

    fn display_name(&mut self, image: &str, pids: &[u32]) -> String {
        let key = image.to_lowercase();
        if let Some((name, seen)) = self.names.get_mut(&key) {
            *seen = self.tick;
            return name.clone();
        }
        let name = pids
            .iter()
            .find_map(|&pid| image_path(pid))
            .and_then(|path| file_description(&path))
            .unwrap_or_else(|| fallback_name(image));
        self.names.insert(key, (name.clone(), self.tick));
        name
    }
}

/// Full exe path of a process, NUL-terminated; `None` when it cannot be
/// opened (protected processes, kernel pseudo-processes, already exited).
fn image_path(pid: u32) -> Option<Vec<u16>> {
    // SAFETY: plain FFI; the handle is owned and closed by OwnedHandle.
    unsafe {
        let handle =
            OwnedHandle::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(
            handle.get(),
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .ok()?;
        let mut path = buf[..len as usize].to_vec();
        path.push(0);
        Some(path)
    }
}

/// `FileDescription` from the exe's version resource ("Microsoft Edge").
fn file_description(path: &[u16]) -> Option<String> {
    let file = PCWSTR(path.as_ptr());
    // SAFETY: `path` is NUL-terminated; `data` outlives every pointer
    // VerQueryValueW returns into it, and each returned length is honored.
    unsafe {
        let size = GetFileVersionInfoSizeW(file, None);
        if size == 0 {
            return None;
        }
        // u32 elements: version blocks are DWORD-aligned.
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        GetFileVersionInfoW(file, 0, size, data.as_mut_ptr().cast()).ok()?;
        let block = data.as_ptr().cast::<c_void>();

        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let mut tables = Vec::new();
        if VerQueryValueW(block, w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool()
            && !ptr.is_null()
            && len >= 4
        {
            let pair = ptr as *const u16;
            let (lang, cp) = (pair.read_unaligned(), pair.add(1).read_unaligned());
            tables.push(format!("{lang:04x}{cp:04x}"));
        }
        tables.extend(["040904b0".to_owned(), "040904e4".to_owned()]);

        for table in tables {
            let sub = HSTRING::from(format!("\\StringFileInfo\\{table}\\FileDescription"));
            if VerQueryValueW(block, &sub, &mut ptr, &mut len).as_bool()
                && !ptr.is_null()
                && len > 0
            {
                let chars = std::slice::from_raw_parts(ptr as *const u16, len as usize);
                let text = String::from_utf16_lossy(chars);
                let text = text.trim_end_matches('\0').trim();
                if !text.is_empty() {
                    return Some(text.to_owned());
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    fn entry(pid: u32, create: i64, time: u64, image: &str) -> Entry {
        Entry {
            pid,
            create,
            time,
            private: 0,
            read: 0,
            write: 0,
            image: image.into(),
        }
    }

    fn mem(pid: u32, private: u64, image: &str) -> Entry {
        Entry {
            private,
            ..entry(pid, pid as i64, 0, image)
        }
    }

    fn io(pid: u32, create: i64, read: u64, write: u64, image: &str) -> Entry {
        Entry {
            read,
            write,
            ..entry(pid, create, 0, image)
        }
    }

    fn prev(items: &[(u32, i64, u64)]) -> HashMap<Key, Counters> {
        items
            .iter()
            .map(|&(p, c, time)| {
                (
                    (p, c),
                    Counters {
                        time,
                        ..Counters::default()
                    },
                )
            })
            .collect()
    }

    fn prev_io(items: &[(u32, i64, u64, u64)]) -> HashMap<Key, Counters> {
        items
            .iter()
            .map(|&(p, c, read, write)| {
                (
                    (p, c),
                    Counters {
                        time: 0,
                        read,
                        write,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn layout_matches_system_struct() {
        assert_eq!(offset_of!(RawEntry, next_entry_offset), 0);
        assert_eq!(offset_of!(RawEntry, working_set_private_size), 8);
        assert_eq!(offset_of!(RawEntry, create_time), 32);
        assert_eq!(offset_of!(RawEntry, user_time), 40);
        assert_eq!(offset_of!(RawEntry, kernel_time), 48);
        assert_eq!(offset_of!(RawEntry, image_name), 56);
        assert_eq!(offset_of!(RawEntry, unique_process_id), 80);
        assert_eq!(offset_of!(RawEntry, read_transfer_count), 232);
        assert_eq!(offset_of!(RawEntry, write_transfer_count), 240);
        // The system record is 256 bytes before its threads.
        assert_eq!(std::mem::size_of::<RawEntry>(), 248);
        assert_eq!(std::mem::size_of::<UnicodeString>(), 16);
    }

    #[test]
    fn io_rates_over_the_window_grouped_by_app() {
        const MIB: u64 = 1 << 20;
        let before = prev_io(&[
            (1, 1, 10 * MIB, 0),
            (2, 2, 0, 0),
            (3, 3, 0, 4 * MIB),
            (4, 4, 5, 5),
        ]);
        let now = [
            io(0, 0, 99 * MIB, 99 * MIB, ""), // Idle: never listed
            io(1, 1, 12 * MIB, MIB, "msedge.exe"),
            io(2, 2, MIB, 0, "MSEdge.exe"),
            io(3, 3, 0, 5 * MIB, "code.exe"),
            io(4, 4, 5, 5, "idle.exe"), // no I/O in the window
        ];
        let r = rank_io(&before, &now, 2.0, 5).unwrap();
        assert_eq!(r.running, 4);
        let top: Vec<_> = r
            .top
            .iter()
            .map(|t| (t.image.as_str(), t.count, t.value, t.parts))
            .collect();
        let half = |b: u64| b as f64 / 2.0;
        assert_eq!(
            top,
            [
                ("msedge.exe", 2, half(4 * MIB), [half(3 * MIB), half(MIB)]),
                ("code.exe", 1, half(MIB), [0.0, half(MIB)]),
            ]
        );
        assert_eq!(r.others, 0.0);
    }

    #[test]
    fn io_new_reused_and_backwards_processes_add_nothing() {
        // PID 7 was reused (new create time), PID 8 is new, PID 9 went backwards.
        let before = prev_io(&[(7, 1, 0, 0), (9, 9, 500, 500)]);
        let now = [
            io(7, 2, 900, 900, "reused.exe"),
            io(8, 8, 900, 900, "new.exe"),
            io(9, 9, 400, 400, "back.exe"),
        ];
        let r = rank_io(&before, &now, 1.0, 5).unwrap();
        assert_eq!(r.running, 3);
        assert!(r.top.is_empty());
        assert_eq!(r.others, 0.0);
    }

    #[test]
    fn io_others_sum_the_rest_and_idle_apps_drop_out() {
        let before = prev_io(&[(1, 1, 0, 0), (2, 2, 0, 0), (3, 3, 0, 0), (4, 4, 0, 0)]);
        let now = [
            io(1, 1, 300, 0, "a.exe"),
            io(2, 2, 0, 200, "b.exe"),
            io(3, 3, 50, 50, "c.exe"),
            io(4, 4, 0, 0, "d.exe"),
        ];
        let r = rank_io(&before, &now, 1.0, 2).unwrap();
        let names: Vec<_> = r.top.iter().map(|t| t.image.as_str()).collect();
        assert_eq!(names, ["a.exe", "b.exe"]);
        assert_eq!(r.others, 100.0);
        // With room for all four, the idle one is still left out.
        let r = rank_io(&before, &now, 1.0, 5).unwrap();
        assert_eq!(r.top.len(), 3);
    }

    #[test]
    fn io_list_sorts_by_name_ignoring_case() {
        let app = |name: &str, key: &str, value| AppUsage {
            name: name.into(),
            key: key.into(),
            count: 1,
            value,
            split: None,
        };
        let mut apps = vec![
            app("System", "system", 9.0),
            app("explorer", "explorer.exe", 1.0),
            app("Antimalware", "msmpeng.exe", 5.0),
            app("Code", "code2.exe", 2.0),
            app("code", "code1.exe", 3.0),
        ];
        sort_by_name(&mut apps);
        let keys: Vec<&str> = apps.iter().map(|a| a.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "msmpeng.exe",
                "code1.exe",
                "code2.exe",
                "explorer.exe",
                "system"
            ]
        );
    }

    #[test]
    fn pids_of_an_app() {
        let p = [
            (10, "msedge.exe".to_owned()),
            (11, "code.exe".to_owned()),
            (12, "msedge.exe".to_owned()),
        ];
        assert_eq!(pids_of(&p, "msedge.exe"), [10, 12]);
        assert!(pids_of(&p, "missing.exe").is_empty());
    }

    #[test]
    fn io_without_elapsed_time_gives_none() {
        let before = prev_io(&[(1, 1, 0, 0)]);
        let now = [io(1, 1, 10, 10, "a.exe")];
        assert_eq!(rank_io(&before, &now, 0.0, 5), None);
        assert_eq!(rank_io(&before, &now, -1.0, 5), None);
        assert_eq!(rank_io(&before, &now, f64::NAN, 5), None);
    }

    #[test]
    fn shares_use_idle_in_the_denominator() {
        let before = prev(&[(0, 0, 0), (10, 1, 0), (20, 2, 0)]);
        let now = [
            entry(0, 0, 600, ""),
            entry(10, 1, 300, "a.exe"),
            entry(20, 2, 100, "b.exe"),
        ];
        let r = rank(&before, &now, 5).unwrap();
        assert_eq!(r.running, 2);
        assert_eq!(r.top.len(), 2);
        assert_eq!((r.top[0].image.as_str(), r.top[0].value), ("a.exe", 30.0));
        assert_eq!((r.top[1].image.as_str(), r.top[1].value), ("b.exe", 10.0));
        assert_eq!(r.others, 0.0);
    }

    #[test]
    fn groups_by_image_name_ignoring_case() {
        let before = prev(&[(0, 0, 0), (1, 1, 0), (2, 2, 0), (3, 3, 0)]);
        let now = [
            entry(0, 0, 50, ""),
            entry(1, 1, 10, "msedge.exe"),
            entry(2, 2, 20, "MSEdge.exe"),
            entry(3, 3, 20, "code.exe"),
        ];
        let r = rank(&before, &now, 5).unwrap();
        assert_eq!(r.top[0].count, 2);
        assert_eq!(r.top[0].value, 30.0);
        assert_eq!(r.top[1].image, "code.exe");
        assert_eq!(r.top[1].count, 1);
    }

    #[test]
    fn new_reused_and_backwards_processes_add_nothing() {
        // PID 7 was reused (new create time), PID 8 is new, PID 9 went backwards.
        let before = prev(&[(0, 0, 0), (7, 1, 0), (9, 9, 500)]);
        let now = [
            entry(0, 0, 100, ""),
            entry(7, 2, 900, "reused.exe"),
            entry(8, 8, 900, "new.exe"),
            entry(9, 9, 400, "back.exe"),
        ];
        let r = rank(&before, &now, 5).unwrap();
        assert_eq!(r.running, 3);
        assert!(r.top.iter().all(|t| t.value == 0.0));
    }

    #[test]
    fn memory_ranks_by_private_working_set() {
        const MIB: u64 = 1 << 20;
        let now = [
            mem(0, 999 * MIB, ""), // Idle: never listed
            mem(1, 300 * MIB, "msedge.exe"),
            mem(2, 200 * MIB, "MSEdge.exe"),
            mem(3, 400 * MIB, "code.exe"),
            mem(4, 100 * MIB, "b.exe"),
            mem(5, 100 * MIB, "a.exe"),
            mem(6, 50 * MIB, "c.exe"),
        ];
        let r = rank_memory(&now, 3);
        assert_eq!(r.running, 6);
        let top: Vec<_> = r
            .top
            .iter()
            .map(|t| (t.image.as_str(), t.count, t.value))
            .collect();
        assert_eq!(
            top,
            [
                ("msedge.exe", 2, (500 * MIB) as f64),
                ("code.exe", 1, (400 * MIB) as f64),
                ("a.exe", 1, (100 * MIB) as f64), // tie with b.exe: by name
            ]
        );
        assert_eq!(r.others, (150 * MIB) as f64);
    }

    #[test]
    fn memory_ranking_of_nothing_is_empty() {
        let r = rank_memory(&[mem(0, 5, "")], 5);
        assert_eq!(r.running, 0);
        assert!(r.top.is_empty());
        assert_eq!(r.others, 0.0);
    }

    #[test]
    fn top_n_orders_by_use_then_name_and_sums_the_rest() {
        let before = prev(&[(0, 0, 0), (1, 1, 0), (2, 2, 0), (3, 3, 0), (4, 4, 0)]);
        let now = [
            entry(0, 0, 40, ""),
            entry(1, 1, 10, "b.exe"),
            entry(2, 2, 10, "a.exe"),
            entry(3, 3, 30, "c.exe"),
            entry(4, 4, 10, "d.exe"),
        ];
        let r = rank(&before, &now, 2).unwrap();
        let names: Vec<_> = r.top.iter().map(|t| t.image.as_str()).collect();
        assert_eq!(names, ["c.exe", "a.exe"]);
        assert_eq!(r.others, 20.0);
    }

    #[test]
    fn no_elapsed_time_gives_none() {
        assert_eq!(
            rank(
                &HashMap::new(),
                &[entry(0, 0, 5, ""), entry(1, 1, 5, "a.exe")],
                5
            ),
            None
        );
        let same = prev(&[(0, 0, 5)]);
        assert_eq!(rank(&same, &[entry(0, 0, 5, "")], 5), None);
    }

    #[test]
    fn fallback_names() {
        assert_eq!(fallback_name("msedge.exe"), "msedge");
        assert_eq!(fallback_name("Code.EXE"), "Code");
        assert_eq!(fallback_name("System"), "System");
        assert_eq!(fallback_name("Memory Compression"), "Memory Compression");
        assert_eq!(fallback_name(".exe"), ".exe");
        assert_eq!(fallback_name("DWM.exe"), "Desktop Window Manager");
        assert_eq!(fallback_name("svchost.exe"), "Service Host");
    }

    /// Builds a two-record buffer the way the system lays it out, names after
    /// the records, and parses it.
    #[test]
    fn parses_linked_records() {
        let rec = std::mem::size_of::<RawEntry>();
        let mut buf = vec![0u64; (2 * rec + 64) / 8];
        let base = buf.as_mut_ptr() as *mut u8;
        let name: Vec<u16> = "app.exe".encode_utf16().collect();
        // SAFETY: every write stays inside `buf`.
        unsafe {
            let name_ptr = base.add(2 * rec) as *mut u16;
            std::ptr::copy_nonoverlapping(name.as_ptr(), name_ptr, name.len());
            let mut first: RawEntry = std::mem::zeroed();
            first.next_entry_offset = rec as u32;
            first.user_time = 7;
            first.kernel_time = 3;
            std::ptr::write_unaligned(base as *mut RawEntry, first);
            let mut second: RawEntry = std::mem::zeroed();
            second.unique_process_id = 42;
            second.create_time = 99;
            second.user_time = 5;
            second.working_set_private_size = 4096;
            second.read_transfer_count = 1000;
            second.write_transfer_count = 2000;
            second.image_name = UnicodeString {
                length: (name.len() * 2) as u16,
                maximum_length: (name.len() * 2) as u16,
                buffer: name_ptr,
            };
            std::ptr::write_unaligned(base.add(rec) as *mut RawEntry, second);
        }
        // SAFETY: views the whole u64 buffer as bytes.
        let bytes = unsafe { std::slice::from_raw_parts(base as *const u8, buf.len() * 8) };
        let entries = parse(bytes);
        let second = Entry {
            private: 4096,
            read: 1000,
            write: 2000,
            ..entry(42, 99, 5, "app.exe")
        };
        assert_eq!(entries, [entry(0, 0, 10, ""), second]);
    }

    #[test]
    fn name_outside_the_buffer_is_ignored() {
        let buf = [0u8; 64];
        let outside = [0x41u16; 4];
        let name = UnicodeString {
            length: 8,
            maximum_length: 8,
            buffer: outside.as_ptr(),
        };
        assert_eq!(image_name(&name, &buf), "");
    }
}

/// Reads the real process list: `cargo test -- --ignored --nocapture`.
#[cfg(test)]
mod live {
    #[test]
    #[ignore = "reads the live process list"]
    fn lists_top_apps() {
        let mut s = super::ProcSampler::open().expect("NtQuerySystemInformation");
        s.baseline();
        std::thread::sleep(std::time::Duration::from_secs(1));
        let p = s.sample();
        println!("{p:#?}");
        assert!(matches!(p, super::Processes::Ready(ref l)
            if l.running > 10 && l.cpu.as_ref().is_some_and(|c| !c.top.is_empty())
                && !l.memory.top.is_empty() && l.io.is_some()));
    }
}
