//! What the strip and its tooltip show, decoupled from where it comes from.
//!
//! The metrics thread fills CPU / RAM / GPU, throughput and connectivity
//! (`window::on_metrics`); the network thread fills `net`
//! (`window::on_netinfo`). Until data arrives every field is `None` and the
//! UI renders its "unavailable" state.

pub use crate::metrics::{AppUsage, Disk, FileUsage, Files, Memory, Processes, TopList, Traffic};
use crate::net::NetInfo;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetView {
    pub public_ip: Option<String>,
    pub lan_ip: Option<String>,
    /// "City, Country".
    pub location: Option<String>,
    /// ISO 3166 alpha-2 code shown next to the location, e.g. "UA".
    pub country_code: Option<String>,
    /// Last refresh failed; values are from an earlier successful lookup.
    pub stale: bool,
    /// Local time of the last successful public lookup, "14:02".
    pub updated: Option<String>,
}

impl NetView {
    /// Applies a finished lookup. The LAN IP is always current. When every
    /// public provider failed, the last public values stay, grayed out (`stale`).
    pub fn update(&mut self, info: NetInfo) {
        self.lan_ip = info.lan_ip;
        let Some(geo) = info.public else {
            self.stale = true;
            return;
        };
        // An IP-only answer for the same IP keeps the location already known.
        let keep_location = geo.location.is_none() && self.public_ip.as_ref() == Some(&geo.ip);
        if !keep_location {
            self.location = geo.location;
            self.country_code = geo.country_code;
        }
        self.public_ip = Some(geo.ip);
        self.stale = false;
        self.updated = info.at;
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelView {
    pub cpu: Option<f32>,
    pub ram: Option<Memory>,
    /// `None` when GPU counters are unavailable.
    pub gpu: Option<f32>,
    /// °C; `None` hides the temperature (no readable sensor).
    pub cpu_temp: Option<f32>,
    pub gpu_temp: Option<f32>,
    /// Active time and read / write rates; `None` when unavailable.
    pub disk: Option<Disk>,
    /// Download / upload rate; `None` until the first sample.
    pub traffic: Option<Traffic>,
    /// Internet access as Windows reports it; `None` when unknown.
    pub online: Option<bool>,
    pub net: NetView,
    /// Top apps by CPU, memory and I/O for the details flyout; `Off` while the
    /// tooltip is closed.
    pub processes: Processes,
    /// Top files of the app the Files flyout shows; `Off` while it is closed.
    pub files: Files,
}

impl PanelView {
    /// The I/O list of the Disk flyout, if there is one.
    pub fn io_list(&self) -> Option<&TopList> {
        match &self.processes {
            Processes::Ready(list) => list.io.as_ref(),
            _ => None,
        }
    }
}

/// Internet status shown by the globe and the tooltip header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Online,
    Offline,
    Unknown,
}

impl PanelView {
    /// Windows' connectivity when known, else the outcome of the last IP lookup.
    pub fn status(&self) -> Status {
        match self.online {
            Some(true) => Status::Online,
            Some(false) => Status::Offline,
            None if self.net.stale => Status::Offline,
            None if self.net.public_ip.is_some() => Status::Online,
            None => Status::Unknown,
        }
    }
}

/// Rounds a load percentage for display and color classification.
pub fn round_percent(value: f32) -> u32 {
    if value.is_nan() {
        0
    } else {
        value.clamp(0.0, 100.0).round() as u32
    }
}

/// Tooltip form: "42 %", or "N/A" when the metric is unavailable.
pub fn percent_text(value: Option<f32>) -> String {
    match value {
        Some(v) => format!("{} %", round_percent(v)),
        None => "N/A".to_owned(),
    }
}

/// Strip form: "42%", or "N/A".
pub fn compact_percent(value: Option<f32>) -> String {
    match value {
        Some(v) => format!("{}%", round_percent(v)),
        None => "N/A".to_owned(),
    }
}

/// Rounds a temperature for display and color classification.
pub fn round_celsius(value: f32) -> u32 {
    if value.is_nan() {
        0
    } else {
        value.clamp(0.0, 999.0).round() as u32
    }
}

/// Strip form: "58°".
pub fn compact_temp(celsius: f32) -> String {
    format!("{}°", round_celsius(celsius))
}

/// Tooltip form: "58 °C".
pub fn temp_text(celsius: f32) -> String {
    format!("{} °C", round_celsius(celsius))
}

/// "R 4.1 · W 0.3 MB/s": both rates in the unit of the larger one, so they
/// compare at a glance.
pub fn disk_rates_text(read: f64, write: f64) -> String {
    let (read, write) = (clean_rate(read), clean_rate(write));
    let (_, unit) = rate_parts(read.max(write));
    format!(
        "R {} · W {} {unit}",
        rate_in(read, unit),
        rate_in(write, unit)
    )
}

/// Flyout read / write split of an app's I/O, "R 1.6 · W 0.1": both numbers in
/// the unit of their sum (the value printed beside it), without the unit.
pub fn io_split_text(read: f64, write: f64) -> String {
    let (read, write) = (clean_rate(read), clean_rate(write));
    let (_, unit) = rate_parts(read + write);
    format!("R {} · W {}", rate_in(read, unit), rate_in(write, unit))
}

/// A rate as a non-negative finite number.
fn clean_rate(v: f64) -> f64 {
    if v.is_finite() {
        v.max(0.0)
    } else {
        0.0
    }
}

/// A rate written in `unit` (one of `rate_parts`' units): one decimal below
/// 10 except in B/s, as `rate_parts` does.
fn rate_in(bytes_per_sec: f64, unit: &str) -> String {
    let div = match unit {
        "B/s" => 1.0,
        "KB/s" => 1024.0,
        "MB/s" => 1024.0 * 1024.0,
        _ => 1024.0 * 1024.0 * 1024.0,
    };
    let v = bytes_per_sec / div;
    if div > 1.0 && v < 9.95 {
        format!("{v:.1}")
    } else {
        format!("{v:.0}")
    }
}

/// "10.1 / 16.0 GB" using binary gigabytes, like Task Manager.
pub fn memory_text(mem: Memory) -> String {
    const GIB: f64 = (1u64 << 30) as f64;
    format!(
        "{:.1} / {:.1} GB",
        mem.used as f64 / GIB,
        mem.total as f64 / GIB
    )
}

/// A byte rate split into number and unit, at most 4 + 4 characters so the
/// strip slots never overflow: ("1.2", "MB/s"), ("84", "KB/s"), ("0", "B/s").
/// Binary units (1 KB = 1024 B), one decimal below 10.
pub fn rate_parts(bytes_per_sec: f64) -> (String, &'static str) {
    const UNITS: [&str; 4] = ["B/s", "KB/s", "MB/s", "GB/s"];
    let mut v = if bytes_per_sec.is_finite() {
        bytes_per_sec.max(0.0)
    } else {
        0.0
    };
    let mut unit = 0;
    // 999.5 would round to "1000", one character too many.
    while v >= 999.5 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    let number = if unit > 0 && v < 9.95 {
        format!("{v:.1}")
    } else {
        format!("{v:.0}")
    };
    (number, UNITS[unit])
}

/// "1.2 MB/s".
pub fn rate_text(bytes_per_sec: f64) -> String {
    let (number, unit) = rate_parts(bytes_per_sec);
    format!("{number} {unit}")
}

/// Clamps an app's CPU share to 0–100; NaN → 0.
pub fn clamp_share(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 100.0)
    }
}

/// Flyout form of an app's CPU share, one decimal: "9.8 %".
pub fn process_percent(value: f32) -> String {
    format!("{:.1} %", clamp_share(value))
}

/// Process count after an app name, "×14"; nothing for a single process.
pub fn count_text(count: u32) -> Option<String> {
    (count > 1).then(|| format!("×{count}"))
}

/// Flyout header detail: "by CPU · 214 running", or "by CPU" before data.
pub fn running_text(by: &str, running: Option<u32>) -> String {
    match running {
        Some(n) => format!("by {by} · {n} running"),
        None => format!("by {by}"),
    }
}

/// Flyout form of an app's memory, binary units: "412 MB" below 1 GB,
/// "2.14 GB" below 10 GB, "12.3 GB" above. At most 8 characters for any u64.
pub fn memory_size_text(bytes: u64) -> String {
    const MIB: f64 = (1u64 << 20) as f64;
    const GIB: f64 = (1u64 << 30) as f64;
    let b = bytes as f64;
    // Decide on the rounded value, so 1023.6 MB reads "1.00 GB", not "1024 MB".
    if (b / MIB).round() < 1024.0 {
        format!("{:.0} MB", b / MIB)
    } else if b / GIB < 9.995 {
        format!("{:.2} GB", b / GIB)
    } else if b / GIB < 9999.95 {
        format!("{:.1} GB", b / GIB)
    } else {
        format!("{:.0} GB", (b / GIB).min(999_999.0))
    }
}

/// Share of `total` that `bytes` takes, 0–100; 0 for an unknown total.
pub fn memory_share(bytes: f64, total: u64) -> f32 {
    if total == 0 || !bytes.is_finite() {
        return 0.0;
    }
    (bytes / total as f64 * 100.0).clamp(0.0, 100.0) as f32
}

/// Last component of a path: "C:\a\b.db" → "b.db"; a root keeps its drive.
pub fn file_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('\\');
    match trimmed.rfind('\\') {
        Some(i) if i + 1 < trimmed.len() => &trimmed[i + 1..],
        _ => trimmed,
    }
}

/// Folder of a path: "C:\a\b.db" → "C:\a"; "C:\b.db" → "C:\"; no folder → "".
pub fn folder(path: &str) -> &str {
    match path.trim_end_matches('\\').rfind('\\') {
        // Keep the backslash after a drive letter.
        Some(i) if i > 0 && path[..i].ends_with(':') => &path[..=i],
        Some(i) => &path[..i],
        None => "",
    }
}

/// Files flyout header detail: "Microsoft Edge ×14 · 38 files", or without the
/// file count before data.
pub fn files_header(name: &str, count: u32, files: Option<u32>) -> String {
    let mut s = name.to_owned();
    if let Some(c) = count_text(count) {
        s.push(' ');
        s.push_str(&c);
    }
    match files {
        Some(1) => s.push_str(" · 1 file"),
        Some(n) => s.push_str(&format!(" · {n} files")),
        None => {}
    }
    s
}

/// Share of all I/O (`total`, bytes/s) that `value` takes, 0–100; 0 for no I/O.
pub fn io_share(value: f64, total: f64) -> f32 {
    if !value.is_finite() || !total.is_finite() || total <= 0.0 {
        return 0.0;
    }
    (value / total * 100.0).clamp(0.0, 100.0) as f32
}

/// Tooltip footer line.
pub fn footer_text(net: &NetView) -> String {
    match (&net.updated, net.stale) {
        (Some(at), false) => format!("IP updated {at} · right-click for menu"),
        (Some(at), true) => format!("IP lookup failed · last update {at}"),
        (None, true) => "IP lookup failed".to_owned(),
        (None, false) if net.public_ip.is_none() => "Looking up IP…".to_owned(),
        (None, false) => "Right-click for menu".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    #[test]
    fn process_texts() {
        assert_eq!(process_percent(9.83), "9.8 %");
        assert_eq!(process_percent(42.0), "42.0 %");
        assert_eq!(process_percent(-1.0), "0.0 %");
        assert_eq!(process_percent(f32::NAN), "0.0 %");
        assert_eq!(process_percent(250.0), "100.0 %");
        assert_eq!(count_text(1), None);
        assert_eq!(count_text(0), None);
        assert_eq!(count_text(14).as_deref(), Some("×14"));
        assert_eq!(running_text("CPU", Some(214)), "by CPU · 214 running");
        assert_eq!(running_text("CPU", None), "by CPU");
        assert_eq!(running_text("memory", Some(9)), "by memory · 9 running");
    }

    #[test]
    fn memory_sizes() {
        const MIB: u64 = 1 << 20;
        assert_eq!(memory_size_text(0), "0 MB");
        assert_eq!(memory_size_text(412 * MIB), "412 MB");
        assert_eq!(memory_size_text(GIB - 1), "1.00 GB");
        assert_eq!(memory_size_text(GIB - MIB), "1023 MB");
        assert_eq!(memory_size_text(GIB), "1.00 GB");
        assert_eq!(memory_size_text(GIB * 214 / 100), "2.14 GB");
        assert_eq!(memory_size_text(GIB * 9999 / 1000), "10.0 GB");
        assert_eq!(memory_size_text(GIB * 123 / 10), "12.3 GB");
        for b in [0, MIB, GIB, 99 * GIB, 9999 * GIB, u64::MAX] {
            let s = memory_size_text(b);
            assert!(s.chars().count() <= 9, "{b}: {s}");
        }
        assert!(memory_size_text(99 * GIB).len() <= "00.00 GB".len());
    }

    #[test]
    fn memory_shares() {
        assert_eq!(memory_share(GIB as f64, 0), 0.0);
        assert_eq!(memory_share(4.0 * GIB as f64, 16 * GIB), 25.0);
        assert_eq!(memory_share(32.0 * GIB as f64, 16 * GIB), 100.0);
        assert_eq!(memory_share(f64::NAN, 16 * GIB), 0.0);
    }

    #[test]
    fn percent_rounds_and_clamps() {
        assert_eq!(percent_text(Some(41.6)), "42 %");
        assert_eq!(percent_text(Some(-3.0)), "0 %");
        assert_eq!(percent_text(Some(100.4)), "100 %");
        assert_eq!(percent_text(None), "N/A");
        assert_eq!(round_percent(f32::NAN), 0);
        assert_eq!(compact_percent(Some(7.2)), "7%");
        assert_eq!(compact_percent(Some(100.0)), "100%");
        assert_eq!(compact_percent(None), "N/A");
    }

    #[test]
    fn memory_formats_in_gib() {
        let mem = Memory {
            used: GIB * 101 / 10,
            total: GIB * 16,
        };
        assert_eq!(memory_text(mem), "10.1 / 16.0 GB");
        assert_eq!(round_percent(mem.percent()), 63);
    }

    #[test]
    fn rate_scales_units_and_fits_slots() {
        let parts = |v: f64| {
            let (n, u) = rate_parts(v);
            (n, u.to_owned())
        };
        assert_eq!(parts(0.0), ("0".into(), "B/s".into()));
        assert_eq!(parts(999.0), ("999".into(), "B/s".into()));
        assert_eq!(parts(999.6), ("1.0".into(), "KB/s".into()));
        assert_eq!(parts(84.0 * 1024.0), ("84".into(), "KB/s".into()));
        assert_eq!(parts(1.2 * 1024.0 * 1024.0), ("1.2".into(), "MB/s".into()));
        assert_eq!(parts(24.8 * 1024.0 * 1024.0), ("25".into(), "MB/s".into()));
        assert_eq!(parts(9.96 * 1024.0), ("10".into(), "KB/s".into()));
        assert_eq!(parts(-5.0), ("0".into(), "B/s".into()));
        assert_eq!(parts(f64::NAN), ("0".into(), "B/s".into()));
        assert_eq!(parts(1e15).1, "GB/s");
        for v in [0.0, 999.4, 1023.0 * 1024.0, 5e9, 1e12] {
            let (n, u) = rate_parts(v);
            assert!(n.len() <= 4 && u.len() <= 4, "{v}: {n} {u}");
        }
        assert_eq!(rate_text(84.0 * 1024.0), "84 KB/s");
    }

    #[test]
    fn temps_format_both_forms() {
        assert_eq!(compact_temp(57.6), "58°");
        assert_eq!(temp_text(51.2), "51 °C");
        assert_eq!(round_celsius(f32::NAN), 0);
        assert_eq!(round_celsius(-5.0), 0);
    }

    #[test]
    fn disk_rates_share_the_larger_unit() {
        const MIB: f64 = 1024.0 * 1024.0;
        assert_eq!(disk_rates_text(4.1 * MIB, 0.3 * MIB), "R 4.1 · W 0.3 MB/s");
        assert_eq!(disk_rates_text(0.0, 120.0 * MIB), "R 0.0 · W 120 MB/s");
        assert_eq!(disk_rates_text(512.0, 0.0), "R 512 · W 0 B/s");
        assert_eq!(disk_rates_text(0.0, 0.0), "R 0 · W 0 B/s");
        assert_eq!(disk_rates_text(f64::NAN, -1.0), "R 0 · W 0 B/s");
    }

    #[test]
    fn io_split_uses_the_unit_of_the_total() {
        const KIB: f64 = 1024.0;
        const MIB: f64 = 1024.0 * KIB;
        // 1.7 MB/s total: both parts in MB/s.
        assert_eq!(io_split_text(1.6 * MIB, 0.1 * MIB), "R 1.6 · W 0.1");
        // 596 KB/s total.
        assert_eq!(io_split_text(512.0 * KIB, 84.0 * KIB), "R 512 · W 84");
        // 600 + 600 KB/s = 1.2 MB/s: the parts follow the total's unit.
        assert_eq!(io_split_text(600.0 * KIB, 600.0 * KIB), "R 0.6 · W 0.6");
        assert_eq!(io_split_text(0.0, 0.0), "R 0 · W 0");
        assert_eq!(io_split_text(f64::NAN, -5.0), "R 0 · W 0");
        // The widest form fits the "R 999 · W 999" slot.
        assert_eq!(io_split_text(500.0 * MIB, 499.0 * MIB), "R 500 · W 499");
    }

    #[test]
    fn file_names_and_folders() {
        assert_eq!(file_name("C:\\a\\b.db"), "b.db");
        assert_eq!(file_name("C:\\b.db"), "b.db");
        assert_eq!(file_name("\\\\srv\\share\\f"), "f");
        assert_eq!(file_name("History"), "History");
        assert_eq!(folder("C:\\a\\b.db"), "C:\\a");
        assert_eq!(folder("C:\\b.db"), "C:\\");
        assert_eq!(folder("\\\\srv\\share\\f"), "\\\\srv\\share");
        assert_eq!(folder("History"), "");
    }

    #[test]
    fn files_header_with_count_and_files() {
        assert_eq!(
            files_header("Microsoft Edge", 14, Some(38)),
            "Microsoft Edge ×14 · 38 files"
        );
        assert_eq!(files_header("System", 1, Some(1)), "System · 1 file");
        assert_eq!(files_header("System", 1, None), "System");
    }

    #[test]
    fn io_shares_of_the_total() {
        assert_eq!(io_share(50.0, 200.0), 25.0);
        assert_eq!(io_share(50.0, 0.0), 0.0);
        assert_eq!(io_share(f64::NAN, 10.0), 0.0);
        assert_eq!(io_share(300.0, 200.0), 100.0);
    }

    #[test]
    fn status_prefers_windows_then_lookup() {
        let mut v = PanelView::default();
        assert_eq!(v.status(), Status::Unknown);
        v.net.public_ip = Some("203.0.113.42".into());
        assert_eq!(v.status(), Status::Online);
        v.net.stale = true;
        assert_eq!(v.status(), Status::Offline);
        v.online = Some(true);
        assert_eq!(v.status(), Status::Online);
        v.online = Some(false);
        assert_eq!(v.status(), Status::Offline);
    }

    #[test]
    fn footer_follows_lookup_state() {
        let mut net = NetView::default();
        assert_eq!(footer_text(&net), "Looking up IP…");
        net.public_ip = Some("203.0.113.42".into());
        net.updated = Some("14:02".into());
        assert_eq!(footer_text(&net), "IP updated 14:02 · right-click for menu");
        net.stale = true;
        assert_eq!(footer_text(&net), "IP lookup failed · last update 14:02");
        net.updated = None;
        assert_eq!(footer_text(&net), "IP lookup failed");
    }

    fn info(lan: Option<&str>, public: Option<(&str, Option<&str>, Option<&str>)>) -> NetInfo {
        NetInfo {
            lan_ip: lan.map(Into::into),
            public: public.map(|(ip, loc, code)| crate::net::Geo {
                ip: ip.into(),
                location: loc.map(Into::into),
                country_code: code.map(Into::into),
            }),
            at: Some("14:02".into()),
        }
    }

    #[test]
    fn net_update_success_then_failure() {
        let mut net = NetView::default();
        net.update(info(
            Some("192.168.1.15"),
            Some(("203.0.113.42", Some("Kyiv, Ukraine"), Some("UA"))),
        ));
        let fresh = NetView {
            public_ip: Some("203.0.113.42".into()),
            lan_ip: Some("192.168.1.15".into()),
            location: Some("Kyiv, Ukraine".into()),
            country_code: Some("UA".into()),
            stale: false,
            updated: Some("14:02".into()),
        };
        assert_eq!(net, fresh);

        // Offline: public values and their time kept but stale; LAN follows the adapter.
        let mut failed = info(None, None);
        failed.at = Some("14:12".into());
        net.update(failed);
        assert_eq!(
            net,
            NetView {
                lan_ip: None,
                stale: true,
                ..fresh.clone()
            }
        );

        // Back online: stale cleared.
        net.update(info(
            Some("192.168.1.15"),
            Some(("203.0.113.42", Some("Kyiv, Ukraine"), Some("UA"))),
        ));
        assert_eq!(net, fresh);
    }

    #[test]
    fn net_update_ip_only_answer() {
        let mut net = NetView::default();
        net.update(info(
            None,
            Some(("203.0.113.42", Some("Kyiv, Ukraine"), Some("UA"))),
        ));
        // Same IP without location: keep the known location.
        net.update(info(None, Some(("203.0.113.42", None, None))));
        assert_eq!(net.location.as_deref(), Some("Kyiv, Ukraine"));
        assert_eq!(net.country_code.as_deref(), Some("UA"));
        // New IP without location: the old location no longer applies.
        net.update(info(None, Some(("198.51.100.7", None, None))));
        assert_eq!(net.public_ip.as_deref(), Some("198.51.100.7"));
        assert_eq!(net.location, None);
        assert_eq!(net.country_code, None);
    }
}
