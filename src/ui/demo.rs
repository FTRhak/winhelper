//! Debug-only sample data reproducing the states in design/WinHelper.bl
//! ("WinHelper · Minimal"), so the visual design can be checked without real load.
//!
//! `WINHELPER_DEMO=normal|high|offline` fills the strip and tooltip;
//! `WINHELPER_THEME=dark|light` overrides the system theme. Neither exists in
//! release builds.

use super::theme::Theme;
use super::view::{
    AppUsage, Disk, Memory, NetView, PanelView, ProcessList, Processes, TopList, Traffic,
};

const GIB: u64 = 1 << 30;
const KIB: f64 = 1024.0;
const MIB: f64 = 1024.0 * 1024.0;

pub fn theme_override() -> Option<Theme> {
    match std::env::var("WINHELPER_THEME").ok()?.as_str() {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None,
    }
}

/// A flyout list from `(name, processes, value)`: % CPU, or MiB for memory
/// (`unit` turns them into the stored unit).
fn top_list(apps: &[(&str, u32, f64)], others: f64, unit: f64) -> TopList {
    TopList {
        top: apps
            .iter()
            .map(|&(name, count, value)| AppUsage {
                name: name.into(),
                count,
                value: value * unit,
            })
            .collect(),
        others: others * unit,
    }
}

/// Flyout data: top apps by CPU (%) and by memory (MiB).
fn processes(
    cpu: (&[(&str, u32, f64)], f64),
    memory: (&[(&str, u32, f64)], f64),
    running: u32,
) -> Processes {
    Processes::Ready(ProcessList {
        cpu: Some(top_list(cpu.0, cpu.1, 1.0)),
        memory: top_list(memory.0, memory.1, MIB),
        running,
    })
}

pub fn view() -> Option<PanelView> {
    let kind = std::env::var("WINHELPER_DEMO").ok()?;
    let mem = |tenths: u64| Memory {
        used: GIB * tenths / 10,
        total: GIB * 16,
    };
    let net = NetView {
        public_ip: Some("203.0.113.42".into()),
        lan_ip: Some("192.168.1.15".into()),
        location: Some("Kyiv, Ukraine".into()),
        country_code: Some("UA".into()),
        stale: false,
        updated: Some("14:02".into()),
    };
    Some(match kind.as_str() {
        "high" => PanelView {
            cpu: Some(91.0),
            ram: Some(mem(125)),
            gpu: None,
            cpu_temp: Some(92.0),
            gpu_temp: None,
            disk: Some(Disk {
                active: 74.0,
                read: 85.0 * MIB,
                write: 40.0 * MIB,
            }),
            traffic: Some(Traffic {
                down: 24.8 * MIB,
                up: 1.6 * MIB,
            }),
            online: Some(true),
            net,
            processes: processes(
                (
                    &[
                        ("Shader Compiler", 12, 63.4),
                        ("Microsoft Edge", 14, 11.2),
                        ("Visual Studio Code", 9, 6.5),
                        ("Antimalware Service Executable", 1, 4.1),
                        ("Desktop Window Manager", 1, 2.0),
                    ],
                    3.8,
                ),
                (
                    &[
                        ("Shader Compiler", 12, 10_240.0),
                        ("Microsoft Edge", 14, 2_314.0),
                        ("Visual Studio Code", 9, 1_413.0),
                        ("Antimalware Service Executable", 1, 412.0),
                        ("Desktop Window Manager", 1, 286.0),
                    ],
                    2_150.0,
                ),
                231,
            ),
        },
        "offline" => PanelView {
            cpu: Some(7.0),
            ram: Some(mem(66)),
            gpu: Some(3.0),
            cpu_temp: Some(41.0),
            gpu_temp: Some(38.0),
            disk: Some(Disk {
                active: 2.0,
                read: 0.1 * MIB,
                write: 0.0,
            }),
            traffic: Some(Traffic::default()),
            online: Some(false),
            net: NetView {
                lan_ip: None,
                stale: true,
                ..net
            },
            processes: processes(
                (
                    &[("System", 1, 1.6), ("Desktop Window Manager", 1, 0.9)],
                    4.5,
                ),
                (
                    &[
                        ("Windows Explorer", 1, 168.0),
                        ("Desktop Window Manager", 1, 141.0),
                    ],
                    3_890.0,
                ),
                188,
            ),
        },
        _ => PanelView {
            cpu: Some(42.0),
            ram: Some(mem(101)),
            gpu: Some(18.0),
            cpu_temp: Some(58.0),
            gpu_temp: Some(51.0),
            disk: Some(Disk {
                active: 12.0,
                read: 4.1 * MIB,
                write: 0.3 * MIB,
            }),
            traffic: Some(Traffic {
                down: 1.2 * MIB,
                up: 84.0 * KIB,
            }),
            online: Some(true),
            net,
            processes: processes(
                (
                    &[
                        ("Microsoft Edge", 14, 9.8),
                        ("Visual Studio Code", 9, 7.1),
                        ("System", 1, 4.2),
                        ("Antimalware Service", 1, 3.6),
                        ("Desktop Window Manager", 1, 2.4),
                    ],
                    14.9,
                ),
                (
                    &[
                        ("Microsoft Edge", 14, 2_191.0),    // 2.14 GB
                        ("Visual Studio Code", 9, 1_413.0), // 1.38 GB
                        ("Antimalware Service", 1, 412.0),
                        ("Desktop Window Manager", 1, 286.0),
                        ("Windows Explorer", 1, 178.0),
                    ],
                    4_710.0, // 4.60 GB
                ),
                214,
            ),
        },
    })
}
