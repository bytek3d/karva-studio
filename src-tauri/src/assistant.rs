//! Asistan: bilgisayarda kurulu yapay zekâ ajanının komut satırını (Claude Code, Gemini, Antigravity, Codex) çalıştırır.
//! Ajan yalnız metin üretir: kendi araçları kapalı, boş bir klasörde koşar. Döndürdüğü işlem listesini arayüz
//! denetleyip uygular (`src/lib/assistant.ts`). Hesap ve anahtar ajanın kendisindedir; burada saklanmaz.

use serde::Serialize;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Agent {
    id: &'static str,
    name: &'static str,
    /// komutun adı
    bin: &'static str,
    /// PATH dışında bakılan klasörler (kullanıcı klasörüne göre)
    dirs: &'static [&'static str],
    args: &'static [&'static str],
    env: &'static [(&'static str, &'static str)],
    /// oturum açma komutu; boşsa ajanın kendi penceresinden girilir
    login: &'static [&'static str],
}

/// Yalnız kendi penceresiyle çalışan, dışarıdan kullanılamayan uygulamalar: listede nedeniyle görünsün
const APPS: &[(&str, &str, &[&str])] = &[
    ("cursor", "Cursor", &["AppData/Local/Programs/cursor", "/Applications/Cursor.app"]),
    ("copilot", "Copilot", &["C:/Program Files (x86)/Microsoft/Copilot/Application"]),
];

/// İstem hepsine standart girdiden verilir: komut satırı sınırına takılmaz, işlem listesinde görünmez
const AGENTS: &[Agent] = &[
    Agent {
        id: "claude",
        name: "Claude Code",
        bin: "claude",
        dirs: &[".claude/local"],
        args: &["-p", "--output-format", "json", "--tools", "", "--strict-mcp-config", "--no-session-persistence"],
        env: &[],
        login: &["auth", "login"],
    },
    Agent {
        id: "antigravity",
        name: "Antigravity (Gemini)",
        bin: "agy",
        dirs: &["AppData/Local/agy/bin", ".gemini/antigravity-cli/bin"],
        args: &[
            "--sandbox",
            "--disable-slash-commands",
            "--settings",
            r#"{"permissions":{"deny":["*","read_file(*)","write_file(*)","command(*)","read_url(*)","execute_url(*)","mcp(*)"]}}"#,
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "-p",
            "",
        ],
        env: &[],
        login: &["login"],
    },
    Agent {
        id: "gemini",
        name: "Gemini CLI",
        bin: "gemini",
        dirs: &[],
        args: &["--output-format", "json", "--approval-mode", "default"],
        env: &[("GEMINI_CLI_TRUST_WORKSPACE", "true")],
        login: &[],
    },
    Agent {
        id: "codex",
        name: "Codex",
        bin: "codex",
        dirs: &[],
        args: &["exec", "--sandbox", "read-only", "--skip-git-repo-check", "-"],
        env: &[],
        login: &["login"],
    },
];

/// Kurulum programlarının PATH'e her zaman eklemediği yerler (kullanıcı klasörüne göre)
const HOME_DIRS: &[&str] = &[".local/bin", "AppData/Roaming/npm", ".npm-global/bin", ".bun/bin", ".volta/bin"];
#[cfg(not(windows))]
const SYSTEM_DIRS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin"];
#[cfg(windows)]
const SYSTEM_DIRS: &[&str] = &[];

/// Yanıt bundan uzun sürerse ajan durdurulur
const LIMIT: Duration = Duration::from_secs(300);
/// Ajanın yazabileceği en çok bayt
const MAX_OUT: usize = 4 << 20;
const MAX_PROMPT: usize = 400_000;
pub const STOPPED: &str = "cancelled";

#[derive(Serialize, Debug, Clone)]
pub struct Found {
    pub id: &'static str,
    pub name: &'static str,
    pub state: State,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Ready,
    /// kurulu, oturum açılmamış
    Login,
    /// komut satırı yok: kullanılamaz
    App,
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

fn find_in(bin: &str, dirs: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let exts: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
    // göreli klasör (PATH'te "." gibi) sayılmaz: açılan modelin yanındaki dosya çalışmasın
    dirs.filter(|d| d.is_absolute()).flat_map(|d| exts.iter().map(move |e| d.join(format!("{bin}{e}")))).find(|p| p.is_file())
}

fn locate(a: &Agent) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = home();
    let own = home.iter().flat_map(|h| a.dirs.iter().chain(HOME_DIRS).map(move |d| h.join(d)));
    find_in(a.bin, std::env::split_paths(&path).chain(own).chain(SYSTEM_DIRS.iter().map(PathBuf::from))).or_else(|| if a.id == "claude" { bundled_claude(home.as_deref()?) } else { None })
}

fn subdirs(d: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(d).map(|r| r.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default()
}

/// Claude masaüstü uygulamasının ve düzenleyici eklentilerinin içindeki Claude Code. Sürümü yoldadır, en yenisi alınır
fn bundled_claude(home: &Path) -> Option<PathBuf> {
    let exe = if cfg!(windows) { "claude.exe" } else { "claude" };
    let mut roots: Vec<PathBuf> = ["AppData/Roaming/Claude", "Library/Application Support/Claude"].iter().map(|d| home.join(d)).collect();
    // mağaza sürümü
    roots.extend(subdirs(&home.join("AppData/Local/Claude-Data")));
    let mut found: Vec<(Vec<u32>, PathBuf)> = Vec::new();
    let version = |p: &Path| -> Vec<u32> { p.file_name().map(|n| n.to_string_lossy().split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect()).unwrap_or_default() };
    for v in roots.iter().flat_map(|r| subdirs(&r.join("claude-code"))) {
        let deep = subdirs(&v);
        let at = std::iter::once(&v).chain(&deep).flat_map(|d| [d.join(exe), d.join("Contents/MacOS").join(exe)]).find(|p| p.is_file());
        found.extend(at.map(|p| (version(&v), p)));
    }
    for ed in [".vscode", ".cursor", ".antigravity", ".windsurf"] {
        for x in subdirs(&home.join(ed).join("extensions")) {
            let p = x.join("resources/native-binary").join(exe);
            if x.file_name().is_some_and(|n| n.to_string_lossy().starts_with("anthropic.claude-code-")) && p.is_file() {
                found.push((version(&x), p));
            }
        }
    }
    found.into_iter().max_by(|a, b| a.0.cmp(&b.0)).map(|f| f.1)
}

/// Oturum açık mı; yalnız Claude bunu istek harcamadan söyleyebiliyor, diğerlerinde ilk istekte anlaşılır
fn state(a: &Agent, exe: &Path) -> State {
    if a.id != "claude" {
        return State::Ready;
    }
    let mut cmd = Command::new(exe);
    cmd.args(["auth", "status"]).current_dir(std::env::temp_dir());
    let out = run(cmd, String::new(), Duration::from_secs(15), &|| false).map(|o| o.out).unwrap_or_default();
    match serde_json::from_str::<Value>(out.trim()).ok().and_then(|v| v.get("loggedIn")?.as_bool()) {
        Some(false) => State::Login,
        _ => State::Ready,
    }
}

/// Kurulu ajanların hepsi; kullanıma hazır olanlar önce
pub fn list() -> Vec<Found> {
    let mut v: Vec<Found> = AGENTS.iter().filter_map(|a| Some(Found { id: a.id, name: a.name, state: state(a, &locate(a)?) })).collect();
    let home = home().unwrap_or_default();
    v.extend(APPS.iter().filter(|(_, _, dirs)| dirs.iter().any(|d| home.join(d).is_dir())).map(|&(id, name, _)| Found { id, name, state: State::App }));
    v.sort_by_key(|f| f.state as u8);
    v
}

/// Ajanın kendi oturum açma ekranını ayrı pencerede başlatır; bilgileri kullanıcı orada girer
pub fn login(id: &str) -> Result<(), String> {
    let a = AGENTS.iter().find(|a| a.id == id && !a.login.is_empty()).ok_or("Bilinmeyen ajan")?;
    let exe = locate(a).ok_or_else(|| format!("{} bulunamadı", a.name))?;
    let mut cmd = Command::new(exe);
    cmd.args(a.login).current_dir(std::env::temp_dir());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NEW_CONSOLE: u32 = 0x0000_0010;
        cmd.creation_flags(NEW_CONSOLE);
    }
    let mut c = cmd.spawn().map_err(|e| format!("Ajan başlatılamadı: {e}"))?;
    std::thread::spawn(move || c.wait());
    Ok(())
}

/// Her istek bir sıra numarası alır; numarası geçen istek durur
static TURN: AtomicU64 = AtomicU64::new(0);

pub fn stop() {
    TURN.fetch_add(1, Ordering::SeqCst);
}

/// Ajana istemi verir, yanıt metnini döndürür
pub fn ask(id: &str, prompt: &str) -> Result<String, String> {
    let a = AGENTS.iter().find(|a| a.id == id).ok_or("Bilinmeyen ajan")?;
    if prompt.len() > MAX_PROMPT {
        return Err("İstek çok uzun; sohbeti temizleyip yeniden deneyin".into());
    }
    let exe = locate(a).ok_or_else(|| format!("{} bulunamadı", a.name))?;
    // ajan çalıştığı klasörü okuyabilir: hep boş bir klasör
    let dir = std::env::temp_dir().join("KarvaStudio").join("assistant");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Geçici klasör oluşturulamadı: {e}"))?;
    let input = if a.id == "antigravity" {
        format!("{}\n", serde_json::json!({ "event": "user", "message": { "role": "user", "content": prompt } }))
    } else {
        prompt.to_string()
    };
    let mut cmd = Command::new(&exe);
    cmd.args(a.args).envs(a.env.iter().copied()).current_dir(&dir);
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    let o = run(cmd, input, LIMIT, &|| TURN.load(Ordering::SeqCst) != turn)?;
    answer(&o).map_err(|e| format!("{}: {e}", a.name))
}

struct Output {
    ok: bool,
    out: String,
    err: String,
}

fn kill(c: &mut Child) {
    // npm ile kurulan ajan .cmd üstünden node çalıştırır: alt işlemler de kapanmalı
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &c.id().to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(NO_WINDOW).status();
    }
    let _ = c.kill();
    let _ = c.wait();
}

#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

fn drain(mut r: impl Read + Send + 'static) -> (Arc<Mutex<Vec<u8>>>, std::thread::JoinHandle<()>) {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let b = buf.clone();
    let h = std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        while let Ok(n @ 1..) = r.read(&mut chunk) {
            let mut b = b.lock().unwrap_or_else(|e| e.into_inner());
            if b.len() < MAX_OUT {
                b.extend_from_slice(&chunk[..n]);
            }
        }
    });
    (buf, h)
}

fn run(mut cmd: Command, input: String, limit: Duration, stopped: &dyn Fn() -> bool) -> Result<Output, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(NO_WINDOW);
    }
    let mut c = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Ajan başlatılamadı: {e}"))?;
    let mut stdin = c.stdin.take().ok_or("Ajan başlatılamadı")?;
    std::thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let (out, h1) = drain(c.stdout.take().ok_or("Ajan başlatılamadı")?);
    let (err, h2) = drain(c.stderr.take().ok_or("Ajan başlatılamadı")?);
    let start = Instant::now();
    let ok = loop {
        if stopped() {
            kill(&mut c);
            return Err(STOPPED.into());
        }
        if start.elapsed() > limit {
            kill(&mut c);
            return Err("Ajan zamanında yanıt vermedi".into());
        }
        match c.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(60)),
            Err(e) => return Err(e.to_string()),
        }
    };
    // ajanın arkada bıraktığı sunucu boruyu açık tutabilir: kapanması süresiz beklenmez
    let end = Instant::now() + Duration::from_secs(2);
    while !(h1.is_finished() && h2.is_finished()) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    let text = |b: &Arc<Mutex<Vec<u8>>>| String::from_utf8_lossy(&b.lock().unwrap_or_else(|e| e.into_inner())).into_owned();
    Ok(Output { ok, out: text(&out), err: text(&err) })
}

/// Ajanın çıktı zarfından yanıt metni. Zarf tek JSON, satır satır JSON ya da düz metin olabilir
fn answer(o: &Output) -> Result<String, String> {
    let whole = serde_json::from_str::<Value>(o.out.trim()).ok();
    let envelope = whole.or_else(|| {
        o.out.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).find(|v| v.get("event").is_some_and(|e| e == "result") || v.get("type").is_some_and(|e| e == "result"))
    });
    if let Some(v) = &envelope {
        let v = v.get("result").filter(|r| r.is_object()).unwrap_or(v);
        let text = ["result", "response"].iter().find_map(|k| v.get(k)?.as_str()).unwrap_or("").trim();
        let bad = v.get("is_error").is_some_and(|b| b == true) || v.get("status").is_some_and(|s| s == "ERROR");
        let error = v.get("error").and_then(|e| e.as_str().or_else(|| e.get("message")?.as_str())).unwrap_or("");
        if bad || (text.is_empty() && !error.is_empty()) {
            return Err(short(if error.is_empty() { text } else { error }));
        }
        if !text.is_empty() {
            return Ok(text.to_string());
        }
    }
    let plain = o.out.trim();
    if o.ok && envelope.is_none() && !plain.is_empty() {
        return Ok(plain.to_string());
    }
    Err(short(if o.err.trim().is_empty() { plain } else { &o.err }))
}

/// Hatanın son satırları
fn short(s: &str) -> String {
    let l: Vec<&str> = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let t = l[l.len().saturating_sub(3)..].join(" ");
    if t.is_empty() { "yanıt alınamadı".into() } else { t.chars().take(400).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(ok: bool, out: &str, err: &str) -> Result<String, String> {
        answer(&Output { ok, out: out.into(), err: err.into() })
    }

    #[test]
    fn reads_every_envelope() {
        // Claude Code
        assert_eq!(out(true, r#"{"type":"result","is_error":false,"result":"selam"}"#, "").unwrap(), "selam");
        assert_eq!(out(false, r#"{"type":"result","is_error":true,"result":"Please run /login"}"#, "").unwrap_err(), "Please run /login");
        // Gemini CLI
        assert_eq!(out(true, "{\n \"response\": \"selam\",\n \"stats\": {}\n}", "uyarı").unwrap(), "selam");
        assert_eq!(out(false, r#"{"error":{"message":"kota doldu"}}"#, "").unwrap_err(), "kota doldu");
        // Antigravity: satır satır olaylar
        let s = "{\"event\":\"init\",\"init\":{}}\n{\"event\":\"result\",\"result\":{\"status\":\"SUCCESS\",\"response\":\"selam\\n\"}}\n";
        assert_eq!(out(true, s, "").unwrap(), "selam");
        assert_eq!(out(true, "{\"event\":\"result\",\"result\":{\"status\":\"ERROR\",\"response\":\"\",\"error\":\"giriş yok\"}}", "").unwrap_err(), "giriş yok");
        // Codex: düz metin
        assert_eq!(out(true, "selam\n", "günlük").unwrap(), "selam");
        assert_eq!(out(false, "", "a\nb\nc\nd\n").unwrap_err(), "b c d");
        assert!(out(true, "", "").is_err());
    }

    #[test]
    fn finds_only_in_absolute_dirs() {
        let dir = std::env::temp_dir().join(format!("karva_ajan_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join(if cfg!(windows) { "deneme.cmd" } else { "deneme" });
        std::fs::write(&f, "").unwrap();
        assert_eq!(find_in("deneme", [PathBuf::from("."), dir.clone()].into_iter()), Some(f));
        assert_eq!(find_in("deneme", [PathBuf::from(".")].into_iter()), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn finds_newest_bundled_claude() {
        let home = std::env::temp_dir().join(format!("karva_ev_{}", std::process::id()));
        let exe = if cfg!(windows) { "claude.exe" } else { "claude" };
        assert_eq!(bundled_claude(&home), None);
        let put = |d: &str| {
            let d = home.join(d);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(exe), "").unwrap();
            d.join(exe)
        };
        put("AppData/Roaming/Claude/claude-code/2.1.99");
        let new = put("AppData/Local/Claude-Data/claude_x/claude-code/2.1.354/3c0b");
        put(".vscode/extensions/anthropic.claude-code-2.1.100-win32-x64/resources/native-binary");
        assert_eq!(bundled_claude(&home), Some(new));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn stops_and_times_out() {
        let slow = || {
            let mut c = Command::new(if cfg!(windows) { "ping" } else { "sleep" });
            c.args(if cfg!(windows) { &["-n", "20", "127.0.0.1"][..] } else { &["20"][..] });
            c
        };
        let t = Instant::now();
        assert_eq!(run(slow(), String::new(), LIMIT, &|| t.elapsed() > Duration::from_millis(200)).err().as_deref(), Some(STOPPED));
        assert!(run(slow(), String::new(), Duration::from_millis(200), &|| false).is_err());
        assert!(t.elapsed() < Duration::from_secs(10));
    }

    /// Kurulu ajanlarla gerçek deneme (kota harcar): AGENT=antigravity cargo test -p karva-studio --lib live_agent -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_agent() {
        println!("{:?}", list());
        let id = std::env::var("AGENT").unwrap_or_else(|_| "antigravity".into());
        println!("{:?}", ask(&id, "Yalnız şu JSON'u yaz, başka hiçbir şey yazma: {\"say\":\"şığ\"}"));
    }
}
