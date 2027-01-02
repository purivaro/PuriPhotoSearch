<img src="src-tauri/icons/128x128@2x.png" width="96" alt="โลโก้ Puri Photo Search">

# Puri Photo Search 2

**หารูปของใครก็ได้ จากทุกกิจกรรม ในไม่กี่วินาที** — AI หาใบหน้าในรูปให้เอง ตั้งชื่อครั้งเดียว ค้นเจอทุกงาน · รูปและข้อมูลอยู่ในเครื่อง ไม่ส่งออกไปไหน

<p align="center">
  <img src="docs/images/readme/person.webp" width="920" alt="หน้าของบุคคลใน Puri Photo Search: รูปทั้งหมดของคนคนเดียวจากทุกกิจกรรม พร้อมตัวกรองกิจกรรมและสถานะการแต่ง">
</p>

## ดาวน์โหลด — รุ่นทดลอง 2.0.0-alpha.26

| ระบบ | ดาวน์โหลด | ควรรู้ก่อนติดตั้ง |
|---|---|---|
| **macOS** 13.4 ขึ้นไป (ชิป Apple และ Intel) | **[⬇ PuriPhotoSearch-mac.dmg](https://github.com/purivaro/PuriPhotoSearch/releases/download/v2.0.0-alpha.26/PuriPhotoSearch-mac.dmg)** (30 MB) | เซ็นและผ่านการตรวจของ Apple แล้ว เปิดติดตั้งได้ตามปกติ |
| **Windows** 10 / 11 (64-bit) | **[⬇ PuriPhotoSearch-windows-setup.exe](https://github.com/purivaro/PuriPhotoSearch/releases/download/v2.0.0-alpha.26/PuriPhotoSearch-windows-setup.exe)** (14 MB) | ยังไม่ได้เซ็นและยังไม่เคยลองบนเครื่องจริง — เมื่อ SmartScreen เตือน กด "More info" แล้ว "Run anyway" |

วิธีติดตั้งอยู่[ด้านล่าง](#ติดตั้ง-macos) · รุ่นอื่นและ `SHA256SUMS.txt` อยู่ที่หน้า [Releases](https://github.com/purivaro/PuriPhotoSearch/releases)

แอป desktop สำหรับคลังภาพกิจกรรม: เพิ่มโฟลเดอร์งานที่มีอยู่แล้วในเครื่อง ตั้งชื่อคนจากใบหน้า ค้นรูปข้ามกิจกรรม แต่งภาพ และส่งออกสำเนา
เปิดได้ทั้ง JPEG, HEIC ของ iPhone, PNG และไฟล์ RAW จากกล้อง (ARW, CR2, CR3, NEF, ORF, RAF, RW2, DNG ฯลฯ)
รูปต้นฉบับอยู่ที่เดิมเสมอ แอปเก็บข้อมูลสำหรับค้นหาไว้แยกต่างหากในเครื่อง ไม่มีบัญชี ไม่มีการส่งข้อมูลออก

เขียนใหม่ด้วย Rust + Tauri 2 + React แทนรุ่น Python (PuriPhotoSearch 1.9.3)

> **สถานะ: รุ่นทดลอง (2.0.0-alpha.26) ยังไม่พร้อมใช้กับงานจริง**
> วิเคราะห์ใบหน้าอัตโนมัติใช้ได้บน Mac ชิป Apple และ Windows 64-bit (กดดาวน์โหลดตัววิเคราะห์ครั้งเดียว ~290 MB) AI จัดรูปให้บุคคลเอง ผู้ใช้แจ้งเฉพาะรูปที่ไม่ใช่
> สิ่งที่ทำแล้ว ทดสอบแล้ว และยังไม่ได้ทำ ดูที่ [docs/IMPLEMENTATION_STATUS.md](docs/IMPLEMENTATION_STATUS.md)

## ภาพหน้าจอ

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/readme/review.webp" alt="หน้าตรวจสอบใบหน้า: AI เสนอว่าใบหน้ากลุ่มนี้เป็นใคร ผู้ใช้ติ๊กแล้วยืนยันทั้งกลุ่ม">
      <b>AI เสนอชื่อ ตรวจแล้วยืนยันทีละกลุ่ม</b><br>
      บอกชื่อไม่กี่รูป แอปตามหารูปที่เหลือของคนนั้นให้ ยืนยันผิดกด “เลิกทำ” ได้
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/readme/viewer.webp" alt="ตัวดูภาพ: กรอบใบหน้าพร้อมชื่อของแต่ละคนบนรูป และรายชื่อคนในรูปด้านขวา">
      <b>รู้ว่าใครอยู่ในรูป</b><br>
      กรอบใบหน้าและชื่อบนรูป แยกชัดว่าใบไหนยืนยันแล้ว ใบไหน AI เสนอ
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/readme/search.webp" alt="หน้าค้นหารูป: กรองด้วยกลุ่มบุคคล พบรูปจากหลายกิจกรรม">
      <b>ค้นข้ามกิจกรรม</b><br>
      ค้นด้วยชื่อคน หลายคนพร้อมกัน กลุ่มบุคคล กิจกรรม ช่วงวันที่ หรือใบหน้าจากภาพตัวอย่าง แล้วส่งออกสำเนาได้ทันที
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/readme/editor.webp" alt="หน้าแต่งภาพ: แถบปรับแสงและสีพร้อมฮิสโตแกรม">
      <b>แต่งภาพในแอป</b><br>
      แสงและสี ฟิลเตอร์ ตัด หมุน ปรับเฉพาะส่วน รีทัช และไฟล์ RAW — ไฟล์ต้นฉบับไม่ถูกแตะ กลับเป็นภาพเดิมได้ทุกเมื่อ
    </td>
  </tr>
</table>

<sub>คนในภาพตัวอย่างเป็นบุคคลสมมติ รูปสร้างด้วย AI เพื่อสาธิตเท่านั้น</sub>

## ติดตั้ง (macOS)

1. ดาวน์โหลด `PuriPhotoSearch-mac.dmg` จากลิงก์ด้านบน
2. เปิดไฟล์ แล้วลาก **Puri Photo Search** ไปไว้ใน Applications
3. เปิดแอปได้ตามปกติ — ตัวติดตั้งเซ็นด้วย Developer ID และผ่านการ notarize ของ Apple แล้ว จึงไม่ต้องปลดล็อกใน System Settings

ต้องการ macOS 13.4 ขึ้นไป (ข้อกำหนดของตัววิเคราะห์ใบหน้า; รุ่น 2.0.0-alpha.1 ใช้กับ macOS 12 ได้)
ไฟล์เป็น universal (Apple Silicon + Intel — บน Intel ไม่มีการวิเคราะห์ใบหน้าอัตโนมัติ) **ทดสอบจริงเฉพาะ macOS 26.7 และ 27.3 บน Apple Silicon**
ไม่ต้องติดตั้ง Python, Node หรือ Rust ตรวจไฟล์ที่ดาวน์โหลดได้ด้วย `shasum -a 256 PuriPhotoSearch-mac.dmg` เทียบกับ `SHA256SUMS.txt`

รุ่นนี้เป็นคนละแอปกับ PuriPhotoSearch 1.x (Python): ติดตั้งคู่กันได้ และไม่แตะข้อมูลของรุ่นเดิม
ถ้าเครื่องมีข้อมูลของรุ่น 1.x (macOS) แอปจะเสนอให้นำรายชื่อบุคคลเข้าตอนเปิดครั้งแรก พร้อมกับเสนอดาวน์โหลดตัววิเคราะห์ใบหน้า

## อัปเดต

ตั้งแต่รุ่น 2.0.0-alpha.4 แอป**อัปเดตตัวเองได้**: ตอนเปิดแอป (และทุก 6 ชั่วโมงถ้าเปิดค้างไว้) แอปถาม GitHub ว่ามีรุ่นใหม่ไหม
ถ้ามีจะดาวน์โหลดไว้เบื้องหลัง ตรวจลายเซ็น แล้วขึ้นปุ่ม **"มีรุ่นใหม่พร้อมติดตั้ง"** ที่เมนูซ้าย กดแล้วแอปปิด ติดตั้ง และเปิดใหม่เอง
คลัง ชื่อบุคคล และรูปต้นฉบับไม่ถูกแตะ งานเบื้องหลังที่ค้างทำต่อเองหลังเปิดใหม่ ปิดการตรวจอัตโนมัติหรือสั่งตรวจเองได้ที่ ตั้งค่า → ทั่วไป → อัปเดตแอป

- **รุ่น 2.0.0-alpha.3 และเก่ากว่ายังไม่มีตัวอัปเดต** ต้องดาวน์โหลดตัวติดตั้งรุ่นใหม่มาติดตั้งทับเองหนึ่งครั้ง (คลังเดิมใช้ต่อได้)
- บน macOS แอปต้องอยู่ในโฟลเดอร์ Applications (เปิดจากไฟล์ `.dmg` โดยตรงจะอัปเดตไม่ได้ แอปจะบอกเอง)
- การถามหารุ่นใหม่ไม่ส่งรูป ชื่อบุคคล หรือข้อมูลในคลังออกไป — แอปอ่านไฟล์ `latest.json` หนึ่งไฟล์จาก GitHub เท่านั้น
- macOS: แอป 2.0.0-alpha.25 ตัวที่เผยแพร่อัปเดตตัวเองเป็น 2.0.0-alpha.26 ได้จริง (ทดสอบ 2 ม.ค. 2570) · ก่อนหน้านั้น: แอป 2.0.0-alpha.24 อัปเดตตัวเองเป็น 2.0.0-alpha.25 (ทดสอบ 1 ม.ค. 2570) แอป 2.0.0-alpha.23 อัปเดตตัวเองเป็น 2.0.0-alpha.24 (ทดสอบ 28 ธ.ค. 2569) แอป 2.0.0-alpha.22 อัปเดตตัวเองเป็น 2.0.0-alpha.23 แอป 2.0.0-alpha.21 อัปเดตตัวเองเป็น 2.0.0-alpha.22 และแอป 2.0.0-alpha.20 กับ 2.0.0-alpha.19 อัปเดตตัวเองเป็น 2.0.0-alpha.21 ได้จริง (ทดสอบ 16 ธ.ค. 2569) · ช่วง 2.0.0-alpha.19 → 2.0.0-alpha.20 ไม่ได้ทดสอบด้วยแอปตัวที่เผยแพร่ และทดสอบย้อนหลังไม่ได้แล้ว (แอปที่เผยแพร่ไปรุ่นล่าสุดเสมอ) · ก่อนหน้านั้น: แอป 2.0.0-alpha.18 และ 2.0.0-alpha.17 อัปเดตตัวเองเป็น 2.0.0-alpha.19 ได้จริง (ทดสอบ 16 ธ.ค. 2569; ก่อนหน้านั้นทุกช่วงตั้งแต่ alpha.4 ถึง alpha.17 ผ่านเช่นกัน ยกเว้นช่วง alpha.17 → alpha.18 ที่ไม่ได้ทดสอบด้วยแอปตัวที่เผยแพร่ก่อนรุ่น alpha.19 ออก) — ทดสอบกับคลังว่าง ถ้ากดอัปเดตแล้วไม่สำเร็จ ให้ดาวน์โหลดตัวติดตั้งจากหน้านี้มาติดตั้งทับ (คลังเดิมใช้ต่อได้)
- **Windows: การอัปเดตในแอปผ่านการทดสอบบนเครื่องของ GitHub เท่านั้น ยังไม่เคยเกิดบนเครื่องจริง** — ถ้ากดแล้วไม่สำเร็จ ให้ดาวน์โหลดตัวติดตั้งจากหน้านี้มาติดตั้งทับ

## ติดตั้ง (Windows) — ยังไม่เคยลองบนเครื่องจริง

ตั้งแต่รุ่น 2.0.0-alpha.3 มี `PuriPhotoSearch-windows-setup.exe` (ลิงก์ด้านบน) สำหรับ Windows 10 รุ่น 1803 ขึ้นไป หรือ Windows 11, 64-bit

1. ดาวน์โหลดแล้วเปิดไฟล์ ตัวติดตั้ง**ไม่ได้เซ็น** (ยังไม่มีใบรับรองของ Windows) SmartScreen จะเตือนว่าไม่รู้จักผู้เผยแพร่ — กด "More info" แล้ว "Run anyway"
2. ติดตั้งเฉพาะผู้ใช้ปัจจุบัน ไม่ต้องใช้สิทธิ์ผู้ดูแลเครื่อง ถ้าเครื่องยังไม่มี WebView2 ตัวติดตั้งจะดาวน์โหลดให้

**หลักฐานทั้งหมดของรุ่น Windows มาจากเครื่อง runner ของ GitHub** (Windows Server 2025): เทสต์ Rust ทั้งชุด, เส้นทางหลักในหน้าต่าง WebView2 จริง
และตัววิเคราะห์ใบหน้ากับโมเดลจริง ยังไม่มีใครติดตั้งและใช้บนเครื่อง Windows จริง — รายละเอียดใน [docs/TEST_REPORT.md](docs/TEST_REPORT.md)
การนำรายชื่อจากรุ่น Python เข้ายังใช้ได้เฉพาะ macOS (ไม่ทราบตำแหน่งข้อมูลของรุ่นเดิมบน Windows)

## เอกสาร

| ไฟล์ | เนื้อหา |
|---|---|
| [docs/IMPLEMENTATION_STATUS.md](docs/IMPLEMENTATION_STATUS.md) | หน้าจอ S01–S22 และข้อกำหนด → ทำแล้ว / บางส่วน / ยังไม่ทำ พร้อมหลักฐาน |
| [docs/TEST_REPORT.md](docs/TEST_REPORT.md) | สิ่งที่รันจริง ผล และสิ่งที่ยังไม่ได้รัน |
| [docs/LEGACY_AUDIT.md](docs/LEGACY_AUDIT.md) | ผลตรวจรุ่น Python และฐานข้อมูลเดิม |
| [docs/DECISIONS.md](docs/DECISIONS.md) | การตัดสินใจด้านสถาปัตยกรรมและเหตุผล |
| [docs/DATA_MODEL.md](docs/DATA_MODEL.md) | schema, กติกาข้อมูล, ตำแหน่งข้อมูลจริง |
| [docs/MIGRATION.md](docs/MIGRATION.md) | แผนย้ายข้อมูลจากรุ่น Python (ตอนนี้ทำได้แค่ตรวจแบบอ่านอย่างเดียว) |
| [AGENTS.md](AGENTS.md) | กติกาสำหรับผู้พัฒนา |

ไฟล์ RAW อ่านด้วย [rawler](https://github.com/dnglab/dnglab) (สัญญาอนุญาต LGPL-2.1) ซึ่งลิงก์อยู่ในตัวแอป — source ของแอปทั้งหมดอยู่ใน repo นี้
จึงสร้างแอปใหม่กับ rawler ที่แก้เองได้ (`crates/core/Cargo.toml`) · โมเดลใบหน้า InsightFace `buffalo_l` ใช้ได้เฉพาะงานที่ไม่ใช่เชิงพาณิชย์และไม่อยู่ในตัวติดตั้ง

## สิ่งที่ต้องมีเพื่อพัฒนา

- macOS (ทดสอบบน macOS 26.7, Apple Silicon เท่านั้น) พร้อม Xcode Command Line Tools — หรือ Windows พร้อม Visual Studio Build Tools (build และทดสอบผ่าน CI เท่านั้น)
- Rust stable ≥ 1.89 (ทดสอบด้วย 1.99.1) — เครื่องนี้ติดตั้ง rustup ผ่าน Homebrew จึงต้อง
  `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`
- Node ≥ 22 และ pnpm 10

ผู้ใช้ปลายทางไม่ต้องติดตั้งสิ่งเหล่านี้

## รัน

```sh
pnpm install
pnpm tauri dev                 # แอปจริง ใช้คลังจริงของเครื่อง
PURI_DATA_DIR=/tmp/puri-test pnpm tauri dev   # แอปจริง กับคลังทิ้งได้ (debug build เท่านั้น)
```

พัฒนา UI ในเบราว์เซอร์กับ Rust จริง (ไม่มี mock data):

```sh
cargo run -p puri-devbridge    # http://127.0.0.1:1421 — คลังทดสอบที่ target/dev-library
pnpm dev                       # http://localhost:1420
```

โฟลเดอร์รูปทดสอบ (รูปที่สร้างขึ้น มีงานลงวันที่ รูปแนวตั้ง ไฟล์เสีย และไฟล์ที่ยังไม่รองรับ):

```sh
cargo run -p puri-core --example make_fixtures -- /tmp/puri-photos
```

## ทดสอบ

```sh
pnpm check                     # typecheck + vitest + cargo fmt --check + clippy -D warnings + cargo test
e2e/run.sh                     # เส้นทางหลักในหน้าต่างแอปจริง (ต้องมี desktop session)
e2e/setup.sh                   # หน้าต่าง "เตรียมแอปให้พร้อมใช้" ตอนเปิดครั้งแรก กับฐานรุ่น Python จำลอง (macOS)
e2e/update.sh                  # แอปจริงอัปเดตตัวเองจากรุ่นปัจจุบันเป็นรุ่นทดสอบ (build สองรอบ หลายนาที; Windows รันใน workflow Release เท่านั้น)
LIVE=1 e2e/update.sh           # หลังออกรุ่น: แอปรุ่นเก่าอัปเดตตัวเองจาก GitHub จริงเป็นรุ่นที่เพิ่งเผยแพร่ (macOS, ออกเครือข่าย)
e2e/update-published.sh        # หลังออกรุ่น: แอปรุ่นก่อนหน้าตัวที่เผยแพร่จริงอัปเดตตัวเองเป็นรุ่นล่าสุด (macOS, ต้องได้สิทธิ์ Accessibility)
```

## สร้างตัวติดตั้ง

```sh
APPLE_SIGNING_IDENTITY="Developer ID Application: …" PURI_NOTARY_PROFILE=<โปรไฟล์ของ notarytool> scripts/release-mac.sh
```

ได้ `target/release-download/PuriPhotoSearch-mac.dmg` (universal, เซ็น + notarize + staple) และ `SHA256SUMS.txt`
ใบรับรองและรหัสอยู่ใน keychain ของเครื่องที่ build สคริปต์ไม่อ่านหรือเขียนความลับ

ให้ GitHub Actions ทำแทน: เจ้าของใบรับรองรัน `scripts/setup-release-secrets.sh` หนึ่งครั้ง (ส่งใบรับรองและรหัส notarize ขึ้นเป็น secret ของ repo)
จากนั้น push tag `v*` แล้ว workflow `Release` จะ build + เซ็น + notarize และแนบตัวติดตั้งกับ release ให้ ถ้ายังไม่มี secret ของ Apple
workflow จะได้แอปที่เซ็นแบบ ad-hoc เท่านั้น ซึ่งเครื่องอื่นเปิดตามปกติไม่ได้ (รอบซ้อมแบบ `workflow_dispatch` เท่านั้น — tag ที่ไม่มีกุญแจของตัวอัปเดตถูกปฏิเสธ)

### ออกรุ่นใหม่ (ให้แอปที่ติดตั้งแล้วอัปเดตตาม)

1. PR ปรับเลขรุ่นให้ตรงกันสามที่ (`Cargo.toml` ของ workspace, `src-tauri/tauri.conf.json`, `package.json`) และแก้ลิงก์ดาวน์โหลดบนสุดของไฟล์นี้
   พร้อมเขียน `docs/release-notes/<เลขรุ่น>.md` — ข้อความ "มีอะไรใหม่" ที่แอปแสดงในกล่องยืนยันก่อนอัปเดต
   (ข้อความธรรมดา ภาษาไทย บรรทัดละเรื่อง ไม่ใช่ Markdown; ไม่มีไฟล์ = แอปไม่แสดงส่วนนี้)
2. merge แล้ว push tag `v<เลขรุ่น>` — tag ที่ไม่ตรงกับเลขรุ่นใน `tauri.conf.json` ถูกปฏิเสธ
3. workflow `Release` สร้างตัวติดตั้ง + ไฟล์อัปเดตที่เซ็นด้วยกุญแจของตัวอัปเดต แนบกับ release แล้วเขียน `latest.json` ลง branch `updates`
   แอปที่ติดตั้งแล้วอ่านไฟล์นั้น (`raw.githubusercontent.com/…/updates/latest.json`) และเห็นรุ่นใหม่ภายในไม่กี่นาที
4. แก้ข้อความประกาศของ release (workflow ใส่รายการ PR ภาษาอังกฤษให้ก่อน) แล้วรัน `e2e/update-published.sh` ยืนยันว่าแอปรุ่นก่อนหน้าตัวที่เผยแพร่
   อัปเดตตัวเองมาเป็นรุ่นนี้ได้จริง (ถ้าเครื่องไม่ได้ให้สิทธิ์ Accessibility ใช้ `LIVE=1 e2e/update.sh` ซึ่งพิสูจน์ได้ทุกอย่างยกเว้นฝั่งแอปรุ่นเก่า)

**กุญแจของตัวอัปเดต** (คนละเรื่องกับใบรับรองของ Apple) อยู่ที่ `~/.config/puriphotosearch/updater.key` บน Mac ของเจ้าของ workflow ใช้ผ่าน secret
`TAURI_SIGNING_PRIVATE_KEY` ที่เจ้าของตั้งเองจากไฟล์นั้น (`gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.config/puriphotosearch/updater.key`
หรือ `scripts/setup-release-secrets.sh`); กุญแจสาธารณะคู่กันฝังอยู่ใน `src-tauri/tauri.conf.json` แอปติดตั้งเฉพาะไฟล์ที่ตรวจกับกุญแจสาธารณะนั้นผ่าน
**ไฟล์กุญแจมีที่เดียวและอ่านกลับจาก GitHub ไม่ได้ — ทำหายแล้วแอปที่แจกไปจะอัปเดตเองไม่ได้อีก ควรสำรองไว้นอกเครื่อง**

ถอนรุ่นที่มีปัญหา: แก้ `latest.json` บน branch `updates` ให้กลับเป็นของรุ่นก่อน (ทุก release แนบ `latest.json` ของตัวเองไว้) แอปที่ยังไม่ได้อัปเดตจะไม่ถูกชวนอีก
ส่วนเครื่องที่อัปเดตไปแล้วไม่ถอยกลับเอง ต้องออกรุ่นแก้ที่เลขสูงกว่า

ลิงก์ดาวน์โหลดบนสุดของไฟล์นี้ชี้ไปที่ tag ของรุ่นล่าสุดโดยตรง (ทุกรุ่นยังเป็น pre-release ลิงก์ `releases/latest` ของ GitHub จึงใช้ไม่ได้) — **แก้เลขรุ่นในลิงก์ทุกครั้งที่ออกรุ่นใหม่**

## ข้อมูลอยู่ที่ไหน

| อะไร | ตำแหน่ง |
|---|---|
| คลัง (ชื่อคน, คำยืนยัน, กิจกรรม) | `~/Library/Application Support/com.purivaro.puriphotosearch2/library/` |
| ภาพย่อและครอปใบหน้า (ลบได้ สร้างใหม่ได้) | `~/Library/Caches/com.purivaro.puriphotosearch2/` |
| คลัง / ภาพย่อ บน Windows | `%APPDATA%\com.purivaro.puriphotosearch2\library\` / `%LOCALAPPDATA%\com.purivaro.puriphotosearch2\` |
| รูปต้นฉบับ | โฟลเดอร์เดิมของผู้ใช้ — แอปอ่านอย่างเดียว |
| ข้อมูลของรุ่น Python | `~/Library/Application Support/PuriPhotoSearch/` — รุ่นนี้ไม่เขียนลงที่นี่ |

สำรองและกู้คืนคลังได้ที่ ตั้งค่า → คลังข้อมูลและสำรอง แอปสำรองให้เองวันละครั้งด้วย (เก็บในโฟลเดอร์คลัง) — ชุดสำรองไม่รวมไฟล์รูปต้นฉบับ รายละเอียดใน [docs/DATA_MODEL.md](docs/DATA_MODEL.md)

## โครง

```
crates/core      กติกาข้อมูลทั้งหมด (ไม่ขึ้นกับ Tauri) + เทสต์กับไฟล์จริง
crates/devbridge เครื่องมือพัฒนา: คำสั่งชุดเดียวกันผ่าน HTTP ในเครื่อง
crates/faces     ตัววิเคราะห์ใบหน้า (ONNX Runtime + โมเดล buffalo_l ที่แอปดาวน์โหลดเอง)
src-tauri        เปลือก Tauri: ลงทะเบียนคำสั่ง, protocol puri://, native picker
src              React UI
e2e              ทดสอบแอปจริงด้วยสคริปต์ที่ฉีดเข้า debug build
```
