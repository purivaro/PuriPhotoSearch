//! ไฟล์ HEIC/HEIF (iPhone และกล้องที่บันทึก HEIF) — DECISIONS ข้อ 106
//! ถอดด้วย crate `heifer` (pure Rust) จึงได้ผลเดียวกันบน macOS และ Windows โดยไม่ต้องลงตัวถอดรหัสของระบบ
//!
//! ภาพที่ได้ตั้งตรงแล้ว (ตัวถอดหมุนตามที่ไฟล์กำหนด) และเป็น sRGB เหมือนภาพที่ล้างจาก RAW: iPhone บันทึกเป็น Display P3
//! ถ้าไม่แปลง ภาพย่อ ภาพที่แต่ง และไฟล์ที่ส่งออกจะสีไม่ตรงกัน

use crate::error::{AppError, Result};
use crate::media::{self, ExifInfo};
use image::DynamicImage;
use std::path::Path;

/// `hif` = ไฟล์ HEIF ของกล้อง Sony และ Canon
pub const EXTS: &[&str] = &["heic", "heif", "hif"];

const MAX_PIXELS: u64 = 250_000_000;
const MAX_MEMORY: u64 = 2 * 1024 * 1024 * 1024;

pub fn is_heic_path(path: &Path) -> bool {
    path.extension().is_some_and(|e| EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// bytes เป็นภาพ HEIF ที่บีบแบบ HEVC หรือไม่ ดูจากกล่อง `ftyp` ต้นไฟล์ — วิดีโอ (MP4/MOV), CR3 และ AVIF ไม่ใช่
pub fn is_heic_bytes(bytes: &[u8]) -> bool {
    if bytes.get(4..8) != Some(b"ftyp".as_slice()) {
        return false;
    }
    let size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let Some(body) = bytes.get(8..size.clamp(12, 512).min(bytes.len())) else { return false };
    // ยี่ห้อหลัก 4 ไบต์ · เลขรุ่น 4 ไบต์ · ยี่ห้อที่เข้ากันได้ตัวละ 4 ไบต์
    let brands = || body.as_chunks::<4>().0.iter().enumerate().filter(|(i, _)| *i != 1).map(|(_, b)| b);
    brands().any(|b| matches!(b, b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1"))
        && !brands().any(|b| matches!(b, b"avif" | b"avis"))
}

fn heic_error(e: heifer::Error) -> AppError {
    match e {
        heifer::Error::Unsupported(_) => AppError::new("UNSUPPORTED_FORMAT", format!("ไฟล์ HEIC แบบนี้ยังเปิดไม่ได้ ({e})")),
        heifer::Error::LimitExceeded(_) => AppError::new("DECODE_FAILED", "รูปมีจำนวนพิกเซลมากเกินกว่าที่แอปรองรับ"),
        _ => AppError::new("DECODE_FAILED", format!("เปิดไฟล์รูปนี้ไม่ได้ ไฟล์อาจเสียหาย ({e})")),
    }
}

/// ขนาดภาพที่ตั้งตรงแล้ว (ไม่ถอดรหัสภาพ)
pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    heifer::read_info(bytes).ok().map(|i| (i.width, i.height))
}

/// ข้อมูล EXIF แบบ TIFF ที่ฝังในไฟล์
pub(crate) fn exif_tiff(bytes: &[u8]) -> Option<Vec<u8>> {
    heifer::read_metadata(bytes).ok()?.exif
}

/// วันถ่ายจาก EXIF · orientation เป็น 1 เสมอ: ค่าใน EXIF (iPhone เขียน 6 หรือ 3) บอกการหมุนที่ตัวถอดทำให้แล้ว ใช้อีกจะหมุนซ้ำ
pub(crate) fn exif(bytes: &[u8]) -> ExifInfo {
    let tiff = exif_tiff(bytes).and_then(|tiff| exif::Reader::new().read_raw(tiff).ok());
    ExifInfo { orientation: 1, ..tiff.map(|e| media::exif_info(&e)).unwrap_or_default() }
}

/// ภาพเต็มขนาด ตั้งตรง sRGB · ส่วนโปร่งใส (มีน้อยมาก เช่น sticker) ยังเก็บไว้แบบเดียวกับ PNG
pub fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    let options = heifer::Options::new()
        .with_max_pixels(MAX_PIXELS)
        .with_max_memory_bytes(MAX_MEMORY)
        // โปรไฟล์สีแปลก ๆ ที่แปลงเป็น sRGB ไม่ได้: เห็นรูปที่สีเพี้ยนเล็กน้อยดีกว่าเปิดไม่ได้
        .with_fallback_to_coded_color(true);
    let img = heifer::decode_srgb_rgba8(bytes, &options).map_err(heic_error)?;
    let (w, h, has_alpha) = (img.width, img.height, img.has_alpha);
    let rgba =
        image::RgbaImage::from_raw(w, h, img.data).ok_or_else(|| AppError::internal("ขนาดภาพ HEIC ไม่ตรงกับข้อมูล"))?;
    let img = DynamicImage::ImageRgba8(rgba);
    Ok(if has_alpha { img } else { DynamicImage::ImageRgb8(img.into_rgb8()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: &[u8] = include_bytes!("../tests/fixtures/phone.heic");
    const P3: &[u8] = include_bytes!("../tests/fixtures/p3.heic");

    /// สีที่มุมทั้งสี่ (ซ้ายบน ขวาบน ซ้ายล่าง ขวาล่าง) ห่างขอบ 5%
    fn corners(img: &DynamicImage) -> [[u8; 3]; 4] {
        let img = img.to_rgb8();
        let (w, h) = img.dimensions();
        let (x, y) = (w / 20, h / 20);
        [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)].map(|(x, y)| img.get_pixel(x, y).0)
    }

    /// รูปตั้งตรงของ `phone.heic`: แดง เขียว น้ำเงิน เหลือง
    #[track_caller]
    fn upright(img: &DynamicImage) {
        assert!(img.height() > img.width(), "ต้องเป็นแนวตั้ง {}x{}", img.width(), img.height());
        let want = [[208u8, 32, 32], [32, 160, 48], [32, 64, 192], [224, 192, 32]];
        for (got, want) in corners(img).iter().zip(want) {
            assert!(got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 14), "มุมไม่ตรง ได้ {got:?} ควรเป็น {want:?}");
        }
    }

    #[test]
    fn sniffs_heic_by_content() {
        assert!(is_heic_bytes(PHONE));
        assert!(!crate::raw::is_raw_bytes(PHONE));
        let ftyp = |brands: &[u8]| [&(8 + brands.len() as u32).to_be_bytes(), b"ftyp".as_slice(), brands].concat();
        assert!(is_heic_bytes(&ftyp(b"mif1\0\0\0\0mif1heic")));
        assert!(is_heic_bytes(&ftyp(b"heix\0\0\0\0mif1heix")), "10 บิตของกล้อง");
        assert!(!is_heic_bytes(&ftyp(b"avif\0\0\0\0mif1avif")));
        assert!(!is_heic_bytes(&ftyp(b"isom\0\0\0\0isommp41")));
        assert!(!is_heic_bytes(&ftyp(b"qt  \0\0\0\0qt  ")));
        assert!(!is_heic_bytes(&ftyp(b"crx \0\0\0\0crx isom")));
        assert!(!is_heic_bytes(b"\0\0\0\x08ftyp"));
        assert!(!is_heic_bytes(&[0xFF, 0xD8, 0xFF]));
        assert!(!is_heic_bytes(b""));
    }

    /// iPhone เก็บรูปแนวตั้งเป็นแนวนอน พร้อมคำสั่งหมุนสองที่ (ในไฟล์ และ Orientation 6 ใน EXIF) — ต้องหมุนครั้งเดียวทุกทาง
    #[test]
    fn a_phone_photo_is_rotated_once() {
        upright(&decode(PHONE).unwrap());
        assert_eq!(dimensions(PHONE), Some((360, 480)));
        assert_eq!(media::upright_dimensions(PHONE), Some((360, 480)));
        for edge in [100, 480, u32::MAX] {
            upright(&media::decode_upright(PHONE, edge).unwrap());
        }
        let read = media::read_exif(PHONE);
        assert_eq!(read.orientation, 1);
        assert_eq!(read.taken_at_local.as_deref(), Some("2026-12-31T10:20:30"));
        assert_eq!(read.tz_offset.as_deref(), Some("+07:00"));

        let done = media::process(PHONE).unwrap();
        assert_eq!((done.width, done.height), (360, 480));
        upright(&media::decode(&done.thumbnail_jpeg).unwrap());
        upright(&media::decode(&media::thumbnail_only(PHONE, 200).unwrap()).unwrap());
        // ครอปมุมขวาล่าง = สีเหลือง
        let crop = media::decode(&media::face_crop(PHONE, (0.75, 0.8, 0.1, 0.08), false).unwrap()).unwrap().to_rgb8();
        let [r, g, b] = crop.get_pixel(crop.width() / 2, crop.height() / 2).0;
        assert!(r > 200 && g > 170 && b < 60, "ครอปผิดตำแหน่ง {r},{g},{b}");
    }

    #[test]
    fn exported_jpeg_is_upright_and_keeps_the_date() {
        for fit in [
            media::Fit::Original,
            media::Fit::LongEdge(240),
            media::Fit::MaxBytes { edge: u32::MAX, bytes: 300_000 },
            media::Fit::MaxBytes { edge: 240, bytes: 300_000 },
        ] {
            let jpeg = media::export_jpeg(PHONE, fit, None, None).unwrap();
            assert!(jpeg.starts_with(&[0xFF, 0xD8]));
            let info = media::read_exif(&jpeg);
            assert_eq!((info.orientation, info.taken_at_local.as_deref()), (1, Some("2026-12-31T10:20:30")), "{fit:?}");
            upright(&media::decode(&jpeg).unwrap());
        }
        // แต่งแล้วก็เช่นกัน
        let turned = crate::edit::EditSettings { rotate: 90, ..Default::default() };
        let edit = media::ExportEdit { settings: &turned, raw: None };
        let jpeg = media::export_jpeg(PHONE, media::Fit::Original, None, Some(&edit)).unwrap();
        let img = media::decode(&jpeg).unwrap();
        assert_eq!((img.width(), img.height()), (480, 360), "หมุน 90° จากที่ตั้งตรง");
        assert_eq!(media::read_exif(&jpeg).taken_at_local.as_deref(), Some("2026-12-31T10:20:30"));
    }

    /// สีในไฟล์เป็น Display P3: (200, 80, 60) บน P3 = ราว (217, 69, 51) บน sRGB · เทาไม่เปลี่ยน
    /// iPhone บอกใน EXIF ว่าภาพไม่ใช่ sRGB (เป็น Display P3): สำเนาเป็น sRGB แล้วจึงต้องบอกตามจริง
    #[test]
    fn the_copy_says_it_is_srgb() {
        // ช่องค่า ISO ของไฟล์ทดสอบ → ColorSpace 65535 แบบที่ iPhone เขียน
        let (iso, space) = (b"\x88\x27\0\x03\0\0\0\x01\0\x40", b"\xA0\x01\0\x03\0\0\0\x01\xFF\xFF");
        let at = PHONE.windows(iso.len()).position(|w| w == iso).unwrap();
        let mut phone = PHONE.to_vec();
        phone[at..at + space.len()].copy_from_slice(space);
        let color_space = |bytes: &[u8]| {
            let exif = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(bytes)).unwrap();
            exif.get_field(exif::Tag::ColorSpace, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0))
        };
        let jpeg = media::export_jpeg(&phone, media::Fit::Original, None, None).unwrap();
        assert_eq!((color_space(&phone), color_space(&jpeg)), (Some(65535), Some(1)));
        assert!(media::read_exif(&jpeg).taken_at_local.is_some());
    }

    #[test]
    fn colours_become_srgb() {
        let [left, right, ..] = corners(&decode(P3).unwrap());
        for (got, want) in [(left, [217u8, 69, 51]), (right, [128, 128, 128])] {
            assert!(got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 4), "ได้ {got:?} ควรเป็น {want:?}");
        }
    }

    #[test]
    fn a_damaged_file_is_an_error_not_a_crash() {
        for cut in [16, 200, PHONE.len() / 2, PHONE.len() - 40] {
            assert!(decode(&PHONE[..cut]).is_err() || cut == PHONE.len() - 40, "ตัดเหลือ {cut} ไบต์");
        }
        let mut broken = PHONE.to_vec();
        for i in (40..broken.len()).step_by(7) {
            broken[i] ^= 0xA5;
        }
        assert!(media::process(&broken).is_err());
        assert_eq!(media::read_exif(&broken).orientation, 1);
    }
}
