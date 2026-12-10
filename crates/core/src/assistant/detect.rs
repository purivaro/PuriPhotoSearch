//! หา CLI ของ AI ที่ผู้ใช้ติดตั้งและล็อกอินไว้แล้ว (Claude Code, Codex ของ ChatGPT, Gemini CLI)
//!
//! แอปไม่ขอ ไม่อ่าน และไม่เก็บรหัสผ่าน API key หรือ token ใด ๆ — ใช้บัญชีที่ล็อกอินใน CLI นั้นอยู่แล้ว
//! (แนวทางเดียวกับ PuriCat: AI_INTEGRATION.md) · ทุกคำสั่งรันแบบไม่ผ่าน shell, ปิด stdin, หมดเวลา 8 วินาที

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

const PROBE_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Claude,
    Codex,
    Gemini,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Claude, Provider::Codex, Provider::Gemini];

    pub fn binary(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Codex => "codex",
            Provider::Gemini => "gemini",
        }
    }

    /// คำสั่งล็อกอินที่ผู้ใช้พิมพ์เองใน Terminal
    pub fn login_command(self) -> &'static str {
        match self {
            Provider::Claude => "claude auth login",
            Provider::Codex => "codex login",
            Provider::Gemini => "gemini",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliStatus {
    pub provider: Provider,
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    /// None = ไม่รู้ (CLI ไม่มีคำสั่งบอกสถานะ หรือตอบแปลก)
    pub signed_in: Option<bool>,
    pub login_command: String,
    /// สร้างภาพได้ผ่านบัญชีนี้ (Codex ของ ChatGPT มีเครื่องมือสร้างภาพในตัว)
    pub can_generate_images: bool,
    /// ล็อกอินจากในแอปได้ (`ai_login` · ตอนนี้มีแค่ Gemini CLI ที่ใช้บัญชี Google)
    pub can_sign_in: bool,
}

pub fn detect_all() -> Vec<CliStatus> {
    let handles: Vec<_> = Provider::ALL.into_iter().map(|p| std::thread::spawn(move || detect(p))).collect();
    handles.into_iter().zip(Provider::ALL).map(|(h, p)| h.join().unwrap_or_else(|_| missing(p))).collect()
}

fn missing(provider: Provider) -> CliStatus {
    CliStatus {
        provider,
        installed: false,
        path: None,
        version: None,
        signed_in: None,
        login_command: provider.login_command().into(),
        can_generate_images: false,
        can_sign_in: false,
    }
}

pub fn detect(provider: Provider) -> CliStatus {
    let Some(path) = locate(provider) else { return missing(provider) };
    let version = run(&path, &["--version"], PROBE_TIMEOUT)
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(|l| l.trim().to_string()))
        .filter(|v| !v.is_empty());
    let signed_in = match provider {
        Provider::Claude => run(&path, &["auth", "status", "--json"], PROBE_TIMEOUT)
            .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok()?.get("loggedIn")?.as_bool()),
        Provider::Codex => run(&path, &["login", "status"], PROBE_TIMEOUT).map(|o| {
            let text =
                format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).to_lowercase();
            o.status.success() && text.contains("logged in") && !text.contains("not logged in")
        }),
        Provider::Gemini => gemini_signed_in(),
    };
    CliStatus {
        provider,
        installed: true,
        path: Some(path.to_string_lossy().into_owned()),
        version,
        signed_in,
        login_command: provider.login_command().into(),
        can_generate_images: provider == Provider::Codex,
        can_sign_in: provider == Provider::Gemini && gemini_can_sign_in(),
    }
}

/// สิ่งที่แอปรู้เรื่องการล็อกอินของ Gemini ระหว่างเปิดแอป (CLI ไม่มีคำสั่งบอกสถานะ)
struct GeminiAuth {
    /// เวลาที่รอบคุยพบว่าต้องล็อกอินใหม่ (token หมดอายุหรือถูกถอน)
    needed: Option<SystemTime>,
    /// ล็อกอินจากแอปสำเร็จแล้ว (CLI ตอบคำถามทดสอบได้)
    verified: bool,
}

static GEMINI_AUTH: Mutex<GeminiAuth> = Mutex::new(GeminiAuth { needed: None, verified: false });

pub(crate) fn mark_login_needed() {
    *GEMINI_AUTH.lock().unwrap_or_else(|e| e.into_inner()) =
        GeminiAuth { needed: Some(SystemTime::now()), verified: false };
}

pub(crate) fn mark_signed_in() {
    *GEMINI_AUTH.lock().unwrap_or_else(|e| e.into_inner()) = GeminiAuth { needed: None, verified: true };
}

/// โฟลเดอร์ค่าตั้งของ Gemini CLI (`GEMINI_CLI_HOME` แทนโฟลเดอร์บ้านได้ แบบเดียวกับตัว CLI)
fn gemini_dir() -> Option<PathBuf> {
    std::env::var_os("GEMINI_CLI_HOME").map(PathBuf::from).or_else(home_dir).map(|h| h.join(".gemini"))
}

/// วิธีล็อกอินที่เลือกไว้ในค่าตั้งของ Gemini CLI (`security.auth.selectedType` · รุ่นเก่าใช้ `selectedAuthType`)
/// อ่านแบบหาคำ เพราะไฟล์นี้ใส่หมายเหตุได้ (ไม่ใช่ JSON ล้วน)
fn gemini_selected_type() -> Option<String> {
    let text = std::fs::read_to_string(gemini_dir()?.join("settings.json")).ok()?;
    selected_type_in(&text)
}

fn selected_type_in(text: &str) -> Option<String> {
    let key = ["\"selectedType\"", "\"selectedAuthType\""].iter().find_map(|k| text.find(k).map(|i| i + k.len()))?;
    let rest = text[key..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

/// วิธีล็อกอินที่ CLI จะใช้มาจากตัวแปรแวดล้อม (API key / Vertex AI) — แอปไม่ไปแทน
fn gemini_env_auth() -> bool {
    std::env::var_os("GEMINI_API_KEY").is_some_and(|v| !v.is_empty())
        || std::env::var("GOOGLE_GENAI_USE_VERTEXAI").is_ok_and(|v| v == "true")
        || std::env::var("GOOGLE_GENAI_USE_GCA").is_ok_and(|v| v == "true")
}

/// ล็อกอินด้วยบัญชี Google จากแอปได้: ค่าตั้งยังไม่เลือกวิธี (และไม่ได้ใช้ API key ทางตัวแปรแวดล้อม) หรือเลือกบัญชี Google ไว้แล้ว
pub(crate) fn gemini_can_sign_in() -> bool {
    match gemini_selected_type() {
        Some(t) => t == "oauth-personal",
        None => !gemini_env_auth() || std::env::var("GOOGLE_GENAI_USE_GCA").is_ok_and(|v| v == "true"),
    }
}

/// ต้องบอก CLI ว่าใช้บัญชี Google (`GOOGLE_GENAI_USE_GCA`): ค่าตั้งยังไม่เลือกวิธีล็อกอิน และไม่มีวิธีอื่นจากตัวแปรแวดล้อม
/// — ล็อกอินจากแอปไม่ได้เขียนค่าตั้งของ CLI ให้ รอบคุยต่อไปจึงต้องบอกเหมือนกัน
pub(crate) fn gemini_needs_google_env() -> bool {
    gemini_selected_type().is_none() && !gemini_env_auth()
}

/// Gemini CLI ไม่มีคำสั่งบอกสถานะ: ยังไม่มีค่าตั้งและ token = ยังไม่ล็อกอิน · มี = ไม่รู้จนกว่าจะลองคุย
/// รอบคุยที่เพิ่งพบว่าต้องล็อกอินใหม่ = ยังไม่ล็อกอิน จนกว่าจะมี token ใหม่กว่าเวลานั้น · ล็อกอินจากแอปสำเร็จ = ล็อกอินแล้ว
fn gemini_signed_in() -> Option<bool> {
    let creds = gemini_dir().and_then(|d| std::fs::metadata(d.join("oauth_creds.json")).ok());
    let (needed, verified) = {
        let auth = GEMINI_AUTH.lock().unwrap_or_else(|e| e.into_inner());
        (auth.needed, auth.verified)
    };
    if let Some(at) = needed {
        if !creds.as_ref().and_then(|m| m.modified().ok()).is_some_and(|m| m > at) {
            return Some(false);
        }
    }
    if verified && creds.is_some() {
        return Some(true);
    }
    if creds.is_some() || gemini_selected_type().is_some() || gemini_env_auth() {
        None
    } else {
        Some(false)
    }
}

/// ตำแหน่งของ CLI — Codex มักมีหลายตัว (npm และที่มากับแอป ChatGPT) จึงเลือกตัวที่รุ่นใหม่ที่สุด
/// (ตัวเก่าอาจคุยกับบริการไม่ได้แล้ว: codex-cli 0.133 ถูกปฏิเสธทุกรุ่นโมเดลเมื่อ 21 พ.ย. 2569)
pub fn locate(provider: Provider) -> Option<PathBuf> {
    let mut found = candidates(provider.binary());
    found.dedup();
    match provider {
        Provider::Codex if found.len() > 1 => found.into_iter().max_by_key(|p| {
            run(p, &["--version"], PROBE_TIMEOUT)
                .map(|o| version_key(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or_default()
        }),
        _ => found.into_iter().next(),
    }
}

/// "codex-cli 0.171.0-alpha.13" → [0, 171, 0] สำหรับเทียบรุ่น
fn version_key(text: &str) -> Vec<u64> {
    text.split_whitespace()
        .find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(|w| w.split(['.', '-']).take(3).map(|n| n.parse().unwrap_or(0)).collect())
        .unwrap_or_default()
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

fn executable_names(binary: &str) -> Vec<String> {
    if cfg!(windows) {
        vec![format!("{binary}.exe"), format!("{binary}.cmd")]
    } else {
        vec![binary.to_string()]
    }
}

fn candidates(binary: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(home) = home_dir() {
        for sub in
            [".local/bin", ".claude/local", ".npm-global/bin", ".bun/bin", ".volta/bin", "bin", "AppData/Roaming/npm"]
        {
            dirs.push(home.join(sub));
        }
        // nvm: ทุกรุ่นของ node
        if let Ok(entries) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            dirs.extend(entries.flatten().map(|e| e.path().join("bin")));
        }
    }
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    let mut found: Vec<PathBuf> = dirs
        .iter()
        .flat_map(|d| executable_names(binary).into_iter().map(move |n| d.join(n)))
        .filter(|p| p.is_file())
        .collect();
    if binary == "codex" && cfg!(target_os = "macos") {
        // Codex ที่มากับแอป ChatGPT / Codex บน Mac (มักใหม่กว่าตัวที่ติดตั้งผ่าน npm)
        for app in ["/Applications/ChatGPT.app", "/Applications/Codex.app"] {
            let p = Path::new(app).join("Contents/Resources/codex-cli/bin/codex");
            if p.is_file() {
                found.push(p);
            }
        }
    }
    if found.is_empty() {
        found.extend(locate_via_login_shell(binary));
    }
    found
}

/// ทางสุดท้ายสำหรับตัวจัดการรุ่น (asdf, mise ฯลฯ): ถาม login shell ของผู้ใช้
#[cfg(unix)]
fn locate_via_login_shell(binary: &str) -> Option<PathBuf> {
    let shell = std::env::var("SHELL").ok().filter(|s| s.starts_with('/'))?;
    let output = run(Path::new(&shell), &["-lic", &format!("command -v {binary}")], PROBE_TIMEOUT)?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with('/'))
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

#[cfg(not(unix))]
fn locate_via_login_shell(_binary: &str) -> Option<PathBuf> {
    None
}

/// คำสั่งที่รัน CLI: บน Windows ไฟล์ .cmd ต้องรันผ่าน cmd
pub(crate) fn command(path: &Path) -> Command {
    let mut cmd = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd")) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(path);
        c
    } else {
        Command::new(path)
    };
    // CLI ที่เขียนด้วย Node ต้องหา node เจอแม้แอปถูกเปิดจาก Finder (PATH สั้น)
    if let Some(dir) = path.parent() {
        let mut paths = vec![dir.to_path_buf()];
        if let Some(old) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&old));
        }
        if let Ok(joined) = std::env::join_paths(paths) {
            cmd.env("PATH", joined);
        }
    }
    cmd
}

/// รันคำสั่งสั้น ๆ แบบมีเวลาจำกัด — หมดเวลา = None (และฆ่า process)
pub(crate) fn run(path: &Path, args: &[&str], timeout: Duration) -> Option<Output> {
    let mut child =
        command(path).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().ok(),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gemini_login_choice_is_read_from_settings_with_comments() {
        let modern = "{\n  // หมายเหตุ\n  \"security\": { \"auth\": { \"selectedType\" : \"oauth-personal\" } }\n}";
        assert_eq!(selected_type_in(modern).as_deref(), Some("oauth-personal"));
        assert_eq!(selected_type_in("{\"selectedAuthType\":\"gemini-api-key\"}").as_deref(), Some("gemini-api-key"));
        assert_eq!(selected_type_in("{\"ide\":{\"enabled\":true}}"), None);
        assert_eq!(selected_type_in("{\"selectedType\": null}"), None);
    }

    #[test]
    fn versions_compare_numerically() {
        assert_eq!(version_key("codex-cli 0.171.0-alpha.13"), vec![0, 171, 0]);
        assert!(version_key("codex-cli 0.171.0-alpha.13") > version_key("codex-cli 0.133.0"));
        assert_eq!(version_key("2.1.303 (Claude Code)"), vec![2, 1, 303]);
    }
}
