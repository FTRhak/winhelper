//! Per-file I/O of one app for the Files flyout (docs/plans/disk-files-details.md §4).
//!
//! Windows keeps no per-file I/O counters, so a private real-time ETW session on
//! `Microsoft-Windows-Kernel-File` reports each Read / Write (bytes, FileObject,
//! PID) and each Create (FileObject → path) of the target app's processes. It
//! runs only while the Files flyout is open and needs admin rights; without
//! them `start` returns `StartError::Denied`.
//!
//! Files opened before the session started send no Create, and the provider has
//! no name rundown, so a FileObject with I/O but no name is looked up in the
//! system handle table (object address → owner PID + handle), duplicated and
//! named with `GetFinalPathNameByHandleW` (P0 named 100 % of app bytes this way).
//! FileObjects without a handle (memory-mapped I/O, closed meanwhile) count as
//! "Other files".

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::{s, w, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, DuplicateHandle, DUPLICATE_SAME_ACCESS, ERROR_ACCESS_DENIED, ERROR_SUCCESS, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    GetFinalPathNameByHandleW, QueryDosDeviceW, FILE_NAME_NORMALIZED,
};
use windows::Win32::System::Diagnostics::Etw::{
    CloseTrace, ControlTraceW, EnableTraceEx2, OpenTraceW, ProcessTrace, StartTraceW,
    CONTROLTRACE_HANDLE, ENABLE_TRACE_PARAMETERS, ENABLE_TRACE_PARAMETERS_VERSION_2,
    EVENT_CONTROL_CODE_ENABLE_PROVIDER, EVENT_FILTER_DESCRIPTOR, EVENT_FILTER_TYPE_PID,
    EVENT_HEADER_FLAG_64_BIT_HEADER, EVENT_RECORD, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW,
    EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE, PROCESSTRACE_HANDLE,
    PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_REAL_TIME, WNODE_FLAG_TRACED_GUID,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_DUP_HANDLE};

/// Files listed in the flyout.
pub const TOP_FILES: usize = 5;

/// One file in the list: its DOS path and its rates in bytes/s.
#[derive(Clone, Debug, PartialEq)]
pub struct FileUsage {
    pub path: String,
    pub read: f64,
    pub write: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileList {
    /// At most `TOP_FILES`, by read + write, ties by path.
    pub top: Vec<FileUsage>,
    /// Bytes/s of the rest, unnamed files and overflow included.
    pub others: f64,
    /// Distinct files with I/O in the window.
    pub files: u32,
}

/// State of the per-file data shown by the Files flyout.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Files {
    /// Not traced (the Files flyout is closed).
    #[default]
    Off,
    /// Tracing started; no full window yet.
    Measuring,
    /// The list; an empty `top` means the app did no file I/O.
    Ready(FileList),
    /// Tracing needs administrator rights.
    Denied,
    /// Tracing failed for another reason.
    Unavailable,
}

// ---- Event decoding (Kernel-File v1, 64-bit headers; layouts from P0) ---------

const ID_CREATE: u16 = 12;
const ID_READ: u16 = 15;
const ID_WRITE: u16 = 16;

fn le_u64(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

fn le_u32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// Read / Write v1: (FileObject @16, IOSize @36); the record is 48 bytes.
fn decode_io(data: &[u8]) -> Option<(u64, u32)> {
    Some((le_u64(data, 16)?, le_u32(data, 36)?))
}

/// Create v1: (FileObject @8, FileName @32 as NUL-terminated UTF-16).
fn decode_create(data: &[u8]) -> Option<(u64, String)> {
    let object = le_u64(data, 8)?;
    let units: Vec<u16> = data
        .get(32..)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&u| u != 0)
        .collect();
    (!units.is_empty()).then(|| (object, String::from_utf16_lossy(&units)))
}

// ---- Paths ------------------------------------------------------------------

/// NT device names of the drive letters: ("\device\harddiskvolume3", "C:").
#[derive(Clone, Debug, Default)]
pub struct DriveMap(Vec<(String, String)>);

impl DriveMap {
    /// Reads the current drive letters with `QueryDosDeviceW`.
    fn read() -> Self {
        let mut map = Vec::new();
        for letter in b'A'..=b'Z' {
            let drive = format!("{}:", letter as char);
            let name: Vec<u16> = drive.encode_utf16().chain(Some(0)).collect();
            let mut buf = [0u16; 512];
            // SAFETY: `name` is NUL-terminated and `buf` is writable.
            let n = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut buf)) } as usize;
            if n > 0 {
                let end = buf[..n].iter().position(|&u| u == 0).unwrap_or(n);
                let device = String::from_utf16_lossy(&buf[..end]).to_lowercase();
                map.push((device, drive));
            }
        }
        Self(map)
    }
}

/// `\Device\HarddiskVolume3\Users\x` → `C:\Users\x`; `\Device\Mup\srv\share`
/// → `\\srv\share`; anything else unchanged.
fn nt_to_dos(path: &str, drives: &DriveMap) -> String {
    let lower = path.to_lowercase();
    for (device, drive) in &drives.0 {
        if let Some(rest) = lower.strip_prefix(device.as_str()) {
            if rest.is_empty() || rest.starts_with('\\') {
                return format!("{drive}{}", &path[device.len()..]);
            }
        }
    }
    if lower.starts_with("\\device\\mup\\") {
        return format!("\\{}", &path["\\device\\mup".len()..]);
    }
    path.to_owned()
}

/// `GetFinalPathNameByHandleW` form → plain DOS path.
fn clean_handle_path(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{rest}")
    } else if let Some(rest) = path.strip_prefix("\\\\?\\") {
        rest.to_owned()
    } else {
        path.to_owned()
    }
}

// ---- Ranking -----------------------------------------------------------------

/// Bytes read / written per FileObject in one window.
type Io = HashMap<u64, (u64, u64)>;

/// Ranks the files of one window: FileObjects are merged by path (ignoring
/// case), unnamed ones and `overflow` go to `others`. `None` when no time passed.
fn rank_files(
    io: &Io,
    overflow: u64,
    names: &HashMap<u64, String>,
    secs: f64,
    n: usize,
) -> Option<FileList> {
    if secs.is_nan() || secs <= 0.0 {
        return None;
    }
    let mut groups: HashMap<String, (&str, u64, u64)> = HashMap::new();
    let mut unnamed = (0u64, 0u32);
    for (object, &(read, write)) in io {
        match names.get(object) {
            Some(path) => {
                let g = groups
                    .entry(path.to_lowercase())
                    .or_insert((path.as_str(), 0, 0));
                g.1 = g.1.saturating_add(read);
                g.2 = g.2.saturating_add(write);
            }
            None => {
                unnamed.0 = unnamed.0.saturating_add(read.saturating_add(write));
                unnamed.1 += 1;
            }
        }
    }
    let files = groups.len() as u32 + unnamed.1;
    let mut list: Vec<(String, (&str, u64, u64))> = groups.into_iter().collect();
    list.retain(|(_, g)| g.1 + g.2 > 0);
    list.sort_by(|(ka, a), (kb, b)| (b.1 + b.2).cmp(&(a.1 + a.2)).then_with(|| ka.cmp(kb)));
    let rest = list
        .iter()
        .skip(n)
        .fold(unnamed.0.saturating_add(overflow), |acc, (_, g)| {
            acc.saturating_add(g.1 + g.2)
        });
    let top = list
        .into_iter()
        .take(n)
        .map(|(_, (path, read, write))| FileUsage {
            path: path.to_owned(),
            read: read as f64 / secs,
            write: write as f64 / secs,
        })
        .collect();
    Some(FileList {
        top,
        others: rest as f64 / secs,
        files,
    })
}

// ---- Session -----------------------------------------------------------------

const PROVIDER: GUID = GUID::from_u128(0xedd08927_9cc4_4e65_b970_c2560fb5c289);
/// CREATE | READ | WRITE (FILENAME named ≈ 0 % of bytes in P0, so it is off).
const KEYWORDS: u64 = 0x80 | 0x100 | 0x200;
const LEVEL_INFO: u8 = 4;
const SESSION: &str = "WinHelper File IO";
const INVALID_PROCESSTRACE: u64 = u64::MAX;
/// The kernel PID filter takes at most this many PIDs.
const MAX_FILTER_PIDS: usize = 8;
/// Bounds on what one window / the name cache may hold.
const MAX_WINDOW_FILES: usize = 4096;
const MAX_NAMES: usize = 8192;
/// Handle-table lookups: at most one per interval, a few files each.
const LOOKUP_INTERVAL: Duration = Duration::from_secs(5);
const LOOKUP_MAX: usize = 16;
const PATH_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Trace {
    pids: HashSet<u32>,
    io: Io,
    /// Bytes beyond `MAX_WINDOW_FILES` in this window.
    overflow: u64,
    /// FileObject → DOS path, kept while the session runs.
    names: HashMap<u64, String>,
}

struct Shared {
    drives: DriveMap,
    trace: Mutex<Trace>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartError {
    /// Not elevated (and not in "Performance Log Users").
    Denied,
    Failed,
}

/// A running trace of one set of PIDs. Dropping it stops the session.
pub struct FileTracer {
    session: CONTROLTRACE_HANDLE,
    consumer: PROCESSTRACE_HANDLE,
    thread: Option<JoinHandle<()>>,
    shared: Arc<Shared>,
    /// PIDs the kernel filter was last set to (sorted).
    pids: Vec<u32>,
    taken: Instant,
    last_lookup: Option<Instant>,
    /// FileObjects a lookup could not name; not tried again.
    unresolved: HashSet<u64>,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// EVENT_TRACE_PROPERTIES followed by room for the session name.
fn properties() -> Vec<u64> {
    let head = std::mem::size_of::<EVENT_TRACE_PROPERTIES>();
    let total = head + wide(SESSION).len() * 2;
    let mut buf = vec![0u64; total.div_ceil(8)];
    // SAFETY: `buf` is large enough for the struct and 8-byte aligned.
    unsafe {
        let p = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
        (*p).Wnode.BufferSize = total as u32;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        (*p).Wnode.ClientContext = 1; // QPC timestamps
        (*p).BufferSize = 64; // KB
        (*p).MinimumBuffers = 4;
        (*p).MaximumBuffers = 16;
        (*p).FlushTimer = 1; // s
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        (*p).LoggerNameOffset = head as u32;
    }
    buf
}

/// Stops the session by name (one left over after a crash) or by handle.
fn stop_session(session: CONTROLTRACE_HANDLE) {
    let name = wide(SESSION);
    let mut props = properties();
    let by_name = if session.Value == 0 {
        PCWSTR(name.as_ptr())
    } else {
        PCWSTR::null()
    };
    // SAFETY: `props` holds a valid EVENT_TRACE_PROPERTIES with room for the name.
    unsafe {
        let _ = ControlTraceW(
            session,
            by_name,
            props.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES,
            EVENT_TRACE_CONTROL_STOP,
        );
    }
}

/// Enables the provider, with a kernel PID filter when the set is small enough.
fn enable(session: CONTROLTRACE_HANDLE, pids: &[u32]) -> bool {
    let mut filter = EVENT_FILTER_DESCRIPTOR {
        Ptr: pids.as_ptr() as u64,
        Size: std::mem::size_of_val(pids) as u32,
        Type: EVENT_FILTER_TYPE_PID,
    };
    let params = ENABLE_TRACE_PARAMETERS {
        Version: ENABLE_TRACE_PARAMETERS_VERSION_2,
        EnableFilterDesc: &mut filter,
        FilterDescCount: 1,
        ..Default::default()
    };
    let filtered = (1..=MAX_FILTER_PIDS).contains(&pids.len());
    // SAFETY: `filter`, `params` and `pids` outlive the call.
    unsafe {
        EnableTraceEx2(
            session,
            &PROVIDER,
            EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
            LEVEL_INFO,
            KEYWORDS,
            0,
            0,
            filtered.then_some(&params as *const _),
        ) == ERROR_SUCCESS
    }
}

unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    let r = &*record;
    let header = &r.EventHeader;
    let d = header.EventDescriptor;
    if d.Version != 1
        || header.Flags as u32 & EVENT_HEADER_FLAG_64_BIT_HEADER == 0
        || !matches!(d.Id, ID_CREATE | ID_READ | ID_WRITE)
        || r.UserContext.is_null()
        || r.UserData.is_null()
    {
        return;
    }
    let shared = &*(r.UserContext as *const Shared);
    let data = std::slice::from_raw_parts(r.UserData as *const u8, r.UserDataLength as usize);
    let Ok(mut guard) = shared.trace.lock() else {
        return;
    };
    // Disjoint field borrows through one deref of the guard.
    let t = &mut *guard;
    // Also filtered here: the kernel filter is off for apps with many processes.
    if !t.pids.contains(&header.ProcessId) {
        return;
    }
    match d.Id {
        ID_READ | ID_WRITE => {
            let Some((object, size)) = decode_io(data) else {
                return;
            };
            let size = size as u64;
            let full = t.io.len() >= MAX_WINDOW_FILES;
            match t.io.get_mut(&object) {
                Some(e) if d.Id == ID_READ => e.0 += size,
                Some(e) => e.1 += size,
                None if full => t.overflow += size,
                None => {
                    let e = if d.Id == ID_READ {
                        (size, 0)
                    } else {
                        (0, size)
                    };
                    t.io.insert(object, e);
                }
            }
        }
        _ => {
            if let Some((object, path)) = decode_create(data) {
                if t.names.len() < MAX_NAMES || t.names.contains_key(&object) {
                    let path = nt_to_dos(&path, &shared.drives);
                    t.names.insert(object, path);
                }
            }
        }
    }
}

impl FileTracer {
    /// Starts a session for `pids`. Events arrive after about 2 s (flush timer).
    pub fn start(pids: &[u32]) -> Result<Self, StartError> {
        let shared = Arc::new(Shared {
            drives: DriveMap::read(),
            trace: Mutex::new(Trace {
                pids: pids.iter().copied().collect(),
                ..Default::default()
            }),
        });
        stop_session(CONTROLTRACE_HANDLE::default());
        let name = wide(SESSION);
        let mut props = properties();
        let mut session = CONTROLTRACE_HANDLE::default();
        // SAFETY: `props` and `name` outlive the call.
        let err = unsafe {
            StartTraceW(
                &mut session,
                PCWSTR(name.as_ptr()),
                props.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES,
            )
        };
        if err == ERROR_ACCESS_DENIED {
            return Err(StartError::Denied);
        }
        if err != ERROR_SUCCESS {
            return Err(StartError::Failed);
        }
        let mut sorted = pids.to_vec();
        sorted.sort_unstable();
        if !enable(session, &sorted) {
            stop_session(session);
            return Err(StartError::Failed);
        }
        let mut logfile = EVENT_TRACE_LOGFILEW {
            LoggerName: PWSTR(name.as_ptr() as *mut u16),
            Context: Arc::as_ptr(&shared) as *mut c_void,
            ..Default::default()
        };
        logfile.Anonymous1.ProcessTraceMode =
            PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        logfile.Anonymous2.EventRecordCallback = Some(on_event);
        // SAFETY: `logfile` is fully set up; `name` outlives the call.
        let consumer = unsafe { OpenTraceW(&mut logfile) };
        if consumer.Value == INVALID_PROCESSTRACE {
            stop_session(session);
            return Err(StartError::Failed);
        }
        let handle = consumer.Value;
        let thread = std::thread::Builder::new()
            .name("filetrace".into())
            .spawn(move || {
                // SAFETY: the handle stays open until Drop closes it, after which
                // ProcessTrace returns.
                unsafe {
                    let _ = ProcessTrace(&[PROCESSTRACE_HANDLE { Value: handle }], None, None);
                }
            });
        let Ok(thread) = thread else {
            // SAFETY: the consumer handle is valid and not used elsewhere.
            unsafe {
                let _ = CloseTrace(consumer);
            }
            stop_session(session);
            return Err(StartError::Failed);
        };
        Ok(Self {
            session,
            consumer,
            thread: Some(thread),
            shared,
            pids: sorted,
            taken: Instant::now(),
            last_lookup: None,
            unresolved: HashSet::new(),
        })
    }

    /// Traces this PID set: the app's processes changed, or (with `new_app`)
    /// another app, which also discards the current window.
    pub fn set_pids(&mut self, pids: &[u32], new_app: bool) {
        let mut sorted = pids.to_vec();
        sorted.sort_unstable();
        let changed = sorted != self.pids;
        if !changed && !new_app {
            return;
        }
        if let Ok(mut t) = self.shared.trace.lock() {
            t.pids = sorted.iter().copied().collect();
            if new_app {
                t.io.clear();
                t.overflow = 0;
            }
        }
        if changed {
            enable(self.session, &sorted);
            self.pids = sorted;
        }
        if new_app {
            self.taken = Instant::now();
        }
    }

    /// Takes the window since the last call and ranks its files, naming
    /// unnamed ones through the handle table first (rate-limited).
    pub fn take(&mut self) -> Option<FileList> {
        let secs = self.taken.elapsed().as_secs_f64();
        self.taken = Instant::now();
        let (io, overflow) = {
            let mut t = self.shared.trace.lock().ok()?;
            let overflow = std::mem::take(&mut t.overflow);
            (std::mem::take(&mut t.io), overflow)
        };
        self.lookup_names(&io);
        let t = self.shared.trace.lock().ok()?;
        rank_files(&io, overflow, &t.names, secs, TOP_FILES)
    }

    /// Names the largest unnamed FileObjects of `io` through their handles.
    fn lookup_names(&mut self, io: &Io) {
        if self
            .last_lookup
            .is_some_and(|t| t.elapsed() < LOOKUP_INTERVAL)
        {
            return;
        }
        let mut wanted: Vec<(u64, u64)> = {
            let Ok(t) = self.shared.trace.lock() else {
                return;
            };
            io.iter()
                .filter(|(o, _)| !t.names.contains_key(o) && !self.unresolved.contains(o))
                .map(|(o, (r, w))| (*o, r + w))
                .collect()
        };
        if wanted.is_empty() {
            return;
        }
        self.last_lookup = Some(Instant::now());
        wanted.sort_by_key(|w| std::cmp::Reverse(w.1));
        wanted.truncate(LOOKUP_MAX);
        let objects: HashSet<u64> = wanted.iter().map(|w| w.0).collect();
        let found = find_handles(&objects).unwrap_or_default();
        let named = resolve_paths(found);
        let Ok(mut t) = self.shared.trace.lock() else {
            return;
        };
        for (object, _) in wanted {
            match named.get(&object) {
                Some(path) if t.names.len() < MAX_NAMES => {
                    t.names.insert(object, clean_handle_path(path));
                }
                _ => {
                    self.unresolved.insert(object);
                }
            }
        }
    }
}

impl Drop for FileTracer {
    fn drop(&mut self) {
        stop_session(self.session);
        // SAFETY: the consumer handle is valid; closing it ends ProcessTrace.
        unsafe {
            let _ = CloseTrace(self.consumer);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

// ---- Handle table ------------------------------------------------------------

/// `SYSTEM_HANDLE_TABLE_ENTRY_INFO_EX` (64-bit).
#[repr(C)]
#[derive(Clone, Copy)]
struct HandleEntry {
    object: usize,
    pid: usize,
    handle: usize,
    _access: u32,
    _backtrace: u16,
    _type_index: u16,
    _attributes: u32,
    _reserved: u32,
}

type QueryFn = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;
const SYSTEM_EXTENDED_HANDLE_INFORMATION: u32 = 64;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
/// The table header: NumberOfHandles + Reserved.
const TABLE_HEADER: usize = 16;
const MAX_TABLE: usize = 64 * 1024 * 1024;

/// Owner PID and handle value of each wanted object. The table buffer (several
/// MB) lives only inside this call.
fn find_handles(objects: &HashSet<u64>) -> Option<Vec<(u64, u32, usize)>> {
    // SAFETY: ntdll is mapped into every process; the export has had this
    // signature since Windows NT. The buffer is bounds-checked below.
    unsafe {
        let module = LoadLibraryExW(w!("ntdll.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let query: QueryFn =
            std::mem::transmute(GetProcAddress(module, s!("NtQuerySystemInformation"))?);
        let mut bytes = 1024 * 1024;
        for _ in 0..4 {
            // u64 elements keep the buffer 8-byte aligned.
            let mut buf = vec![0u64; bytes / 8];
            let mut needed = 0u32;
            let status = query(
                SYSTEM_EXTENDED_HANDLE_INFORMATION,
                buf.as_mut_ptr().cast(),
                bytes as u32,
                &mut needed,
            );
            if status >= 0 {
                let count = *(buf.as_ptr() as *const usize);
                let max = (bytes - TABLE_HEADER) / std::mem::size_of::<HandleEntry>();
                let first = (buf.as_ptr() as *const u8).add(TABLE_HEADER) as *const HandleEntry;
                let entries = std::slice::from_raw_parts(first, count.min(max));
                return Some(
                    entries
                        .iter()
                        .filter(|h| objects.contains(&(h.object as u64)))
                        .map(|h| (h.object as u64, h.pid as u32, h.handle))
                        .collect(),
                );
            }
            if status != STATUS_INFO_LENGTH_MISMATCH {
                return None;
            }
            // Handles come and go between calls, so leave some room.
            bytes = (needed as usize).max(bytes) + 256 * 1024;
            if bytes > MAX_TABLE {
                return None;
            }
        }
        None
    }
}

/// Paths of handles in other processes, on a helper thread:
/// `GetFinalPathNameByHandleW` can block on some handle types, so each one
/// gets `PATH_TIMEOUT` and the rest is given up after a timeout.
fn resolve_paths(found: Vec<(u64, u32, usize)>) -> HashMap<u64, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let count = found.len();
    let spawned = std::thread::Builder::new()
        .name("filepath".into())
        .spawn(move || {
            for (object, pid, handle) in found {
                if tx.send((object, handle_path(pid, handle))).is_err() {
                    return;
                }
            }
        });
    let mut names = HashMap::new();
    if spawned.is_err() {
        return names;
    }
    for _ in 0..count {
        match rx.recv_timeout(PATH_TIMEOUT) {
            Ok((object, Some(path))) => {
                names.insert(object, path);
            }
            Ok((_, None)) => {}
            // A blocked call: the thread finishes on its own later.
            Err(_) => break,
        }
    }
    names
}

/// Duplicates `handle` of process `pid` and asks for its path.
fn handle_path(pid: u32, handle: usize) -> Option<String> {
    // SAFETY: every handle opened here is closed before returning.
    unsafe {
        let process = OpenProcess(PROCESS_DUP_HANDLE, false, pid).ok()?;
        let mut own = HANDLE::default();
        let dup = DuplicateHandle(
            process,
            HANDLE(handle as *mut c_void),
            GetCurrentProcess(),
            &mut own,
            0,
            false,
            DUPLICATE_SAME_ACCESS,
        );
        let _ = CloseHandle(process);
        dup.ok()?;
        let mut buf = [0u16; 1024];
        let n = GetFinalPathNameByHandleW(own, &mut buf, FILE_NAME_NORMALIZED) as usize;
        let _ = CloseHandle(own);
        (n > 0 && n < buf.len()).then(|| String::from_utf16_lossy(&buf[..n]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn io_record(object: u64, size: u32) -> Vec<u8> {
        let mut d = vec![0u8; 48];
        d[16..24].copy_from_slice(&object.to_le_bytes());
        d[24..32].copy_from_slice(&0xdead_u64.to_le_bytes()); // FileKey, unused
        d[36..40].copy_from_slice(&size.to_le_bytes());
        d
    }

    fn create_record(object: u64, name: &str) -> Vec<u8> {
        let mut d = vec![0u8; 32];
        d[8..16].copy_from_slice(&object.to_le_bytes());
        for u in name.encode_utf16().chain(Some(0)) {
            d.extend_from_slice(&u.to_le_bytes());
        }
        d
    }

    #[test]
    fn decodes_read_write_v1() {
        assert_eq!(
            decode_io(&io_record(0xffff_1234, 4096)),
            Some((0xffff_1234, 4096))
        );
        assert_eq!(decode_io(&io_record(1, 1)[..39]), None);
    }

    #[test]
    fn decodes_create_v1() {
        let d = create_record(0xabc, "\\Device\\HarddiskVolume3\\a.txt");
        assert_eq!(
            decode_create(&d),
            Some((0xabc, "\\Device\\HarddiskVolume3\\a.txt".to_owned()))
        );
        // No terminating NUL: the name runs to the end of the record.
        let mut d = create_record(7, "x");
        d.truncate(34);
        assert_eq!(decode_create(&d), Some((7, "x".to_owned())));
        assert_eq!(decode_create(&create_record(7, "")), None);
        assert_eq!(decode_create(&[0u8; 20]), None);
    }

    fn drives() -> DriveMap {
        DriveMap(vec![
            ("\\device\\harddiskvolume3".into(), "C:".into()),
            ("\\device\\harddiskvolume6".into(), "E:".into()),
        ])
    }

    #[test]
    fn nt_paths_become_dos_paths() {
        let d = drives();
        assert_eq!(
            nt_to_dos("\\Device\\HarddiskVolume3\\Users\\a.db", &d),
            "C:\\Users\\a.db"
        );
        assert_eq!(nt_to_dos("\\Device\\HarddiskVolume6", &d), "E:");
        // Volume 3 must not match volume 30.
        assert_eq!(
            nt_to_dos("\\Device\\HarddiskVolume30\\x", &d),
            "\\Device\\HarddiskVolume30\\x"
        );
        assert_eq!(
            nt_to_dos("\\Device\\Mup\\server\\share\\f", &d),
            "\\\\server\\share\\f"
        );
    }

    #[test]
    fn handle_paths_lose_their_prefix() {
        assert_eq!(clean_handle_path("\\\\?\\C:\\a\\b"), "C:\\a\\b");
        assert_eq!(
            clean_handle_path("\\\\?\\UNC\\srv\\share\\f"),
            "\\\\srv\\share\\f"
        );
        assert_eq!(clean_handle_path("C:\\x"), "C:\\x");
    }

    #[test]
    fn ranks_files_by_bytes_merging_paths() {
        let io: Io = [
            (1, (600, 0)),   // a.db
            (2, (200, 100)), // A.DB through a second handle
            (3, (0, 500)),   // log
            (4, (50, 0)),    // unnamed
            (5, (0, 0)),     // no bytes
            (6, (10, 0)),    // c
        ]
        .into();
        let names: HashMap<u64, String> = [
            (1, "C:\\a.db".to_owned()),
            (2, "C:\\A.DB".to_owned()),
            (3, "C:\\log".to_owned()),
            (5, "C:\\empty".to_owned()),
            (6, "C:\\c".to_owned()),
        ]
        .into();
        let l = rank_files(&io, 40, &names, 2.0, 2).unwrap();
        assert_eq!(l.files, 5); // a.db, log, empty, c + one unnamed
        assert_eq!(l.top.len(), 2);
        assert_eq!(l.top[0].read, 400.0);
        assert_eq!(l.top[0].write, 50.0);
        assert!(l.top[0].path.eq_ignore_ascii_case("C:\\a.db"));
        assert_eq!(l.top[1].path, "C:\\log");
        // c (10) + unnamed (50) + overflow (40), over 2 s.
        assert_eq!(l.others, 50.0);
    }

    #[test]
    fn ranking_edge_cases() {
        let names = HashMap::new();
        assert_eq!(rank_files(&Io::new(), 0, &names, 0.0, 5), None);
        assert_eq!(rank_files(&Io::new(), 0, &names, f64::NAN, 5), None);
        let empty = rank_files(&Io::new(), 0, &names, 1.0, 5).unwrap();
        assert!(empty.top.is_empty());
        assert_eq!((empty.others, empty.files), (0.0, 0));
        // Ties by path.
        let io: Io = [(1, (5, 0)), (2, (5, 0))].into();
        let names: HashMap<u64, String> = [(1, "C:\\b".to_owned()), (2, "C:\\a".to_owned())].into();
        let l = rank_files(&io, 0, &names, 1.0, 5).unwrap();
        assert_eq!(l.top[0].path, "C:\\a");
    }
}

/// Starts a real session (needs an elevated terminal):
/// `cargo test filetrace -- --ignored --nocapture`.
#[cfg(test)]
mod live {
    #[test]
    #[ignore = "starts a Kernel-File ETW session; needs an elevated terminal"]
    fn traces_own_file_io() {
        let pid = std::process::id();
        let mut t = super::FileTracer::start(&[pid]).expect("elevated terminal");
        let path = std::env::temp_dir().join("winhelper-filetrace-test.bin");
        let end = std::time::Instant::now() + std::time::Duration::from_secs(4);
        while std::time::Instant::now() < end {
            std::fs::write(&path, vec![7u8; 4 << 20]).unwrap();
            let _ = std::fs::read(&path).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let list = t.take().unwrap();
        let _ = std::fs::remove_file(&path);
        println!("{list:#?}");
        assert!(list
            .top
            .iter()
            .any(|f| f.path.ends_with("winhelper-filetrace-test.bin")));
    }
}
