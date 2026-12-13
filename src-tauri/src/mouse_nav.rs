//! ปุ่มข้างของเมาส์ (ย้อนกลับ / ไปข้างหน้า) บน macOS
//!
//! WKWebView ส่งปุ่มพวกนี้ให้หน้าเว็บผิดหมายเลข (รายงานเป็นปุ่มกลาง — WebKit bug 280755) หน้าเว็บจึงแยกไม่ออก
//! ที่นี่ดักเหตุการณ์ที่ AppKit ก่อนถึง webview แล้วส่ง `puri:history` ให้หน้าเว็บย้อน history เอง
//! (กติกาเดียวกับปุ่มย้อนกลับบนจอ — src/app/navigation.tsx) · Windows ไม่ต้องทำ: WebView2 ย้อนให้อยู่แล้ว

use block2::RcBlock;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use tauri::{AppHandle, Manager};

// NSEventMask ของ NSEventTypeOtherMouseDown (25) และ NSEventTypeOtherMouseUp (26)
const OTHER_MOUSE_DOWN: u64 = 1 << 25;
const OTHER_MOUSE_UP: u64 = 1 << 26;
// NSEventTypeSwipe (31)
const SWIPE: u64 = 1 << 31;

/// ปุ่มหมายเลข 3 = ย้อนกลับ, 4 = ไปข้างหน้า (0 ซ้าย, 1 ขวา, 2 กลาง)
fn direction(event: *mut AnyObject) -> Option<&'static str> {
    let button: isize = unsafe { msg_send![event, buttonNumber] };
    match button {
        3 => Some("back"),
        4 => Some("forward"),
        _ => None,
    }
}

/// มีหน้าต่างของระบบ (เลือกโฟลเดอร์ ฯลฯ) เปิดทับอยู่: ไม่เปลี่ยนหน้าที่อยู่ข้างใต้
fn system_dialog_open(app: &AppHandle) -> bool {
    unsafe {
        let ns_app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let modal: *mut AnyObject = msg_send![ns_app, modalWindow];
        if !modal.is_null() {
            return true;
        }
        let Some(window) = app.get_webview_window("main").and_then(|w| w.ns_window().ok()) else {
            return false;
        };
        let sheet: *mut AnyObject = msg_send![window.cast::<AnyObject>(), attachedSheet];
        !sheet.is_null()
    }
}

/// การปัดนิ้วไปด้านข้าง (`NSEventTypeSwipe`): ปัดซ้าย `deltaX` เป็นบวก = ย้อนกลับ, ปัดขวา = ไปข้างหน้า (แบบเดียวกับ Safari และ Chrome)
/// ที่มาสองทาง: ปัดสามนิ้วบนแทร็กแพด (เมื่อตั้ง "ปัดระหว่างหน้า" เป็นสามนิ้ว) และ **Logi Options+** ซึ่งแปลงปุ่ม "Back"/"Forward"
/// ของเมาส์ Logitech เป็นการปัดนี้ (ค่าตั้งของมันชื่อ `OSX_GESTURE_BACK`) แทนที่จะส่งปุ่มหมายเลข 3/4
fn swipe_direction(event: *mut AnyObject) -> Option<&'static str> {
    let delta_x: f64 = unsafe { msg_send![event, deltaX] };
    if delta_x > 0.5 {
        Some("back")
    } else if delta_x < -0.5 {
        Some("forward")
    } else {
        None
    }
}

fn send(app: &AppHandle, direction: &str) {
    if system_dialog_open(app) {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.eval(format!("window.dispatchEvent(new CustomEvent('puri:history',{{detail:'{direction}'}}))"));
    }
}

fn monitor(mask: u64, handler: &block2::Block<dyn Fn(*mut AnyObject) -> *mut AnyObject>) {
    let _: *mut AnyObject =
        unsafe { msg_send![class!(NSEvent), addLocalMonitorForEventsMatchingMask: mask, handler: handler] };
}

/// ต้องเรียกบน main thread (ใน `setup`) · ตัวดักอยู่ตลอดอายุของแอป
pub fn install(app: &AppHandle) {
    // กดลง: กลืนไว้ ไม่ให้ webview เห็นเป็นปุ่มกลาง
    monitor(
        OTHER_MOUSE_DOWN,
        &RcBlock::new(|event: *mut AnyObject| -> *mut AnyObject {
            #[cfg(debug_assertions)]
            trace::event("otherMouseDown", event);
            if direction(event).is_some() {
                std::ptr::null_mut()
            } else {
                event
            }
        }),
    );
    // ปล่อย: สั่งย้อน (จังหวะเดียวกับเบราว์เซอร์)
    let handle = app.clone();
    monitor(
        OTHER_MOUSE_UP,
        &RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
            #[cfg(debug_assertions)]
            trace::event("otherMouseUp", event);
            let Some(direction) = direction(event) else {
                return event;
            };
            send(&handle, direction);
            std::ptr::null_mut()
        }),
    );
    let handle = app.clone();
    monitor(
        SWIPE,
        &RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
            #[cfg(debug_assertions)]
            trace::event("swipe", event);
            let Some(direction) = swipe_direction(event) else {
                return event;
            };
            send(&handle, direction);
            std::ptr::null_mut()
        }),
    );
    #[cfg(debug_assertions)]
    trace::install();
}

/// บันทึกเหตุการณ์ที่เข้ามาในแอปทดสอบลงไฟล์ที่ `PURI_EVENT_TRACE` ชี้ (debug build เท่านั้น) — ใช้หาว่าเมาส์/ไดรเวอร์ของผู้ใช้
/// ส่งอะไรมาจริงเมื่อกดปุ่มข้าง · แป้นพิมพ์บันทึกเฉพาะที่กดพร้อม ⌘ หรือ Ctrl (ไม่บันทึกข้อความที่พิมพ์)
#[cfg(debug_assertions)]
mod trace {
    use super::{monitor, AnyObject};
    use block2::RcBlock;
    use objc2::msg_send;
    use std::io::Write;

    fn write(line: String) {
        let Some(path) = std::env::var_os("PURI_EVENT_TRACE") else {
            return;
        };
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }

    pub fn event(kind: &str, event: *mut AnyObject) {
        if std::env::var_os("PURI_EVENT_TRACE").is_none() {
            return;
        }
        let detail = unsafe {
            match kind {
                "otherMouseDown" | "otherMouseUp" => {
                    let button: isize = msg_send![event, buttonNumber];
                    format!("button={button}")
                }
                "swipe" => {
                    let (dx, dy): (f64, f64) = (msg_send![event, deltaX], msg_send![event, deltaY]);
                    format!("deltaX={dx} deltaY={dy}")
                }
                "scroll" => {
                    let (phase, momentum): (usize, usize) = (msg_send![event, phase], msg_send![event, momentumPhase]);
                    // เฉพาะจุดเริ่ม/จบของการเลื่อน ไม่บันทึกทุกเฟรม
                    if phase & (1 | 8 | 16) == 0 && momentum & (1 | 8) == 0 {
                        return;
                    }
                    let dx: f64 = msg_send![event, scrollingDeltaX];
                    format!("phase={phase} momentum={momentum} dx={dx}")
                }
                "keyDown" => {
                    let flags: usize = msg_send![event, modifierFlags];
                    // ⌘ = 1<<20, Ctrl = 1<<18
                    if flags & ((1 << 20) | (1 << 18)) == 0 {
                        return;
                    }
                    let code: u16 = msg_send![event, keyCode];
                    format!("keyCode={code} flags={flags:#x}")
                }
                "systemDefined" => {
                    let subtype: i16 = msg_send![event, subtype];
                    let data: isize = msg_send![event, data1];
                    format!("subtype={subtype} data1={data:#x}")
                }
                _ => String::new(),
            }
        };
        write(format!("{kind} {detail}"));
    }

    pub fn install() {
        if std::env::var_os("PURI_EVENT_TRACE").is_none() {
            return;
        }
        write("— เริ่มบันทึก —".to_string());
        // (ชนิดของ NSEvent, ชื่อ) — ปุ่มเมาส์อื่นและการปัดบันทึกในตัวดักของมันเอง
        for (kind, name) in [
            (10u32, "keyDown"),
            (14, "systemDefined"),
            (18, "rotate"),
            (19, "beginGesture"),
            (20, "endGesture"),
            (22, "scroll"),
            (29, "gesture"),
            (30, "magnify"),
            (32, "smartMagnify"),
        ] {
            monitor(
                1 << kind,
                &RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
                    self::event(name, event);
                    event
                }),
            );
        }
    }
}

/// เทสต์ end-to-end: ใส่เหตุการณ์ "กดแล้วปล่อยปุ่มข้างของเมาส์" ลงคิวของแอปเอง (ไม่แตะเมาส์จริงและแอปอื่น)
/// ทดสอบได้ตั้งแต่ AppKit ส่งเหตุการณ์ → ตัวดัก → หน้าเว็บ แต่ไม่ได้ทดสอบว่าเมาส์/ไดรเวอร์ส่งปุ่มหมายเลขนี้จริง
#[cfg(debug_assertions)]
pub fn post_for_test(button: u32) {
    use objc2::encode::{Encoding, RefEncode};
    use std::ffi::c_void;

    #[repr(C)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    struct CGEvent {
        _opaque: [u8; 0],
    }
    unsafe impl RefEncode for CGEvent {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventCreateMouseEvent(source: *const c_void, kind: u32, position: CGPoint, button: u32) -> *mut CGEvent;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(object: *const c_void);
    }
    unsafe {
        let ns_app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        // kCGEventOtherMouseDown = 25, kCGEventOtherMouseUp = 26
        for kind in [25u32, 26] {
            let cg = CGEventCreateMouseEvent(std::ptr::null(), kind, CGPoint { x: 0.0, y: 0.0 }, button);
            if cg.is_null() {
                continue;
            }
            let event: *mut AnyObject = msg_send![class!(NSEvent), eventWithCGEvent: cg];
            if !event.is_null() {
                let _: () = msg_send![ns_app, postEvent: event, atStart: false];
            }
            CFRelease(cg.cast());
        }
    }
}
