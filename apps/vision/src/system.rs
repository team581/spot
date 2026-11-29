//! CPU, memory, GPU, temperature, fan, and power readings from procfs and sysfs.

use std::sync::Mutex;

use serde::Serialize;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub struct SystemStatus {
    /// CPU use since the previous reading.
    pub cpu_percent: Option<f64>,
    pub memory_percent: Option<f64>,
    /// Jetson GPU load.
    pub gpu_percent: Option<f64>,
    pub disk_percent: Option<f64>,
    pub temperatures: Vec<Temperature>,
    /// Jetson fan speed, which drops to zero if the fan fails.
    pub fan_rpm: Option<f64>,
    /// Power rails measured by the Jetson module's INA3221 monitor.
    pub power: Vec<PowerRail>,
    pub uptime_s: Option<f64>,
}

#[derive(Serialize, ToSchema)]
pub struct Temperature {
    pub name: String,
    pub celsius: f64,
}

#[derive(Serialize, ToSchema)]
pub struct PowerRail {
    pub name: String,
    pub volts: f64,
    pub watts: f64,
}

const GPU_LOAD: &str = "/sys/devices/platform/bus@0/17000000.gpu/load";

/// Keeps the previous CPU counters to report use between readings.
#[derive(Default)]
pub struct System(Mutex<Option<(u64, u64)>>);

fn read(path: impl AsRef<std::path::Path>) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn cpu_percent(previous: &Mutex<Option<(u64, u64)>>, stat: &str) -> Option<f64> {
    let line = stat.lines().next()?;
    let values: Vec<u64> = line.split_whitespace().skip(1).filter_map(|v| v.parse().ok()).collect();
    let idle = values.get(3)? + values.get(4).unwrap_or(&0);
    let total: u64 = values.iter().sum();
    let (last_idle, last_total) = previous.lock().unwrap().replace((idle, total))?;
    let elapsed = total.checked_sub(last_total).filter(|t| *t > 0)?;
    let idle = idle.saturating_sub(last_idle);
    Some((100.0 * (1.0 - idle as f64 / elapsed as f64)).clamp(0.0, 100.0))
}

impl System {
    pub fn read(&self, disk: &std::path::Path) -> SystemStatus {
        let cpu = read("/proc/stat").and_then(|stat| cpu_percent(&self.0, &stat));
        let memory = read("/proc/meminfo").and_then(|info| {
            let field = |name: &str| -> Option<f64> {
                info.lines().find(|l| l.starts_with(name))?.split_whitespace().nth(1)?.parse().ok()
            };
            Some(100.0 * (1.0 - field("MemAvailable:")? / field("MemTotal:")?))
        });
        let gpu = read(GPU_LOAD).and_then(|l| l.trim().parse::<f64>().ok()).map(|load| load / 10.0);
        let mut temperatures: Vec<Temperature> = std::fs::read_dir("/sys/class/thermal")
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let name = read(path.join("type"))?.trim().to_string();
                let millidegrees: f64 = read(path.join("temp"))?.trim().parse().ok()?;
                // Unpopulated Jetson zones report -40 °C or less.
                (millidegrees > -40_000.0)
                    .then(|| Temperature { name, celsius: millidegrees / 1000.0 })
            })
            .collect();
        temperatures.sort_by(|a, b| a.name.cmp(&b.name));
        let hwmons: Vec<std::path::PathBuf> = std::fs::read_dir("/sys/class/hwmon")
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .collect();
        let number = |path: std::path::PathBuf| -> Option<f64> { read(path)?.trim().parse().ok() };
        // The fan tachometer is the hwmon with an `rpm` reading.
        let fan = hwmons.iter().find_map(|h| number(h.join("rpm")));
        let power = hwmons
            .iter()
            .filter(|h| read(h.join("name")).is_some_and(|n| n.trim() == "ina3221"))
            .flat_map(|h| {
                (1..=3).filter_map(move |channel| {
                    let name = read(h.join(format!("in{channel}_label")))?.trim().to_string();
                    let millivolts = number(h.join(format!("in{channel}_input")))?;
                    let milliamps = number(h.join(format!("curr{channel}_input")))?;
                    Some(PowerRail {
                        name,
                        volts: millivolts / 1000.0,
                        watts: millivolts * milliamps / 1e6,
                    })
                })
            })
            .collect();
        let uptime = read("/proc/uptime").and_then(|u| u.split_whitespace().next()?.parse().ok());
        SystemStatus {
            cpu_percent: cpu,
            memory_percent: memory,
            gpu_percent: gpu,
            disk_percent: disk_percent(disk),
            temperatures,
            fan_rpm: fan,
            power,
            uptime_s: uptime,
        }
    }
}

pub fn disk_percent(path: &std::path::Path) -> Option<f64> {
    let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    // SAFETY: `stat` is written by statvfs before it is read.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(path.as_ptr(), &mut stat) } == 0 && stat.f_blocks > 0)
        .then(|| 100.0 * (1.0 - stat.f_bavail as f64 / stat.f_blocks as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_percent_handles_decreasing_iowait_without_underflow() {
        let prev = Mutex::new(None);
        assert_eq!(cpu_percent(&prev, "cpu  100 0 0 100 10 0 0 0 0 0\n"), None);
        // iowait drops from 10 to 8 while user ticks up by 5: total +3, idle -2.
        let pct = cpu_percent(&prev, "cpu  105 0 0 100 8 0 0 0 0 0\n").unwrap();
        assert_eq!(pct, 100.0);
        // idle rises by 10 while total only rises by 5: raw -100% clamps to 0.0.
        let pct = cpu_percent(&prev, "cpu  100 0 0 110 8 0 0 0 0 0\n").unwrap();
        assert_eq!(pct, 0.0);
    }
}
