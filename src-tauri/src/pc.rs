//! Ayarlar → Bilgisayar: donanım ve gerekli yazılım bilgisi. Hiçbiri bilgisayardan dışarı gönderilmez.

use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PcInfo {
    cpu: String,
    threads: usize,
    /// GB; okunamazsa 0
    ram: f32,
    ram_free: f32,
    os: String,
    /// Arayüzü çizen sistem bileşeni (Windows'ta WebView2) sürümü
    webview: String,
    /// Bir milyon üçgende ağır bir işlemin tahmini süresi (saniye); yalnız ölçüm istenince
    seconds: Option<f32>,
}

pub fn info(measure: bool) -> Result<PcInfo, String> {
    let (ram, ram_free) = memory().unwrap_or_default();
    Ok(PcInfo {
        cpu: cpu().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" "),
        threads: std::thread::available_parallelism().map_or(0, |n| n.get()),
        ram,
        ram_free,
        os: os().unwrap_or_else(|| std::env::consts::OS.into()),
        webview: tauri::webview_version().unwrap_or_default(),
        seconds: if measure { Some(mesh_core::bench::seconds_per_million()?) } else { None },
    })
}

#[cfg(windows)]
fn reg(key: &str, name: &str) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let mut buf = [0u16; 256];
    let mut n = std::mem::size_of_val(&buf) as u32;
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut n)) };
    let len = buf.iter().position(|&c| c == 0)?;
    (r.is_ok() && len > 0).then(|| String::from_utf16_lossy(&buf[..len]))
}

#[cfg(windows)]
fn cpu() -> Option<String> {
    reg(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
}

#[cfg(windows)]
fn os() -> Option<String> {
    const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = reg(KEY, "CurrentBuildNumber")?;
    // ProductName Windows 11'de de "Windows 10" yazar; sürümü yapı numarası belirler
    let name = if build.parse::<u32>().is_ok_and(|b| b >= 22000) { "Windows 11" } else { "Windows 10" };
    Some(format!("{name} {} ({build})", reg(KEY, "DisplayVersion").unwrap_or_default()).replace("  ", " "))
}

#[cfg(windows)]
fn memory() -> Option<(f32, f32)> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    let gb = |b: u64| b as f32 / (1u64 << 30) as f32;
    Some((gb(m.ullTotalPhys), gb(m.ullAvailPhys)))
}

#[cfg(target_os = "linux")]
fn cpu() -> Option<String> {
    let s = std::fs::read_to_string("/proc/cpuinfo").ok()?;
    Some(s.lines().find(|l| l.starts_with("model name"))?.split_once(':')?.1.trim().into())
}

#[cfg(target_os = "linux")]
fn os() -> Option<String> {
    let s = std::fs::read_to_string("/etc/os-release").ok()?;
    Some(s.lines().find_map(|l| l.strip_prefix("PRETTY_NAME="))?.trim_matches('"').into())
}

#[cfg(target_os = "linux")]
fn memory() -> Option<(f32, f32)> {
    let s = std::fs::read_to_string("/proc/meminfo").ok()?;
    let gb = |k: &str| -> Option<f32> { Some(s.lines().find_map(|l| l.strip_prefix(k))?.split_whitespace().next()?.parse::<f32>().ok()? / (1 << 20) as f32) };
    Some((gb("MemTotal:")?, gb("MemAvailable:").unwrap_or(0.0)))
}

#[cfg(target_os = "macos")]
fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = std::process::Command::new(cmd).args(args).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (o.status.success() && !s.is_empty()).then_some(s)
}

#[cfg(target_os = "macos")]
fn cpu() -> Option<String> {
    run("/usr/sbin/sysctl", &["-n", "machdep.cpu.brand_string"])
}

#[cfg(target_os = "macos")]
fn os() -> Option<String> {
    Some(format!("macOS {}", run("/usr/bin/sw_vers", &["-productVersion"])?))
}

#[cfg(target_os = "macos")]
fn memory() -> Option<(f32, f32)> {
    Some((run("/usr/sbin/sysctl", &["-n", "hw.memsize"])?.parse::<f64>().ok()? as f32 / (1u64 << 30) as f32, 0.0))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_this_pc() {
        let i = super::info(false).unwrap();
        println!("{}", serde_json::to_string(&i).unwrap());
        assert!(i.threads > 0 && i.ram > 0.5 && !i.os.is_empty() && i.seconds.is_none());
    }
}
