//! ล็อกอิน Gemini CLI จากในแอป (DECISIONS ข้อ 52)
//!
//! Gemini CLI ไม่มีคำสั่งล็อกอินแยก มันล็อกอินตอนเริ่มคุยครั้งแรก แอปจึงรัน CLI กับคำถามสั้น ๆ หนึ่งข้อ แล้วตอบ "y" ที่คำถามขออนุญาตของมัน
//! CLI จะเปิดหน้าล็อกอินของ Google ในเบราว์เซอร์ และรอจนผู้ใช้ล็อกอินเสร็จ
//! - token อยู่ในที่ของ Gemini CLI เอง (`~/.gemini/oauth_creds.json`) แอปไม่อ่านและไม่เก็บ
//! - ถ้าผู้ใช้ปิดหน้าล็อกอินหรือไม่ให้สิทธิ์ CLI จะถามขออนุญาตซ้ำแล้วค้าง แอปจึงหยุด CLI เมื่อเห็นคำถามครั้งที่สอง
//! - รอนานที่สุด 6 นาที (ตัว CLI เองรอหน้าล็อกอิน 5 นาที)

use super::detect::{self, Provider};
use super::Event;
use crate::error::{AppError, Result};
use crate::App;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LOGIN_TIMEOUT: Duration = Duration::from_secs(6 * 60);
/// คำถามขออนุญาตเปิดเบราว์เซอร์ของ Gemini CLI (`authConsent.js`)
const CONSENT: &str = "Do you want to continue";
/// คำถามที่ส่งหลังล็อกอิน: ยืนยันว่าบัญชีคุยกับ Gemini ได้จริง
const PROMPT: &str = "Reply with the single word OK.";
const MAX_OUTPUT: usize = 256 * 1024;

/// มีการล็อกอินค้างอยู่ (กันเปิดหน้าล็อกอินซ้อนกัน)
static RUNNING: AtomicBool = AtomicBool::new(false);

/// เริ่มล็อกอินในเบื้องหลัง คืนรหัสรอบ (อ่านผลด้วย `ai_events` และหยุดด้วย `ai_cancel`)
pub fn start(app: &App, provider: Provider) -> Result<String> {
    if provider != Provider::Gemini {
        return Err(AppError::invalid(format!(
            "ล็อกอิน {} จากในแอปยังไม่ได้ เปิด Terminal แล้วพิมพ์ {} แทน",
            provider.binary(),
            provider.login_command()
        )));
    }
    let path =
        detect::locate(provider).ok_or_else(|| AppError::new("SOURCE_UNAVAILABLE", "ไม่พบ Gemini CLI ในเครื่องนี้"))?;
    if !detect::gemini_can_sign_in() {
        return Err(AppError::invalid(
            "Gemini CLI ตั้งให้ใช้ API key หรือ Vertex AI อยู่ จึงล็อกอินด้วย Google จากแอปไม่ได้ เปิด Terminal แล้วพิมพ์ gemini แทน",
        ));
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err(AppError::invalid("กำลังล็อกอิน Gemini อยู่ ทำในเบราว์เซอร์ให้เสร็จก่อน หรือกดยกเลิก"));
    }
    let cwd = match super::scratch_dir(app) {
        Ok(dir) => dir,
        Err(e) => {
            RUNNING.store(false, Ordering::SeqCst);
            return Err(e);
        }
    };
    let google_env = detect::gemini_needs_google_env();
    let (id, turn) = super::register(app);
    std::thread::spawn(move || {
        let result = sign_in(&path, &cwd, google_env, &turn.cancel, LOGIN_TIMEOUT);
        if result.is_ok() {
            detect::mark_signed_in();
        }
        let stopped = turn.cancel.load(Ordering::Relaxed);
        turn.push(Event::Finished {
            ok: result.is_ok() && !stopped,
            stopped,
            error: if stopped { None } else { result.err() },
            undoable: 0,
        });
        turn.done.store(true, Ordering::Relaxed);
        RUNNING.store(false, Ordering::SeqCst);
    });
    Ok(id)
}

/// รัน CLI จนล็อกอินเสร็จ ล้มเหลว ถูกยกเลิก หรือหมดเวลา
/// `google_env` = บอก CLI ให้ใช้บัญชี Google (เมื่อในค่าตั้งของ CLI ยังไม่ได้เลือกวิธีล็อกอิน)
fn sign_in(
    path: &Path,
    cwd: &Path,
    google_env: bool,
    cancel: &AtomicBool,
    timeout: Duration,
) -> std::result::Result<(), String> {
    let mut cmd = detect::command(path);
    cmd.args(["-p", PROMPT, "--output-format", "json"])
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // ต้องให้ CLI เปิดเบราว์เซอร์เอง (ทางพิมพ์รหัสจากหน้าเว็บกลับมาใส่ ใช้กับแอปไม่ได้)
        .env_remove("NO_BROWSER");
    if google_env {
        cmd.env("GOOGLE_GENAI_USE_GCA", "true");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| format!("เปิด Gemini CLI ไม่สำเร็จ: {e}"))?;
    // ตอบคำถามขออนุญาตเปิดเบราว์เซอร์ครั้งแรกแทนผู้ใช้ (ผู้ใช้กดปุ่มล็อกอินเองแล้ว) แล้วปิด stdin
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"y\n");
    }
    // stdout (คำถามขออนุญาต) และ stderr (ข้อผิดพลาด) แยกกัน: คำถามไม่มีขึ้นบรรทัดใหม่ปิดท้าย ถ้ารวมกันข้อผิดพลาดจะต่อท้ายบรรทัดคำถาม
    let (stdout, stderr) = (Arc::new(Mutex::new(String::new())), Arc::new(Mutex::new(String::new())));
    let readers: Vec<_> = [
        child.stdout.take().map(|s| (Box::new(s) as Box<dyn Read + Send>, stdout.clone())),
        child.stderr.take().map(|s| (Box::new(s) as Box<dyn Read + Send>, stderr.clone())),
    ]
    .into_iter()
    .flatten()
    .map(|(mut stream, output)| {
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut out = output.lock().unwrap_or_else(|e| e.into_inner());
                if out.len() < MAX_OUTPUT {
                    out.push_str(&String::from_utf8_lossy(&buf[..n]));
                }
            }
        })
    })
    .collect();
    let started = Instant::now();
    let read = |output: &Mutex<String>| output.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let finished = loop {
        if cancel.load(Ordering::Relaxed) {
            super::kill(&mut child);
            return Err("หยุดแล้ว".into());
        }
        if started.elapsed() > timeout {
            super::kill(&mut child);
            return Err("รอล็อกอินนานเกิน 6 นาที จึงหยุดไว้ก่อน กดล็อกอินใหม่ได้".into());
        }
        if read(&stdout).matches(CONSENT).count() + read(&stderr).matches(CONSENT).count() >= 2 {
            // ล็อกอินไม่สำเร็จ CLI จึงถามซ้ำ และจะค้างรอคำตอบที่ไม่มีวันมา
            super::kill(&mut child);
            return Err("ยังล็อกอินไม่สำเร็จ หน้าล็อกอินของ Google ถูกปิดหรือไม่ได้ให้สิทธิ์ กดล็อกอินใหม่ได้".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => {
                super::kill(&mut child);
                return Err(format!("ติดตาม Gemini CLI ไม่ได้: {e}"));
            }
        }
    };
    for reader in readers {
        let _ = reader.join();
    }
    if finished.success() {
        return Ok(());
    }
    let last = |text: String| plain(&text).lines().map(str::trim).rfind(|l| !l.is_empty()).map(str::to_string);
    let reason =
        last(read(&stderr)).or_else(|| last(read(&stdout))).unwrap_or_else(|| "Gemini CLI จบโดยไม่บอกเหตุผล".into());
    let reason: String = reason.chars().take(300).collect();
    Err(format!("ล็อกอิน Gemini ไม่สำเร็จ ({reason})"))
}

/// ตัดรหัสควบคุมจอ (ANSI escape) ออกจากข้อความของ CLI
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                // ตัวจบของ CSI คือตัวอักษร @–~
                for d in chars.by_ref() {
                    if ('@'..='~').contains(&d) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Gemini CLI ปลอม: บันทึก argument / env / stdin แล้วทำตามสคริปต์ที่ให้
    fn fake(dir: &Path, body: &str) -> std::path::PathBuf {
        let path = dir.join("gemini");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{log}/args\"\nprintf 'NO_BROWSER=%s GCA=%s\\n' \"$NO_BROWSER\" \"$GOOGLE_GENAI_USE_GCA\" > \"{log}/env\"\n{body}\n",
            log = dir.display()
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// คำถามขออนุญาตแบบเดียวกับ Gemini CLI แล้วอ่านคำตอบหนึ่งบรรทัด
    const ASK: &str = "printf '\\nOpening authentication page in your browser. Do you want to continue? [Y/n]: '\nread answer\necho \"$answer\" >> \"$(dirname \"$0\")/answers\"";

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn answers_the_consent_once_opens_the_browser_and_succeeds_when_the_cli_does() {
        let d = dir();
        let cli = fake(
            d.path(),
            &format!("{ASK}\necho 'Waiting for authentication...' >&2\nsleep 0.3\necho '{{\"response\":\"OK\"}}'"),
        );
        let never = AtomicBool::new(false);
        sign_in(&cli, d.path(), true, &never, Duration::from_secs(20)).unwrap();
        assert_eq!(std::fs::read_to_string(d.path().join("answers")).unwrap(), "y\n");
        // NO_BROWSER ต้องไม่ถูกส่งต่อ (แม้แอปเองถูกเปิดพร้อมค่านี้) · ใช้บัญชี Google เมื่อขอ
        assert_eq!(std::fs::read_to_string(d.path().join("env")).unwrap(), "NO_BROWSER= GCA=true\n");
        let args = std::fs::read_to_string(d.path().join("args")).unwrap();
        assert_eq!(args, format!("-p\n{PROMPT}\n--output-format\njson\n"));

        // ค่าตั้งของ CLI เลือกวิธีล็อกอินไว้แล้ว: ไม่แตะ
        sign_in(&cli, d.path(), false, &never, Duration::from_secs(20)).unwrap();
        assert_eq!(std::fs::read_to_string(d.path().join("env")).unwrap(), "NO_BROWSER= GCA=\n");
    }

    #[test]
    fn a_second_consent_question_means_the_login_failed_and_stops_the_cli() {
        let d = dir();
        // ผู้ใช้ปิดหน้าล็อกอิน: CLI ถามซ้ำแล้วค้าง (stdin ปิดแล้ว ไม่มีคำตอบ)
        let cli = fake(d.path(), &format!("{ASK}\n{ASK}\nsleep 60"));
        let never = AtomicBool::new(false);
        let started = Instant::now();
        let err = sign_in(&cli, d.path(), true, &never, Duration::from_secs(30)).unwrap_err();
        assert!(err.contains("ยังล็อกอินไม่สำเร็จ"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(10), "หยุดทันทีที่เห็นคำถามครั้งที่สอง: {:?}", started.elapsed());
    }

    #[test]
    fn cancel_and_timeout_stop_a_cli_that_waits_for_the_browser() {
        let d = dir();
        let cli = fake(d.path(), &format!("{ASK}\nsleep 60"));
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            flag.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        assert_eq!(sign_in(&cli, d.path(), true, &cancel, Duration::from_secs(30)).unwrap_err(), "หยุดแล้ว");
        assert!(started.elapsed() < Duration::from_secs(10));
        stopper.join().unwrap();

        let never = AtomicBool::new(false);
        let err = sign_in(&cli, d.path(), true, &never, Duration::from_millis(500)).unwrap_err();
        assert!(err.contains("นานเกิน"), "{err}");
    }

    #[test]
    fn a_failing_cli_reports_its_last_line_without_screen_codes() {
        let d = dir();
        let cli = fake(
            d.path(),
            &format!("{ASK}\nprintf '\\033[31mFailed to authenticate with user code.\\033[0m\\n' >&2\nexit 41"),
        );
        let never = AtomicBool::new(false);
        let err = sign_in(&cli, d.path(), true, &never, Duration::from_secs(20)).unwrap_err();
        assert_eq!(err, "ล็อกอิน Gemini ไม่สำเร็จ (Failed to authenticate with user code.)");
    }
}
