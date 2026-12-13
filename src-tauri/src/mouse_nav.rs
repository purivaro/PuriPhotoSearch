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

/// ต้องเรียกบน main thread (ใน `setup`) · ตัวดักอยู่ตลอดอายุของแอป
pub fn install(app: &AppHandle) {
    // กดลง: กลืนไว้ ไม่ให้ webview เห็นเป็นปุ่มกลาง
    let down = RcBlock::new(|event: *mut AnyObject| -> *mut AnyObject {
        if direction(event).is_some() {
            std::ptr::null_mut()
        } else {
            event
        }
    });
    // ปล่อย: สั่งย้อน (จังหวะเดียวกับเบราว์เซอร์)
    let app = app.clone();
    let up = RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
        let Some(direction) = direction(event) else {
            return event;
        };
        if !system_dialog_open(&app) {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window
                    .eval(format!("window.dispatchEvent(new CustomEvent('puri:history',{{detail:'{direction}'}}))"));
            }
        }
        std::ptr::null_mut()
    });
    unsafe {
        let _: *mut AnyObject =
            msg_send![class!(NSEvent), addLocalMonitorForEventsMatchingMask: OTHER_MOUSE_DOWN, handler: &*down];
        let _: *mut AnyObject =
            msg_send![class!(NSEvent), addLocalMonitorForEventsMatchingMask: OTHER_MOUSE_UP, handler: &*up];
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
