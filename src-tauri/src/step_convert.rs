//! STEP çevirisi ayrı işlemde koşar: truck bozuk dosyada panikleyebilir ve yayın derlemesinde panik programı kapatır.
//! Bu exe `--step-convert girdi çıktı.stl` ile kendini çağırır; çıktı STL gövdelerine ayrılarak okunur.

use mesh_core::Mesh;
use std::path::Path;

pub const CONVERT_ARG: &str = "--step-convert";

/// Dosyadaki gövdeler ve tam çevrilemeyen yüz sayısı
pub fn load(path: &Path) -> Result<(Vec<Mesh>, usize), String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let tmp = std::env::temp_dir().join(format!("karva_step_{}_{}.stl", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let r = convert(path, &tmp).and_then(|bad| mesh_core::step::read_bodies(&tmp).map(|m| (m, bad)));
    let _ = std::fs::remove_file(&tmp);
    r
}

fn convert(path: &Path, out: &Path) -> Result<usize, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    const LIMIT: Duration = Duration::from_secs(180);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    cmd.arg(CONVERT_ARG).args([path, out]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut ch = cmd
        .spawn()
        .map_err(|e| format!("STEP çevirici başlatılamadı: {e}"))?;
    let t0 = Instant::now();
    let st = loop {
        match ch.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s,
            None if t0.elapsed() > LIMIT => {
                let _ = ch.kill();
                let _ = ch.wait();
                return Err("STEP dosyası çok karmaşık: 3 dakikada çevrilemedi".into());
            }
            None if mesh_core::cancel::is_cancelled() => {
                let _ = ch.kill();
                let _ = ch.wait();
                return Err("cancelled".into());
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let mut msg = String::new();
    if let Some(mut o) = ch.stdout.take() {
        let _ = o.read_to_string(&mut msg);
    }
    match st.code() {
        Some(0) => Ok(msg.trim().parse().unwrap_or(0)),
        Some(1) if !msg.trim().is_empty() => Err(msg.trim().to_string()),
        _ => Err("STEP dosyası çevrilemedi: desteklenmeyen ya da bozuk yüzey içeriyor".into()),
    }
}
