//! สมดุลแสงขาวที่เก็บแบบเข้ารหัสในไฟล์ ARW (DECISIONS ข้อ 77): ไฟล์แบบลดขนาด (Lossless Compressed M/S) กล้องคูณสมดุลแสงขาว
//! **แบบอัตโนมัติ** มาในข้อมูลภาพแล้ว ไม่ใช่ค่าที่ช่างภาพตั้งไว้ — วัดกับภาพที่ส่งออกจาก Lightroom แล้วสีคลาดตามอัตราส่วนของ
//! สองค่านี้ทุกรูป จึงต้องอ่านทั้งสองค่ามาแก้กลับ

use crate::lens::Tiff;

/// ตัวคูณสมดุลแสงขาว (แดง เขียว น้ำเงิน เทียบกับเขียว)
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct WhiteBalance {
    /// แบบอัตโนมัติ
    pub auto: [f32; 3],
    /// ที่ตั้งไว้ตอนถ่าย
    pub shot: [f32; 3],
}

/// ส่วนที่เข้ารหัส: ตำแหน่ง ความยาว กุญแจ (ในส่วนข้อมูลเฉพาะของผู้ผลิต)
const PRIVATE: u16 = 0xC634;
const OFFSET: u16 = 0x7200;
const LENGTH: u16 = 0x7201;
const KEY: u16 = 0x7221;
/// ในส่วนที่ถอดแล้ว: ค่า RGGB
const AUTO: u16 = 0x7312;
const SHOT: u16 = 0x7313;

pub(crate) fn white_balance(bytes: &[u8]) -> Option<WhiteBalance> {
    let (file, _) = Tiff::new(bytes)?;
    let private = file.u32(file.entry(file.first_ifd()?, PRIVATE)?.2)? as usize;
    let value = |tag: u16| file.u32(file.entry(private, tag)?.2);
    let start = value(OFFSET)? as usize;
    let hidden = bytes.get(start..start.checked_add(value(LENGTH)? as usize)?)?;
    let plain = decrypt(hidden, value(KEY)?);
    let table = Tiff { bytes: &plain, le: true };
    let levels = |tag: u16| -> Option<[f32; 3]> {
        // ค่า 16 บิต 4 ตัว = 8 ไบต์ จึงเก็บเป็นตำแหน่ง ซึ่งนับจากต้นไฟล์ (ไฟล์จริงเป็นชนิด 8 = มีเครื่องหมาย)
        let (typ, n, at) = table.entry(0, tag)?;
        let at = at.checked_sub(start).filter(|_| matches!(typ, 3 | 8) && n == 4)?;
        let v = |i: usize| table.u16(at + i * 2).filter(|v| *v > 0).map(f32::from);
        let green = v(1)?;
        Some([v(0)? / green, 1.0, v(3)? / green])
    };
    Some(WhiteBalance { auto: levels(AUTO)?, shot: levels(SHOT)? })
}

/// ลำดับตัวเลขที่สร้างจากกุญแจ XOR กับข้อมูลทีละ 32 บิต (เข้ารหัสและถอดเป็นการคำนวณเดียวกัน)
fn decrypt(data: &[u8], key: u32) -> Vec<u8> {
    let mut pad = [0u32; 128];
    let mut k = key;
    for p in &mut pad[..4] {
        k = k.wrapping_mul(48_828_125).wrapping_add(1);
        *p = k;
    }
    pad[3] = (pad[3] << 1) | ((pad[0] ^ pad[2]) >> 31);
    for i in 4..127 {
        pad[i] = ((pad[i - 4] ^ pad[i - 2]) << 1) | ((pad[i - 3] ^ pad[i - 1]) >> 31);
    }
    let mut out = Vec::with_capacity(data.len());
    for (i, word) in data.as_chunks::<4>().0.iter().enumerate() {
        let p = i + 127;
        pad[p & 127] = pad[(p + 1) & 127] ^ pad[(p + 65) & 127];
        // ลำดับตัวเลขเป็น big-endian ตามไบต์ในไฟล์
        out.extend(word.iter().zip(pad[p & 127].to_be_bytes()).map(|(a, b)| a ^ b));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ifd(entries: &[(u16, u16, u32, u32)]) -> Vec<u8> {
        let mut out = (entries.len() as u16).to_le_bytes().to_vec();
        for (tag, typ, n, value) in entries {
            out.extend([tag.to_le_bytes(), typ.to_le_bytes()].concat());
            out.extend([n.to_le_bytes(), value.to_le_bytes()].concat());
        }
        out.extend([0; 4]);
        out
    }

    /// โครงของไฟล์ ARW: ส่วนหัว → ข้อมูลเฉพาะของ Sony → ส่วนที่เข้ารหัส
    fn arw(auto: [u16; 4], shot: [u16; 4], key: u32) -> Vec<u8> {
        let private_at = 8 + ifd(&[(0, 0, 0, 0)]).len();
        let start = private_at + ifd(&[(0, 0, 0, 0); 3]).len();
        let values = ifd(&[(0, 0, 0, 0); 2]).len();
        let mut plain = ifd(&[(AUTO, 8, 4, (start + values) as u32), (SHOT, 8, 4, (start + values + 8) as u32)]);
        plain.extend(auto.iter().chain(&shot).flat_map(|v| v.to_le_bytes()));
        plain.resize(plain.len().next_multiple_of(4), 0);
        let hidden = decrypt(&plain, key);
        let mut out = b"II*\0\x08\0\0\0".to_vec();
        out.extend(ifd(&[(PRIVATE, 1, 4, private_at as u32)]));
        out.extend(ifd(&[(OFFSET, 4, 1, start as u32), (LENGTH, 4, 1, hidden.len() as u32), (KEY, 7, 4, key)]));
        out.extend(hidden);
        out
    }

    #[test]
    fn reads_both_white_balances_and_refuses_damaged_files() {
        let file = arw([2400, 1024, 1024, 1744], [2576, 1024, 1024, 1615], 0x1234_5678);
        let found = white_balance(&file).unwrap();
        assert_eq!(found.auto, [2400.0 / 1024.0, 1.0, 1744.0 / 1024.0]);
        assert_eq!(found.shot, [2576.0 / 1024.0, 1.0, 1615.0 / 1024.0]);
        for cut in (0..file.len()).step_by(3) {
            assert_eq!(white_balance(&file[..cut]), None, "ไฟล์ขาดที่ {cut}");
        }
        assert_eq!(white_balance(&arw([0; 4], [2576, 1024, 1024, 1615], 7)), None, "ค่า 0 ใช้หารไม่ได้");
        assert_eq!(white_balance(b"not a tiff"), None);
    }
}
