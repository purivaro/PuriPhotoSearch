// ทดสอบเส้นทางหลักในหน้าต่างจริงของ Puri Photo Search (debug build ฉีดไฟล์นี้หลังหน้าโหลดเสร็จ — ดู e2e/run.sh)
// ทุกขั้นขับผ่าน DOM จริง → IPC จริง → Rust จริง → คลัง SQLite และไฟล์รูปจริงในโฟลเดอร์ชั่วคราว
//   เลือกโฟลเดอร์ → ตรวจรายการ → เพิ่มกิจกรรม → แสดงรูป → ตั้งชื่อบุคคล → ค้นหารูป → เปิดต้นฉบับ → ส่งออกสำเนา → แต่งภาพ + preset
(async () => {
  if (window.__e2eStarted) return;
  window.__e2eStarted = true;
  // หน้าต่างจริงจำค่าที่เลือกไว้ในหน้าต่างส่งออกข้ามรอบ: เริ่มเหมือนเครื่องที่ไม่เคยส่งออก
  const remembered = Object.keys(localStorage).filter((key) => key.startsWith('puriphoto.export'));
  if (remembered.length > 0) {
    remembered.forEach((key) => localStorage.removeItem(key));
    location.reload();
    return;
  }

  const invoke = window.__TAURI_INTERNALS__.invoke;
  // คำสั่งที่ไม่ตอบเลย (เช่น ฝั่ง Rust ล้มกลางคำสั่ง) ต้องทำให้เทสต์ล้มพร้อมชื่อคำสั่ง ไม่ใช่ค้างเงียบ
  const rpc = (cmd, args = {}) =>
    Promise.race([
      invoke(cmd, { args }),
      new Promise((_, reject) => setTimeout(() => reject(new Error(`คำสั่ง ${cmd} ไม่ตอบใน 120 วินาที`)), 120000)),
    ]);
  const PAUSE = 900; // พอให้ตัวรันถ่ายภาพหน้าต่างของแต่ละขั้น
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const log = [];
  // CSP ที่ถูกบล็อกและ error ที่ไม่มีใครจับระหว่างรัน ถือเป็นส่วนของรายงาน
  const problems = [];
  addEventListener('securitypolicyviolation', (e) => problems.push(`csp: ${e.violatedDirective} blocked ${e.blockedURI || 'inline'}`));
  addEventListener('error', (e) => problems.push(`error: ${e.message}`));
  addEventListener('unhandledrejection', (e) => problems.push(`rejection: ${e.reason?.message ?? e.reason}`));

  // เส้นทางการเปลี่ยนหน้าล่าสุด (เวลาเป็น ms นับจากเริ่ม): ขั้นที่ล้มเพราะ "ไปอยู่ผิดหน้า" จะเห็นว่าหน้าเปลี่ยนไปตามลำดับใด
  // popstate = ย้อน/ไปข้างหน้าใน history · poll = hash เปลี่ยนโดยไม่มี popstate (push หรือ replace)
  const started = Date.now();
  const nav = [];
  const noteNav = (how) => {
    if (nav.at(-1)?.endsWith(` ${location.hash}`)) return;
    nav.push(`${Date.now() - started} ${how} idx=${history.state?.idx ?? '-'} ${location.hash}`);
    if (nav.length > 16) nav.shift();
  };
  addEventListener('popstate', () => noteNav('popstate'));
  setInterval(() => noteNav('poll'), 25);

  const report = (stage, extra = {}) => invoke('e2e_report', { text: JSON.stringify({ stage, ...extra, problems, ...(stage === 'FAILED' ? { nav } : {}), log }, null, 1) });
  const stage = async (name, data = {}) => {
    log.push({ stage: name, ...data });
    await report(name);
    await sleep(PAUSE);
  };

  const waitFor = async (fn, what, timeout = 20000) => {
    const end = Date.now() + timeout;
    for (;;) {
      // หน้าใหม่ยังวาดไม่เสร็จ = ยังไม่มี element ให้อ่าน: นับว่ายังไม่พร้อมแล้วรอต่อ ครบเวลาแล้วยังล้มพร้อมเหตุ
      let v = null;
      let why = '';
      try {
        v = await fn();
      } catch (e) {
        why = ` (${e?.message ?? e})`;
      }
      if (v) return v;
      if (Date.now() > end) throw new Error(`รอไม่สำเร็จ: ${what}${why}`);
      await sleep(50);
    }
  };
  const all = (sel, root = document) => [...root.querySelectorAll(sel)];
  const tid = (id, root = document) => root.querySelector(`[data-testid="${id}"]`);
  const tids = (id, root = document) => all(`[data-testid="${id}"]`, root);
  const text = (el) => el.textContent.replace(/\s+/g, ' ').trim();
  const see = (id, what = id, timeout) => waitFor(() => tid(id), what, timeout);
  const click = async (el, what) => {
    if (!el) throw new Error(`ไม่มีสิ่งให้กด: ${what}`);
    el.scrollIntoView({ block: 'nearest' });
    el.click();
    await sleep(80);
  };
  // เมนูของ Radix เปิดด้วย pointerdown ไม่ใช่ click
  const openMenu = async (el, what) => {
    if (!el) throw new Error(`ไม่มีเมนูให้เปิด: ${what}`);
    el.scrollIntoView({ block: 'nearest' });
    el.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, cancelable: true, button: 0, pointerType: 'mouse' }));
    await sleep(80);
  };
  const type = async (el, value) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
    await sleep(60);
  };
  const expect = (cond, message) => {
    if (!cond) throw new Error(`ไม่ตรงที่คาด: ${message}`);
  };
  const jobsIdle = () => waitFor(async () => (await rpc('list_jobs', { activeOnly: true })).length === 0, 'งานเบื้องหลังเสร็จ', 60000);
  const photoCard = (filename) => tids('photo-card').find((c) => tid('photo-card-open', c)?.getAttribute('aria-label')?.includes(filename));

  // ตัวชี้สังเคราะห์ไม่มี pointer จริงให้ capture: WebKit จะโยน NotFoundError — กลืนเฉพาะในเทสต์ ไม่แตะโค้ดของแอป
  const capture = Element.prototype.setPointerCapture;
  Element.prototype.setPointerCapture = function (id) {
    try {
      capture.call(this, id);
    } catch {
      /* synthetic pointer */
    }
  };
  /** ลากกรอบบนภาพ: พิกัดเป็นสัดส่วนของกล่องภาพที่แสดงจริง */
  const drawBox = async (x0, y0, x1, y1) => {
    const stageEl = tid('viewer-stage');
    const box = tid('viewer-image-box').getBoundingClientRect();
    const at = (fx, fy) => ({ clientX: box.left + box.width * fx, clientY: box.top + box.height * fy });
    const fire = (kind, p) =>
      stageEl.dispatchEvent(new PointerEvent(kind, { bubbles: true, cancelable: true, pointerId: 1, pointerType: 'mouse', button: 0, buttons: kind === 'pointerup' ? 0 : 1, ...p }));
    fire('pointerdown', at(x0, y0));
    await sleep(40);
    for (let i = 1; i <= 6; i++) {
      fire('pointermove', at(x0 + ((x1 - x0) * i) / 6, y0 + ((y1 - y0) * i) / 6));
      await sleep(20);
    }
    fire('pointerup', at(x1, y1));
    await sleep(120);
  };
  /** วาดกรอบแล้วตั้งชื่อ: เลือกคนเดิมถ้ามีชื่อนี้ ไม่งั้นสร้างบุคคลใหม่ */
  const labelFace = async (name, [x0, y0, x1, y1]) => {
    const before = tids('face-box').length;
    await click(await see('viewer-add-face'), 'เพิ่มกรอบใบหน้า');
    await drawBox(x0, y0, x1, y1);
    await see('face-draft-box', 'กรอบที่กำลังวาด');
    await type(await see('person-picker-input'), name);
    const choice = await waitFor(
      () => tids('person-picker-option').find((o) => text(o).includes(name)) ?? tid('person-picker-create'),
      `ตัวเลือกบุคคล “${name}”`,
    );
    await click(choice, `เลือกบุคคล ${name}`);
    await waitFor(() => tids('face-box').length === before + 1, `กรอบใบหน้าของ ${name} ถูกบันทึก`);
  };

  try {
    // ── S01: คลังว่าง → หน้าเริ่มต้น
    await waitFor(() => location.hash.startsWith('#/welcome'), 'หน้าเริ่มต้นใช้งาน');
    const caps = await rpc('get_capabilities');
    expect(caps.folderPicker === 'native', 'แอปจริงใช้ native folder picker');
    expect(caps.faceAnalysis.available === false, 'ยังไม่มี AI ต้องรายงานตามจริง');
    await see('welcome-add-folder');
    await stage('welcome');

    // ── S02–S03: เลือกโฟลเดอร์ → ตรวจรายการ
    await click(tid('welcome-add-folder'), 'เพิ่มโฟลเดอร์กิจกรรม');
    await see('import-review', 'หน้าตรวจรายการ', 30000);
    const rows = () => tids('import-draft-row');
    await waitFor(() => rows().length === 4, 'สี่แถว: สามงาน + รูปในโฟลเดอร์แม่');
    const titles = rows().map((r) => tid('import-draft-title', r).value);
    expect(titles.includes('งานอบรม AI') && titles.includes('ต้อนรับคณะญาติโยม') && titles.includes('กิจกรรมจุดประทีป'), `ชื่อที่เสนอ: ${titles}`);
    expect(text(tid('import-review')).includes('พ.ย. 2569'), 'วันที่เสนอจากชื่อโฟลเดอร์ 691118 ใต้ 2569');
    expect(text(tid('import-review')).includes('.webp'), 'รายงานไฟล์ที่ยังไม่รองรับ');
    // ไฟล์ RAW นับแยก มีสวิตช์ "รวมไฟล์ RAW" ปิดไว้ก่อนเพราะโฟลเดอร์มี JPEG ด้วย (DECISIONS ข้อ 25)
    expect(tid('import-include-raw')?.getAttribute('aria-checked') === 'false', 'สวิตช์รวมไฟล์ RAW ปิดไว้ก่อน');
    expect(text(tid('import-review')).includes('รวมไฟล์ RAW (1 ไฟล์)'), 'นับไฟล์ RAW แยก');
    // เครื่องที่ไม่มีตัววิเคราะห์ใบหน้า (e2e ปิดไว้): ไม่มีตัวเลือก "หาคนเลย / แต่งก่อน" มีแต่คำอธิบาย
    expect(tid('import-face-unsupported') && !tid('import-face-choice'), 'ไม่มีตัวเลือกสแกนใบหน้าเมื่อเครื่องนี้ยังไม่มี AI');
    expect((await rpc('list_events')).length === 0, 'ยังไม่มีกิจกรรมถาวรก่อนกดเพิ่ม');
    // แก้ชื่อกิจกรรมหนึ่งงานก่อนเพิ่ม (ไม่เปลี่ยนชื่อโฟลเดอร์จริง)
    const lightsRow = rows().find((r) => tid('import-draft-title', r).value === 'กิจกรรมจุดประทีป');
    await type(tid('import-draft-title', lightsRow), 'จุดประทีป ๒๕๖๙');
    // เปิดเป็นงานแต่งภาพ (DECISIONS ข้อ 102): รวม RAW ให้เอง และคำในหน้าเปลี่ยนตาม · กลับเป็นกิจกรรมแล้วค่าเดิมกลับมา
    expect(tid('import-kind-event')?.getAttribute('aria-selected') === 'true', 'โฟลเดอร์ที่มี JPEG เพิ่มเป็นกิจกรรม');
    await click(tid('import-kind-edit'), 'เพิ่มเป็นงานแต่งภาพ');
    await waitFor(() => tid('import-include-raw').getAttribute('aria-checked') === 'true' && text(tid('import-commit')).includes('งาน ·'), 'งานแต่งภาพรวม RAW ให้เอง');
    await click(tid('import-kind-event'), 'เพิ่มเป็นกิจกรรม');
    await waitFor(() => tid('import-include-raw').getAttribute('aria-checked') === 'false' && text(tid('import-commit')).includes('กิจกรรม'), 'กลับเป็นกิจกรรม');
    await stage('import-review', { titles });
    // โฟลเดอร์ที่ชื่อเป็นปี: เสนอให้ผูกเป็นโฟลเดอร์กิจกรรม (DECISIONS ข้อ 103) — ดูรายการและเลือกได้ ปิดแล้วไม่มีอะไรถูกผูก
    await click(tid('import-event-root'), 'ผูกโฟลเดอร์');
    await waitFor(() => tids('event-root-folder').length === 3, 'โฟลเดอร์งานสามโฟลเดอร์ในปี 2569');
    expect(text(tid('event-root-path')).endsWith('photos') && text(tid('event-root-count')).includes('3 กิจกรรม'), `ผูกโฟลเดอร์ที่เก็บปี: ${text(tid('event-root-path'))}`);
    await click(tids('event-root-folder')[0].querySelector('[role="checkbox"]'), 'ไม่เลือกหนึ่งโฟลเดอร์');
    await waitFor(() => text(tid('event-root-count')).includes('2 กิจกรรม') && tid('event-root-year').querySelector('[role="checkbox"]').getAttribute('aria-checked') === 'mixed', 'ปีเป็นเลือกบางส่วน');
    await stage('event-root-dialog');
    await click(document.querySelector('[role="dialog"] button[aria-label="ปิด"]'), 'ปิดโดยไม่ผูก');
    await waitFor(() => !tid('event-root-path') && tid('import-review'), 'ยังอยู่หน้าตรวจรายการ');
    expect((await rpc('get_event_root')) === null, 'ปิดแล้วไม่มีอะไรถูกผูก');

    // ── เพิ่มกิจกรรม
    await click(tid('import-commit'), 'ยืนยันเพิ่มกิจกรรม');
    await waitFor(() => location.hash.startsWith('#/events'), 'ไปหน้ากิจกรรมหลังเพิ่มหลายงาน');
    await waitFor(() => tids('event-card').length === 4, 'การ์ดกิจกรรมสี่ใบ');
    // ลากหน้าต่างได้ทั้งแถบบน: แถบกว้างเต็มพื้นที่เนื้อหา และนับรวมตัวหนังสือชื่อหน้า (DECISIONS ข้อ 83)
    {
      const bar = (await see('page-header')).getBoundingClientRect();
      const area = document.querySelector('[data-page-scroll]');
      const left = area.getBoundingClientRect().left;
      expect(Math.abs(bar.left - left) < 1 && Math.abs(bar.width - area.clientWidth) < 1 && area.scrollWidth <= area.clientWidth, `แถบบนเต็มความกว้าง (${bar.left} กว้าง ${bar.width} จาก ${left} กว้าง ${area.clientWidth})`);
      const title = tid('page-header').querySelector('h1');
      expect(title.closest('[data-tauri-drag-region]')?.getAttribute('data-tauri-drag-region') === 'deep', 'จับที่ชื่อหน้าแล้วลากหน้าต่างได้');
    }
    await jobsIdle();
    const events = await rpc('list_events');
    expect(events.some((e) => e.title === 'จุดประทีป ๒๕๖๙'), 'ชื่อที่แก้ถูกใช้');
    const ai = events.find((e) => e.title === 'งานอบรม AI');
    expect(ai.photoCount === 6 && ai.thumbReadyCount === 5 && ai.failedCount === 1, `งานอบรม AI: ${JSON.stringify(ai)}`);
    expect(ai.eventDate === '2026-11-18', 'วันกิจกรรมจากชื่อโฟลเดอร์');
    await waitFor(() => all('[data-testid="event-card"] img').some((i) => i.naturalWidth > 0), 'ภาพปกโหลดผ่าน puri://');
    await stage('events', { events: events.map((e) => [e.title, e.photoCount]) });

    // ── กรองรายการกิจกรรมตามช่วงวันกิจกรรม ด้วยช่องวันที่ของแอป (พิมพ์แบบ พ.ศ. แล้ว Enter · เลือกจากปฏิทิน · ช่วงสำเร็จรูป)
    {
      const key = (el, k) => el.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
      const day = (iso) => all('[data-testid="date-day"]').find((d) => d.dataset.date === iso);
      const undated = events.filter((e) => !e.eventDate).length;
      const since = events.filter((e) => e.eventDate && e.eventDate >= '2026-11-18').length;
      const onDay = events.filter((e) => e.eventDate === '2026-11-18').length;
      expect(onDay >= 1 && since <= events.length, `กิจกรรมวันที่ 18 พ.ย. 2569: ${onDay}`);
      const from = tid('events-date-from');
      const to = tid('events-date-to');
      await type(from, '18/11/2569');
      await see('date-panel', 'พิมพ์ในช่องวันที่แล้วปฏิทินเปิด');
      expect(text(tid('date-title')).startsWith('พฤศจิกายน 2569'), `ปฏิทินตามไปเดือนที่พิมพ์: ${text(tid('date-title'))}`);
      expect(day('2026-11-18')?.dataset.cursor === 'true', 'ปฏิทินชี้วันที่ที่พิมพ์');
      key(from, 'Enter');
      await waitFor(() => !tid('date-panel') && from.dataset.value === '2026-11-18', 'Enter ใช้วันที่ที่พิมพ์ แล้วปฏิทินปิด');
      expect(from.value === 'พุธ 18 พ.ย. 2569', `ช่องแสดงวันที่แบบอ่านง่าย: ${from.value}`);
      await waitFor(() => location.hash.includes('from=2026-11-18') && tids('event-card').length === since, `ตั้งแต่ 18 พ.ย. 2569 เหลือ ${since} กิจกรรม`);
      if (undated > 0) {
        expect(text(tid('events-undated-note')).startsWith(`ซ่อน ${undated} กิจกรรมที่ยังไม่ระบุวันที่`), `บอกจำนวนที่ซ่อน: ${text(tid('events-undated-note'))}`);
        await click(tid('events-undated-toggle'), 'แสดงกิจกรรมที่ยังไม่ระบุวันที่ด้วย');
        await waitFor(() => tids('event-card').length === since + undated && location.hash.includes('nodate=1'), 'รวมกิจกรรมที่ยังไม่ระบุวันที่');
        await click(tid('events-undated-toggle'), 'ซ่อนกิจกรรมที่ยังไม่ระบุวันที่');
        await waitFor(() => tids('event-card').length === since, 'ซ่อนอีกครั้ง');
      }
      // ช่อง "ถึง": เลือกได้ไม่ก่อนวัน "ตั้งแต่" · เลือกวันในปฏิทินแล้วปิดเอง
      await type(to, '18/11/2569');
      await see('date-panel', 'ปฏิทินของช่อง “ถึง”');
      expect(day('2026-11-17')?.disabled && !day('2026-11-18')?.disabled, 'วันก่อน “ตั้งแต่” เลือกไม่ได้');
      await click(day('2026-11-18'), 'เลือกวันที่ 18 ในปฏิทิน');
      await waitFor(() => !tid('date-panel') && to.dataset.value === '2026-11-18', 'เลือกวันแล้วปฏิทินปิดเอง');
      await waitFor(() => location.hash.includes('to=2026-11-18') && tids('event-card').length === onDay, `วันที่ 18 พ.ย. 2569 วันเดียว เหลือ ${onDay} กิจกรรม`);
      await stage('events-date-filter', { from: from.value, to: to.value, cards: onDay, undated });
      // พิมพ์วันที่นอกช่วง: บอกเหตุผลที่ช่อง ค่าไม่เปลี่ยน · Esc ปิดโดยค่าเดิมอยู่
      await type(to, '1/11/2569');
      key(to, 'Enter');
      await waitFor(() => text(tid('date-error') ?? document.createElement('i')).startsWith('เลือกได้ตั้งแต่ 18/11/2569'), 'บอกช่วงที่เลือกได้');
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
      await waitFor(() => !tid('date-panel'), 'Esc ปิดปฏิทิน');
      expect(to.dataset.value === '2026-11-18' && location.hash.includes('to=2026-11-18'), 'Esc แล้วค่าเดิมยังอยู่');
      // ช่วงสำเร็จรูป แล้วล้าง
      const year = new Date().getFullYear();
      const preset = tids('events-date-preset').find((b) => b.dataset.preset === 'year');
      await click(preset, 'ช่วงสำเร็จรูป: ปีนี้');
      await waitFor(() => from.dataset.value === `${year}-01-01` && to.dataset.value === `${year}-12-31` && preset.getAttribute('aria-pressed') === 'true', 'ปีนี้ = 1 ม.ค. ถึง 31 ธ.ค.');
      await click(tid('events-date-clear'), 'ล้างช่วงวันที่');
      await waitFor(() => !location.hash.includes('from=') && !location.hash.includes('to=') && tids('event-card').length === events.length && !tid('events-date-clear'), 'ล้างแล้วกลับมาครบทุกกิจกรรม');
    }

    // ── ป้ายกิจกรรม (DECISIONS ข้อ 67): สร้างป้ายแรก → ติดให้หลายกิจกรรม → กรอง → ติดจากเมนูการ์ดด้วยการพิมพ์ชื่อใหม่ → แก้ชื่อ/สี → ลบ
    {
      const key = (el, k) => el.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
      const esc = () => document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
      const closeDialog = async () => {
        await click(all('[role="dialog"] button[aria-label="ปิด"]').at(-1), 'ปิดกล่อง');
        await waitFor(() => !tid('manage-tags') && !tid('tag-chooser'), 'กล่องปิด');
      };
      const cardOf = (id) => tids('event-card').find((c) => c.dataset.eventId === id);
      const pills = (id) => tids('event-tag', cardOf(id)).map(text);
      const chip = (name) => tids('events-tag-chip').find((c) => text(c).startsWith(name));
      const option = (name) => tids('tag-chooser-option').find((o) => text(o).startsWith(name));
      const row = (name) => tids('manage-tags-row').find((r) => text(r).startsWith(name));
      const form = () => tid('tag-create-form');
      const [first, second] = events.filter((e) => e.id !== ai.id);

      // ยังไม่มีป้าย: แถวกรองเป็นทางเข้าสร้างป้ายแรก · ชื่อซ้ำ (ต่างแค่ช่องว่าง) บอกที่ฟอร์มและไม่ถูกสร้าง
      expect(tids('event-tag').length === 0 && tids('events-tag-chip').length === 0, 'คลังใหม่ยังไม่มีป้าย');
      await click(await see('events-tags-create', 'ปุ่มสร้างป้ายในแถวกรอง'), 'สร้างป้าย');
      await see('tag-create-form', 'ฟอร์มป้ายใหม่');
      await type(tid('tag-form-name', form()), 'อบรม');
      await click(tid('tag-form-submit', form()), 'สร้างป้าย อบรม');
      await waitFor(() => tids('manage-tags-row').length === 1 && tid('tag-form-name', form()).value === '', 'ป้ายแรกอยู่ในรายการ ฟอร์มว่างพร้อมสร้างต่อ');
      await type(tid('tag-form-name', form()), ' อบรม ');
      await click(tid('tag-form-submit', form()), 'สร้างป้ายชื่อซ้ำ');
      await waitFor(() => text(tid('tag-form-error') ?? document.createElement('i')) === 'มีป้ายชื่อนี้อยู่แล้ว', 'ชื่อซ้ำ: บอกที่ฟอร์ม');
      expect((await rpc('list_event_tags')).length === 1, 'ชื่อซ้ำไม่ถูกสร้าง');
      await closeDialog();
      await waitFor(() => chip('อบรม') && !tid('events-tags-create'), 'ป้ายขึ้นในแถวกรอง');

      // เลือกสองกิจกรรมแล้วติดป้ายจากแถบของที่เลือก: ติ๊ก = ติดทันที การ์ดที่ไม่ได้เลือกไม่ถูกแตะ
      for (const event of [first, second]) await click(tid('event-card-select', cardOf(event.id).parentElement), 'ช่องเลือกบนการ์ดกิจกรรม');
      await click(await see('event-selection-tags', 'ปุ่มติดป้ายบนแถบของที่เลือก'), 'ติดป้าย');
      await click(await waitFor(() => option('อบรม'), 'ป้าย อบรม ในรายการ'), 'ติ๊กป้าย อบรม');
      await waitFor(() => option('อบรม')?.dataset.state === 'all' && [first, second].every((event) => pills(event.id).join() === 'อบรม'), 'ป้ายขึ้นบนการ์ดทั้งสองใบ');
      expect(pills(ai.id).length === 0, 'กิจกรรมที่ไม่ได้เลือกไม่ถูกติดป้าย');
      await stage('event-tags-bulk', { tagged: [first.title, second.title] });
      esc();
      await waitFor(() => !tid('tag-chooser'), 'Esc ปิดรายการป้าย');
      await click(tid('event-selection-clear'), 'ล้างที่เลือก');

      // กรอง: ป้ายที่เลือก (อยู่ใน URL) · รวม "ยังไม่มีป้าย" · เฉพาะที่ยังไม่มีป้าย · ล้าง
      await click(chip('อบรม'), 'กรองด้วยป้าย อบรม');
      await waitFor(() => tids('event-card').length === 2 && location.hash.includes('tags=') && chip('อบรม').getAttribute('aria-pressed') === 'true', 'เหลือสองกิจกรรมที่ติดป้าย');
      await click(tid('events-tag-none'), 'รวมกิจกรรมที่ยังไม่มีป้าย');
      await waitFor(() => tids('event-card').length === events.length && location.hash.includes('notag=1'), 'ติดป้ายที่เลือก หรือยังไม่มีป้าย = ทุกกิจกรรม');
      await click(chip('อบรม'), 'เอาป้าย อบรม ออกจากตัวกรอง');
      await waitFor(() => tids('event-card').length === events.length - 2 && !cardOf(first.id) && cardOf(ai.id), 'เหลือเฉพาะกิจกรรมที่ยังไม่มีป้าย');
      await stage('event-tags-filter', { untagged: events.length - 2 });
      await click(tid('events-tag-clear'), 'ล้างป้าย');
      await waitFor(() => tids('event-card').length === events.length && !location.hash.includes('tags=') && !location.hash.includes('notag=') && !tid('events-tag-clear'), 'ล้างแล้วกลับมาครบทุกกิจกรรม');

      // เมนูบนการ์ด → ป้าย…: พิมพ์ชื่อที่ยังไม่มีแล้ว Enter = สร้างและติด · ↓ Enter = ติดป้ายถัดไปด้วยแป้นพิมพ์
      await openMenu(tid('event-card-more', cardOf(ai.id).parentElement), 'เมนูบนการ์ดกิจกรรม');
      await click(await see('event-card-tags', 'คำสั่งป้ายบนการ์ด'), 'ป้าย…');
      const input = await see('tag-chooser-input', 'ช่องค้นป้าย');
      await type(input, 'สัมมนา');
      await see('tag-chooser-create', 'เสนอสร้างป้ายชื่อที่พิมพ์');
      expect(!option('อบรม'), 'พิมพ์แล้วรายการเหลือเฉพาะป้ายที่ชื่อตรง');
      key(input, 'Enter');
      await waitFor(() => option('สัมมนา')?.dataset.state === 'all' && option('อบรม')?.dataset.state === 'none' && input.value === '', 'Enter = สร้างป้ายและติดให้กิจกรรมนี้');
      key(input, 'ArrowDown');
      // สองปุ่มที่ส่งติดกันในจังหวะเดียวไม่มีการวาดหน้าคั่น (คนกดจริงเป็นคนละจังหวะเสมอ): รอให้แถบเลือกเลื่อนก่อน
      await waitFor(() => option('อบรม')?.classList.contains('bg-sunken'), '↓ เลื่อนแถบเลือกไปที่ป้าย อบรม');
      key(input, 'Enter');
      await waitFor(() => option('อบรม')?.dataset.state === 'all' && option('สัมมนา')?.dataset.state === 'all', '↓ แล้ว Enter = ติดป้าย อบรม (ป้าย สัมมนา ยังติดอยู่)');
      await closeDialog();
      await waitFor(() => pills(ai.id).join() === 'สัมมนา,อบรม', `การ์ดมีสองป้าย: ${pills(ai.id)}`);

      // จัดการป้าย: แก้ชื่อและสี (การ์ดเปลี่ยนตาม) · ลบป้าย (บอกจำนวนกิจกรรม) — กิจกรรมและรูปอยู่ครบ
      await click(tid('events-tags-manage'), 'จัดการป้าย');
      await click(tid('manage-tags-edit', await waitFor(() => row('สัมมนา'), 'แถวป้าย สัมมนา')), 'แก้ป้าย สัมมนา');
      const edit = await see('tag-edit-form', 'ฟอร์มแก้ป้าย');
      await type(tid('tag-form-name', edit), 'สัมมนาวิชาการ');
      await click(tids('tag-color', edit).find((b) => b.dataset.color === 'purple'), 'สีม่วง');
      await click(tid('tag-form-submit', edit), 'บันทึกป้าย');
      await waitFor(() => !tid('tag-edit-form') && row('สัมมนาวิชาการ'), 'ชื่อใหม่ในรายการป้าย');
      await waitFor(() => tids('event-tag', cardOf(ai.id)).some((p) => text(p) === 'สัมมนาวิชาการ' && p.classList.contains('tag-purple')), 'ป้ายบนการ์ดเปลี่ยนชื่อและสีตาม');
      await click(tid('manage-tags-delete', row('อบรม')), 'ลบป้าย อบรม');
      await waitFor(() => all('[role="dialog"], [role="alertdialog"]').some((d) => text(d).includes('3 กิจกรรมที่ติดป้ายนี้จะไม่มีป้ายนี้อีก')), 'กล่องยืนยันบอกจำนวนกิจกรรมที่ติดป้ายนี้');
      await stage('event-tags-manage');
      await click(all('[role="dialog"] button, [role="alertdialog"] button').find((b) => text(b) === 'ลบป้าย'), 'ยืนยันลบป้าย');
      await waitFor(() => tids('manage-tags-row').length === 1 && [first, second].every((event) => pills(event.id).length === 0) && pills(ai.id).join() === 'สัมมนาวิชาการ', 'ป้ายที่ลบหายจากทุกการ์ด');
      await closeDialog();
      const after = await rpc('list_events');
      expect(after.length === events.length && after.every((e) => e.photoCount === events.find((x) => x.id === e.id).photoCount), 'ลบป้ายแล้วกิจกรรมและรูปอยู่ครบ');
      const tags = await rpc('list_event_tags');
      expect(tags.length === 1 && tags[0].name === 'สัมมนาวิชาการ' && tags[0].color === 'purple' && tags[0].eventCount === 1, `ป้ายในคลัง: ${JSON.stringify(tags)}`);
      await stage('event-tags', { tags: tags.map((t) => [t.name, t.color, t.eventCount]) });
    }

    // ── S13: แสดงรูปของกิจกรรม
    await click(tids('event-card').find((c) => c.dataset.eventId === ai.id), 'เปิดงานอบรม AI');
    await waitFor(() => location.hash.startsWith(`#/events/${ai.id}`), 'หน้ารายละเอียดกิจกรรม');
    await waitFor(() => tids('photo-card').length === 6, 'รูปหกใบใน grid');
    // ภาพย่อโหลดแบบ lazy — ตอนเครื่องถูกงานอื่นใช้ CPU หนัก (เช่น mediaanalysisd ของ macOS) ใช้เวลาเกิน 20 วินาทีได้
    await waitFor(() => all('[data-testid="photo-card"] img').filter((i) => i.naturalWidth > 0).length >= 5, 'ภาพย่อโหลดจริง', 60000);
    await stage('event-detail');
    expect(tids('event-tag', tid('event-detail-tags')).map(text).join() === 'สัมมนาวิชาการ' && text(tid('event-tags-button')) === 'ป้าย', 'หัวหน้ากิจกรรมแสดงป้ายของงาน และมีปุ่มป้าย');

    // แถวป้ายคนอยู่เหนือแถวตัวกรองเต็มความกว้าง (ตัวกรองไม่แทรกกลางรายชื่อคน)
    {
      const chips = tid('event-person-chips').getBoundingClientRect();
      const filters = tid('event-photo-filters').getBoundingClientRect();
      expect(chips.bottom <= filters.top && Math.abs(chips.left - filters.left) < 1 && Math.abs(chips.width - filters.width) < 1, `ป้ายคนกับตัวกรองอยู่คนละแถว: ${JSON.stringify([chips, filters])}`);
    }

    // เลือกภาพปกจากรูปในงาน: ปุ่มบนภาพปก → เลือกรูปอื่น → ภาพปกของกิจกรรมเปลี่ยนในคลังและบนหน้า
    {
      const before = (await rpc('get_event', { eventId: ai.id })).coverPhotoId;
      await click(await see('event-cover-change', 'ปุ่มเปลี่ยนปก'), 'เปลี่ยนปก');
      await waitFor(() => tids('cover-picker-photo').length === 6, 'รูปหกใบในตัวเลือกภาพปก');
      expect(tid('cover-picker-save').disabled, 'ยังไม่เลือกรูป: ปุ่มใช้เป็นภาพปกกดไม่ได้');
      const pick = tids('cover-picker-photo').find((b) => !b.disabled && b.dataset.photoId !== before);
      await click(pick, 'รูปที่จะใช้เป็นภาพปก');
      await waitFor(() => pick.getAttribute('aria-checked') === 'true' && !tid('cover-picker-save').disabled, 'เลือกรูปแล้วปุ่มกดได้');
      await stage('cover-picker');
      await click(tid('cover-picker-save'), 'ใช้เป็นภาพปก');
      await waitFor(() => !tid('cover-picker'), 'ตัวเลือกภาพปกปิด');
      const after = (await rpc('get_event', { eventId: ai.id })).coverPhotoId;
      expect(after === pick.dataset.photoId && after !== before, `ภาพปกเปลี่ยนเป็นรูปที่เลือก: ${before} → ${after}`);
      // URL ของภาพปกมีรุ่นของภาพย่อ: แต่งรูปปกแล้วได้ภาพใหม่ ไม่ใช้ภาพเดิมที่ค้างใน cache ของหน้าต่างแอป
      await waitFor(() => tid('event-cover')?.src.includes(`${after}?v=`), 'ภาพปกบนหน้ากิจกรรมเป็นรูปใหม่ พร้อมรุ่นของภาพ');
    }

    // ── S15: ตัวดูภาพ + ระบุใบหน้าเอง
    await click(tid('photo-card-open', photoCard('IMG_0248.jpg')), 'เปิดรูป IMG_0248.jpg');
    await see('photo-viewer');
    await waitFor(() => all('[data-testid="viewer-image-box"] img').some((i) => i.naturalWidth === 1200), 'ต้นฉบับ 1200px โหลดผ่าน puri://photo');
    await labelFace('คุณกานต์', [0.2, 0.22, 0.4, 0.58]);
    await labelFace('คุณเมย์', [0.52, 0.24, 0.72, 0.6]);
    expect(tids('face-row').length === 2, 'สองคนในรูป');
    // ใบหน้าที่ยืนยันแล้วขึ้นแค่ชื่อ ทั้งบนภาพและในแผงขวา (DECISIONS ข้อ 90) — สถานะอยู่ที่เครื่องหมายถูกและ aria-label
    expect(tids('face-box').map(text).sort().join() === 'คุณกานต์,คุณเมย์', `ป้ายบนภาพมีแค่ชื่อ: ${tids('face-box').map(text).join()}`);
    expect(tids('face-box').every((b) => b.getAttribute('aria-label').endsWith('ยืนยันแล้ว')), 'โปรแกรมอ่านหน้าจอยังรู้ว่ายืนยันแล้ว');
    expect(!tids('face-row').some((r) => text(r).includes('ยืนยันแล้ว')), 'แถวใบหน้าในแผงไม่มีคำว่ายืนยันแล้ว');
    await stage('viewer-two-faces');

    // รูปถัดไปตามลำดับของ grid แล้วเลือก "คนเดิม" จากรายชื่อ
    await click(tid('viewer-next'), 'รูปถัดไป');
    await waitFor(() => tids('face-box').length === 0, 'รูปถัดไปยังไม่มีใบหน้า');
    await labelFace('คุณกานต์', [0.4, 0.22, 0.6, 0.58]);
    let people = await rpc('list_people', {});
    expect(people.length === 2, `ต้องมีสองคน ไม่สร้างคนชื่อซ้ำ: ${people.map((p) => p.displayName)}`);
    const kan = people.find((p) => p.displayName === 'คุณกานต์');
    const may = people.find((p) => p.displayName === 'คุณเมย์');
    expect(kan.confirmedPhotoCount === 2 && may.confirmedPhotoCount === 1, 'จำนวนรูปยืนยันของแต่ละคน');

    // เปิดต้นฉบับ / แสดงใน Finder: คำสั่งจริงของแอป (ตัวรันตั้ง PURI_DISABLE_OPEN ไม่ให้หน้าต่างอื่นเด้ง)
    await click(tid('viewer-open-original'), 'เปิดต้นฉบับ');
    await click(tid('viewer-reveal'), 'เปิดใน Finder');
    await sleep(300);
    // ปุ่มลัดใต้สองปุ่มนั้น: ตั้งเป็นภาพปก (คำสั่งเดียวกับในเมนู ⋮) และเปิดหน้าต่างสร้างภาพด้วย AI
    {
      const shown = decodeURIComponent(location.hash.split('?')[0].split('/')[2]);
      const { eventId } = await rpc('get_photo_details', { photoId: shown });
      const before = (await rpc('get_event', { eventId })).coverPhotoId;
      await click(tid('viewer-set-cover'), 'ตั้งเป็นภาพปก');
      await waitFor(async () => (await rpc('get_event', { eventId })).coverPhotoId === shown, 'รูปที่เปิดอยู่เป็นภาพปกของกิจกรรม');
      // คืนภาพปกเดิม ขั้นถัด ๆ ไปของเทสต์จึงเห็นคลังเหมือนก่อนเพิ่มข้อตรวจนี้
      if (before && before !== shown) await rpc('set_event_cover', { eventId, photoId: before });
      await click(tid('viewer-generate'), 'สร้างภาพด้วย AI');
      const generate = () => all('[role="dialog"]').find((d) => d.querySelector('h2')?.textContent === 'สร้างภาพด้วย AI');
      const dialog = await waitFor(generate, 'หน้าต่างสร้างภาพด้วย AI');
      await click(dialog.querySelector('[aria-label="ปิด"]'), 'ปิดหน้าต่างสร้างภาพ');
      await waitFor(() => !generate(), 'หน้าต่างสร้างภาพปิด');
      expect(tid('viewer-reveal'), 'ปิดหน้าต่างสร้างภาพแล้วยังอยู่ในตัวดูภาพ');
    }
    await stage('viewer-labelled', { people: people.map((p) => [p.displayName, p.confirmedPhotoCount]) });

    // ดูที่ 100% (Z · ดับเบิลคลิก — DECISIONS ข้อ 53): 1 พิกเซลของภาพ = 1 พิกเซลของจอ
    // ภาพทดสอบกว้าง 1200 px — จอ Retina พอดีหน้าต่างก็เกิน 100% อยู่แล้ว (ปุ่มปิด) · จอ dpr 1 ของ runner Windows ขยายไป 100% ได้
    {
      const pressZ = () => window.dispatchEvent(new KeyboardEvent('keydown', { code: 'KeyZ', key: 'ผ', bubbles: true, cancelable: true }));
      const dpr = window.devicePixelRatio || 1;
      const shownPx = () => tid('viewer-image-box').getBoundingClientRect().width * dpr;
      const fitPx = shownPx();
      const actualButton = tid('viewer-actual');
      if (1200 > fitPx * 1.01) {
        expect(!actualButton.disabled, `ปุ่ม 100% ใช้ได้เมื่อพอดีหน้าต่างแสดง ${Math.round(fitPx)} จาก 1200 px`);
        pressZ(); // แป้นไทย: ตำแหน่ง Z คือ ผ
        await waitFor(() => Math.abs(shownPx() - 1200) < 2 && actualButton.getAttribute('aria-pressed') === 'true', 'Z = 100%');
        expect(text(tid('viewer-fit')) === '100%', `ป้ายขนาดบอก 100%: ${text(tid('viewer-fit'))}`);
        await stage('viewer-actual', { dpr, fitPx: Math.round(fitPx) });
        // ไล่ดูรูปที่ 100%: รูปก่อนหน้าก็เปิดที่ 100% ของรูปนั้น
        await click(tid('viewer-prev'), 'รูปก่อนหน้าขณะดูที่ 100%');
        await waitFor(() => tids('face-box').length === 2 && Math.abs(shownPx() - 1200) < 2, 'รูปก่อนหน้ายังเป็น 100%');
        // ดับเบิลคลิกบนภาพ = กลับพอดีหน้าต่าง
        const stageBox = tid('viewer-stage').getBoundingClientRect();
        tid('viewer-stage').dispatchEvent(
          new MouseEvent('dblclick', { bubbles: true, cancelable: true, clientX: stageBox.left + stageBox.width / 2, clientY: stageBox.top + stageBox.height / 2 }),
        );
        await waitFor(() => text(tid('viewer-fit')) === 'พอดีหน้าต่าง' && Math.abs(shownPx() - fitPx) < 2, 'ดับเบิลคลิกกลับพอดีหน้าต่าง');
        await click(tid('viewer-next'), 'กลับรูปเดิม');
        await waitFor(() => tids('face-box').length === 1, 'กลับมารูปที่มีหนึ่งใบหน้า');
      } else {
        expect(actualButton.disabled, `ปุ่ม 100% ปิดเมื่อพอดีหน้าต่างก็แสดงเกิน 100% อยู่แล้ว (${Math.round(fitPx)} px)`);
        pressZ();
        await sleep(200);
        expect(text(tid('viewer-fit')) === 'พอดีหน้าต่าง' && Math.abs(shownPx() - fitPx) < 1, 'Z ไม่ขยายรูปที่เล็กกว่าพื้นที่');
      }
    }

    // ปิดตัวดูภาพ: กลับหน้ากิจกรรมเดิม
    await click(tid('viewer-close'), 'ปิดตัวดูภาพ');
    await waitFor(() => !tid('photo-viewer') && location.hash.startsWith(`#/events/${ai.id}`), 'กลับหน้ากิจกรรมเดิม');

    // ── S11: จัดกลุ่มบุคคล — สร้าง · ชื่อซ้ำ · เพิ่มหลายคน · นำออก · มุมมองยังไม่จัดกลุ่ม · เปลี่ยนชื่อ · ลบ (บุคคลและรูปอยู่ครบ)
    {
      await click(tid('nav-people'), 'เมนูบุคคล');
      await waitFor(() => tids('person-card').length === 2, 'การ์ดบุคคลสองใบ');
      await click(tid('people-groups'), 'จัดกลุ่ม');
      await waitFor(() => location.hash.startsWith('#/people/groups'), 'หน้าจัดกลุ่ม');
      expect(tid('nav-people').getAttribute('aria-current') === 'page', 'เมนูบุคคลยังเป็นหน้าปัจจุบัน');
      await waitFor(() => text(tid('group-ungrouped')).endsWith('2'), 'ยังไม่จัดกลุ่ม 2 คน');
      expect(tids('group-item').length === 0, 'ยังไม่มีกลุ่ม');
      const inDialog = (label) => all('[role="dialog"] button').find((b) => text(b) === label);
      const nameDialog = async (name) => {
        await type(await see('group-name-input'), name);
        await click(tid('group-name-save'), 'บันทึกชื่อกลุ่ม');
      };
      await click(tid('group-create'), 'กลุ่มใหม่');
      await nameDialog('ทีมงาน');
      await waitFor(() => text(tid('group-title') ?? document.body) === 'ทีมงาน' && location.hash.includes('group='), 'เปิดกลุ่มที่เพิ่งสร้าง');
      const teamId = tid('group-pane').dataset.groupId;
      // ชื่อซ้ำ (ต่างแค่ช่องว่าง) ถูกบอกใต้ช่อง ไม่ปิดฟอร์ม
      await click(tid('group-create'), 'กลุ่มใหม่อีกกลุ่ม');
      await nameDialog('  ทีมงาน ');
      await waitFor(() => document.getElementById('group-name-help')?.textContent.includes('มีกลุ่มชื่อนี้อยู่แล้ว'), 'บอกว่าชื่อซ้ำ');
      await click(inDialog('ยกเลิก'), 'ยกเลิก');
      await waitFor(() => !tid('group-name-input'), 'ปิดฟอร์ม');
      expect(tids('group-item').length === 1, 'ไม่สร้างกลุ่มซ้ำ');
      // เพิ่มสองคนจากหน้าต่างเลือกหลายคน (พิมพ์ค้นได้)
      await click(tid('group-add-people'), 'เพิ่มบุคคลเข้ากลุ่ม');
      await waitFor(() => tids('add-members-option').length === 2, 'ตัวเลือกสองคน');
      await type(tid('add-members-input'), 'เมย์');
      await waitFor(() => tids('add-members-option').length === 1, 'ค้นแล้วเหลือคุณเมย์');
      await click(tids('add-members-option')[0], 'เลือกคุณเมย์');
      await type(tid('add-members-input'), '');
      await waitFor(() => tids('add-members-option').length === 2, 'ล้างคำค้น เห็นทั้งสองคน');
      await click(tids('add-members-option').find((o) => o.dataset.personId === kan.id), 'เลือกคุณกานต์');
      expect(text(tid('add-members-save')) === 'เพิ่ม 2 คน', 'ที่เลือกไว้ก่อนค้นยังอยู่');
      await click(tid('add-members-save'), 'เพิ่มเข้ากลุ่ม');
      await waitFor(() => tids('group-member').length === 2 && text(tids('group-item')[0]).endsWith('2'), 'สมาชิกสองคน');
      await waitFor(() => text(tid('group-ungrouped')).endsWith('0'), 'ไม่เหลือคนที่ยังไม่จัดกลุ่ม');
      await stage('groups-members');
      // ค้นรูปตามกลุ่ม (DECISIONS ข้อ 61): "ดูรูปของกลุ่มนี้" → หน้าค้นหามีป้ายกลุ่ม ได้รูปที่มีสมาชิกคนใดคนหนึ่ง (คุณกานต์ 2 รูป คุณเมย์อยู่ในรูปเดียวกันหนึ่งรูป = 2 รูป)
      {
        await click(await see('group-search-photos'), 'ดูรูปของกลุ่มนี้');
        await waitFor(() => location.hash.startsWith('#/search') && location.hash.includes(`g=${teamId}`), 'หน้าค้นหาพร้อมตัวกรองกลุ่มใน URL');
        const chip = await see('search-group-chip', 'ป้ายกลุ่มในตัวกรอง');
        expect(text(chip).includes('ทีมงาน (2)'), `ป้ายกลุ่ม: ${text(chip)}`);
        await waitFor(() => text(tid('search-total')) === 'พบ 2 รูป', 'รูปของสมาชิกในกลุ่ม 2 รูป');
        expect(tids('photo-card').length === 2 && photoCard('IMG_0248.jpg'), 'ผลเป็นรูปที่มีคุณกานต์หรือคุณเมย์');
        // ตัวเลือกกลุ่มพิมพ์ค้นได้ และกลุ่มที่เลือกไว้ถูกติ๊ก
        await click(tid('search-add-group'), 'เพิ่มกลุ่ม');
        await type(await see('search-group-input'), 'ทีม');
        const option = await waitFor(() => tids('search-group-option').length === 1 && tids('search-group-option')[0], 'ค้นแล้วเหลือกลุ่มทีมงาน');
        expect(option.querySelector('input').checked && text(option).includes('2 คน'), `ตัวเลือกกลุ่ม: ${text(option)}`);
        await stage('search-group');
        // เอาเครื่องหมายออก = เลิกกรองตามกลุ่ม ผลกลับเป็นทั้งคลัง
        await click(option.querySelector('input'), 'เอากลุ่มออกจากตัวกรอง');
        await waitFor(() => !tid('search-group-chip') && text(tid('search-total')).startsWith('รูปทั้งหมดในคลัง'), 'เลิกกรองตามกลุ่มแล้ว');
        location.hash = `#/people/groups?group=${teamId}`;
        await waitFor(() => tid('group-pane')?.dataset.groupId === teamId && tids('group-member').length === 2, 'กลับมาที่กลุ่มทีมงาน');
      }
      // นำคุณกานต์ออก: บุคคลยังอยู่
      const kanRow = () => tids('group-member').find((r) => r.dataset.personId === kan.id);
      await click(tid('group-member-check', kanRow()), 'เลือกคุณกานต์');
      await waitFor(() => text(tid('group-selection-count')).includes('เลือก 1 คน'), 'แถบเลือกหนึ่งคน');
      await click(tid('group-remove-selected'), 'นำออกจากกลุ่มนี้');
      await waitFor(() => tids('group-member').length === 1 && !kanRow(), 'เหลือคุณเมย์คนเดียว');
      expect((await rpc('list_people', {})).length === 2, 'นำออกจากกลุ่มไม่ลบบุคคล');
      // มุมมองยังไม่จัดกลุ่ม → เลือกคุณกานต์ → สร้างกลุ่มใหม่จากคำที่พิมพ์แล้วเพิ่ม
      await click(tid('group-ungrouped'), 'ยังไม่จัดกลุ่ม');
      await waitFor(() => tids('group-member').length === 1 && kanRow(), 'คุณกานต์อยู่ในยังไม่จัดกลุ่ม');
      await click(tid('group-member-check', kanRow()), 'เลือกคุณกานต์');
      await click(await see('group-add-to'), 'เพิ่มเข้ากลุ่ม…');
      await type(await see('group-chooser-input'), 'อาสาสมัคร');
      await click(await see('group-chooser-create'), 'สร้างกลุ่มอาสาสมัครแล้วเพิ่ม');
      await waitFor(() => tids('group-item').length === 2 && tids('group-member').length === 0, 'คุณกานต์เข้ากลุ่มใหม่แล้ว');
      const kanGroups = (await rpc('get_person', { personId: kan.id })).groups.map((g) => g.name);
      expect(kanGroups.length === 1 && kanGroups[0] === 'อาสาสมัคร', 'คุณกานต์อยู่กลุ่มอาสาสมัคร');
      // เปลี่ยนชื่อ แล้วลบทั้งสองกลุ่ม: บุคคลอยู่ครบ (ขั้นต่อไปของ e2e ไม่มีกลุ่ม)
      await click(tids('group-item').find((g) => g.dataset.groupId === teamId), 'กลุ่มทีมงาน');
      await click(await see('group-rename'), 'เปลี่ยนชื่อ');
      await nameDialog('ทีมงานหลัก');
      await waitFor(() => text(tid('group-title')) === 'ทีมงานหลัก', 'ชื่อกลุ่มใหม่');
      await stage('groups');
      for (let i = 0; i < 2; i++) {
        await click(await see('group-delete'), 'ลบกลุ่ม');
        await click(await waitFor(() => inDialog('ลบกลุ่ม'), 'ปุ่มยืนยันลบกลุ่ม'), 'ยืนยันลบกลุ่ม');
        await waitFor(() => tids('group-item').length === 1 - i, `เหลือ ${1 - i} กลุ่ม`);
      }
      expect((await rpc('list_groups', {})).length === 0 && (await rpc('list_people', {})).length === 2, 'ลบกลุ่มแล้วบุคคลอยู่ครบ');
    }

    // ── S17: ย้ายใบหน้าที่ผิดไปคนอื่นจากหน้าบุคคล แล้วเลิกทำ (DECISIONS ข้อ 57) — ขั้นต่อไปเห็นข้อมูลเหมือนเดิม
    let sharedPhotoId = null; // รูปที่มีทั้งคุณกานต์และคุณเมย์ (ใช้ต่อในขั้นประวัติการแก้)
    {
      await click(tid('nav-people'), 'เมนูบุคคล');
      await waitFor(() => tids('person-card').length === 2, 'การ์ดบุคคลสองใบ');
      await click(tid('person-card-open', tids('person-card').find((c) => c.dataset.personId === kan.id)), 'เปิดคุณกานต์');
      await waitFor(() => location.hash.startsWith(`#/people/${kan.id}`) && photoCard('IMG_0248.jpg'), 'หน้าคุณกานต์พร้อมรูป');
      await click(tid('photo-card-select', photoCard('IMG_0248.jpg')), 'เลือกรูป IMG_0248.jpg');
      await click(await see('split-selected'), 'ย้ายไปคนอื่น');
      await waitFor(() => tids('split-face').length === 1, 'ใบหน้าของคุณกานต์ในรูปที่เลือก');
      await type(await see('person-picker-input'), 'เมย์');
      await click(await waitFor(() => tids('person-picker-option').find((o) => text(o).includes('คุณเมย์')), 'ตัวเลือกคุณเมย์'), 'เลือกคุณเมย์');
      // คุณเมย์อยู่ในรูปนี้แล้ว: เตือนก่อนย้าย แต่ไม่ห้าม
      await see('split-conflict', 'คำเตือนคนเดียวกันสองที่ในรูปเดียว');
      await stage('split-preview');
      await click(tid('split-confirm'), 'ย้ายใบหน้า');
      await waitFor(() => !tid('split-dialog'), 'ปิดหน้าต่างย้ายใบหน้า');
      // แถบแจ้งผลอยู่ 10 วินาที: จับปุ่มเลิกทำไว้ก่อน แล้วตรวจผลของการย้ายให้เสร็จในเวลาสั้น ๆ ก่อนกด
      const undoButton = await waitFor(() => all('[data-sonner-toast] button').find((b) => text(b) === 'เลิกทำ'), 'ปุ่มเลิกทำในแถบแจ้งผล');
      expect((await rpc('get_person', { personId: kan.id })).confirmedPhotoCount === 1, 'คุณกานต์เหลือหนึ่งรูป');
      await waitFor(() => !photoCard('IMG_0248.jpg'), 'รูปที่ย้ายออกหายจากหน้าคุณกานต์', 4000);
      await click(undoButton, 'เลิกทำ');
      await waitFor(async () => (await rpc('get_person', { personId: kan.id })).confirmedPhotoCount === 2, 'คืนรูปให้คุณกานต์');
      await waitFor(() => photoCard('IMG_0248.jpg'), 'รูปกลับมาในหน้าคุณกานต์');
      sharedPhotoId = photoCard('IMG_0248.jpg').dataset.photoId;
      const faces = (await rpc('get_photo_details', { photoId: sharedPhotoId })).faces;
      expect(faces.filter((f) => f.person?.displayName === 'คุณกานต์').length === 1 && faces.filter((f) => f.person?.displayName === 'คุณเมย์').length === 1, 'รูปกลับเป็นคุณกานต์หนึ่ง คุณเมย์หนึ่ง');
      await stage('split-undo');
    }

    // ── S17: รวมคุณเมย์เข้ากับคุณกานต์ (สมมุติว่ากดผิด) แล้วเลิกทำ (DECISIONS ข้อ 58) — ทั้งสองคนกลับมาพร้อมรูปของตัวเอง
    {
      const counts = async (id) => {
        const p = await rpc('get_person', { personId: id });
        return `${p.confirmedPhotoCount}/${p.aiPhotoCount}/${p.pinned}`;
      };
      const before = [await counts(kan.id), await counts(may.id)];
      await openMenu(await see('person-more'), 'เมนูของบุคคล');
      await click(await see('person-merge'), 'รวมกับบุคคลที่ซ้ำ');
      await see('merge-dialog', 'หน้าต่างรวมบุคคล');
      await type(await see('person-picker-input'), 'เมย์');
      await click(await waitFor(() => tids('person-picker-option').find((o) => text(o).includes('คุณเมย์')), 'ตัวเลือกคุณเมย์'), 'เลือกคุณเมย์');
      await waitFor(() => tid('merge-chosen') && text(tid('merge-chosen')).includes('คุณเมย์'), 'คุณเมย์อยู่ในรายการที่จะรวม');
      await see('merge-undo-note', 'คำบอกว่าเลิกทำได้');
      await stage('merge-preview');
      await click(tid('merge-confirm'), 'รวม');
      await waitFor(() => !tid('merge-dialog'), 'ปิดหน้าต่างรวมบุคคล');
      // แถบของขั้นก่อนหน้าอาจยังไม่หายจากหน้าจอ: เจาะจงแถบของการรวม
      const undoMerge = await waitFor(() => {
        const merged = all('[data-sonner-toast]').find((t) => text(t).includes('รวม 1 คนเข้ากับ คุณกานต์'));
        return merged && all('button', merged).find((b) => text(b) === 'เลิกทำ');
      }, 'ปุ่มเลิกทำหลังรวม');
      expect((await rpc('list_people', {})).length === 1, 'รวมแล้วเหลือคนเดียว');
      await click(undoMerge, 'เลิกทำการรวม');
      await waitFor(async () => (await rpc('list_people', {})).length === 2, 'คุณเมย์กลับมาในรายชื่อ');
      const after = [await counts(kan.id), await counts(may.id)];
      expect(after.join() === before.join(), `จำนวนรูปและหมุดของสองคนกลับเป็นอย่างเดิม ${before.join()} → ${after.join()}`);
      await waitFor(() => all('[data-sonner-toast]').some((t) => text(t).includes('แยก 1 คนกลับออกจาก คุณกานต์')), 'แถบแจ้งว่าแยกกลับแล้ว');
      await stage('merge-undo', { before, after });
    }

    // ── S19: แท็บ "การแก้ข้อมูล" — รวมอีกครั้งแล้วปล่อยให้แถบแจ้งผลหายไป ย้อนจากรายการได้ (DECISIONS ข้อ 59)
    {
      const merged = await rpc('merge_persons', { targetId: kan.id, sourceIds: [may.id], requestId: crypto.randomUUID() });
      expect((await rpc('list_people', {})).length === 1, 'รวมอีกครั้งเหลือคนเดียว');
      location.hash = '#/activity?tab=edits';
      await see('edit-history-list', 'รายการแก้ข้อมูล');
      const rowOf = (id) => tids('edit-row').find((r) => r.dataset.operationId === id);
      const row = await waitFor(() => rowOf(merged.operationId), 'แถวของการรวมครั้งล่าสุด');
      expect(tids('edit-row')[0] === row, 'รายการใหม่สุดอยู่บนสุด');
      expect(text(tid('edit-row-title', row)) === 'รวม คุณเมย์ เข้ากับ คุณกานต์', `ประโยคของการรวม: ${text(tid('edit-row-title', row))}`);
      // การรวมและการย้ายที่เลิกทำไปแล้วในขั้นก่อน: บอกว่าย้อนแล้ว ไม่มีปุ่มย้อน
      const states = tids('edit-row').map((r) => `${r.dataset.kind}:${r.dataset.undo}`);
      expect(states.filter((s) => s === 'merge_persons:undone').length === 1 && states.filter((s) => s === 'split_faces:undone').length === 1, `รายการที่ย้อนแล้ว: ${states.join(' ')}`);
      expect(tids('edit-row').filter((r) => tid('edit-row-undo', r)).length === 1, 'ปุ่มย้อนมีเฉพาะรายการที่ยังย้อนได้');
      await click(tid('edit-history-undoable'), 'เฉพาะรายการที่ย้อนได้');
      await waitFor(() => tids('edit-row').length === 1 && rowOf(merged.operationId), 'เหลือรายการเดียวที่ย้อนได้');
      await click(tid('edit-row-undo', rowOf(merged.operationId)), 'ย้อน');
      const dialog = await waitFor(() => all('[role="alertdialog"], [role="dialog"]').find((d) => text(d).includes('แยก คุณเมย์ กลับออกจาก คุณกานต์?')), 'หน้าต่างถามยืนยันบอกว่าใครจะกลับมา');
      await stage('edit-history-confirm', { states });
      await click(all('button', dialog).find((b) => text(b) === 'แยกกลับ'), 'แยกกลับ');
      await waitFor(async () => (await rpc('list_people', {})).length === 2, 'คุณเมย์กลับมาในรายชื่อ');
      await see('edit-history', 'แท็บการแก้ข้อมูล');
      await waitFor(() => tids('edit-row').length === 0 && text(tid('edit-history')).includes('ไม่มีรายการที่ย้อนได้'), 'ไม่เหลือรายการที่ย้อนได้');
      await click(tid('edit-history-undoable'), 'ดูทั้งหมด');
      const undone = await waitFor(() => rowOf(merged.operationId)?.dataset.undo === 'undone' && rowOf(merged.operationId), 'รายการเดิมบอกว่าย้อนแล้ว');
      expect(!tid('edit-row-undo', undone), 'รายการที่ย้อนแล้วไม่มีปุ่มย้อน');
      expect(text(tid('edit-row-title', tids('edit-row')[0])) === 'เลิกทำ: รวม คุณเมย์ เข้ากับ คุณกานต์', `รายการบนสุดคือการเลิกทำ: ${text(tid('edit-row-title', tids('edit-row')[0]))}`);
      const kanNow = await rpc('get_person', { personId: kan.id });
      const mayNow = await rpc('get_person', { personId: may.id });
      expect(kanNow.confirmedPhotoCount === 2 && mayNow.confirmedPhotoCount === 1, `รูปของสองคนกลับเป็นอย่างเดิม ${kanNow.confirmedPhotoCount}/${mayNow.confirmedPhotoCount}`);
      await stage('edit-history', { rows: tids('edit-row').map((r) => text(tid('edit-row-title', r))) });

      // ย้ายใบหน้าของคุณกานต์ไปรอตั้งชื่อ แล้วมีคนใส่ชื่อคุณเมย์ให้ใบนั้น: รายการของการย้ายบอกว่าใบหน้าถูกแก้ต่อ ไม่มีปุ่มย้อน (DECISIONS ข้อ 60)
      const kanFace = (await rpc('get_photo_details', { photoId: sharedPhotoId })).faces.find((f) => f.person?.displayName === 'คุณกานต์').id;
      const moved = await rpc('split_faces', { requestId: crypto.randomUUID(), personId: kan.id, faceIds: [kanFace], destination: { kind: 'unnamed' } });
      await rpc('assign_faces', { requestId: crypto.randomUUID(), faceIds: [kanFace], personId: may.id });
      const movedRow = await waitFor(() => rowOf(moved.operationId)?.dataset.undo === 'unavailable' && rowOf(moved.operationId), 'แถวของการย้ายใบหน้าที่ถูกแก้ต่อ');
      expect(text(tid('edit-row-title', movedRow)) === 'ย้าย 1 ใบหน้าออกจาก คุณกานต์ ไปรอตั้งชื่อ', `ประโยคของการย้าย: ${text(tid('edit-row-title', movedRow))}`);
      expect(movedRow.dataset.undoBlocked === 'edited' && !tid('edit-row-undo', movedRow) && text(tid('edit-row-unavailable', movedRow)).includes('ถูกแก้ต่อ'), `การย้ายที่ถูกแก้ต่อ: ${text(movedRow)}`);

      // ย้อนไม่ได้ที่รายการบอกล่วงหน้าไม่ได้: เอาชื่อคุณเมย์ออกจากใบนั้น แล้วแจ้งว่าใบนั้นไม่ใช่คุณเมย์ — กดย้อนแล้วแอปต้องไม่ย้อน บอกเหตุผล และไม่เปลี่ยนอะไร
      const removed = await rpc('unassign_faces', { faceIds: [kanFace] });
      await rpc('reject_suggestions', { faceIds: [kanFace], personId: may.id });
      const removedRow = await waitFor(() => rowOf(removed.operationId)?.dataset.undo === 'available' && rowOf(removed.operationId), 'แถวของการเอาชื่อออก');
      expect(text(tid('edit-row-title', removedRow)) === 'เอาชื่อออกจาก 1 ใบหน้า', `ประโยคของการเอาชื่อออก: ${text(tid('edit-row-title', removedRow))}`);
      await click(tid('edit-row-undo', removedRow), 'ย้อนการเอาชื่อออก');
      const ask = await waitFor(() => all('[role="alertdialog"], [role="dialog"]').find((d) => text(d).includes('ใส่ชื่อเดิมคืนให้ 1 ใบหน้า?')), 'หน้าต่างถามยืนยันการใส่ชื่อคืน');
      await click(all('button', ask).find((b) => text(b) === 'ใส่ชื่อคืน'), 'ใส่ชื่อคืน');
      const refused = await see('edit-history-refused', 'ข้อความว่าย้อนไม่ได้');
      expect(text(refused).includes('ถูกแก้ต่อหลังรายการนี้') && text(refused).includes('ไม่มีอะไรถูกเปลี่ยน'), `เหตุผลที่ย้อนไม่ได้: ${text(refused)}`);
      const stillNobody = (await rpc('get_photo_details', { photoId: sharedPhotoId })).faces.find((f) => f.id === kanFace).person;
      expect(stillNobody === null && (await rpc('get_person', { personId: may.id })).confirmedPhotoCount === 1, `ย้อนไม่ได้แล้วข้อมูลไม่เปลี่ยน (${stillNobody?.displayName})`);
      await stage('edit-history-refused', { refused: text(refused) });
      await click(all('button', ask).find((b) => text(b) === 'ยกเลิก'), 'ปิดหน้าต่างถามยืนยัน');
      await waitFor(() => !tid('edit-history-refused'), 'ปิดหน้าต่างแล้ว');
      expect(rowOf(removed.operationId).dataset.undo === 'available' && tid('edit-row-undo', rowOf(removed.operationId)), 'รายการที่ย้อนไม่สำเร็จยังอยู่ในสถานะเดิม');
      await rpc('restore_suggestions', { faceIds: [kanFace], personId: may.id });
      // คืนสภาพให้ขั้นต่อไป: ใส่ชื่อคุณกานต์กลับให้ใบนั้น
      await rpc('assign_faces', { requestId: crypto.randomUUID(), faceIds: [kanFace], personId: kan.id });
      const back = [await rpc('get_person', { personId: kan.id }), await rpc('get_person', { personId: may.id })].map((p) => `${p.confirmedPhotoCount}/${p.aiPhotoCount}`);
      expect(back.join() === '2/0,1/0', `คืนสภาพก่อนขั้นต่อไป ${back.join()}`);
    }

    // ── S15/S19: เลิกทำการแก้ใบหน้า (DECISIONS ข้อ 60) — "ไม่ใช่บุคคลนี้" ในตัวดูภาพแล้วกด "เลิกทำ" ได้คำยืนยันเดิมคืน · "เอากรอบออก" ที่พลาดแถบแจ้งผล ย้อนจากรายการ
    {
      const confirmed = async () => [await rpc('get_person', { personId: kan.id }), await rpc('get_person', { personId: may.id })].map((p) => p.confirmedPhotoCount).join('/');
      const kanFaceOf = async () => (await rpc('get_photo_details', { photoId: sharedPhotoId })).faces.find((f) => f.person?.displayName === 'คุณกานต์');
      const kanFace = (await kanFaceOf()).id;
      location.hash = `#/people/${kan.id}`;
      await waitFor(() => location.hash.startsWith(`#/people/${kan.id}`) && photoCard('IMG_0248.jpg'), 'หน้าคุณกานต์พร้อมรูป');
      await click(tid('photo-card-open', photoCard('IMG_0248.jpg')), 'เปิดรูป IMG_0248.jpg');
      await see('photo-viewer');
      const kanRow = () => tids('face-row').find((r) => r.dataset.faceId === kanFace);
      await click((await waitFor(kanRow, 'แถวใบหน้าของคุณกานต์')).querySelector('button'), 'เลือกใบหน้าของคุณกานต์');
      await click(await waitFor(() => tid('face-unassign', kanRow()), 'ปุ่มไม่ใช่บุคคลนี้'), 'ไม่ใช่บุคคลนี้');
      const undoButton = await waitFor(() => {
        const bar = all('[data-sonner-toast]').find((t) => text(t).includes('เอา คุณกานต์ ออกจากใบหน้านี้แล้ว'));
        return bar && all('button', bar).find((b) => text(b) === 'เลิกทำ');
      }, 'ปุ่มเลิกทำหลังเอาชื่อออก');
      await waitFor(() => kanRow()?.dataset.faceState !== 'confirmed', 'ใบหน้านี้ไม่มีชื่อที่ยืนยันแล้ว');
      expect((await confirmed()) === '1/1', `เอาชื่อออกแล้วคุณกานต์เหลือหนึ่งรูป ${await confirmed()}`);
      await stage('face-unassign-toast');
      await click(undoButton, 'เลิกทำ');
      await waitFor(() => all('[data-sonner-toast]').some((t) => text(t).includes('คืน คุณกานต์ ให้ใบหน้านี้แล้ว')), 'แถบแจ้งว่าคืนชื่อแล้ว');
      await waitFor(() => kanRow()?.dataset.faceState === 'confirmed' && text(kanRow()).includes('คุณกานต์'), 'ชื่อคุณกานต์กลับมาที่แถวใบหน้า');
      expect((await confirmed()) === '2/1', `เลิกทำแล้วรูปของสองคนกลับเป็นอย่างเดิม ${await confirmed()}`);
      // ชื่อกลับมาด้วยการย้อนรายการเดิม ไม่ใช่การยืนยันใหม่อีกรายการ
      const latest = (await rpc('list_operations', { limit: 2 })).items;
      expect(latest[0].kind === 'undo_operation' && latest[0].original?.kind === 'unassign_faces' && latest[1].undo === 'undone', `รายการล่าสุด: ${latest.map((e) => `${e.kind}:${e.undo}`).join(' ')}`);
      await stage('face-unassign-undone');
      await click(tid('viewer-close'), 'ปิดตัวดูภาพ');
      await waitFor(() => !tid('photo-viewer'), 'ปิดตัวดูภาพแล้ว');

      // เอากรอบออกแล้วไม่ได้กดเลิกทำ: กรอบหายจากรูป → ย้อนจากแท็บการแก้ข้อมูล กรอบกลับมาพร้อมชื่อ
      const ignored = await rpc('ignore_faces', { faceIds: [kanFace] });
      expect(ignored.undoable === true && !(await kanFaceOf()) && (await confirmed()) === '1/1', 'เอากรอบออกแล้วคุณกานต์ไม่อยู่ในรูปนี้');
      location.hash = '#/activity?tab=edits';
      await see('edit-history-list', 'รายการแก้ข้อมูล');
      const rowOf = (id) => tids('edit-row').find((r) => r.dataset.operationId === id);
      const row = await waitFor(() => rowOf(ignored.operationId), 'แถวของการเอากรอบออก');
      expect(text(tid('edit-row-title', row)) === 'เอากรอบใบหน้าออก 1 กรอบ' && row.dataset.undo === 'available', `แถวของการเอากรอบออก: ${text(row)}`);
      // การใส่ชื่อที่ถูกแก้ทับไปแล้ว (ขั้นก่อน: ใส่ชื่อคุณเมย์ แล้วใส่ชื่อคุณกานต์ทับ) บอกเหตุผล ไม่มีปุ่มย้อน
      const edited = tids('edit-row').filter((r) => r.dataset.undoBlocked === 'edited');
      expect(edited.length > 0 && edited.every((r) => !tid('edit-row-undo', r) && text(tid('edit-row-unavailable', r)).includes('ถูกแก้ต่อ')), `รายการที่ถูกแก้ต่อ: ${edited.map((r) => text(r)).join(' | ')}`);
      await click(tid('edit-row-undo', row), 'ย้อนการเอากรอบออก');
      const ask = await waitFor(() => all('[role="alertdialog"], [role="dialog"]').find((d) => text(d).includes('นำ 1 กรอบกลับมา?')), 'หน้าต่างถามยืนยันนำกรอบกลับมา');
      await stage('edit-history-face-confirm', { states: tids('edit-row').map((r) => `${r.dataset.kind}:${r.dataset.undo}${r.dataset.undoBlocked ? `(${r.dataset.undoBlocked})` : ''}`) });
      await click(all('button', ask).find((b) => text(b) === 'นำกรอบกลับมา'), 'นำกรอบกลับมา');
      await waitFor(() => rowOf(ignored.operationId)?.dataset.undo === 'undone', 'รายการบอกว่าย้อนแล้ว');
      await waitFor(() => all('[data-sonner-toast]').some((t) => text(t).includes('นำ 1 กรอบกลับมาแล้ว')), 'แถบแจ้งว่านำกรอบกลับมาแล้ว');
      expect((await kanFaceOf())?.id === kanFace && (await confirmed()) === '2/1', `กรอบกลับมาพร้อมชื่อคุณกานต์ ${await confirmed()}`);
      await stage('edit-history-face-undone', { rows: tids('edit-row').slice(0, 4).map((r) => text(tid('edit-row-title', r))) });

      // ── S15: คนที่ไม่ได้สนใจ (DECISIONS ข้อ 95) — ✕ ท้ายแถวเอากรอบออกทันที · "เอากรอบที่ไม่มีชื่อออก" เหลือเฉพาะคนที่มีชื่อ · เลิกทำครั้งเดียวได้คืน
      const nameless = await rpc('unassign_faces', { faceIds: [kanFace] });
      const faceIds = async () => (await rpc('get_photo_details', { photoId: sharedPhotoId })).faces.map((f) => f.id);
      const everyone = (await faceIds()).length;
      location.hash = `#/people/${may.id}`;
      await waitFor(() => location.hash.startsWith(`#/people/${may.id}`) && photoCard('IMG_0248.jpg'), 'หน้าคุณเมย์พร้อมรูป');
      await click(tid('photo-card-open', photoCard('IMG_0248.jpg')), 'เปิดรูป IMG_0248.jpg');
      await see('photo-viewer');
      const unknownRow = () => tids('face-row').find((r) => r.dataset.faceId === kanFace && r.dataset.faceState === 'unknown');
      await waitFor(unknownRow, 'แถวของคนที่ไม่มีชื่อ');
      expect(tids('face-remove-quick').length === 1, `✕ มีเฉพาะแถวที่ไม่มีชื่อ (${tids('face-remove-quick').length})`);
      const undoToast = (words) =>
        waitFor(() => {
          const bar = all('[data-sonner-toast]').find((t) => text(t).includes(words));
          return bar && all('button', bar).find((b) => text(b) === 'เลิกทำ');
        }, `ปุ่มเลิกทำของ “${words}”`);
      for (const [button, label] of [
        [() => tid('face-remove-quick', unknownRow()), '✕ ท้ายแถว'],
        [() => tid('viewer-remove-unnamed'), 'เอากรอบที่ไม่มีชื่อออก'],
      ]) {
        await waitFor(() => !all('[data-sonner-toast]').some((t) => text(t).includes('เอากรอบนี้ออกแล้ว')), 'ไม่มีแถบแจ้งผลของรอบก่อน', 15_000);
        await stage('face-remove', { label, button: text(tid('viewer-remove-unnamed')) });
        await click(button(), label);
        await waitFor(() => !tids('face-row').some((r) => r.dataset.faceId === kanFace), `${label}: แถวหายไป`);
        expect(!tid('viewer-remove-unnamed') && tids('face-row').length === everyone - 1, `${label}: เหลือเฉพาะคนที่มีชื่อ และไม่มีปุ่มให้กดอีก`);
        expect((await faceIds()).length === everyone - 1, `${label}: คลังเอากรอบออกใบเดียว`);
        await click(await undoToast('เอากรอบนี้ออกแล้ว'), 'เลิกทำ');
        await waitFor(unknownRow, `${label}: เลิกทำแล้วกรอบกลับมา`);
      }
      await click(tid('viewer-close'), 'ปิดตัวดูภาพ');
      await waitFor(() => !tid('photo-viewer'), 'ปิดตัวดูภาพแล้ว');
      await rpc('undo_operation', { operationId: nameless.operationId });
      expect((await confirmed()) === '2/1', `คืนชื่อก่อนขั้นต่อไป ${await confirmed()}`);
    }

    // ── S09: กดรูปใหญ่ในหน้าบุคคล → เลือกรูปหลักจากใบหน้าที่ยืนยันแล้ว (DECISIONS ข้อ 92)
    {
      location.hash = `#/people/${kan.id}`;
      await click(await waitFor(() => tid('person-cover'), 'รูปหลักในหน้าบุคคล'), 'เปลี่ยนรูปหลัก');
      const dialog = await see('person-cover-dialog', 'หน้าต่างเลือกรูปหลัก');
      await waitFor(() => tids('person-cover-face', dialog).length === 2, 'ใบหน้าที่ยืนยันแล้วของคุณกานต์สองใบ');
      const before = (await rpc('get_person', { personId: kan.id })).coverFaceId;
      const other = tids('person-cover-face', dialog).find((b) => b.dataset.faceId !== before);
      expect(tid('person-cover-save').disabled, 'ยังไม่เลือก = กดใช้ไม่ได้');
      await click(other, 'เลือกอีกใบหน้าหนึ่ง');
      await stage('person-cover-picker');
      await click(tid('person-cover-save'), 'ใช้รูปนี้');
      await waitFor(() => !tid('person-cover-dialog'), 'หน้าต่างปิดเอง');
      await waitFor(() => tid('person-cover').querySelector('img')?.src.includes(other.dataset.faceId), 'รูปในหน้าบุคคลเปลี่ยนตาม');
      expect((await rpc('get_person', { personId: kan.id })).coverFaceId === other.dataset.faceId, 'จำรูปหลักที่เลือก');
      await rpc('set_person_cover', { personId: kan.id, faceId: before });
    }

    // ── S08: บุคคล — ปักหมุด + ดูเร็ว + ปรากฏร่วมในภาพ
    await click(tid('nav-people'), 'เมนูบุคคล');
    await waitFor(() => tids('person-card').length === 2, 'การ์ดบุคคลสองใบ');
    const kanCard = () => tids('person-card').find((c) => c.dataset.personId === kan.id);
    // คนที่ปักหมุดขึ้นก่อนเสมอ: คุณเมย์ (ตามชื่ออยู่หลังคุณกานต์) ปักแล้วขึ้นมาเป็นใบแรก เอาออกแล้วกลับที่เดิม
    const firstCard = () => tids('person-card')[0]?.dataset.personId;
    expect(firstCard() === kan.id, 'เรียงตามชื่อ: คุณกานต์มาก่อน');
    const mayCard = () => tids('person-card').find((c) => c.dataset.personId !== kan.id);
    const mayId = mayCard().dataset.personId;
    await click(tid('person-pin', mayCard()), 'ปักหมุดคุณเมย์');
    await waitFor(() => firstCard() === mayId, 'คนที่ปักหมุดขึ้นเป็นใบแรก');
    await stage('people-pinned-first');
    await click(tid('person-pin', mayCard()), 'เอาหมุดคุณเมย์ออก');
    await waitFor(() => firstCard() === kan.id, 'เอาหมุดออกแล้วกลับไปเรียงตามชื่อ');
    await click(tid('person-pin', kanCard()), 'ปักหมุดคุณกานต์');
    await waitFor(() => tid('person-pin', kanCard()).getAttribute('aria-pressed') === 'true', 'สถานะปักหมุด');
    expect(location.hash.startsWith('#/people') && !location.hash.includes(kan.id), 'ปักหมุดไม่เปิดการ์ด');
    await click(tid('person-quickview', kanCard()), 'ดูเร็ว');
    const panel = await see('person-quickview-panel');
    expect(location.hash.startsWith('#/people') && !location.hash.includes(kan.id), 'ดูเร็วไม่เปลี่ยนหน้า');
    const co = await waitFor(() => tid('coappearance-item', panel), 'รายการปรากฏร่วมในภาพ');
    expect(text(co).includes('คุณเมย์'), 'คุณเมย์ปรากฏร่วมกับคุณกานต์');
    await waitFor(() => all('img', panel).some((i) => i.naturalWidth > 0), 'ภาพครอปใบหน้า/ภาพกิจกรรมในแผงโหลดจริง');
    // พิมพ์ค้นชื่อค้างอยู่แล้วกด Esc: เป็นของช่องค้นหา แผงดูเร็วยังเปิดอยู่
    {
      const search = tid('people-search');
      const esc = () => search.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
      await type(search, 'กานต์');
      esc();
      await sleep(200);
      expect(tid('person-quickview-panel'), 'Esc ขณะพิมพ์ค้นชื่อไม่ปิดแผงดูเร็ว');
      await type(search, '');
      await waitFor(() => tids('person-card').length === 2, 'ล้างช่องค้นหาแล้วการ์ดกลับมาครบ');
    }
    await stage('people-quickview');

    // ── S06: กดคนร่วม → ค้นแบบ "มีทุกคนในภาพเดียวกัน"
    await click(co, 'เลือกคนร่วม');
    await waitFor(() => location.hash.startsWith('#/search'), 'หน้าค้นหา');
    await waitFor(() => tids('search-person-chip').length === 2, 'chip บุคคลสองคน');
    await waitFor(() => tids('photo-card').length === 1 && photoCard('IMG_0248.jpg'), 'AND: เฉพาะรูปที่มีทั้งสองคน');
    await stage('search-all');
    await click(tid('search-person-mode-any'), 'มีคนใดคนหนึ่ง');
    await waitFor(() => tids('photo-card').length === 2, 'OR: สองรูป ไม่ซ้ำ');
    await stage('search-any');

    // ── เลือกทั้งหมด / ส่งออก จากแถวเหนือตาราง โดยไม่ต้องติ๊กรูปก่อน (DECISIONS ข้อ 82)
    expect(text(await see('results-export')).includes('2 รูป') && !tid('selection-bar'), 'ปุ่มส่งออกบอกจำนวนของผลนี้');
    await click(tid('results-export'), 'ส่งออกทั้งชุดผล');
    expect(text(await see('export-intro')).includes('2 รูป') && !tid('selection-bar'), 'หน้าต่างส่งออกของทั้งชุดผล');
    await click(all('[role="dialog"] button').find((b) => text(b) === 'ยกเลิก'), 'ยกเลิก');
    await waitFor(() => !tid('export-intro'), 'หน้าต่างส่งออกปิด');
    await click(tid('results-select-all'), 'เลือกทั้งหมด');
    await waitFor(() => text(tid('selection-count')).includes('2'), 'เลือกครบทั้งชุดผล');
    await click(tid('results-select-none'), 'ล้างที่เลือก');
    await waitFor(() => !tid('selection-bar'), 'แถบเลือกหายไป');

    // ── ⌘A เลือกรูปทั้งหมด ไม่ใช่ข้อความในแอป (DECISIONS ข้อ 89) · ในช่องพิมพ์ยังเลือกข้อความของช่องนั้นตามปกติ · แป้นไทย: ตำแหน่ง A คือ ฟ
    const selectAllKey = (target) => {
      const e = new KeyboardEvent('keydown', { code: 'KeyA', key: 'ฟ', bubbles: true, cancelable: true, ...(navigator.platform.startsWith('Mac') ? { metaKey: true } : { ctrlKey: true }) });
      target.dispatchEvent(e);
      return e.defaultPrevented;
    };
    expect(!selectAllKey(tid('search-input')) && !tid('selection-bar'), 'ในช่องค้นหา: เป็นของช่องพิมพ์ ไม่เลือกรูป');
    expect(selectAllKey(document.body), 'นอกช่องพิมพ์: ไม่ปล่อยให้เลือกข้อความทั้งหน้า');
    await waitFor(() => tid('selection-count') && text(tid('selection-count')).includes('2'), '⌘A เลือกครบทั้งชุดผล');
    const selectable = (el) => getComputedStyle(el).webkitUserSelect ?? getComputedStyle(el).userSelect;
    expect(selectable(tid('selection-count')) === 'none' && selectable(tid('search-input')) === 'text', 'ข้อความบนหน้าจอลากเลือกไม่ได้ ช่องพิมพ์เลือกได้');
    await click(tid('selection-clear'), 'ล้างที่เลือก');
    // เมนู แก้ไข › เลือกทั้งหมด ของ macOS มาเป็น selectstart ที่ html โดยไม่มีการกดเมาส์ · คลิกข้างนอกเพื่อปิดเมนูในแอปก็ได้ selectstart ที่ html แต่มีการกด = ไม่เลือกรูป
    {
      const html = document.documentElement;
      const at = (kind) => html.dispatchEvent(new PointerEvent(kind, { bubbles: true, cancelable: true, pointerId: 7, button: 0, pointerType: 'mouse' }));
      const selectStart = () => html.dispatchEvent(new Event('selectstart', { bubbles: true, cancelable: true }));
      await waitFor(() => !tid('selection-bar'), 'ล้างแล้ว');
      at('pointerdown');
      selectStart();
      at('pointerup');
      await sleep(250);
      expect(!tid('selection-bar'), 'กดเมาส์นอกเมนู ไม่ใช่คำสั่งเลือกทั้งหมด');
      selectStart();
      await waitFor(() => tid('selection-count') && text(tid('selection-count')).includes('2'), 'แก้ไข › เลือกทั้งหมด เลือกครบทั้งชุดผล');
      await click(tid('selection-clear'), 'ล้างที่เลือก');
    }

    // ── "ดูรูปใหญ่" = ตัวดูภาพเต็มทันที ไม่มีมุมมองคั่นกลาง (DECISIONS ข้อ 80) · กลับเป็นตารางที่รูปเดิม เข้าใหม่ได้รูปเดิม
    // · สวิตช์ "แสดงใบหน้า" จำไว้ข้ามรูปและข้ามการเปิดปิด
    {
      const searchHash = location.hash;
      await click(tid('photo-view-large'), 'ดูรูปใหญ่');
      await waitFor(() => tid('photo-viewer') && tids('film-thumb').length === 2, 'ตัวดูภาพเปิดเลย พร้อมแถวภาพย่อของทุกรูปในชุด');
      const firstHash = location.hash;
      await click(await see('viewer-next'), 'รูปถัดไป');
      await waitFor(() => location.hash !== firstHash, 'รูปที่สอง');
      const secondHash = location.hash;
      await click(await see('viewer-toggle-faces'), 'ปิดการแสดงใบหน้า');
      await waitFor(() => tid('viewer-toggle-faces').getAttribute('aria-checked') === 'false' && !tid('face-box'), 'ไม่แสดงใบหน้า');
      // ปุ่มคู่เดียวกันอยู่ในตารางข้างหลังด้วย: กดตัวที่อยู่ในตัวดูภาพ
      await click(tid('photo-view-grid', tid('photo-viewer')), 'กลับเป็นตารางจากในตัวดูภาพ');
      await waitFor(() => !tid('photo-viewer') && location.hash === searchHash && tids('photo-card').length === 2, 'กลับมาที่ผลค้นหาเดิม');
      await waitFor(() => secondHash.includes(document.activeElement?.closest('[data-photo-id]')?.dataset.photoId ?? '?'), 'ตารางอยู่ที่รูปที่ดูล่าสุด');
      await click(tid('photo-view-large'), 'ดูรูปใหญ่อีกครั้ง');
      await waitFor(() => location.hash === secondHash, 'เปิดที่รูปที่ดูล่าสุด ไม่ใช่รูปแรก');
      expect((await see('viewer-toggle-faces')).getAttribute('aria-checked') === 'false', 'เปิดใหม่แล้วยังปิดการแสดงใบหน้าอยู่');
      await stage('photo-large');
      await click(tid('viewer-toggle-faces'), 'เปิดการแสดงใบหน้ากลับ');
      await click(tid('viewer-close'), 'ปิดตัวดูภาพ');
      await waitFor(() => !tid('photo-viewer') && tids('photo-card').length === 2, 'กลับมาที่ผลค้นหา');
    }

    // ── S18: เลือกทั้งสองรูป → ส่งออกสำเนา
    for (const card of tids('photo-card')) await click(tid('photo-card-select', card), 'เลือกรูป');
    await waitFor(() => text(tid('selection-count')).includes('2'), 'แถบเลือกบอกสองรูป');
    await click(tid('export-button'), 'ส่งออกสำเนา');
    await click(await see('export-pick-destination'), 'เลือกปลายทาง');
    const plan = await see('export-plan');
    expect(text(plan).includes('__EXPORT__'), 'แผนแสดงปลายทางที่เลือก');
    // โฟลเดอร์และชื่อไฟล์ของสำเนา (DECISIONS ข้อ 93): แผนตอบกลับตามที่เลือกทันที แล้วกลับเป็นแบบเดิมก่อนเริ่มจริง
    {
      const samples = () => tids('export-samples').flatMap((ul) => all('li', ul)).map(text);
      const settled = () => !tid('export-confirm').disabled;
      const choose = async (id, value) => {
        const el = all('select', tid(id)?.parentElement ?? document).find((x) => x.dataset.testid === id);
        Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, value);
        el.dispatchEvent(new Event('change', { bubbles: true }));
        await sleep(60);
      };
      await click(await see('export-folder-mode-source'), 'ชื่อเดียวกับงาน');
      await waitFor(() => settled() && text(tid('export-destination')).includes('งานอบรม AI'), 'ปลายทางมีโฟลเดอร์ชื่อเดียวกับงาน');
      await click(tid('export-folder-mode-custom'), 'ตั้งเอง');
      expect(tid('export-folder-name').value.includes('งานอบรม AI'), 'ชื่อเริ่มต้นคือชื่อโฟลเดอร์งาน');
      await type(tid('export-folder-name'), 'รูปคัดแล้ว');
      await waitFor(() => settled() && text(tid('export-destination')).endsWith('รูปคัดแล้ว'), 'ปลายทางมีโฟลเดอร์ที่ตั้งเอง');
      await type(tid('export-folder-name'), ' ');
      await waitFor(() => !settled() && all('[role="alert"]', tid('export-folder')).length === 1, 'ชื่อว่าง: บอกที่ช่อง และยังเริ่มไม่ได้');
      await type(tid('export-folder-name'), 'รูปคัดแล้ว');
      await click(tid('export-naming-mode-custom'), 'ตั้งชื่อใหม่');
      await waitFor(() => settled() && samples().some((t) => /งานอบรม AI_001\.jpg$/.test(t)) && samples().some((t) => /_002\.jpg$/.test(t)), 'ชื่อโฟลเดอร์งาน + เลขรันสามหลัก');
      await choose('export-name-digits', '4');
      await click(tids('export-name-up')[1], 'เลื่อนเลขรันขึ้นก่อน');
      await choose('export-name-separator', '-');
      await waitFor(() => settled() && samples().some((t) => /→0001-[^/]*งานอบรม AI\.jpg$/.test(t)), 'เลขสี่หลักอยู่หน้า คั่นด้วยขีด');
      await click(tids('export-name-remove')[0], 'เอาเลขรันออก');
      const needsNumber = () => !settled() && all('[role="alert"]', tid('export-naming')).length === 1;
      await waitFor(needsNumber, 'สองรูปชื่อเดียวกัน: บอกให้ใส่เลข');
      // ปิดทิ้งไว้ทั้งที่ชื่อยังไม่ครบ: เปิดใหม่ต้องเห็นช่องที่ต้องแก้ ไม่ใช่หน้าต่างที่ไปต่อไม่ได้
      await click(all('[role="dialog"] button').find((b) => text(b) === 'ยกเลิก'), 'ยกเลิก');
      await waitFor(() => !tid('export-plan'), 'หน้าต่างส่งออกปิด');
      await click(tid('export-button'), 'ส่งออกสำเนาอีกครั้ง');
      await waitFor(() => tid('export-naming') && needsNumber(), 'เปิดใหม่ยังบอกให้ใส่เลข');
      await click(tid('export-name-add'), 'เพิ่มส่วน');
      await choose('export-quality', '80');
      await waitFor(() => tids('export-name-part').length === 2 && settled(), 'ครบสองส่วน ตรวจแผนแล้ว');
      await stage('export-naming');
      await choose('export-resize-preset', '2048');
      await click(tid('export-resize-limit'), 'ขนาดไฟล์ไม่เกิน');
      await waitFor(() => tid('export-resize-max') && tid('export-quality').disabled && tid('export-resize-preset').value === '2048' && settled(), 'ความละเอียดคู่กับขนาดไฟล์ คุณภาพเป็นอัตโนมัติ');
      await stage('export-size-limit');
      await type(tid('export-resize-max'), '0');
      await waitFor(() => !settled() && all('[role="alert"]', tid('export-resize')).length === 1, 'ขนาดไฟล์ผิด: บอกที่ช่อง');
      await type(tid('export-resize-max'), '1');
      await click(tid('export-resize-limit'), 'เลิกจำกัดขนาดไฟล์');
      await choose('export-resize-preset', 'original');
      await choose('export-quality', '90');
      await click(tid('export-naming-mode-original'), 'ชื่อเดิม');
      await click(tid('export-folder-mode-none'), 'ไม่สร้างโฟลเดอร์');
      await waitFor(() => settled() && /[\\/]export$/.test(text(tid('export-destination'))) && samples().every((t) => /IMG_\d+\.jpg$/.test(t)), 'กลับเป็นแบบเดิม');
    }
    await stage('export-plan');
    await click(tid('export-confirm'), 'เริ่มส่งออก');
    const done = await see('export-report', 'รายงานส่งออก', 30000);
    await stage('export-report', { report: text(done).slice(0, 160) });
    await click(tid('export-done'), 'ปิดรายงาน');

    // ── S13: ช่องค้นหาบุคคลของกิจกรรม — มีเฉพาะคนในงานนี้ พิมพ์ค้น + Enter แล้วกรองรูปตามคนนั้น
    {
      const inEvent = (await rpc('get_event', { eventId: ai.id })).people;
      expect(inEvent.length > 0, 'งานอบรม AI มีคนที่ตั้งชื่อแล้ว');
      const target = inEvent[inEvent.length - 1].person;
      location.hash = `#/events/${ai.id}`;
      await click(await see('event-person-select', 'ช่องค้นหาบุคคลของงาน'), 'เปิดช่องค้นหาบุคคล');
      const search = await see('event-person-search', 'ช่องพิมพ์ค้นหา');
      await waitFor(() => tids('event-person-option').length === inEvent.length, 'รายชื่อมีเฉพาะคนในงานนี้');
      expect(tid('event-person-option-all'), 'มีแถว “ทุกคน” เมื่อยังไม่พิมพ์');
      await type(search, 'ไม่มีคนชื่อนี้');
      await waitFor(() => tid('event-person-none') && text(tid('event-person-none')).includes('ไม่พบ'), 'ค้นไม่เจอ: บอกว่าไม่พบ');
      await type(search, target.displayName.replace('คุณ', 'คุณ '));
      await waitFor(
        () => tids('event-person-option').length === 1 && tids('event-person-option')[0].dataset.personId === target.id && tids('event-person-option')[0].getAttribute('data-selected') === 'true',
        'พิมพ์ชื่อ (มีช่องว่างแทรก) แล้วเหลือคนนั้นและถูกไฮไลต์',
      );
      await stage('event-person-select', { people: inEvent.length });
      search.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
      await waitFor(() => location.hash.includes(`person=${target.id}`) && !tid('event-person-search'), 'Enter เลือกคนนั้นและปิดแผง');
      await sleep(300);
      expect(!tid('event-person-search'), 'เลือกด้วย Enter แล้วแผงไม่เปิดซ้ำ');
      expect(text(tid('event-person-select')).includes(target.displayName), 'ปุ่มแสดงคนที่เลือก');
      await click(tid('event-person-all'), 'ทุกคน');
      await waitFor(() => !location.hash.includes('person='), 'ล้างตัวกรองบุคคล');
    }

    // ── S08 + S18: หน้าบุคคล — ติ๊กหลายคน → ส่งออกสำเนาแยกโฟลเดอร์ละคน (ตั้งชื่อตามชื่อบุคคล)
    const lastExport = async () => {
      const job = (await rpc('list_jobs', {})).find((j) => j.kind === 'export');
      return rpc('get_export_report', { jobId: job.id });
    };
    {
      await click(tid('nav-people'), 'เมนูบุคคล');
      await waitFor(() => tids('person-card').length === 2, 'การ์ดบุคคลสองใบ');
      expect(!tid('people-selection-bar'), 'ยังไม่ติ๊กใคร ไม่มีแถบเลือก');
      await click(tid('person-card-select', tids('person-card')[0]), 'ติ๊กคนแรก');
      await waitFor(() => tid('people-selection-count') && text(tid('people-selection-count')).includes('1'), 'แถบเลือกบอกหนึ่งคน');
      expect(location.hash.replace(/\?.*/, '') === '#/people', 'ติ๊กเลือกไม่เปิดหน้าบุคคล');
      await click(tid('people-select-visible'), 'เลือกทั้งหมดที่แสดง');
      await waitFor(() => text(tid('people-selection-count')).includes('2'), 'เลือกครบสองคน');
      await click(tid('people-export-button'), 'ส่งออกสำเนา');
      // จำปลายทางครั้งก่อนไว้: แผนขึ้นเลย แล้วเปลี่ยนเป็นที่อื่นได้
      await waitFor(() => /[\\/]export$/.test(text(tid('export-destination'))), 'เปิดมาที่ปลายทางเดิม');
      expect(!tid('export-folder'), 'แยกตามบุคคล: ไม่มีตัวเลือกโฟลเดอร์');
      await click(tid('export-change-destination'), 'เลือกปลายทางของโฟลเดอร์บุคคล');
      await waitFor(() => /[\\/]export-people$/.test(text(tid('export-destination'))) && !tid('export-confirm').disabled, 'ปลายทางใหม่');
      await waitFor(() => tids('export-plan-folder').length === 2, 'แผน: โฟลเดอร์ละคน');
      const folders = tids('export-plan-folder').map(text);
      expect(folders.some((f) => f.startsWith('คุณกานต์')) && folders.some((f) => f.startsWith('คุณเมย์')), `โฟลเดอร์ตั้งชื่อตามบุคคล: ${folders}`);
      await stage('people-export-plan', { folders });
      await click(tid('export-confirm'), 'เริ่มส่งออกแยกตามบุคคล');
      await see('export-report', 'รายงานส่งออกแยกตามบุคคล', 30000);
      const report = await lastExport();
      const kanNow = (await rpc('list_people', {})).find((p) => p.id === kan.id);
      const kanCount = kanNow.confirmedPhotoCount + kanNow.aiPhotoCount;
      expect(report.folderCount === 2 && report.failed === 0 && report.unavailable === 0, `รายงาน: ${JSON.stringify([report.folderCount, report.failed, report.unavailable])}`);
      expect(report.items.every((i) => i.status === 'copied' && (i.folder === 'คุณกานต์' || i.folder === 'คุณเมย์')), 'ทุกสำเนาอยู่ในโฟลเดอร์ของบุคคล');
      expect(report.items.filter((i) => i.folder === 'คุณกานต์').length === kanCount, `โฟลเดอร์คุณกานต์มีครบทุกรูปของคุณกานต์ (${kanCount})`);
      // IMG_0248.jpg มีทั้งสองคน: ต้องได้สำเนาในโฟลเดอร์ของทั้งคู่
      expect(report.items.filter((i) => i.filename === 'IMG_0248.jpg').length === 2, 'รูปที่มีสองคนถูกคัดลอกลงโฟลเดอร์ของทั้งสองคน');
      await stage('people-export-report', { copied: report.copied });
      await click(tid('export-done'), 'ปิดรายงาน');
      await click(tid('people-selection-clear'), 'ล้างที่เลือก');
      await waitFor(() => !tid('people-selection-bar'), 'ล้างแล้วแถบเลือกหาย');
    }

    // ── S13 + S18: แท็บ "บุคคลที่พบ" ของกิจกรรม — ค้นชื่อ · ปุ่มส่งออกที่การ์ดของคนนั้น (เฉพาะรูปในงานนี้) · เลือกทั้งหมด
    {
      const inEvent = (await rpc('get_event', { eventId: ai.id })).people;
      const target = inEvent[0];
      location.hash = `#/events/${ai.id}?tab=people`;
      await waitFor(() => tids('event-person-row').length === inEvent.length, 'การ์ดบุคคลของงานครบ');
      await type(tid('event-people-search'), target.person.displayName.replace('คุณ', 'คุณ '));
      await waitFor(() => tids('event-person-row').length === 1 && tids('event-person-row')[0].dataset.personId === target.person.id, 'ค้นชื่อแล้วเหลือคนนั้น');
      await click(tid('event-person-export', tids('event-person-row')[0]), 'ส่งออกรูปของคนนี้ในงานนี้');
      await click(await see('export-change-destination'), 'เลือกปลายทาง');
      await waitFor(() => !tid('export-confirm').disabled, 'ตรวจแผนเสร็จ');
      await waitFor(() => tids('export-plan-folder').length === 1, 'แผน: โฟลเดอร์เดียว');
      const folder = text(tids('export-plan-folder')[0]);
      expect(folder.startsWith(`${ai.title}/${target.person.displayName}`), `โฟลเดอร์บุคคลอยู่ใต้โฟลเดอร์ชื่อกิจกรรม: ${folder}`);
      await stage('event-person-export-plan', { folder });
      await click(tid('export-confirm'), 'เริ่มส่งออก');
      await see('export-report', 'รายงานส่งออกของคนในงาน', 30000);
      const report = await lastExport();
      expect(report.folderCount === 1 && report.copied === target.photoCount && report.failed === 0, `ส่งออกเท่าจำนวนรูปของคนนั้นในงานนี้: ${report.copied}/${target.photoCount}`);
      expect(report.items.every((i) => i.folder === `${ai.title}/${target.person.displayName}`), 'ทุกสำเนาอยู่ในโฟลเดอร์ กิจกรรม/บุคคล');
      await click(tid('export-done'), 'ปิดรายงาน');
      await type(tid('event-people-search'), '');
      await waitFor(() => tids('event-person-row').length === inEvent.length, 'ล้างคำค้นแล้วกลับมาครบ');
      await click(tid('event-people-select-all'), 'เลือกทั้งหมด');
      await waitFor(() => tid('people-selection-count') && text(tid('people-selection-count')).includes(String(inEvent.length)), 'เลือกทุกคนในงาน');
      expect(tids('event-person-select-box').every((b) => b.getAttribute('aria-checked') === 'true'), 'ช่องติ๊กทุกใบถูกเลือก');
      await stage('event-people-selected', { people: inEvent.length });
      await click(tid('people-selection-clear'), 'ล้างที่เลือก');
      await waitFor(() => !tid('people-selection-bar'), 'ล้างแล้วแถบเลือกหาย');
    }

    // ── ค้นด้วยชื่อไฟล์ข้ามกิจกรรม → เลือกผลค้นหาทั้งหมด → ส่งออกซ้ำที่เดิม (ชื่อชนต้องไม่ถูกเขียนทับ)
    // ค้นผ่าน ⌘K: พิมพ์แล้ว Enter = "ค้นรูปด้วยคำว่า …" (เคยไม่มีรายการถูกเลือก กด Enter แล้วไม่เกิดอะไร)
    const mod = navigator.platform.startsWith('Mac') ? { metaKey: true } : { ctrlKey: true };
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', bubbles: true, cancelable: true, ...mod }));
    const paletteInput = await see('global-search-input', 'ช่องค้นหาของ ⌘K');
    await type(paletteInput, 'IMG_0248');
    await waitFor(() => tid('palette-search-text')?.getAttribute('aria-selected') === 'true' && text(tid('palette-search-text')).includes('IMG_0248'), 'พิมพ์แล้วรายการ "ค้นรูปด้วยคำว่า" ถูกเลือก');
    paletteInput.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    await waitFor(() => location.hash.startsWith('#/search') && decodeURIComponent(location.hash).includes('IMG_0248'), 'Enter ใน ⌘K เปิดหน้าค้นหาด้วยคำที่พิมพ์');
    await waitFor(() => !tid('global-search-input'), '⌘K ปิดหลังเลือก');
    // รอผลของคำค้นใหม่จริง ๆ (ไม่ใช่การ์ดของผลก่อนหน้า) และรอให้รายการที่เลือกไว้ถูกล้างเพราะตัวกรองเปลี่ยน
    const labels = () => tids('photo-card').map((c) => tid('photo-card-open', c).getAttribute('aria-label'));
    await waitFor(() => labels().length === 2 && labels().every((l) => l.includes('IMG_0248.jpg')) && new Set(labels()).size === 2, 'IMG_0248.jpg มีในสองกิจกรรม');
    await waitFor(() => !tid('selection-bar'), 'รายการที่เลือกถูกล้างเมื่อตัวกรองเปลี่ยน');
    await click(tid('photo-card-select', tids('photo-card')[0]), 'เลือกรูปแรก');
    await click(await see('select-all-results'), 'เลือกผลค้นหาทั้งหมด');
    await waitFor(() => text(tid('selection-count')).includes('2'), 'เลือกผลทั้งหมดสองรูป');
    await click(tid('export-button'), 'ส่งออกสำเนา');
    await click(await see('export-change-destination'), 'เลือกปลายทาง');
    await waitFor(() => /[\\/]export$/.test(text(tid('export-destination'))) && !tid('export-confirm').disabled, 'แผนส่งออกรอบสอง');
    await click(tid('export-confirm'), 'เริ่มส่งออกรอบสอง');
    await see('export-report', 'รายงานส่งออกรอบสอง', 30000);
    const jobs = await rpc('list_jobs', {});
    const exports = jobs.filter((j) => j.kind === 'export');
    // สองรอบของรูปที่เลือก + สองรอบแยกตามบุคคล (หน้าบุคคล · แท็บบุคคลที่พบ)
    expect(exports.length === 4 && exports.every((j) => j.state === 'completed'), `งานส่งออก: ${exports.map((j) => j.state)}`);
    const second = await rpc('get_export_report', { jobId: exports[0].id });
    expect(second.copied === 2 && second.items.some((i) => / \(\d+\)\.jpg$/.test(i.outputPath)), 'ชื่อชนถูกเติมเลขท้าย ไม่เขียนทับ');
    await stage('export-collision', { outputs: second.items.map((i) => i.outputPath.split('/').pop()) });
    await click(tid('export-done'), 'ปิดรายงาน');

    // ── S15b: แต่งภาพ (หลังส่งออก — ตัวรันตรวจว่าสำเนาที่ส่งออกตรงกับต้นฉบับทุก byte)
    // canvas ของหน้าแต่งภาพต้องอ่านพิกเซลของภาพจาก puri:// ได้ (ถ้าไม่มี CORS ภาพจะ "taint" และ getImageData โยน SecurityError)
    if (tid('selection-clear')) await click(tid('selection-clear'), 'ล้างที่เลือก');
    // รูปชื่อนี้มีสองกิจกรรม — เปิดรูปที่ระบุใบหน้าไว้ (ขั้นปรับเฉพาะส่วนใช้ใบหน้าของรูป)
    const labelled = [];
    for (const card of tids('photo-card')) {
      if ((await rpc('get_photo_details', { photoId: card.dataset.photoId })).faces.length === 2) labelled.push(card);
    }
    expect(labelled.length === 1, `รูปที่มีสองใบหน้าในผลค้นหา: ${labelled.length}`);
    await click(tid('photo-card-open', labelled[0]), 'เปิดรูปที่ระบุใบหน้าไว้');
    await see('photo-viewer');
    const editedId = await waitFor(() => location.hash.match(/photos\/([^/?]+)/)?.[1], 'รหัสรูปใน URL ของตัวดูภาพ');
    await click(await see('viewer-edit'), 'แต่งภาพ');
    await see('photo-editor');
    // เปิดมาที่แสงและสี · ตัดและหมุนพับไว้ในแผงเดียวกัน (DECISIONS ข้อ 81)
    expect(tid('editor-exposure') && tid('editor-crop-toggle').getAttribute('aria-expanded') === 'false', 'เปิดที่แสงและสี ตัดและหมุนพับอยู่');
    await click(tid('editor-crop-toggle'), 'เปิดตัดและหมุน');

    // ── AI ช่วยจัดองค์ประกอบ (DECISIONS ข้อ 38): เสนอการครอป → ใช้แบบที่ 1 · ลากเส้นให้ตรง → เอียงตามเส้น · ปรับเอียงอัตโนมัติตอบเสมอ
    await waitFor(() => tid('editor-suggest-crop') && !tid('editor-suggest-crop').disabled, 'ปุ่มเสนอการครอปพร้อม', 30000);
    await click(tid('editor-suggest-crop'), 'เสนอการครอป');
    const firstCrop = await see('editor-crop-suggestion-0', 'กรอบที่ AI เสนอ', 30000);
    expect(text(firstCrop).includes('สัดส่วนเดิม'), `แบบแรกคงสัดส่วนเดิม (ได้ "${text(firstCrop)}")`);
    await click(firstCrop, 'ใช้แบบที่ 1');
    await waitFor(() => tid('editor-crop-suggestion-0')?.getAttribute('aria-pressed') === 'true', 'แบบที่ 1 ถูกใช้');
    expect(parseFloat(tid('editor-crop').style.width) < 100, `กรอบตัดเล็กลงจากทั้งภาพ (กว้าง ${tid('editor-crop').style.width})`);
    // ใช้แบบหนึ่งแล้วยังเปลี่ยนใจได้ (DECISIONS ข้อ 38): เสนอใหม่ยังมีครบทุกแบบ (เคยเหลือแบบเดียว เพราะสัดส่วนของแบบที่ใช้กลายเป็นสัดส่วนที่ล็อก) · "ไม่ตัด" เอาออกได้
    {
      const offers = () => tids('editor-crop-suggestion-none').length && all('[data-testid^="editor-crop-suggestion-"]').map((b) => text(b));
      const first = offers();
      expect(first.length >= 3 && first[0] === 'ไม่ตัด', `เสนอมากกว่าหนึ่งแบบ (ได้ ${first})`);
      await click(tid('editor-crop-suggestion-none'), 'ไม่ตัด');
      await waitFor(() => parseFloat(tid('editor-crop').style.width) === 100, 'ไม่ตัด = ทั้งภาพ');
      await click(tid('editor-crop-suggestion-1'), 'เปลี่ยนไปใช้อีกแบบ');
      await waitFor(() => tid('editor-crop-suggestion-1').getAttribute('aria-pressed') === 'true', 'อีกแบบถูกใช้');
      await click(tid('editor-suggest-crop'), 'เสนอการครอปอีกครั้ง');
      await waitFor(() => tid('editor-suggest-crop').getAttribute('aria-busy') !== 'true', 'เสนอเสร็จ', 30000);
      expect(String(offers()) === String(first), `เสนอใหม่ยังมีครบทุกแบบ (ได้ ${offers()} จาก ${first})`);
      await click(tid('editor-crop-suggestion-0'), 'กลับไปแบบที่ 1');
      await waitFor(() => tid('editor-crop-suggestion-0').getAttribute('aria-pressed') === 'true', 'แบบที่ 1 ถูกใช้อีกครั้ง');
    }
    await click(tid('editor-level-line'), 'ลากเส้นให้ตรงเอง');
    const surface = await see('editor-level-surface');
    const area = surface.getBoundingClientRect();
    const pointer = (kind, x, y) =>
      surface.dispatchEvent(new PointerEvent(kind, { bubbles: true, cancelable: true, clientX: x, clientY: y, pointerId: 7, button: 0, pointerType: 'mouse' }));
    // เส้นลาดลงทางขวา 3° (ภาพเอียงตามเข็ม) → ปรับเอียง −3°
    const [lx, ly, run] = [area.left + area.width * 0.2, area.top + area.height * 0.5, area.width * 0.6];
    pointer('pointerdown', lx, ly);
    await sleep(40);
    pointer('pointermove', lx + run, ly + run * Math.tan((3 * Math.PI) / 180));
    await sleep(40);
    pointer('pointerup', lx + run, ly + run * Math.tan((3 * Math.PI) / 180));
    await waitFor(() => Math.abs(Number(tid('editor-straighten').value) + 3) < 0.15, 'ปรับเอียงตามเส้นที่ลาก');
    expect(!tid('editor-level-surface'), 'ออกจากโหมดลากเส้นเอง');
    expect(!tid('editor-crop-suggestion-0'), 'กรอบที่เสนอไว้หายเมื่อเอียงใหม่ (คิดจากภาพก่อนเอียง)');
    // ย้อนกลับ (ปุ่มข้างของเมาส์ / ⌘[) ระหว่างแต่ง = บันทึกแล้วออกจากโหมดแต่งภาพ ยังอยู่ที่รูปเดิม · กลับมาแต่งต่อได้ค่าเดิม
    {
      window.dispatchEvent(new CustomEvent('puri:history', { detail: 'back' }));
      await waitFor(() => !tid('photo-editor') && tid('photo-viewer'), 'ย้อนกลับ = ออกจากโหมดแต่งภาพ ตัวดูภาพยังเปิดอยู่');
      const saved = (await rpc('get_photo_details', { photoId: editedId })).edit;
      expect(Math.abs((saved?.settings.straighten ?? 0) + 3) < 0.15, `ค่าที่แต่งถูกบันทึกเอง (ได้ ${saved?.settings.straighten})`);
      await click(tid('viewer-edit'), 'แต่งต่อ');
      await waitFor(() => tid('editor-straighten') && Math.abs(Number(tid('editor-straighten').value) + 3) < 0.15, 'กลับมาแต่งต่อ: ตัดและหมุนยังเปิดอยู่ และค่าเดิมอยู่ครบ');
    }
    // รอผลของครั้งนี้จริง ๆ: ข้อความ "ปรับเอียงเป็น −3.0° ตามเส้นที่ลากแล้ว" ของขั้นก่อนยังค้างอยู่บนจอ
    const shown = new Set(all('[data-sonner-toast]'));
    // เพิ่งกลับเข้ามาแต่ง: ปุ่มยังกดไม่ได้จนกว่าภาพจะโหลดเสร็จ (el.click() บนปุ่มที่ปิดอยู่เงียบ ไม่มีผลอะไร)
    await waitFor(() => tid('editor-auto-straighten') && !tid('editor-auto-straighten').disabled, 'ปุ่มปรับเอียงอัตโนมัติพร้อม', 30000);
    await click(tid('editor-auto-straighten'), 'ปรับเอียงอัตโนมัติ');
    await waitFor(() => all('[data-sonner-toast]').some((t) => !shown.has(t) && /เส้น|ตรงอยู่แล้ว|ปรับเอียง/.test(text(t))), 'ผลของปรับเอียงอัตโนมัติ (ปรับหรือบอกว่าไม่แน่ใจ)');
    await waitFor(() => !tid('editor-auto-straighten').disabled, 'ปุ่มปรับเอียงอัตโนมัติกลับมากดได้');
    // กลับค่าเดิมก่อนขั้นถัดไป (ขั้นแสงและสีกับขั้นเฉพาะส่วนอ่านพิกเซลตามตำแหน่งใบหน้า)
    // เลิกทำ / ทำซ้ำ (DECISIONS ข้อ 75) หลังรีเซ็ตทั้งหมด: ได้ค่าเดิมคืนครบ
    const tilted = Number(tid('editor-straighten').value);
    const cropWidth = tid('editor-crop').style.width;
    expect(tilted !== 0 || parseFloat(cropWidth) < 100, 'ก่อนรีเซ็ตมีการแต่งอยู่');
    // รีเซ็ตเฉพาะตัดและหมุน: แสงและสีที่ปรับไว้ไม่หาย
    await type(tid('editor-contrast'), '12');
    await click(await see('editor-crop-reset'), 'รีเซ็ตตัดและหมุน');
    await waitFor(() => Number(tid('editor-straighten').value) === 0 && tid('editor-crop').style.width === '100%' && !tid('editor-crop-reset'), 'ตัดและหมุนกลับเป็นค่าตั้งต้น');
    expect(Number(tid('editor-contrast').value) === 12, 'รีเซ็ตตัดและหมุนแล้วแสงและสียังอยู่');
    await click(tid('editor-undo'), 'เลิกทำการรีเซ็ตตัดและหมุน');
    await click(tid('editor-undo'), 'เลิกทำคอนทราสต์');
    await waitFor(() => Number(tid('editor-straighten').value) === tilted && Number(tid('editor-contrast').value) === 0, 'ตัดและหมุนกลับมา');
    await click(tid('editor-reset'), 'รีเซ็ตทั้งหมด');
    await waitFor(() => Number(tid('editor-straighten').value) === 0, 'กลับเป็นไม่เอียง');
    await click(tid('editor-undo'), 'เลิกทำ');
    await waitFor(() => Number(tid('editor-straighten').value) === tilted && tid('editor-crop').style.width === cropWidth, 'เลิกทำการรีเซ็ต ค่าที่แต่งกลับมา');
    // แป้นภาษาไทย: key เป็นตัวอักษรไทย แต่ code ยังเป็น KeyZ
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ผ', code: 'KeyZ', metaKey: true, shiftKey: true, bubbles: true }));
    await waitFor(() => Number(tid('editor-straighten').value) === 0 && tid('editor-redo').disabled, 'ทำซ้ำ = รีเซ็ตอีกครั้ง');
    await stage('editor-compose', { straighten: -3, undone: tilted });

    const canvasMean = () => {
      const c = tid('editor-preview');
      if (!c || c.width === 0) return 0;
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let sum = 0;
      for (let i = 0; i < d.length; i += 16) sum += d[i] + d[i + 1] + d[i + 2];
      return sum / (d.length / 16) / 3;
    };
    await click(tid('editor-crop-toggle'), 'พับตัดและหมุน');
    const dark = await waitFor(() => canvasMean() || null, 'ตัวอย่างภาพบน canvas (อ่านพิกเซลได้)', 30000);
    // ปรับอัตโนมัติ (DECISIONS ข้อ 74): ค่าแสงคิดใหม่ ไม่ต่อจากค่าที่ลากไว้ · กดซ้ำได้ค่าเดิมและบอกว่าพอดีแล้ว
    const lightValues = () => ['exposure', 'shadows', 'whites', 'blacks'].map((k) => Number(tid(`editor-${k}`).value));
    await type(tid('editor-exposure'), '-2');
    await click(tid('editor-auto'), 'ปรับอัตโนมัติ');
    await waitFor(() => lightValues()[0] >= -1, 'ปรับอัตโนมัติแทนค่าแสงที่ลากไว้');
    const suggested = lightValues();
    await click(tid('editor-auto'), 'ปรับอัตโนมัติซ้ำ');
    await waitFor(() => all('[data-sonner-toast]').some((t) => text(t).includes('แสงของรูปนี้พอดีแล้ว')), 'บอกว่าไม่ได้ปรับเพิ่ม');
    expect(String(lightValues()) === String(suggested), `กดซ้ำได้ค่าเดิม (ได้ ${lightValues()} จาก ${suggested})`);
    // เงาและจุดขาวที่ตั้งไว้ก่อน (ของ preset) ไม่ถูกล้างเป็น 0
    await type(tid('editor-shadows'), '10');
    await type(tid('editor-whites'), '15');
    await type(tid('editor-exposure'), '-2');
    await click(tid('editor-auto'), 'ปรับอัตโนมัติต่อจาก preset');
    await waitFor(() => lightValues()[0] >= -1, 'ปรับอัตโนมัติแทนค่าแสง');
    expect(lightValues()[1] >= 10 && lightValues()[2] >= 15, `เงาและจุดขาวที่ตั้งไว้ยังอยู่ (ได้ ${lightValues()})`);
    // ผลที่มาช้าไม่ทับสิ่งที่ทำทีหลัง (DECISIONS ข้อ 78): กดปรับอัตโนมัติแล้วรีเซ็ตก่อนผลมาถึง = ค่าที่รีเซ็ตต้องอยู่
    // (คอนทราสต์ + รีเซ็ตแสงและสี: แถบที่ปรับอัตโนมัติเปลี่ยนมีค่าเท่าเดิมก่อนและหลังรีเซ็ต)
    for (const [slider, value, resetId] of [['editor-exposure', '-2', 'editor-reset'], ['editor-contrast', '20', 'editor-reset-light']]) {
      await click(tid('editor-reset'), 'เริ่มจากค่าตั้งต้น');
      await type(tid(slider), value);
      tid('editor-auto').click();
      tid(resetId).click();
      const lateUntil = Date.now() + 1500;
      while (Date.now() < lateUntil) {
        await sleep(50);
        expect(lightValues().every((v) => v === 0), `ผลที่มาหลัง ${resetId} ไม่ทับค่าที่รีเซ็ต (ได้ ${lightValues()})`);
      }
    }
    if (!tid('editor-reset-light').disabled) await click(tid('editor-reset-light'), 'รีเซ็ตแสงและสี');
    await waitFor(() => lightValues().every((v) => v === 0) && Math.abs(canvasMean() - dark) < 1, 'กลับเป็นภาพก่อนปรับ');
    await stage('editor-auto', { suggested });

    await type(tid('editor-exposure'), '1');
    const bright = await waitFor(() => (canvasMean() > dark + 10 ? canvasMean() : null), 'ตัวอย่างสว่างขึ้นเมื่อเพิ่มค่าแสง');
    await stage('editor-light', { mean: [Math.round(dark), Math.round(bright)] });

    // ── แป้น + − (DECISIONS ข้อ 86): ค่าแสงเป็นค่าเริ่มต้น · คลิกแถบไหน ปรับแถบนั้น · กดถี่ ๆ = เลิกทำขั้นเดียว · ไม่ขยายภาพ
    {
      const press = (code, key) => window.dispatchEvent(new KeyboardEvent('keydown', { code, key, bubbles: true, cancelable: true }));
      const value = (k) => Number(tid(`editor-${k}`).value);
      const grab = (k) => tid(`editor-${k}`).dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, cancelable: true, pointerId: 6, button: 0, pointerType: 'mouse' }));
      const release = () => window.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 6, button: 0, pointerType: 'mouse' }));
      const width0 = tid('editor-preview').getBoundingClientRect().width;
      grab('exposure');
      release();
      press('Equal', '=');
      await waitFor(() => value('exposure') === 1.1, '+ = เพิ่มค่าแสง');
      expect(text(await see('editor-keyed')).includes('+1.10 EV'), `บอกค่าที่ได้บนภาพ (ได้ "${text(tid('editor-keyed'))}")`);
      press('Minus', 'ข'); // แป้นไทย
      await waitFor(() => value('exposure') === 1, '− = ลดค่าแสง');
      grab('contrast');
      release();
      await waitFor(() => tid('editor-contrast').closest('[data-key-target]'), 'คลิกคอนทราสต์ = แถบที่ + − ปรับ');
      for (let i = 1; i <= 3; i++) {
        press('Minus', '-');
        await waitFor(() => value('contrast') === -5 * i, `− ครั้งที่ ${i} ลดคอนทราสต์`);
      }
      expect(value('exposure') === 1 && tid('editor-preview').getBoundingClientRect().width === width0, 'ค่าแสงและขนาดภาพไม่เปลี่ยน');
      await click(tid('editor-undo'), 'เลิกทำ');
      await waitFor(() => value('contrast') === 0, 'กดถี่ ๆ = ขั้นเดียว');
      grab('exposure');
      release();
      await stage('editor-keys');
    }

    // ── ช่องขยาย 100% (DECISIONS ข้อ 49): ภาพเต็มขนาดวาดใน Rust ส่งมาเป็น bytes · ตามค่าที่แต่ง · คลิกเลือกจุดบนภาพใหญ่
    const loupeMean = () => {
      const c = tid('editor-loupe-canvas');
      if (!c || c.width === 0 || c.classList.contains('invisible')) return 0;
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let sum = 0;
      for (let i = 0; i < d.length; i += 4) sum += d[i] + d[i + 1] + d[i + 2];
      return sum / (d.length / 4) / 3;
    };
    await click(tid('editor-loupe-toggle'), 'เปิดช่องขยาย 100%');
    const loupeBright = await waitFor(() => loupeMean() || null, 'ช่องขยาย 100% มีภาพ', 60000);
    const loupeSize = [tid('editor-loupe-canvas').width, tid('editor-loupe-canvas').height];
    expect(loupeSize[0] > 100 && loupeSize[1] > 100, `ช่องขยายมีขนาดจริง (ได้ ${loupeSize})`);
    await type(tid('editor-exposure'), '0');
    const loupeDark = await waitFor(() => (loupeMean() < loupeBright - 10 ? loupeMean() : null), 'ช่องขยายมืดลงเมื่อลดค่าแสง');
    await type(tid('editor-exposure'), '1');
    await waitFor(() => loupeMean() > loupeDark + 10, 'ช่องขยายสว่างกลับเมื่อเพิ่มค่าแสง');
    await click(tid('editor-loupe-pick'), 'เลือกจุดของช่องขยาย');
    const loupeTarget = await see('editor-loupe-target');
    const before100 = loupeMean();
    const spot = loupeTarget.getBoundingClientRect();
    loupeTarget.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, clientX: spot.left + spot.width * 0.15, clientY: spot.top + spot.height * 0.15 }));
    await waitFor(() => !tid('editor-loupe-target'), 'เลือกจุดแล้วออกจากโหมดเลือก');
    await waitFor(() => loupeMean() > 0 && loupeMean() !== before100, 'ช่องขยายย้ายไปจุดที่คลิก');
    await click(tid('editor-loupe-toggle'), 'ปิดช่องขยาย 100%');
    expect(!tid('editor-loupe-canvas'), 'ช่องขยายปิดแล้ว');
    // คำสั่งคืนหน่วยความจำของภาพเต็มขนาดรับชื่อช่องแบบที่หน้าจอส่ง (หน้าจอไม่แจ้งผู้ใช้เมื่อคำสั่งนี้ล้ม จึงตรวจตรงนี้)
    await rpc('close_loupe', { photoId: 'e2e' });
    await stage('editor-loupe', { size: loupeSize, mean: [Math.round(loupeDark), Math.round(loupeBright)] });

    // ── ขยายภาพใหญ่ และดูก่อนปรับจากแถบใต้ภาพ (DECISIONS ข้อ 76) · ภาพทดสอบกว้าง 1200 px จึงไม่ถึงชั้นภาพเต็มขนาด (เริ่มเมื่อขยายเกิน 2400 px)
    {
      const press = (code, key, kind = 'keydown', more = {}) => window.dispatchEvent(new KeyboardEvent(kind, { code, key, bubbles: true, cancelable: true, ...more }));
      const box = () => tid('editor-preview').getBoundingClientRect();
      const area = tid('editor-stage').getBoundingClientRect();
      const fitBox = box();
      const isFit = () => text(tid('editor-fit')) === 'พอดีหน้าต่าง' && Math.abs(box().width - fitBox.width) < 1;
      expect(isFit() && tid('editor-zoom-out').disabled, 'เปิดมาพอดีหน้าต่าง');
      press('Equal', '=', 'keydown', { metaKey: true });
      await waitFor(() => box().width > fitBox.width * 1.3 && text(tid('editor-fit')).endsWith('%'), '⌘ + ขยายภาพ');
      press('Digit0', 'จ'); // แป้นไทย: ตำแหน่ง 0 คือ จ
      await waitFor(isFit, '0 = พอดีหน้าต่าง');
      // ล้อเมาส์ขยายรอบตัวชี้: จุดของภาพใต้ตัวชี้อยู่ที่เดิม
      const at = { x: area.left + area.width * 0.45, y: area.top + area.height * 0.55 };
      const under = () => [(at.x - box().left) / box().width, (at.y - box().top) / box().height];
      const spot0 = under();
      tid('editor-stage').dispatchEvent(new WheelEvent('wheel', { bubbles: true, cancelable: true, clientX: at.x, clientY: at.y, deltaY: -400 }));
      await waitFor(() => box().width > fitBox.width * 1.5, 'ล้อเมาส์ขยายภาพ');
      const spot1 = under();
      expect(spot1.every((v, k) => Math.abs(v - spot0[k]) < 0.004), `จุดใต้ตัวชี้อยู่ที่เดิม ${spot0} → ${spot1}`);
      await waitFor(() => canvasMean() > dark + 10, 'ภาพที่ขยายยังเป็นภาพที่ปรับแล้ว');
      await click(tid('editor-fit'), 'พอดีหน้าต่าง');
      await waitFor(isFit, 'ปุ่มกลับพอดีหน้าต่าง');
      const dpr = window.devicePixelRatio || 1;
      const can100 = 1200 > fitBox.width * dpr * 1.01;
      expect(tid('editor-actual').disabled === !can100, `ปุ่ม 100% (พอดีหน้าต่างแสดง ${Math.round(fitBox.width * dpr)} จาก 1200 px)`);
      press('KeyZ', 'ผ');
      if (can100) {
        await waitFor(() => Math.abs(box().width * dpr - 1200) < 2 && tid('editor-actual').getAttribute('aria-pressed') === 'true', 'Z = 100%');
        tid('editor-stage').dispatchEvent(new MouseEvent('dblclick', { bubbles: true, cancelable: true, clientX: at.x, clientY: at.y }));
        await waitFor(isFit, 'ดับเบิลคลิกกลับพอดีหน้าต่าง');
      } else {
        await sleep(200);
        expect(isFit(), 'Z ไม่ขยายรูปที่แสดงเกิน 100% อยู่แล้ว');
      }
      // กดค้างดูก่อนปรับ: ปุ่มใต้ภาพ และแป้น \\ — ปล่อยแล้วกลับเป็นภาพที่ปรับ
      const hold = (kind) => tid('editor-before').dispatchEvent(new PointerEvent(kind, { bubbles: true, cancelable: true, pointerId: 5, button: 0, pointerType: 'mouse' }));
      hold('pointerdown');
      await waitFor(() => Math.abs(canvasMean() - dark) < 1, 'กดค้างที่ปุ่ม = ภาพก่อนปรับ');
      hold('pointerup');
      await waitFor(() => canvasMean() > dark + 10, 'ปล่อยปุ่ม = ภาพที่ปรับ');
      press('Backslash', 'ฃ');
      await waitFor(() => Math.abs(canvasMean() - dark) < 1, 'กด \\ ค้าง = ภาพก่อนปรับ');
      press('Backslash', 'ฃ', 'keyup');
      await waitFor(() => canvasMean() > dark + 10, 'ปล่อย \\ = ภาพที่ปรับ');
      // เส้นเทียบก่อน–หลัง (DECISIONS ข้อ 94): ซ้ายของเส้นเป็นภาพก่อนปรับ · ลากได้ · ลูกศรที่เส้นไม่เปลี่ยนรูป · Y เปิดปิด · ปรับแถบแล้วฝั่งก่อนไม่เปลี่ยน
      await click(tid('editor-compare'), 'เทียบก่อน–หลัง');
      const cut = await see('editor-compare-line');
      const beforeSide = await see('editor-compare-before');
      const meanOf = (c) => {
        const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
        let sum = 0;
        for (let k = 0; k < d.length; k += 4) sum += d[k] + d[k + 1] + d[k + 2];
        return sum / (d.length / 4) / 3;
      };
      await waitFor(() => Math.abs(meanOf(beforeSide.querySelector('canvas')) - dark) < 1.5 && canvasMean() > dark + 10, 'ซ้าย = ก่อนปรับ ขวา = ที่ปรับ');
      const cutX = () => cut.getBoundingClientRect().left + cut.getBoundingClientRect().width / 2;
      const middle = cutX();
      const grabLine = (kind, x) => cut.dispatchEvent(new PointerEvent(kind, { bubbles: true, cancelable: true, pointerId: 6, button: 0, clientX: x, clientY: at.y, pointerType: 'mouse' }));
      const capture = Element.prototype.setPointerCapture;
      Element.prototype.setPointerCapture = function () {}; // pointer จำลองจับไม่ได้ (NotFoundError)
      grabLine('pointerdown', middle + 5);
      grabLine('pointermove', middle + 65);
      grabLine('pointerup', middle + 65);
      Element.prototype.setPointerCapture = capture;
      await waitFor(() => Math.abs(cutX() - middle - 60) < 1.5, 'ลากเส้นไปเท่าที่เมาส์ขยับ');
      const onPhoto = location.hash;
      cut.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', code: 'ArrowLeft', bubbles: true, cancelable: true }));
      await waitFor(() => cutX() < middle + 59, 'ลูกศรเลื่อนเส้น');
      expect(location.hash === onPhoto, 'ลูกศรที่เส้นไม่เปลี่ยนรูป');
      await stage('editor-compare');
      press('KeyY', 'ั');
      await waitFor(() => !tid('editor-compare-line') && tid('editor-compare').getAttribute('aria-pressed') === 'false', 'Y = ปิดเส้นเทียบ');
      await stage('editor-zoom', { dpr, fitPx: Math.round(fitBox.width * dpr), can100 });
    }

    const canvasAt = (fx, fy) => {
      const c = tid('editor-preview');
      const d = c.getContext('2d').getImageData(Math.round(c.width * fx) - 2, Math.round(c.height * fy) - 2, 5, 5).data;
      const sum = [0, 0, 0];
      for (let i = 0; i < d.length; i += 4) for (let k = 0; k < 3; k++) sum[k] += d[i + k];
      return sum.map((v) => v / (d.length / 4));
    };
    // นำเข้า preset .xmp ผ่าน picker ของแอป (คำตอบที่ 4 ของ PURI_E2E_PICK) แล้วใช้กับรูปนี้
    const cornerPlain = canvasAt(0.06, 0.08);
    // ทุกแท็บต้องอยู่ในแถบแท็บ — แท็บ Preset เคยล้นออกนอกแผงจนมองไม่เห็น ขณะที่ el.click() ข้างล่างยังกดได้ตามปกติ
    {
      const bar = tid('editor-tab-presets').parentElement.getBoundingClientRect();
      const outside = ['light', 'beauty', 'filters', 'masks', 'presets'].filter((t) => {
        const b = tid(`editor-tab-${t}`).getBoundingClientRect();
        return b.left < bar.left - 0.5 || b.right > bar.right + 0.5;
      });
      expect(outside.length === 0, `แท็บของหน้าแต่งภาพอยู่ในแถบทั้งหมด (ล้นออกนอกแถบ: ${outside.join(', ')})`);
    }
    // ฟิลเตอร์ (DECISIONS ข้อ 97): ภาพย่อวาดจากรูปนี้เอง · ชี้ = ลองบนภาพใหญ่ · กด = ใช้ · กดซ้ำ = เอาออก · ความแรงและโปรดจำไว้
    {
      const like = (a, b, d = 1) => a.every((v, k) => Math.abs(v - b[k]) <= d);
      const gray = (c) => Math.max(...c) - Math.min(...c) <= 2;
      const at = [0.06, 0.08];
      const plain = canvasAt(...at);
      const undoOff = tid('editor-undo').disabled;
      expect(!gray(plain), `จุดที่วัดของภาพมีสี (${plain.map(Math.round)})`);
      await click(tid('editor-tab-filters'), 'แท็บฟิลเตอร์');
      await click(await see('filter-view-all'), 'ฟิลเตอร์ทั้งหมด');
      const tiles = () => all('[data-testid="editor-filters"] canvas');
      await waitFor(() => tiles().length > 30 && tiles().every((c) => c.width > 1 && c.width !== 300), 'ภาพย่อของทุกฟิลเตอร์วาดแล้ว');
      const center = (id) => {
        const c = tid(`filter-${id}`).querySelector('canvas');
        return [...c.getContext('2d').getImageData(Math.round(c.width * at[0]), Math.round(c.height * at[1]), 1, 1).data].slice(0, 3);
      };
      expect(like(center('none'), plain, 24) && gray(center('mono-bold')), `ภาพย่อมาจากรูปนี้ และขาวดำไม่มีสี (${center('none')} · ${center('mono-bold')} · ภาพ ${plain.map(Math.round)})`);
      const over = (el, type) => el.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerType: 'mouse' }));
      over(tid('filter-mono-bold'), 'pointerover');
      await waitFor(() => gray(canvasAt(...at)), 'ชี้ที่ขาวดำ = ลองบนภาพใหญ่');
      expect(tid('filter-none').getAttribute('aria-pressed') === 'true' && tid('editor-undo').disabled === undoOff, 'แค่ชี้ยังไม่ถือว่าใช้');
      over(tid('filter-mono-bold'), 'pointerout');
      await waitFor(() => like(canvasAt(...at), plain), 'เลิกชี้ = ภาพเดิม');
      await click(tid('filter-mono-bold'), 'ใช้ขาวดำ');
      await waitFor(() => tid('filter-mono-bold').getAttribute('aria-pressed') === 'true' && gray(canvasAt(...at)), 'ภาพเป็นขาวดำ');
      expect((await see('editor-filter-amount')).value === '100', 'ขาวดำเริ่มที่ความแรงเต็ม');
      await type(tid('editor-filter-amount'), '0');
      await waitFor(() => like(canvasAt(...at), plain), 'ความแรง 0 = ภาพเดิม');
      await type(tid('editor-filter-amount'), '100');
      await click(tid('filter-mono-bold'), 'กดซ้ำ');
      await waitFor(() => tid('filter-none').getAttribute('aria-pressed') === 'true' && like(canvasAt(...at), plain), 'กดซ้ำ = เอาออก');
      await click(tid('editor-undo'), 'เลิกทำ');
      await waitFor(() => tid('filter-mono-bold').getAttribute('aria-pressed') === 'true', 'เลิกทำแล้วฟิลเตอร์กลับมา');
      await click(tid('filter-star-mono-bold'), 'เก็บไว้ในโปรด');
      await click(tid('filter-view-starred'), 'หมวดโปรด');
      await waitFor(() => tiles().length === 2 && tid('filter-mono-bold'), 'โปรดมีขาวดำ');
      await stage('editor-filters');
      await click(tid('filter-star-mono-bold'), 'เอาออกจากโปรด');
      await click(tid('filter-view-all'), 'ฟิลเตอร์ทั้งหมด');
      await click(await see('filter-none'), 'ไม่ใส่');
      await waitFor(() => like(canvasAt(...at), plain), 'ไม่ใส่ฟิลเตอร์ = ภาพเดิม');
    }
    await click(tid('editor-tab-presets'), 'แท็บ Preset');
    await click(await see('preset-import'), 'นำเข้า .xmp');
    const imported = await see('preset-imported', 'หน้าต่างผลการนำเข้า');
    // Texture นำเข้าได้แล้ว (DECISIONS ข้อ 27) · Profile ยังทำตามไม่ได้
    expect(text(imported).includes('พื้นผิว +15') && text(imported).includes('Adobe Vivid'), `บอกส่วนที่นำเข้าได้/ไม่ได้ (ได้ "${text(imported)}")`);
    await click(tid('preset-imported-apply'), 'ใช้กับรูปนี้');
    await waitFor(() => tids('preset-item').some((b) => b.getAttribute('aria-pressed') === 'true'), 'preset ที่นำเข้าถูกใช้อยู่');
    // กด preset ที่ติ๊กอยู่อีกครั้ง = เลิกใช้ กลับเป็นค่าก่อนใช้ (DECISIONS ข้อ 20) แล้วใช้ใหม่
    {
      const on = () => tids('preset-item').find((b) => b.getAttribute('aria-pressed') === 'true');
      await click(on(), 'เลิกใช้ preset');
      await waitFor(() => !on(), 'ติ๊กหายไป');
      await waitFor(() => canvasAt(0.06, 0.08).every((v, k) => Math.abs(v - cornerPlain[k]) <= 1), 'ภาพกลับเป็นก่อนใช้ preset');
      await click(tids('preset-item')[0], 'ใช้ preset อีกครั้ง');
      await waitFor(on, 'preset ถูกใช้อีกครั้ง');
    }
    // รอภาพตัวอย่างวาดตาม preset ก่อนไปต่อ — ขั้นปรับเฉพาะส่วนวัดค่า "ก่อน" ที่มุมนี้ (บนจอ Retina ภาพตัวอย่างใหญ่ 4 เท่า วาดช้า
    // เคยได้ค่าของภาพก่อนใช้ preset แล้วล้มที่ "ฉากหลังเท่าเดิม")
    await waitFor(() => canvasAt(0.06, 0.08).some((v, k) => Math.abs(v - cornerPlain[k]) > 3), 'ภาพตัวอย่างวาดตาม preset ที่นำเข้า');
    // ปรับเพิ่มแล้วบันทึกเป็น preset ของตัวเอง
    await click(tid('editor-tab-light'), 'แท็บแสงและสี');
    // preset ที่ใช้อยู่มีค่า HSL ส่วนนี้จึงเปิดเองแล้ว (เปิดเฉพาะเมื่อยังพับอยู่)
    if (tid('editor-hsl-toggle').getAttribute('aria-expanded') !== 'true') await click(tid('editor-hsl-toggle'), 'เปิดส่วน HSL');
    expect(tid('editor-hsl-toggle').getAttribute('aria-expanded') === 'true', 'ส่วน HSL เปิดเองเมื่อมีค่าที่ปรับไว้');
    // ทีละสี (DECISIONS ข้อ 88): เลือกสีแดง ปรับความอิ่ม แล้วเปลี่ยนเป็นส้ม — ค่าของแต่ละสีแยกกัน + − ตามไปที่สีใหม่ รีเซ็ตเฉพาะสีที่เลือก
    {
      await click(await see('editor-hsl-mode-color'), 'โหมดทีละสี');
      await click(await see('editor-hsl-color-0'), 'สีแดง');
      const redBefore = Number((await see('editor-hsl-sat-0')).value);
      await type(tid('editor-hsl-sat-0'), '30');
      const mouse = { bubbles: true, cancelable: true, pointerId: 7, button: 0, pointerType: 'mouse' };
      tid('editor-hsl-sat-0').dispatchEvent(new PointerEvent('pointerdown', mouse));
      window.dispatchEvent(new PointerEvent('pointerup', mouse));
      await waitFor(() => tid('editor-hsl-sat-0').closest('[data-key-target]'), 'ความอิ่มของสีแดง = แถบที่ + − ปรับ');
      await click(tid('editor-hsl-color-1'), 'สีส้ม');
      await see('editor-hsl-sat-1');
      expect(!tid('editor-hsl-sat-0') && tids('editor-hsl-toggle').length === 1, 'เห็นเฉพาะแถบของสีที่เลือก');
      const orangeBefore = Number(tid('editor-hsl-sat-1').value);
      const press = (code, k) => window.dispatchEvent(new KeyboardEvent('keydown', { code, key: k, bubbles: true, cancelable: true }));
      press('Equal', '=');
      await waitFor(() => Number(tid('editor-hsl-sat-1').value) === orangeBefore + 5, '+ ปรับความอิ่มของสีที่เปลี่ยนมา');
      press('Minus', '-');
      await waitFor(() => Number(tid('editor-hsl-sat-1').value) === orangeBefore, '− คืนค่าเดิม');
      await click(tid('editor-hsl-color-0'), 'กลับไปสีแดง');
      expect(Number((await see('editor-hsl-sat-0')).value) === 30, 'ค่าของสีแดงยังอยู่');
      await click(await see('editor-hsl-color-reset'), 'รีเซ็ตสีนี้');
      await waitFor(() => Number(tid('editor-hsl-sat-0').value) === 0, 'สีแดงกลับเป็น 0');
      await type(tid('editor-hsl-sat-0'), String(redBefore));
      await click(tid('editor-hsl-mode-lum'), 'ความสว่างของทุกสี');
    }
    await type(await see('editor-hsl-lum-1'), '45');
    await click(tid('editor-tab-presets'), 'แท็บ Preset');
    await click(await see('preset-save'), 'บันทึกค่าปัจจุบัน');
    await type(await see('preset-name-input'), 'ผิวสว่าง e2e');
    await click(tid('preset-name-confirm'), 'บันทึก preset');
    await waitFor(() => tids('preset-item').length === 2, 'preset สองอัน');
    await stage('editor-presets', { presets: tids('preset-item').map((b) => text(b)) });

    // ปรับเฉพาะส่วน (DECISIONS ข้อ 28): บริเวณใบหน้าจากกรอบที่ระบุไว้ → เปลี่ยนเฉพาะผิวหน้า ฉากหลังเท่าเดิม
    // (ผิวของรูปนี้สว่างเกือบขาวแล้วจาก preset ข้างบน "ผิวขาวใส" จึงสว่างขึ้นได้นิดเดียว — ใช้ค่าแสง −1 ของบริเวณให้เห็นผลชัด)
    await click(tid('editor-tab-masks'), 'แท็บเฉพาะส่วน');
    // Mask ตัวคน (DECISIONS ข้อ 40): เทสต์นี้ปิดตัวแยกตัวคน (PURI_DISABLE_FACE_ENGINE) → ปุ่มกดไม่ได้พร้อมเหตุผล ไม่ค้างหรือหายไป
    const addSubject = await see('mask-add-subject');
    expect(addSubject.disabled, 'ปุ่ม “ตัวคน (AI)” กดไม่ได้เมื่อไม่มีตัวแยกตัวคน');
    expect(text(tid('mask-panel')).includes('ยังไม่มีตัวแยกตัวคน'), 'บอกเหตุที่ใช้ Mask ตัวคนไม่ได้');
    // ลบคน/สิ่งของ (ข้อ 42): ไม่มีตัวแยกตัวคน → บอกเหตุ ไม่มีปุ่มลากกรอบ
    await see('remove-unsupported', 'เหตุที่ลบคน/สิ่งของไม่ได้');
    expect(!tid('remove-draw'), 'ไม่มีปุ่มลากกรอบเมื่อลบไม่ได้');
    // Mask ส่วนของคน (ข้อ 43): ไม่มีตัวแยกตัวคน → ปุ่มผม/ผิว/เสื้อผ้ากดไม่ได้ (เหตุขึ้นครั้งเดียวใต้ปุ่มตัวคน)
    await see('mask-add-part-hair', 'ปุ่ม Mask ผม');
    expect(['hair', 'faceSkin', 'bodySkin', 'clothes'].every((p) => tid(`mask-add-part-${p}`)?.disabled), 'ปุ่มส่วนของคนกดไม่ได้');
    // Mask ท้องฟ้า (ข้อ 44): ปุ่มกดไม่ได้เช่นกัน
    expect((await see('mask-add-sky', 'ปุ่ม Mask ท้องฟ้า')).disabled, 'ปุ่มท้องฟ้ากดไม่ได้เมื่อไม่มีตัวแยกตัวคน');
    await see('mask-add-faces');
    // เครื่องมือเห็นครบโดยไม่ต้องเลื่อน (ข้อ 96) · จอเตี้ย: ทุกหัวข้อพับแล้วเห็นพร้อมกัน
    for (const id of ['remove', 'mask']) await click(tid(`${id}-toggle`), `พับ ${id}`);
    const toolsBox = tid('editor-tools').getBoundingClientRect();
    expect(
      ['remove', 'mask'].every((id) => !tid(`${id}-panel`) && tid(`${id}-toggle`).getBoundingClientRect().bottom <= toolsBox.bottom),
      'พับแล้วเหลือแต่หัวข้อ เห็นครบทุกส่วน',
    );
    for (const id of ['remove', 'mask']) await click(tid(`${id}-toggle`), `กาง ${id}`);
    // แก้มของใบหน้าซ้าย (ใต้ตา) และฉากหลังมุมซ้ายบน
    const [skin0, back0] = [canvasAt(0.3, 0.46), canvasAt(0.06, 0.08)];
    await click(await see('mask-add-faces'), 'เพิ่มบริเวณใบหน้าและผิว');
    await see('mask-editor', 'แผงปรับบริเวณที่เลือก');
    await sleep(1600); // ให้สีแดงที่แสดงบริเวณชั่วครู่หายไปก่อน
    await click(tids('mask-look').find((b) => text(b) === 'ผิวขาวใส'), 'จุดเริ่ม “ผิวขาวใส”');
    await type(await see('mask-exposure'), '-1');
    let last = skin0;
    const skin1 = await waitFor(
      () => {
        last = canvasAt(0.3, 0.46);
        return last[1] < skin0[1] - 20 ? last : null;
      },
      { toString: () => `ผิวหน้าในตัวอย่างมืดลงตามค่าแสงของบริเวณ (ก่อน ${skin0.map(Math.round)} · ล่าสุด ${last.map(Math.round)})` },
    );
    const back1 = canvasAt(0.06, 0.08);
    expect(back1.every((v, k) => Math.abs(v - back0[k]) <= 1), `ฉากหลังเท่าเดิม ${back0} → ${back1}`);
    await stage('editor-masks', { skin: [skin0, skin1].map((s) => s.map(Math.round)), back: [back0, back1].map((s) => s.map(Math.round)), dpr: devicePixelRatio });

    // ไล่ระดับ (DECISIONS ข้อ 45): ลากจากขอบบนลงมาครึ่งภาพ → ค่าแสงของบริเวณ −1 ด้านบนมืดลง ด้านล่างเท่าเดิม แล้วลบ Mask นี้
    // (ขั้นถัดไปอ่านพิกเซลรอบใบหน้า)
    const low0 = canvasAt(0.5, 0.95);
    // มีบริเวณที่เลือกอยู่: ตารางเครื่องมืออยู่หลังปุ่ม "เพิ่มบริเวณ"
    expect(!tid('mask-add-linear'), 'กำลังปรับบริเวณหนึ่ง: ตารางเครื่องมือเก็บไว้');
    await click(await see('mask-add', 'ปุ่มเพิ่มบริเวณ'), 'เพิ่มบริเวณ');
    // พับส่วนนี้ระหว่างถือเครื่องมือ = วางเครื่องมือ ไม่ค้างอยู่โดยมองไม่เห็น
    await click(await see('mask-add-linear'), 'เครื่องมือไล่ระดับ');
    await see('gradient-surface', 'พื้นวาดไล่ระดับ');
    await click(tid('mask-toggle'), 'พับระหว่างถือเครื่องมือ');
    await waitFor(() => !tid('gradient-surface') && !tid('mask-panel'), 'พับแล้ววางเครื่องมือด้วย');
    await click(tid('mask-toggle'), 'กางกลับ');
    if (!tid('mask-add-linear')) await click(await see('mask-add'), 'เพิ่มบริเวณ');
    await click(await see('mask-add-linear'), 'เครื่องมือไล่ระดับ');
    const gsurface = await see('gradient-surface', 'พื้นวาดไล่ระดับ');
    const gr = gsurface.getBoundingClientRect();
    const gp = (kind, fx, fy) =>
      gsurface.dispatchEvent(
        new PointerEvent(kind, { bubbles: true, cancelable: true, clientX: gr.left + gr.width * fx, clientY: gr.top + gr.height * fy, pointerId: 8, button: 0, pointerType: 'mouse' }),
      );
    gp('pointerdown', 0.5, 0.01);
    await sleep(60);
    gp('pointermove', 0.5, 0.3);
    await sleep(60);
    gp('pointermove', 0.5, 0.5);
    await sleep(60);
    gp('pointerup', 0.5, 0.5);
    await waitFor(() => tids('mask-item').some((b) => text(b).includes('ไล่ระดับ')), 'Mask ไล่ระดับในรายการ');
    await see('gradient-handle-full', 'จุดจับของไล่ระดับบนภาพ');
    await sleep(1600); // ให้สีแดงที่แสดงบริเวณชั่วครู่หายไปก่อน
    await type(await see('mask-exposure'), '-1');
    let top = back1;
    await waitFor(
      () => {
        top = canvasAt(0.06, 0.08);
        return top[1] < back1[1] - 15 ? top : null;
      },
      { toString: () => `ด้านบนมืดลงตามไล่ระดับ (ก่อน ${back1.map(Math.round)} · ล่าสุด ${top.map(Math.round)})` },
    );
    const low1 = canvasAt(0.5, 0.95);
    expect(low1.every((v, k) => Math.abs(v - low0[k]) <= 1), `ด้านล่างเท่าเดิม ${low0} → ${low1}`);
    const gi = tids('mask-item').findIndex((b) => text(b).includes('ไล่ระดับ'));
    await click(tids('mask-delete')[gi], 'ลบ Mask ไล่ระดับ');
    await waitFor(() => !tids('mask-item').some((b) => text(b).includes('ไล่ระดับ')), 'Mask ไล่ระดับหายจากรายการ');
    // รอภาพตัวอย่างวาดใหม่หลังลบ — ขั้นแปรงวัดค่า "ก่อน" ที่มุมเดียวกัน (เคยได้ค่าที่ยังมืดจากไล่ระดับ แล้วล้มเป็นครั้งคราว)
    await waitFor(() => canvasAt(0.06, 0.08).every((v, k) => Math.abs(v - back1[k]) <= 3), 'ด้านบนกลับเท่าเดิมหลังลบ Mask ไล่ระดับ');
    await stage('editor-gradient', { top: [back1, top].map((s) => s.map(Math.round)) });

    // แปรง (DECISIONS ข้อ 46): Mask แปรงอันใหม่ → ระบายแถบสั้นมุมซ้ายบน → ค่าแสง −1 มืดลงเฉพาะตรงนั้น ·
    // ⌘Z ย้อนเส้น = กลับเท่าเดิม แล้วลบ Mask นี้
    const spot0 = canvasAt(0.08, 0.08);
    await click(tid('mask-add-brush'), 'เพิ่ม Mask แปรง');
    const bsurface = await see('mask-brush-surface', 'พื้นระบายของแปรง');
    const br = bsurface.getBoundingClientRect();
    const bp = (kind, fx, fy) =>
      bsurface.dispatchEvent(
        new PointerEvent(kind, { bubbles: true, cancelable: true, clientX: br.left + br.width * fx, clientY: br.top + br.height * fy, pointerId: 9, button: 0, pointerType: 'mouse' }),
      );
    // ล้อเมาส์ = ขนาดแปรง · ⌘ + ล้อ = ขยายภาพ โดยวงแปรงอยู่ใต้ตัวชี้ที่เดิม · กด Space ค้าง = มือเลื่อนภาพ (DECISIONS ข้อ 76)
    {
      const [x, y] = [br.left + br.width * 0.4, br.top + br.height * 0.4];
      const wheel = (deltaY, more = {}) => bsurface.dispatchEvent(new WheelEvent('wheel', { bubbles: true, cancelable: true, clientX: x, clientY: y, deltaY, ...more }));
      const size = () => Number(tid('mask-brush-size').value);
      const box = () => tid('editor-preview').getBoundingClientRect();
      const ring = () => {
        const r = tid('mask-brush-cursor').querySelector('circle').getBoundingClientRect();
        return [r.left + r.width / 2, r.top + r.height / 2];
      };
      const [size0, width0] = [size(), box().width];
      bp('pointermove', 0.4, 0.4);
      await see('mask-brush-cursor', 'วงแปรง');
      wheel(-200);
      await waitFor(() => size() > size0 * 1.3, 'กลิ้งล้อ = แปรงใหญ่ขึ้น');
      expect(box().width === width0, 'กลิ้งล้อแล้วภาพไม่ขยาย');
      wheel(-400, { metaKey: true });
      await waitFor(() => box().width > width0 * 1.5, '⌘ + ล้อ = ขยายภาพ');
      const [cx, cy] = ring();
      expect(Math.hypot(cx - x, cy - y) < 1.5, `วงแปรงอยู่ใต้ตัวชี้เดิม (${[cx, cy]} จาก ${[x, y]})`);
      const key = (kind) => tid('mask-brush-mode-add').dispatchEvent(new KeyboardEvent(kind, { key: ' ', code: 'Space', bubbles: true, cancelable: true }));
      key('keydown');
      const hand = await see('editor-pan', 'กด Space = มือเลื่อนภาพ');
      const left0 = box().left;
      const drag = (kind, dx) => hand.dispatchEvent(new PointerEvent(kind, { bubbles: true, cancelable: true, clientX: x + dx, clientY: y, pointerId: 9, button: 0, pointerType: 'mouse' }));
      drag('pointerdown', 0);
      drag('pointermove', -40);
      await waitFor(() => Math.abs(box().left - left0 + 40) < 1.5, 'ลากแล้วภาพเลื่อนตาม');
      drag('pointerup', -40);
      key('keyup');
      await waitFor(() => !tid('editor-pan') && tid('mask-brush-panel'), 'ปล่อย Space = กลับเป็นแปรง');
      expect(tid('mask-brush-undo').disabled, 'เลื่อนภาพไม่ใช่การระบาย');
      await click(tid('editor-fit'), 'พอดีหน้าต่าง');
      await waitFor(() => box().width === width0, 'กลับพอดีหน้าต่าง');
      await type(tid('mask-brush-size'), String(size0));
    }
    bp('pointerdown', 0.02, 0.08);
    for (const fx of [0.05, 0.08, 0.11, 0.14]) {
      await sleep(40);
      bp('pointermove', fx, 0.08);
    }
    await sleep(40);
    bp('pointerup', 0.14, 0.08);
    await waitFor(() => text(tid('mask-brush-count')).includes('1 เส้น'), 'นับเส้นที่ระบาย');
    await click(await see('mask-brush-done'), 'ระบายเสร็จ');
    await type(await see('mask-exposure'), '-1');
    let painted = spot0;
    await waitFor(
      () => {
        painted = canvasAt(0.08, 0.08);
        return painted[1] < spot0[1] - 15 ? painted : null;
      },
      { toString: () => `ตรงที่ระบายมืดลง (ก่อน ${spot0.map(Math.round)} · ล่าสุด ${painted.map(Math.round)})` },
    );
    const low2 = canvasAt(0.5, 0.95);
    expect(low2.every((v, k) => Math.abs(v - low0[k]) <= 1), `ส่วนที่ไม่ได้ระบายเท่าเดิม ${low0} → ${low2}`);
    expect(text(tids('mask-item').find((b) => text(b).includes('แปรง'))).includes('ความแรง'), 'Mask แปรงในรายการ');
    await click(await see('mask-brush-start'), 'ระบายต่อ');
    // ⌘Z ย้อนทีละขั้นตามลำดับที่ทำ: ค่าแสงที่ปรับทีหลังก่อน แล้วจึงเส้นที่ระบาย
    const pressUndo = () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ผ', code: 'KeyZ', metaKey: true, bubbles: true }));
    pressUndo();
    await waitFor(() => Number(tid('mask-exposure')?.value ?? 0) === 0 && text(tid('mask-brush-count')).includes('1 เส้น'), 'ย้อนค่าแสงของ Mask เส้นยังอยู่');
    pressUndo();
    await waitFor(() => tid('mask-brush-undo')?.disabled && !tid('mask-brush-count'), 'ย้อนเส้นล่าสุด');
    let undone = painted;
    await waitFor(
      () => {
        undone = canvasAt(0.08, 0.08);
        return undone.every((v, k) => Math.abs(v - spot0[k]) <= 1) ? undone : null;
      },
      { toString: () => `ย้อนแล้วกลับเท่าเดิม (ก่อน ${spot0.map(Math.round)} · ล่าสุด ${undone.map(Math.round)})` },
    );
    const bi = tids('mask-item').findIndex((b) => text(b).includes('แปรง'));
    await click(tids('mask-delete')[bi], 'ลบ Mask แปรง');
    await waitFor(() => !tids('mask-item').some((b) => text(b).includes('แปรง')), 'Mask แปรงหายจากรายการ');
    await stage('editor-brush', { painted: [spot0, painted].map((s) => s.map(Math.round)) });

    // รีทัชใบหน้า (DECISIONS ข้อ 31): หน้าผอม "มาก" ดัดเฉพาะขอบหน้า — ภาพรอบขอบหน้าเปลี่ยน กลางหน้าเท่าเดิม
    const snap = () => {
      const c = tid('editor-preview');
      return c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    };
    const flat0 = snap();
    const centre0 = canvasAt(0.3, 0.42);
    await click(tid('editor-tab-beauty'), 'แท็บแต่งหน้า');
    // ตัวผอม (ข้อ 41): ไม่มีตัวแยกตัวคน → เลือกแล้วบอกเหตุแทนแถบปรับ
    await click(await see('retouch-tool-body', 'ช่องตัวผอม'), 'เลือกตัวผอม');
    await see('body-unsupported', 'เหตุที่ใช้ตัวผอมไม่ได้');
    expect(!tid('retouch-body-level') && !tid('retouch-body-slider'), 'ไม่มีแถบปรับตัวผอมเมื่อใช้ไม่ได้');
    // แต่งหน้า (ข้อ 98): เทสต์นี้ไม่มีตัวหาจุดบนใบหน้า → เครื่องมือที่ต้องใช้บอกเหตุ แบบอัตโนมัติกดไม่ได้ · เครื่องมือเห็นครบโดยไม่ต้องเลื่อน
    await click(tid('retouch-tool-teeth'), 'เลือกฟันขาว');
    await see('beauty-unsupported', 'เหตุที่ใช้ฟันขาวไม่ได้');
    expect(['natural', 'glow', 'full'].every((k) => tid(`beauty-auto-${k}`).disabled), 'แบบอัตโนมัติกดไม่ได้เมื่อไม่มีตัวหาจุด');
    for (const key of ['eyeSize', 'smile', 'mouthSize', 'lips', 'blush', 'eyeShadow', 'eyeLiner', 'brows', 'contour', 'chinLength', 'noseSlim']) {
      await click(tid(`retouch-tool-${key}`), `เลือก ${key}`);
      await see(`retouch-${key}`, `แถบปรับของ ${key}`);
      expect(!!tid('beauty-unsupported') && !tid(`retouch-${key}-slider`) && !tid(`retouch-${key}-color`), `${key} บอกเหตุที่ใช้ไม่ได้`);
    }
    await click(tid('retouch-tool-thin'), 'เลือกหน้าผอม');
    expect(tids('beauty-person').length === 2 && text(tid('beauty-person-name')).includes('ทุกคน'), 'เลือกแต่งทีละคนได้ เริ่มที่ทุกคน');
    await click(tids('retouch-thin-level').find((b) => text(b) === 'มาก'), 'หน้าผอม มาก');
    await waitFor(() => tid('retouch-tool-thin-value') && text(tid('retouch-tool-thin-value')) === '80', 'ช่องหน้าผอมบอกค่าที่ใช้อยู่');
    await waitFor(() => {
      const d = snap();
      for (let i = 0; i < d.length; i += 4) if (Math.abs(d[i] - flat0[i]) > 8) return true;
      return null;
    }, 'ขอบหน้าในตัวอย่างขยับ');
    const centre1 = canvasAt(0.3, 0.42);
    expect(centre1.every((v, k) => Math.abs(v - centre0[k]) <= 3), `กลางหน้าไม่ขยับ ${centre0.map(Math.round)} → ${centre1.map(Math.round)}`);
    await stage('editor-retouch');
    // เฉพาะคนที่สอง: หน้าผอมคนเดียวเป็น "เบา" แล้วกลับไปใช้ค่าของทุกคน
    await click(tids('beauty-person')[1], 'เลือกคนที่สอง');
    await click(tids('retouch-thin-level').find((b) => text(b) === 'เบา'), 'หน้าผอม เบา เฉพาะคนนี้');
    await waitFor(() => tids('beauty-person-own').length === 1 && text(tid('retouch-tool-thin-value')) === '25', 'คนนี้มีค่าของตัวเอง');
    await click(tid('beauty-person-all'), 'กลับไปทุกคน');
    await waitFor(() => text(tid('retouch-tool-thin-value')) === '80', 'ค่าของทุกคนเท่าเดิม');
    await click(tids('beauty-person')[1], 'เลือกคนที่สองอีกครั้ง');
    await click(await see('beauty-person-share', 'ปุ่มใช้ค่าของทุกคน'), 'ใช้ค่าของทุกคน');
    await waitFor(() => tids('beauty-person-own').length === 0 && text(tid('retouch-tool-thin-value')) === '80', 'ไม่มีค่าแยกแล้ว');

    // ฟิลเตอร์ที่เลือกบันทึกไปกับรูป และใช้ preset แล้วยังอยู่ (ตรวจข้างล่าง)
    await click(tid('editor-tab-filters'), 'แท็บฟิลเตอร์');
    await click(await see('filter-saffron'), 'จีวรสวย');
    await waitFor(() => tid('filter-saffron').getAttribute('aria-pressed') === 'true', 'ใช้จีวรสวย');
    await click(tid('editor-tab-masks'), 'แท็บเฉพาะส่วน');
    await click(tid('editor-save'), 'บันทึกการแต่ง');
    await waitFor(() => !tid('photo-editor'), 'ปิดหน้าแต่งภาพหลังบันทึก');
    const edit = (await rpc('get_photo_details', { photoId: editedId })).edit;
    expect(edit?.settings.adjust.exposure === 0.4 && edit.settings.adjust.lum[1] === 45, `ค่าที่บันทึก: ${JSON.stringify(edit?.settings.adjust)}`);
    const mask = edit?.settings.masks?.[0];
    expect(
      edit.settings.masks.length === 1 && mask.area.boxes.length === 2 && mask.adjust.texture === -35 && mask.adjust.exposure === -1,
      `Mask ที่บันทึก: ${JSON.stringify(mask)}`,
    );
    expect(edit.settings.filter?.id === 'saffron' && edit.settings.filter.amount === 80, `ฟิลเตอร์ที่บันทึก: ${JSON.stringify(edit.settings.filter)}`);
    const retouch = edit.settings.retouch;
    expect(retouch?.thin === 80 && retouch.faces.length === 2, `รีทัชที่บันทึก: ${JSON.stringify(retouch)}`);
    await waitFor(() => all('[data-testid="viewer-image-box"] img').some((i) => i.naturalWidth > 0), 'ภาพที่แต่งแล้วโหลดในตัวดูภาพ');
    await click(tid('viewer-close'), 'ปิดตัวดูภาพ');
    await waitFor(() => !tid('photo-viewer'), 'ปิดตัวดูภาพแล้ว');

    // ใช้ preset ของตัวเองกับทุกรูปในผลค้นหาจากแถบเลือกรูป
    for (const card of tids('photo-card')) await click(tid('photo-card-select', card), 'เลือกรูป');
    await click(await see('apply-preset-button'), 'ใช้ preset');
    await see('apply-preset');
    await click(tids('apply-preset-option').find((o) => text(o).includes('ผิวสว่าง e2e')), 'เลือก preset ของตัวเอง');
    await click(tid('apply-preset-confirm'), 'ใช้กับรูปที่เลือก');
    await waitFor(() => !tid('apply-preset'), 'ปิดหน้าต่างหลังใช้ preset');
    const ids = (await rpc('query_photos', { text: 'IMG_0248', limit: 50 })).items.map((i) => i.id);
    expect(ids.length === 2, `ผลค้นหา IMG_0248 สองรูป: ${ids.length}`);
    for (const id of ids) {
      const a = (await rpc('get_photo_details', { photoId: id })).edit?.settings.adjust;
      expect(a?.lum[1] === 45 && a.exposure === 0.4, `รูป ${id} ได้ค่าของ preset: ${JSON.stringify(a)}`);
    }
    const kept = (await rpc('get_photo_details', { photoId: editedId })).edit.settings;
    expect(kept.masks?.length === 1 && kept.filter?.id === 'saffron', 'ใช้ preset (แสงและสี) แล้วการปรับเฉพาะส่วนและฟิลเตอร์ของรูปยังอยู่');
    await stage('apply-preset-many', { photos: ids.length });
    await click(tid('selection-clear'), 'ล้างที่เลือก');

    // ── แต่งทีละรูป (DECISIONS ข้อ 32): กิจกรรม → เฉพาะรูปที่ยังไม่แต่ง → แต่งทีละรูป → ปุ่มไปรูปถัดไป = บันทึกเองแล้วไปต่อ (ไม่ได้แต่ง = ไปเฉย ๆ)
    location.hash = `#/events/${ai.id}?ed=unedited`;
    await waitFor(() => tids('photo-card').length === 5 && !photoCard('IMG_0248.jpg'), 'เฉพาะห้ารูปที่ยังไม่แต่ง (IMG_0248 แต่งแล้ว)');
    const progress = await see('edit-progress');
    expect(text(progress).includes('แต่งแล้ว 1 จาก 6'), `ความคืบหน้าของงาน (ได้ "${text(progress)}")`);
    const [savedId, skippedId] = ['IMG_0249.jpg', 'IMG_0250.jpg'].map((f) => photoCard(f).dataset.photoId);
    await click(await see('edit-in-order'), 'แต่งทีละรูป');
    const editing = () => {
      const name = tid('editor-filename');
      return name ? text(name) : null;
    };
    await waitFor(() => editing() === 'IMG_0249.jpg', 'หน้าแต่งภาพเปิดรูปแรกที่ยังไม่แต่งเอง');
    expect(text(tid('editor-position')) === '1 / 5', `บอกลำดับของรูป (ได้ "${text(tid('editor-position'))}")`);
    // แท็บที่ใช้ล่าสุดยังเปิดอยู่ (DECISIONS ข้อ 84): รอบก่อนจบที่แท็บเฉพาะส่วน
    expect(tid('editor-tab-masks').getAttribute('aria-selected') === 'true', 'เข้าแต่งใหม่ได้แท็บเดิมที่ใช้ล่าสุด');
    await click(tid('editor-tab-light'), 'แท็บแสงและสี');
    if (!tid('editor-rotate-right')) await click(tid('editor-crop-toggle'), 'เปิดตัดและหมุน');
    await click(tid('editor-rotate-right'), 'หมุนขวา');
    // แอปแจ้ง "รูปเปลี่ยน" ก่อนคืนผลการบันทึก: บนเครื่องช้ารายการ "ยังไม่แต่ง" อาจโหลดใหม่เสร็จก่อน (รูปที่เพิ่งบันทึกหลุดจากชุด)
    // — เดิมหน้าแต่งภาพปิดแทนที่จะไปรูปถัดไป (Windows ของ CI ล้มเป็นครั้งคราว) · หน่วงผลการบันทึกไว้จนรายการโหลดใหม่ ให้เกิดทุกครั้ง
    // (`__TAURI_INTERNALS__.invoke` เขียนทับไม่ได้ แต่ IPC ของ Tauri ส่งคำสั่งด้วย `fetch` ของหน้าต่าง โดยมีชื่อคำสั่งใน URL)
    const realFetch = window.fetch;
    let delayed = 0;
    window.fetch = async (input, init) => {
      const response = await realFetch(input, init);
      if (String(input?.url ?? input).includes('save_photo_edit')) {
        delayed += 1;
        await waitFor(() => !photoCard('IMG_0249.jpg'), 'รายการที่ยังไม่แต่งโหลดใหม่ก่อนผลการบันทึกมาถึง');
      }
      return response;
    };
    try {
      await click(tid('editor-next'), 'ไปรูปถัดไป (บันทึกเอง)');
      await waitFor(() => editing() === 'IMG_0250.jpg', 'หน้าแต่งภาพเปิดรูปถัดไปต่อเอง');
    } finally {
      window.fetch = realFetch;
    }
    expect(delayed === 1, `หน่วงผลการบันทึกได้จริง (${delayed} ครั้ง)`);
    expect((await rpc('get_photo_details', { photoId: savedId })).edit?.settings.rotate === 90, 'รูปแรกถูกบันทึกก่อนไปต่อ');
    // แป้นลูกศรขวาไปต่อได้แม้โฟกัสอยู่ที่แถบเลื่อน
    const editorLayer = tid('photo-editor').parentElement;
    tid('editor-straighten').focus();
    tid('editor-straighten').dispatchEvent(new KeyboardEvent('keydown', { code: 'ArrowRight', key: 'ArrowRight', bubbles: true, cancelable: true }));
    await waitFor(() => editing() === 'DSC_0101.jpg', 'ลูกศรขวา = ไปรูปถัดไป หน้าแต่งภาพยังเปิดอยู่');
    expect(tid('photo-editor').parentElement === editorLayer && !tid('photo-editor').getAnimations().length, 'ไปรูปถัดไปแล้วหน้าแต่งภาพไม่จางเข้าใหม่ (เคยเห็นหน้าดูภาพแวบขึ้นมาทุกครั้ง)');
    expect((await rpc('get_photo_details', { photoId: skippedId })).edit === null, 'รูปที่ข้ามไม่ถูกแต่ง');
    await stage('edit-in-order');
    await click(tid('editor-save'), 'เสร็จ');
    await click(await see('viewer-close'), 'ปิดตัวดูภาพ');
    await waitFor(() => tids('photo-card').length === 4 && !photoCard('IMG_0249.jpg'), 'รูปที่แต่งแล้วหลุดจากรายการที่ยังไม่แต่ง');
    await waitFor(() => tid('edit-progress') && text(tid('edit-progress')).includes('แต่งแล้ว 2 จาก 6'), 'ความคืบหน้าเพิ่มขึ้น');

    // ── คัดก่อนแต่ง (DECISIONS ข้อ 33): ในตัวดูภาพกด P = เลือก, X = ไม่เอา แล้วไปรูปถัดไปเอง (ใช้ event.code จึงกดได้แม้แป้นเป็นภาษาไทย)
    const press = (code, key) => window.dispatchEvent(new KeyboardEvent('keydown', { code, key, bubbles: true, cancelable: true }));
    const [pickedId, rejectedId] = ['IMG_0250.jpg', 'DSC_0101.jpg'].map((f) => photoCard(f).dataset.photoId);
    await click(tid('photo-card-open', photoCard('IMG_0250.jpg')), 'เปิด IMG_0250 ในตัวดูภาพ');
    await waitFor(() => location.hash.includes(pickedId) && tid('viewer-flag-pick') && !tid('viewer-flag-pick').disabled, 'ตัวดูภาพพร้อมคัด');
    press('KeyP', 'ย'); // แป้นภาษาไทย: ตัว P คือ "ย"
    await waitFor(() => location.hash.includes(rejectedId), 'กด P แล้วไปรูปถัดไปเอง');
    await waitFor(() => tid('viewer-flag-reject') && !tid('viewer-flag-reject').disabled, 'รูปถัดไปพร้อมคัด');
    press('KeyX', 'x');
    await waitFor(async () => (await rpc('get_photo_details', { photoId: rejectedId })).flag === 'reject', 'กด X แล้วบันทึกว่าไม่เอา');
    expect((await rpc('get_photo_details', { photoId: pickedId })).flag === 'pick', 'กด P แล้วบันทึกว่าเลือก');
    await click(tid('viewer-close'), 'ปิดตัวดูภาพ');
    // ตัวกรองจำไว้ต่อกิจกรรม: ออกไปหน้าอื่นแล้วเข้ามาใหม่ยังเป็น "ยังไม่แต่ง + เลือกไว้" (DECISIONS ข้อ 84)
    const chooseFlag = (value) => {
      const box = document.querySelector('select[aria-label="กรองตามการคัด"]');
      Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(box, value);
      box.dispatchEvent(new Event('change', { bubbles: true }));
    };
    await waitFor(() => !tid('photo-viewer'), 'ตัวดูภาพปิดแล้ว');
    chooseFlag('picked');
    await waitFor(() => location.hash.includes('fl=picked'), 'ตัวกรองอยู่ใน URL');
    location.hash = '#/events';
    await waitFor(() => !tid('event-photo-filters'), 'ออกจากหน้ากิจกรรม');
    location.hash = `#/events/${ai.id}`;
    await waitFor(() => location.hash.includes('fl=picked') && location.hash.includes('ed=unedited') && tids('photo-card').length === 1 && photoCard('IMG_0250.jpg'), 'เข้ามาใหม่ยังกรองเหมือนเดิม');
    expect(tid('photo-card-flag', photoCard('IMG_0250.jpg'))?.dataset.flag === 'pick', 'ป้าย "เลือก" บนภาพย่อ');
    const flags = await see('flag-summary');
    expect(text(flags).includes('เลือกไว้ 1') && text(flags).includes('ไม่เอา 1'), `สรุปการคัด (ได้ "${text(flags)}")`);
    // เลือกหลายรูปแล้วล้างการคัดจากเมนูในแถบเลือก
    await click(tid('photo-card-select', photoCard('IMG_0250.jpg')), 'เลือกรูป');
    await openMenu(await see('flag-menu-button'), 'เมนูคัดรูป');
    await click(await see('flag-menu-clear'), 'ล้างการคัด');
    await waitFor(() => tids('photo-card').length === 0, 'ล้างแล้วหลุดจากรายการที่เลือกไว้');
    expect((await rpc('get_photo_details', { photoId: pickedId })).flag === null, 'ล้างการคัดแล้ว');
    chooseFlag('any');
    await waitFor(() => !location.hash.includes('fl='), 'กลับเป็นทุกการคัด');
    // ล้างตัวกรองแล้วความจำก็ล้างด้วย: เข้ามาใหม่ได้ทุกรูป
    expect(location.hash.includes('ed=unedited'), 'ตัวกรอง "ยังไม่แต่ง" ยังอยู่');
    await click(await see('event-clear-filters'), 'ล้างตัวกรอง');
    await waitFor(() => !location.hash.includes('?'), 'ไม่เหลือตัวกรองใน URL');
    location.hash = '#/events';
    await waitFor(() => !tid('event-photo-filters'), 'ออกจากหน้ากิจกรรม');
    await stage('pick-reject');

    // ── เลือกหลายรูปจากแถวใต้ภาพใหญ่ แล้วทำพร้อมกัน (DECISIONS ข้อ 89): Shift+คลิก · ⌘+คลิก · ⌘A → แต่งเหมือนรูปนี้ · ส่งออก
    {
      location.hash = `#/events/${ai.id}`;
      await waitFor(() => tids('photo-card').length === 6 && photoCard('IMG_0250.jpg'), 'รูปทั้งหกของงานอบรม AI');
      const order = tids('photo-card').map((c) => c.dataset.photoId);
      const at = order.indexOf(pickedId);
      await click(tid('photo-card-open', photoCard('IMG_0250.jpg')), 'เปิด IMG_0250');
      await waitFor(() => tid('photo-viewer') && tids('film-thumb').length === 6, 'แถวภาพย่อครบหกรูป');
      const film = (id, root = tid('photo-viewer')) => tids('film-thumb', root).find((t) => t.dataset.photoId === id);
      const clickWith = (el, keys) => el.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ...keys }));
      const pickedCount = (n, root = tid('photo-viewer')) => waitFor(() => tid('film-picked-count', root) && text(tid('film-picked-count', root)) === `เลือก ${n} รูป`, `แถวภาพย่อบอกว่าเลือก ${n} รูป`);
      expect(!tid('film-picked-bar'), 'ยังไม่เลือก: ไม่มีแถบ');
      const end = at > 2 ? 0 : 5;
      clickWith(film(order[end]), { shiftKey: true });
      await pickedCount(Math.abs(end - at) + 1);
      expect(location.hash.includes(pickedId), 'Shift+คลิกแล้วยังอยู่ที่รูปเดิม');
      clickWith(film(order[at > 0 ? at - 1 : at + 1]), { shiftKey: true });
      await pickedCount(2);
      selectAllKey(document.body);
      await pickedCount(6);
      await click(tid('film-picked-clear'), 'ล้างที่เลือก');
      await waitFor(() => !tid('film-picked-bar'), 'ล้างแล้วแถบหาย');

      // แต่งรูปนี้แล้วให้อีกรูปเหมือนกัน: บันทึกรูปนี้ก่อนเอง ไม่ออกจากหน้าแต่งภาพ
      await click(tid('viewer-edit'), 'แต่งภาพ');
      const editor = await see('photo-editor');
      if (!tid('editor-exposure')) await click(tid('editor-tab-light'), 'แท็บแสงและสี');
      await type(await see('editor-exposure'), '0.2');
      clickWith(film(rejectedId, editor), mod);
      await pickedCount(2, editor);
      await click(tid('film-match-edit', editor), 'แต่งเหมือนรูปนี้');
      expect(text((await see('paste-edit')).closest('[role="dialog"]')).includes('ไปยัง 1 รูปที่เลือก'), 'วางให้รูปอื่นที่เลือก ไม่นับรูปต้นทาง');
      await click(tid('paste-edit-confirm'), 'วาง');
      await waitFor(() => !tid('paste-edit') && tid('photo-editor'), 'วางเสร็จ ยังอยู่ในหน้าแต่งภาพ');
      const exposureOf = async (id) => (await rpc('get_photo_details', { photoId: id })).edit?.settings.adjust.exposure ?? 0;
      expect(Math.abs((await exposureOf(pickedId)) - 0.2) < 1e-6 && Math.abs((await exposureOf(rejectedId)) - 0.2) < 1e-6, 'สองรูปค่าแสงเท่ากัน');
      await stage('film-match-edit');
      await click(tid('film-export', tid('photo-editor')), 'ส่งออกรูปที่เลือก');
      expect(text(await see('export-confirm')).includes('2 สำเนา'), 'หน้าต่างส่งออกของสองรูปที่เลือก');
      await click(all('[role="dialog"] button').find((b) => text(b) === 'ยกเลิก'), 'ยกเลิก');
      await waitFor(() => !tid('export-plan') && tid('photo-editor'), 'กลับมาที่หน้าแต่งภาพ');
      await click(tid('editor-exit'), 'กลับไปตาราง');
      await waitFor(() => !tid('photo-viewer') && tid('selection-count') && text(tid('selection-count')).includes('2'), 'ตารางยังเลือกสองรูปเดิม');
      await click(tid('selection-clear'), 'ล้างที่เลือก');
      for (const id of [pickedId, rejectedId]) await rpc('reset_photo_edit', { photoId: id });
      await waitFor(() => text(tid('edit-progress')).includes('แต่งแล้ว 2 จาก 6'), 'คืนสองรูปเป็นยังไม่แต่ง');
    }

    // ── AI ช่วยคัดภาพ (DECISIONS ข้อ 37): วัดรูปในงานเบื้องหลัง → ระดับการคัด → ใช้ผล → ป้าย AI · ไม่แตะรูปที่คัดเอง → ล้างการคัดของ AI
    location.hash = `#/events/${ai.id}`;
    await waitFor(() => tids('photo-card').length === 6, 'รูปทั้งหกของงานอบรม AI');
    await click(await see('event-cull-open'), 'ปุ่ม AI ช่วยคัด');
    await see('cull-levels', 'ผลการคัดพร้อม (วัดรูปของงานเสร็จ)', 60000);
    expect(tid('cull-level-2').getAttribute('aria-checked') === 'true', 'ค่าตั้งต้นคือระดับ 2 (เบา)');
    const keeps = [1, 2, 3, 4, 5].map((n) => Number(text(tid(`cull-level-${n}`)).replace(/\D/g, '')));
    expect(keeps.every((k, i) => i === 0 || k <= keeps[i - 1]), `ระดับเข้มขึ้นเก็บไม่มากขึ้น (ได้ ${keeps})`);
    await click(tid('cull-level-5'), 'ระดับเข้มมาก');
    await waitFor(() => text(tid('cull-summary')).includes(`เก็บ ${keeps[4]} รูป`), 'สรุปเปลี่ยนตามระดับ');
    await click(tid('cull-level-2'), 'กลับมาระดับเบา');
    await waitFor(() => text(tid('cull-summary')).includes(`เก็บ ${keeps[1]} รูป`), 'สรุประดับเบา');
    expect(text(tid('cull-summary')).includes('คัดเองแล้ว 1 รูป'), `บอกว่ารูปที่คัดเองไม่ถูกแตะ (ได้ "${text(tid('cull-summary'))}")`);
    const cullStatus = await rpc('get_cull_status', { eventId: ai.id });
    await click(tid('cull-apply'), 'ใช้ผลการคัดนี้');
    await waitFor(() => !tid('cull-levels'), 'ปิดหน้าต่างหลังใช้ผล');
    const culled = (await rpc('query_photos', { eventIds: [ai.id], limit: 50 })).items;
    const userRejected = culled.find((i) => i.id === rejectedId);
    expect(userRejected.flag === 'reject' && !userRejected.flagAi, 'รูปที่ผู้ใช้ไม่เอาเองยังเป็นของผู้ใช้');
    const byAi = culled.filter((i) => i.flagAi);
    const expected = cullStatus.measured - cullStatus.userFlagged;
    expect(
      expected > 0 && byAi.length === expected && byAi.filter((i) => i.flag === 'pick').length === keeps[1],
      `AI คัดรูปที่เหลือ ${expected} รูป เก็บ ${keeps[1]} (ได้ ${JSON.stringify(byAi.map((i) => [i.filename, i.flag, i.flagAi.reason]))})`,
    );
    await waitFor(() => tids('photo-card-flag').some((b) => b.dataset.ai), 'ป้าย AI บนภาพย่อ');
    // ล้างการคัดของ AI: การคัดของผู้ใช้อยู่ครบ
    await click(await see('event-cull-open'), 'เปิด AI ช่วยคัดอีกครั้ง');
    await click(await see('cull-clear'), 'ล้างการคัดของ AI');
    const confirmClear = await waitFor(
      () => all('[role="alertdialog"] button, [role="dialog"] button').find((b) => text(b) === 'ล้างการคัดของ AI'),
      'ปุ่มยืนยันล้างการคัดของ AI',
    );
    await click(confirmClear, 'ยืนยันล้าง');
    await waitFor(async () => (await rpc('query_photos', { eventIds: [ai.id], limit: 50 })).items.every((i) => !i.flagAi), 'การคัดของ AI ถูกล้าง');
    expect((await rpc('get_photo_details', { photoId: rejectedId })).flag === 'reject', 'การคัดของผู้ใช้ยังอยู่');
    if (tid('cull-levels')) await click(all('[role="dialog"] button').find((b) => text(b) === 'ปิด'), 'ปิดหน้าต่าง AI ช่วยคัด');
    await waitFor(() => !tid('cull-levels'), 'ปิดหน้าต่างแล้ว');
    await stage('ai-cull', { keeps });

    // ── แต่งให้เลย (DECISIONS ข้อ 79): ครั้งแรกถาม preset → แต่งทุกรูปที่ยังไม่ได้แต่ง → เลิกทำทั้งชุดจากเมนู การแต่งเดิมของผู้ใช้อยู่ครบ
    {
      await rpc('save_edit_preset', { name: 'ทดสอบแต่งให้เลย', adjust: { contrast: 15, vibrance: 10 } });
      const edited = async () => (await rpc('query_photos', { eventIds: [ai.id], limit: 50, editFilter: 'edited' })).items.map((i) => i.id).sort();
      const mine = await edited();
      // งานนี้มีไฟล์เสียหนึ่งรูป (เสีย.jpg) ซึ่งแต่งไม่ได้ จึงไม่ใช่ทั้งหกรูป
      const todo = (await rpc('get_auto_edit_status', { eventId: ai.id })).unedited;
      expect(todo > 0 && mine.length + todo === 5, `รูปที่แต่งได้มีห้ารูป (แต่งแล้ว ${mine.length} เหลือ ${todo})`);
      await click(await see('auto-edit'), 'ปุ่มแต่งให้เลย');
      const option = await waitFor(() => tids('auto-edit-option').find((b) => text(b).includes('ทดสอบแต่งให้เลย')), 'preset ในหน้าต่างเลือก');
      await click(option, 'เลือก preset');
      await waitFor(() => !tid('auto-edit-confirm').disabled, 'ปุ่มยืนยันพร้อม');
      await click(tid('auto-edit-confirm'), 'แต่งทั้งงาน');
      await waitFor(async () => (await edited()).length === mine.length + todo, 'แต่งครบทุกรูปที่แต่งได้', 60000);
      await waitFor(() => tid('auto-edit')?.dataset.state === 'idle', 'ปุ่มกลับมาพร้อมใช้');
      const status = await rpc('get_auto_edit_status', { eventId: ai.id });
      expect(status.preset.name === 'ทดสอบแต่งให้เลย' && status.last.edited === todo, `จำได้ว่าแต่งกี่รูป (ได้ ${JSON.stringify(status.last)})`);
      await openMenu(tid('auto-edit-menu'), 'เมนูข้างปุ่มแต่งให้เลย');
      await click(await see('auto-edit-undo'), 'เลิกทำทั้งชุด');
      const confirmUndo = await waitFor(() => all('[role="alertdialog"] button, [role="dialog"] button').find((b) => text(b) === 'เลิกทำ'), 'ปุ่มยืนยันเลิกทำ');
      await click(confirmUndo, 'ยืนยันเลิกทำ');
      await waitFor(async () => JSON.stringify(await edited()) === JSON.stringify(mine), 'เหลือเฉพาะการแต่งเดิมของผู้ใช้');
      await waitFor(() => !all('[role="alertdialog"], [role="dialog"]').length, 'หน้าต่างยืนยันปิดแล้ว');
      await stage('auto-edit', { mine: mine.length });
    }

    // ── S05: หน้าหลักใช้ข้อมูลจริงจากคลัง
    await click(tid('nav-home'), 'เมนูหน้าหลัก');
    await waitFor(() => tids('person-card', tid('home-people-grid') ?? document).some((c) => c.dataset.personId === kan.id), 'คนที่ปักหมุดอยู่บนหน้าหลัก');
    const summary = await rpc('get_library_summary');
    expect(summary.eventCount === 4 && summary.personCount === 2, `สรุปคลัง: ${JSON.stringify(summary)}`);
    expect(text(tid('library-summary')).includes(String(summary.photoCount)), 'จำนวนรูปบนหน้าหลักมาจากคลัง');
    await stage('home', { summary });

    // ปุ่มผู้ช่วย AI ที่มุมขวาบน: เปิดแผงด้านขวา (ปุ่มหายเพราะหัวแผงมีปุ่มปิดเอง) → ปิดแล้วปุ่มกลับมา · หน้าที่ใช้แถบบนกลางก็มี
    {
      const corner = () => {
        const b = tid('assistant-open')?.getBoundingClientRect();
        const main = document.getElementById('app-main').getBoundingClientRect();
        return b && b.width > 0 && b.right <= main.right && main.right - b.right < 60 && b.top < 100;
      };
      expect(corner(), 'หน้าหลัก: ปุ่มผู้ช่วย AI อยู่มุมขวาบนของเนื้อหา');
      await click(tid('assistant-open'), 'ปุ่มผู้ช่วย AI มุมขวาบน');
      await see('assistant-panel', 'แผงผู้ช่วย AI');
      expect(!tid('assistant-open') && tid('nav-assistant').getAttribute('aria-pressed') === 'true', 'แผงเปิด: ปุ่มมุมขวาบนซ่อน และรายการในเมนูซ้ายบอกว่าเปิดอยู่');
      await click(tid('assistant-close'), 'ปิดผู้ช่วย AI');
      await waitFor(() => !tid('assistant-panel') && tid('assistant-open'), 'ปิดแผงแล้วปุ่มกลับมา');
      await click(tid('nav-events'), 'เมนูกิจกรรม');
      await waitFor(() => tid('job-indicator') && corner(), 'หน้ากิจกรรม: ปุ่มผู้ช่วย AI อยู่ท้ายแถบบน');
      expect(tid('assistant-open').getBoundingClientRect().left >= tid('job-indicator').getBoundingClientRect().right, 'ปุ่มผู้ช่วย AI อยู่ขวาสุด ถัดจากสถานะงาน');
      await click(tid('nav-home'), 'เมนูหน้าหลัก');
      await see('library-summary', 'กลับหน้าหลัก');
    }

    // ── S07: เทสต์นี้ปิดตัววิเคราะห์ใบหน้า → ไม่มีทางเข้า “ค้นด้วยใบหน้า” ให้กดแล้วค้าง; เปิดลิงก์ตรงก็บอกเหตุผล (DECISIONS ข้อ 47)
    expect(!tid('home-face-search'), 'หน้าหลักไม่มีปุ่มค้นด้วยใบหน้าเมื่อยังไม่มีตัววิเคราะห์');
    await click(tid('nav-search'), 'เมนูค้นหารูป');
    await see('search-input', 'หน้าค้นหารูป');
    expect(!tid('search-by-face'), 'หน้าค้นหาไม่มีปุ่มค้นด้วยใบหน้าเมื่อยังไม่มีตัววิเคราะห์');
    location.hash = '#/search/face';
    await see('face-search-unavailable', 'หน้าค้นด้วยใบหน้าบอกว่ายังใช้ไม่ได้');
    expect(!tid('face-search-pick'), 'ไม่มีปุ่มเลือกภาพตัวอย่างเมื่อยังค้นไม่ได้');
    await stage('face-search-unavailable');

    // ── จำทุกหน้า (DECISIONS ข้อ 84): ออกไปหน้าอื่นแล้วกลับเข้ามาด้วยเมนูหรือการ์ด ต้องได้หน้าจอเดิม · ล้างแล้วไม่กลับมาอีก
    {
      const choose = (label, value) => {
        const box = document.querySelector(`select[aria-label="${label}"]`);
        Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(box, value);
        box.dispatchEvent(new Event('change', { bubbles: true }));
      };
      const leave = async () => {
        await click(tid('nav-settings'), 'ไปหน้าตั้งค่า');
        await waitFor(() => location.hash.startsWith('#/settings'), 'หน้าตั้งค่า');
      };
      // บุคคล: การเรียง + คำค้น
      await click(tid('nav-people'), 'เมนูบุคคล');
      await waitFor(() => tids('person-card').length === 2, 'การ์ดบุคคลสองใบ');
      choose('เรียงบุคคลตาม', 'photos');
      await type(tid('people-search'), 'กานต์');
      await waitFor(() => tids('person-card').length === 1 && location.hash.includes('q=') && location.hash.includes('sort=photos'), 'ค้นและเรียงอยู่ใน URL');
      await leave();
      await click(tid('nav-people'), 'กลับมาหน้าบุคคล');
      await waitFor(() => tids('person-card').length === 1 && tid('people-search').value === 'กานต์', 'คำค้นชื่อยังอยู่');
      expect(document.querySelector('select[aria-label="เรียงบุคคลตาม"]').value === 'photos', 'การเรียงยังอยู่');
      // บุคคลหนึ่งคน: แท็บที่เปิดค้างไว้ (เข้าใหม่จากการ์ด ไม่ใช่ปุ่มย้อนกลับ)
      await click(tid('person-card-open', tids('person-card')[0]), 'เปิดคุณกานต์');
      await click(await see('person-tab-events', 'แท็บกิจกรรมของบุคคล'), 'แท็บกิจกรรม');
      await waitFor(() => location.hash.includes('tab=events'), 'แท็บอยู่ใน URL');
      await leave();
      await click(tid('nav-people'), 'กลับมาหน้าบุคคล');
      await click(tid('person-card-open', (await waitFor(() => tids('person-card').length === 1 && tids('person-card')))[0]), 'เปิดคุณกานต์อีกครั้ง');
      await waitFor(() => tid('person-tab-events')?.getAttribute('aria-selected') === 'true', 'เข้าใหม่ยังอยู่แท็บกิจกรรม');
      await click(tid('person-tab-photos'), 'กลับแท็บรูป');
      await click(tid('nav-people'), 'เมนูบุคคล');
      await type(await see('people-search'), '');
      choose('เรียงบุคคลตาม', 'name');
      await waitFor(() => tids('person-card').length === 2 && !location.hash.includes('?'), 'ล้างคำค้นและการเรียง');
      // กลุ่มที่เปิดอยู่
      const group = await rpc('create_group', { name: 'กลุ่มทดสอบความจำ' });
      await click(tid('people-groups'), 'จัดกลุ่ม');
      await click(await waitFor(() => tids('group-item').find((g) => text(g).includes(group.name)), 'กลุ่มในรายการ'), 'เปิดกลุ่ม');
      await waitFor(() => tid('group-pane')?.dataset.groupId === group.id, 'กลุ่มเปิดแล้ว');
      await leave();
      await click(tid('nav-people'), 'เมนูบุคคล');
      await click(await see('people-groups'), 'จัดกลุ่มอีกครั้ง');
      await waitFor(() => tid('group-pane')?.dataset.groupId === group.id, 'กลับมาที่กลุ่มเดิม');
      // กลุ่มที่จำไว้ถูกลบไปแล้ว: หน้ากลุ่มไม่พัง
      await leave();
      await rpc('delete_group', { groupId: group.id });
      await click(tid('nav-people'), 'เมนูบุคคล');
      await click(await see('people-groups'), 'จัดกลุ่มหลังกลุ่มถูกลบ');
      await waitFor(() => tid('group-create') && !tids('group-item').length && tid('group-pane')?.dataset.groupId !== group.id, 'กลุ่มที่ถูกลบไม่ค้างอยู่');
      // ค้นหารูป
      await click(tid('nav-search'), 'เมนูค้นหารูป');
      await type(await see('search-input'), 'IMG_0250');
      // URL เปลี่ยนก่อนที่ React จะวาดใหม่: รอการ์ดของคำค้นนี้จริง ๆ ไม่ใช่ของคำค้นเดิมที่ยังค้างอยู่ (เครื่องช้าของ CI นับผิดชุด)
      const results = () => tids('photo-card').map((c) => tid('photo-card-open', c).getAttribute('aria-label'));
      await waitFor(() => location.hash.includes('q=IMG_0250') && results().length > 0 && results().every((l) => l.includes('IMG_0250')), 'ผลค้นหา');
      const found = results().length;
      await leave();
      await click(tid('nav-search'), 'กลับมาหน้าค้นหารูป');
      await waitFor(() => tid('search-input')?.value === 'IMG_0250' && tids('photo-card').length === found, 'คำค้นและผลค้นหาเดิม');
      await click(await see('search-clear'), 'ล้างการค้นหา');
      await leave();
      await click(tid('nav-search'), 'กลับมาหลังล้าง');
      await waitFor(() => tid('search-input')?.value === '' && !location.hash.includes('q='), 'ล้างแล้วคำค้นเก่าไม่กลับมา');
      await stage('remember-pages');

      // โหมดแต่งภาพ: ออกจากหน้าแต่งภาพทางเมนูโดยไม่กด "เสร็จ" = บันทึกให้ · เปิดรูปใหม่ยังอยู่ในโหมดแต่งภาพ · "เสร็จ" = ออกจากโหมด
      const other = (await rpc('list_events')).find((e) => e.title === 'ต้อนรับคณะญาติโยม');
      await click(tid('nav-events'), 'เมนูกิจกรรม');
      location.hash = `#/events/${other.id}`;
      const first = await waitFor(() => tid('event-title') && text(tid('event-title')) === other.title && tids('photo-card')[0], 'รูปของงานต้อนรับ');
      const photoId = first.dataset.photoId;
      await click(tid('photo-card-open', first), 'เปิดรูป');
      await click(await waitFor(() => tid('viewer-edit') && !tid('viewer-edit').disabled && tid('viewer-edit'), 'ปุ่มแต่งภาพพร้อม'), 'แต่งภาพ');
      await type(await see('editor-exposure'), '0.5');
      await click(tid('nav-settings'), 'ออกทางเมนูโดยไม่กดเสร็จ');
      await waitFor(() => !tid('photo-editor'), 'ออกจากหน้าแต่งภาพ');
      await waitFor(async () => (await rpc('get_photo_details', { photoId })).edit?.settings.adjust.exposure === 0.5, 'การแต่งที่ค้างอยู่ถูกบันทึก');
      location.hash = `#/events/${other.id}`;
      await click(tid('photo-card-open', await waitFor(() => tids('photo-card').find((c) => c.dataset.photoId === photoId), 'การ์ดรูปเดิม')), 'เปิดรูปเดิมจากการ์ด');
      await waitFor(() => tid('editor-exposure')?.value === '0.5', 'เข้าใหม่ยังอยู่ในโหมดแต่งภาพ พร้อมค่าที่แต่งไว้');
      // กลับเป็นตารางจากในโหมดแต่งภาพได้เลย แล้วเข้าใหม่ด้วย "ดูรูปใหญ่"
      await click(tid('photo-view-grid', tid('photo-editor')), 'กลับเป็นตารางจากโหมดแต่งภาพ');
      await waitFor(() => !tid('photo-viewer') && !tid('photo-editor') && location.hash === `#/events/${other.id}`, 'กลับมาที่ตารางของกิจกรรม');
      await click(tid('photo-view-large'), 'ดูรูปใหญ่');
      await see('photo-editor', 'ยังอยู่ในโหมดแต่งภาพ');
      await click(tid('editor-save'), 'เสร็จ');
      await click(await see('viewer-close'), 'ปิดตัวดูภาพ');
      await click(tid('photo-view-large'), 'ดูรูปใหญ่หลังกดเสร็จ');
      await see('viewer-edit', 'กดเสร็จแล้ว = ออกจากโหมดแต่งภาพ เข้าใหม่เป็นตัวดูภาพ');
      expect(!tid('photo-editor'), 'ไม่เปิดหน้าแต่งภาพเอง');
      await click(tid('viewer-close'), 'ปิดตัวดูภาพ');
      await waitFor(() => !tid('photo-viewer'), 'ปิดแล้ว');
      await rpc('reset_photo_edit', { photoId });
      await stage('remember-modes');
    }

    // ── ย้อนกลับ: หน้าบุคคลแท็บกิจกรรม → เปิดกิจกรรม → ย้อน = กลับถึงแท็บเดิม ไม่ใช่หน้ารายชื่อ
    {
      const isMac = /Mac/i.test(navigator.userAgent);
      const personTab = `#/people/${kan.id}?tab=events`;
      const onPersonTab = () => location.hash === personTab && tid('person-tab-events')?.getAttribute('aria-selected') === 'true';
      location.hash = `#/people/${kan.id}`;
      await click(await see('person-tab-events', 'แท็บกิจกรรมของบุคคล'), 'แท็บกิจกรรม');
      await waitFor(onPersonTab, 'แท็บกิจกรรมอยู่ใน URL');
      await click(await see('person-event-card', 'การ์ดกิจกรรมของบุคคล'), 'การ์ดกิจกรรม');
      await waitFor(() => location.hash.startsWith('#/events/') && tid('event-title'), 'หน้ากิจกรรม');
      const eventHash = location.hash;
      expect(tid('nav-back') && !tid('nav-back').disabled, 'หน้ากิจกรรมมีปุ่มย้อนกลับที่กดได้');
      await click(tid('nav-back'), 'ปุ่มย้อนกลับบนแถบบน');
      await waitFor(onPersonTab, 'ปุ่มย้อนกลับพากลับถึงแท็บกิจกรรมของบุคคล');
      await stage('back-button');
      if (isMac) {
        // ⌘] / ⌘[ (ดูจากตำแหน่งแป้น)
        const press = (code) => window.dispatchEvent(new KeyboardEvent('keydown', { code, key: code === 'BracketLeft' ? '[' : ']', metaKey: true, bubbles: true, cancelable: true }));
        press('BracketRight');
        await waitFor(() => location.hash === eventHash, '⌘] ไปข้างหน้า');
        press('BracketLeft');
        await waitFor(onPersonTab, '⌘[ ย้อนกลับ');
        // ปุ่มข้างของเมาส์: ใส่เหตุการณ์ของ AppKit ลงคิวของแอปเอง → ตัวดักฝั่ง native → หน้าเว็บ (ไม่ได้ทดสอบเมาส์/ไดรเวอร์จริง)
        await invoke('e2e_side_button', { button: 4 });
        await waitFor(() => location.hash === eventHash, 'ปุ่มข้างของเมาส์หมายเลข 4 ไปข้างหน้า');
        await invoke('e2e_side_button', { button: 3 });
        await waitFor(onPersonTab, 'ปุ่มข้างของเมาส์หมายเลข 3 ย้อนกลับ');
        await stage('back-mouse');
      }
    }

    // ── งานแต่งภาพ (DECISIONS ข้อ 102): ย้ายกิจกรรมไปเป็นงานแต่งภาพ → ทำเสร็จ → กลับมาทำต่อ → กลับเป็นกิจกรรม
    {
      const eventsBefore = (await rpc('list_events', {})).length;
      const before = await rpc('get_library_summary', {});
      const undo = async () => click(await waitFor(() => all('[data-sonner-toast] button').find((b) => text(b) === 'เลิกทำ'), 'ปุ่มเลิกทำบนแถบแจ้งผล'), 'เลิกทำ');
      location.hash = `#/events/${ai.id}?tab=info`;
      await waitFor(() => tid('event-title') && text(tid('event-title')) === 'งานอบรม AI', 'หน้ากิจกรรมงานอบรม AI');
      await openMenu(await see('event-more'), 'เมนูของกิจกรรม');
      await click(await see('event-to-job'), 'ย้ายไปงานแต่งภาพ');
      await waitFor(() => location.hash.startsWith(`#/edit-jobs/${ai.id}`) && location.hash.includes('tab=info'), 'อยู่หน้าเดิมแท็บเดิม ที่อยู่ใหม่');
      expect(tid('nav-edit-jobs').getAttribute('aria-current') === 'page' && !tid('event-detail-tags'), 'เมนูซ้ายอยู่ที่งานแต่งภาพ และไม่มีป้าย');
      await waitFor(async () => (await rpc('list_events', {})).length === eventsBefore - 1, 'ไม่นับเป็นกิจกรรมแล้ว');
      const after = await rpc('get_library_summary', {});
      expect(after.editJobCount === 1 && after.photoCount < before.photoCount, `จำนวนรูปของคลังไม่รวมงานแต่งภาพ: ${JSON.stringify(after)}`);
      await stage('edit-job-detail');
      await click(tid('nav-edit-jobs'), 'เมนูงานแต่งภาพ');
      const jobCard = () => tids('event-card', tid('edit-job-grid') ?? document.createElement('i')).find((c) => c.dataset.eventId === ai.id);
      await waitFor(jobCard, 'การ์ดงานแต่งภาพ');
      expect(/แต่งแล้ว \d+\/\d+/.test(text(tid('job-card-progress', jobCard()))), `การ์ดบอกว่าแต่งไปกี่รูป: ${text(jobCard())}`);
      await stage('edit-jobs');
      await openMenu(tid('event-card-more', jobCard().parentElement), 'เมนูบนการ์ดงานแต่งภาพ');
      await click(await see('job-finish'), 'ทำเสร็จแล้ว');
      await waitFor(() => !tid('edit-job-grid'), 'ไม่เหลืองานที่กำลังทำ');
      await click(tid('edit-jobs-tab-done'), 'แท็บเสร็จแล้ว');
      await waitFor(() => jobCard() && tid('job-card-finished', jobCard()), 'งานอยู่ในแท็บเสร็จแล้ว');
      // แท็บที่เปิดไว้ถูกจำ: ไปหน้าอื่นแล้วกลับมา
      await click(tid('nav-home'), 'หน้าหลัก');
      await click(tid('nav-edit-jobs'), 'กลับมางานแต่งภาพ');
      await waitFor(() => tid('edit-jobs-tab-done')?.getAttribute('aria-selected') === 'true' && jobCard(), 'ยังอยู่แท็บเสร็จแล้ว');
      await stage('edit-jobs-done');
      await openMenu(tid('event-card-more', jobCard().parentElement), 'เมนูบนการ์ดงานแต่งภาพ');
      await click(await see('job-to-event'), 'ย้ายไปกิจกรรม');
      await waitFor(async () => (await rpc('list_events', {})).length === eventsBefore, 'กลับเป็นกิจกรรม');
      await undo();
      await waitFor(async () => (await rpc('list_events', { kind: 'edit' })).length === 1, 'เลิกทำ: เป็นงานแต่งภาพอีกครั้ง');
      // ลิงก์ของกิจกรรมเดิมยังใช้ได้ พาไปที่อยู่ใหม่
      location.hash = `#/events/${ai.id}`;
      await waitFor(() => location.hash.startsWith(`#/edit-jobs/${ai.id}`) && tid('event-title'), 'ลิงก์เดิมพาไปงานแต่งภาพ');
      await openMenu(await see('event-more'), 'เมนูของงานแต่งภาพ');
      await click(await see('job-to-event'), 'ย้ายไปกิจกรรม');
      await waitFor(() => location.hash.startsWith(`#/events/${ai.id}`), 'กลับมาเป็นกิจกรรม');
      const restored = await rpc('get_library_summary', {});
      expect(restored.photoCount === before.photoCount && restored.editJobCount === 0 && restored.eventCount === before.eventCount, 'จำนวนของคลังกลับมาเท่าเดิม');
    }

    // ── โฟลเดอร์กิจกรรม (DECISIONS ข้อ 103): ผูกแล้วงานที่อยู่ในคลังไม่ซ้ำ · เห็นในหน้ากิจกรรม · เลิกผูกแล้วกิจกรรมอยู่ครบ
    {
      const eventsBefore = (await rpc('list_events', {})).length;
      const result = await rpc('set_event_root', { path: '__PHOTOS__', skipped: [] });
      expect(result.added.length === 0 && result.removed.length === 0, `ทุกงานอยู่ในคลังแล้ว: ${JSON.stringify(result)}`);
      location.hash = '#/home';
      location.hash = '#/events';
      const button = await waitFor(() => text(tid('event-root-button') ?? document.body).trim() === 'photos' && tid('event-root-button'), 'ปุ่มโฟลเดอร์กิจกรรมแสดงชื่อโฟลเดอร์');
      await stage('event-root-bound');
      await click(button, 'โฟลเดอร์กิจกรรม');
      await waitFor(() => tids('event-root-folder').length === 3 && tids('event-root-folder').every((row) => row.dataset.state === 'in_library'), 'ทั้งสามโฟลเดอร์อยู่ในคลังแล้ว');
      await click(await see('event-root-clear'), 'เลิกผูก');
      await waitFor(() => text(tid('event-root-button') ?? document.body).includes('ผูกโฟลเดอร์กิจกรรม'), 'ปุ่มกลับเป็นผูกโฟลเดอร์');
      expect((await rpc('list_events', {})).length === eventsBefore, 'กิจกรรมอยู่ครบ');
    }

    // ── S12/S13: นำกิจกรรมออกจากคลังแล้วนำกลับ (DECISIONS ข้อ 62) — รูปและจำนวนรูปของบุคคลหายไปด้วย ชื่อบุคคลถูกเก็บไว้ ไฟล์ไม่ถูกแตะ (ตัวรันตรวจต้นฉบับท้ายเทสต์)
    {
      const eventsBefore = (await rpc('list_events', {})).length;
      const confirmedOf = async (id) => (await rpc('get_person', { personId: id })).confirmedPhotoCount;
      const kanBefore = await confirmedOf(kan.id);
      expect(kanBefore > 0, 'คุณกานต์มีรูปที่ยืนยันแล้วก่อนนำกิจกรรมออก');
      location.hash = `#/events/${ai.id}`;
      await waitFor(() => tid('event-title') && text(tid('event-title')) === 'งานอบรม AI', 'หน้ากิจกรรมงานอบรม AI');
      // นำรูปที่ไม่พบไฟล์ออก: ไฟล์อยู่ครบ จึงต้องไม่มีรูปใดถูกนำออก
      const photosBefore = (await rpc('get_event', { eventId: ai.id })).photoCount;
      await openMenu(await see('event-more'), 'เมนูของกิจกรรม');
      await click(await see('event-remove-missing'), 'นำรูปที่ไม่พบไฟล์ออก');
      await see('event-remove-missing-effects', 'กล่องยืนยันนำรูปที่ไม่พบไฟล์ออก');
      await click(all('[role="dialog"] button').find((b) => text(b) === 'ตรวจแล้วนำออก'), 'ตรวจแล้วนำออก');
      await waitFor(() => all('[data-sonner-toast]').some((t) => text(t).includes('ไม่มีรูปที่ไฟล์หาย')), 'แถบแจ้งว่าไฟล์อยู่ครบ');
      expect((await rpc('get_event', { eventId: ai.id })).photoCount === photosBefore, 'ไฟล์อยู่ครบ ไม่มีรูปถูกนำออก');
      // นำทั้งกิจกรรมออก
      await openMenu(await see('event-more'), 'เมนูของกิจกรรม');
      await click(await see('event-remove'), 'นำกิจกรรมออกจากคลัง');
      const effects = await see('event-remove-effects', 'กล่องยืนยันนำกิจกรรมออก');
      expect(text(effects).includes('ไม่ลบไฟล์ในเครื่อง') && text(effects).includes('กิจกรรมที่นำออก'), `ผลของการนำออก: ${text(effects)}`);
      await stage('event-remove-confirm');
      await click(all('[role="dialog"] button').find((b) => text(b) === 'นำออกจากคลัง'), 'นำออกจากคลัง');
      await waitFor(() => location.hash.startsWith('#/events') && !location.hash.includes(ai.id) && tids('event-card').length === eventsBefore - 1, 'กลับหน้ากิจกรรม ไม่มีงานอบรม AI');
      expect(!tids('event-card').some((c) => c.dataset.eventId === ai.id), 'การ์ดของกิจกรรมที่นำออกหายไป');
      expect((await confirmedOf(kan.id)) === 0 && (await rpc('list_people', {})).length === 2, 'รูปของคุณกานต์หายจากจำนวน แต่บุคคลยังอยู่');
      expect((await rpc('query_photos', { personIds: [], personMode: 'all', eventIds: [ai.id], faceFilter: 'any', sort: 'filename', limit: 10 })).total === 0, 'ค้นไม่พบรูปของกิจกรรมที่นำออก');
      // รายการกิจกรรมที่นำออก → นำกลับ
      await click(await see('events-show-removed'), 'กิจกรรมที่นำออก');
      const row = await waitFor(() => tids('removed-event').find((r) => r.dataset.eventId === ai.id), 'แถวของงานอบรม AI ในรายการที่นำออก');
      expect(text(row).includes('งานอบรม AI') && text(row).includes('โฟลเดอร์ยังอยู่ในเครื่อง'), `แถวกิจกรรมที่นำออก: ${text(row)}`);
      await stage('events-removed');
      await click(tid('removed-event-restore', row), 'นำกลับเข้าคลัง');
      await waitFor(async () => (await rpc('list_events', {})).length === eventsBefore, 'กิจกรรมกลับเข้าคลัง');
      await waitFor(() => tids('removed-event').length === 0 && text(document.body).includes('ไม่มีกิจกรรมที่นำออก'), 'ไม่เหลือกิจกรรมที่นำออก');
      expect((await confirmedOf(kan.id)) === kanBefore, `รูปของคุณกานต์กลับมาครบ ${await confirmedOf(kan.id)}/${kanBefore}`);
      await click(tid('events-removed-back'), 'กลับไปกิจกรรมในคลัง');
      await waitFor(() => tids('event-card').some((c) => c.dataset.eventId === ai.id), 'การ์ดงานอบรม AI กลับมา');

      // นำออกจากเมนู ⋮ บนการ์ดได้เลย ไม่ต้องเปิดกิจกรรมก่อน — อยู่หน้าเดิม แล้ว "เลิกทำ" จากแถบแจ้งผล
      const confirmRemove = async () => {
        await see('event-remove-effects', 'กล่องยืนยันนำกิจกรรมออก');
        await click(all('[role="dialog"] button').find((b) => text(b) === 'นำออกจากคลัง'), 'นำออกจากคลัง');
      };
      const undoRemove = async () => click(await waitFor(() => all('[data-sonner-toast] button').find((b) => text(b) === 'เลิกทำ'), 'ปุ่มเลิกทำบนแถบแจ้งผล'), 'เลิกทำ');
      const aiCard = () => tids('event-card').find((c) => c.dataset.eventId === ai.id);
      await openMenu(tid('event-card-more', aiCard().parentElement), 'เมนูบนการ์ดกิจกรรม');
      expect(await see('event-card-remove-missing', 'คำสั่งนำรูปที่ไม่พบไฟล์ออกบนการ์ด'), 'โฟลเดอร์ยังอยู่: การ์ดมีคำสั่งนำรูปที่ไม่พบไฟล์ออก');
      await click(await see('event-card-remove'), 'นำกิจกรรมออกจากคลัง (จากการ์ด)');
      await confirmRemove();
      await waitFor(() => !aiCard() && tids('event-card').length === eventsBefore - 1, 'การ์ดหายจากรายการ');
      expect(location.hash.startsWith('#/events') && !location.hash.includes(ai.id), `นำออกจากการ์ดแล้วยังอยู่หน้ารายการกิจกรรม (${location.hash})`);
      await stage('event-card-removed');
      await undoRemove();
      await waitFor(aiCard, 'เลิกทำ: การ์ดงานอบรม AI กลับมา');

      // เลือกหลายกิจกรรมแล้วนำออกพร้อมกัน: ยืนยันครั้งเดียว แจ้งผลครั้งเดียว "เลิกทำ" ครั้งเดียวได้คืนครบ
      {
        const cardOf = (id) => tids('event-card').find((c) => c.dataset.eventId === id);
        const pick = (id) => click(tid('event-card-select', cardOf(id).parentElement), 'ช่องเลือกบนการ์ดกิจกรรม');
        const other = tids('event-card').find((c) => c.dataset.eventId !== ai.id).dataset.eventId;
        expect(!tid('event-selection-bar') && !tid('events-missing-notice'), 'ยังไม่เลือก: ไม่มีแถบของที่เลือก และโฟลเดอร์อยู่ครบจึงไม่มีแถบเตือน');
        await pick(ai.id);
        expect(location.hash.startsWith('#/events') && !location.hash.includes(ai.id), 'กดช่องเลือกแล้วไม่เปิดกิจกรรม');
        await pick(other);
        await waitFor(() => text(tid('event-selection-count') ?? document.createElement('i')) === 'เลือก 2 กิจกรรม', 'แถบบอกว่าเลือก 2 กิจกรรม');
        await click(tid('event-selection-remove'), 'นำออกจากคลัง… (หลายกิจกรรม)');
        const effects = await see('event-bulk-remove-effects', 'กล่องยืนยันนำหลายกิจกรรมออก');
        expect(text(effects).includes('งานอบรม AI') && text(tid('event-bulk-remove-with-folder')).startsWith('2 กิจกรรมยังมีโฟลเดอร์'), `กล่องยืนยันบอกรายชื่อและโฟลเดอร์ที่ยังอยู่: ${text(effects)}`);
        await stage('events-bulk-remove-confirm');
        await click(all('[role="dialog"] button').find((b) => text(b) === 'นำออก 2 กิจกรรม'), 'นำออก 2 กิจกรรม');
        await waitFor(() => tids('event-card').length === eventsBefore - 2 && !tid('event-selection-bar'), 'การ์ดสองใบหายและแถบของที่เลือกปิด');
        expect((await rpc('list_events', {})).length === eventsBefore - 2 && (await rpc('list_events', { archived: true })).length === 2, 'คลังเหลือกิจกรรมน้อยลงสอง และรายการที่นำออกมีสอง');
        const bulkToast = await waitFor(() => all('[data-sonner-toast]').find((t) => text(t).includes('นำ 2 กิจกรรมออกจากคลังแล้ว')), 'แถบแจ้งผลของการนำออกสองกิจกรรม');
        await stage('events-bulk-removed');
        await click(all('button', bulkToast).find((b) => text(b) === 'เลิกทำ'), 'เลิกทำ (หลายกิจกรรม)');
        await waitFor(() => tids('event-card').length === eventsBefore && cardOf(ai.id) && cardOf(other), 'เลิกทำ: การ์ดทั้งสองกลับมา');
        expect((await rpc('list_events', { archived: true })).length === 0 && (await confirmedOf(kan.id)) === kanBefore, 'ไม่เหลือกิจกรรมที่นำออก และรูปของคุณกานต์กลับมาครบ');

        // นำออกสองกิจกรรมอีกครั้ง แล้วนำกลับพร้อมกันจากรายการ "กิจกรรมที่นำออก": เลือกทั้งหมด → ยืนยันครั้งเดียว → แจ้งผลครั้งเดียว (DECISIONS ข้อ 68)
        await pick(ai.id);
        await pick(other);
        await click(await see('event-selection-remove'), 'นำออกจากคลัง… (หลายกิจกรรม)');
        await click(await waitFor(() => all('[role="dialog"] button').find((b) => text(b) === 'นำออก 2 กิจกรรม'), 'ปุ่มยืนยันนำออก 2 กิจกรรม'), 'นำออก 2 กิจกรรม');
        await waitFor(async () => (await rpc('list_events', { archived: true })).length === 2, 'รายการที่นำออกมีสองกิจกรรม');
        await click(await see('events-show-removed'), 'กิจกรรมที่นำออก');
        await waitFor(() => tids('removed-event').length === 2, 'รายการที่นำออกแสดงสองแถว');
        expect(!tid('removed-selection-bar') && tid('removed-select-all') && text(tid('removed-event-count')).startsWith('2 กิจกรรม'), `ยังไม่เลือก: ไม่มีแถบของที่เลือก (${text(tid('removed-event-count'))})`);
        // เลือกทีละแถวได้ และ "เลือกทั้งหมด" เลือกที่เหลือ
        await click(tid('removed-event-select', tids('removed-event')[0]), 'ช่องเลือกของแถวแรก');
        await waitFor(() => text(tid('removed-selection-count') ?? document.createElement('i')) === 'เลือก 1 กิจกรรม', 'แถบบอกว่าเลือก 1 กิจกรรม');
        expect(!tid('removed-select-all'), 'เลือกแล้ว ปุ่มเลือกทั้งหมดเหนือรายการย้ายไปอยู่ในแถบด้านล่าง');
        await click(tid('removed-selection-all'), 'เลือกทั้งหมด (2)');
        await waitFor(() => text(tid('removed-selection-count')) === 'เลือก 2 กิจกรรม' && tids('removed-event-select').every((b) => b.getAttribute('aria-checked') === 'true'), 'เลือกครบสองแถว');
        await click(tid('removed-selection-restore'), 'นำกลับ… (หลายกิจกรรม)');
        const restoreEffects = await see('removed-bulk-restore-effects', 'กล่องยืนยันนำหลายกิจกรรมกลับ');
        expect(text(restoreEffects).includes('พร้อมชื่อบุคคลเดิม') && !tid('removed-bulk-restore-missing'), `โฟลเดอร์อยู่ครบ จึงไม่มีคำเตือนเรื่องไม่พบโฟลเดอร์: ${text(restoreEffects)}`);
        await stage('events-bulk-restore-confirm');
        await click(all('[role="dialog"] button').find((b) => text(b) === 'นำกลับ 2 กิจกรรม'), 'นำกลับ 2 กิจกรรม');
        await waitFor(() => all('[data-sonner-toast]').some((t) => text(t).includes('นำ 2 กิจกรรมกลับเข้าคลังแล้ว')), 'แถบแจ้งผลของการนำกลับสองกิจกรรม');
        await waitFor(() => tids('removed-event').length === 0 && text(document.body).includes('ไม่มีกิจกรรมที่นำออก'), 'ไม่เหลือกิจกรรมที่นำออก');
        expect((await rpc('list_events', {})).length === eventsBefore && (await confirmedOf(kan.id)) === kanBefore, 'กิจกรรมกลับครบ และรูปของคุณกานต์กลับมาครบ');
        await stage('events-bulk-restored');
        await click(tid('events-removed-back'), 'กลับไปกิจกรรมในคลัง');
        await waitFor(() => cardOf(ai.id) && cardOf(other), 'การ์ดทั้งสองกลับมา');
      }

      // แท็บกิจกรรมของบุคคล: นำออกจากการ์ดแล้วยังอยู่ที่แท็บเดิมของคนเดิม
      const personTab = `#/people/${kan.id}?tab=events`;
      location.hash = personTab;
      const personCard = () => all('li[data-event-id]').find((li) => li.dataset.eventId === ai.id && tid('person-event-card', li));
      await openMenu(await waitFor(() => personCard() && tid('event-card-more', personCard()), 'เมนูบนการ์ดกิจกรรมของบุคคล'), 'เมนูบนการ์ดกิจกรรมของบุคคล');
      await click(await see('event-card-remove'), 'นำกิจกรรมออกจากคลัง (จากการ์ดในหน้าบุคคล)');
      await confirmRemove();
      await waitFor(() => !personCard(), 'การ์ดหายจากแท็บกิจกรรมของบุคคล');
      expect(location.hash === personTab, `นำออกแล้วยังอยู่แท็บกิจกรรมของบุคคล (${location.hash})`);
      expect((await confirmedOf(kan.id)) === 0, 'รูปของคุณกานต์ในกิจกรรมที่นำออกไม่ถูกนับ');
      await stage('person-event-card-removed');
      await undoRemove();
      await waitFor(personCard, 'เลิกทำ: การ์ดกลับมาในแท็บกิจกรรมของบุคคล');
      expect((await confirmedOf(kan.id)) === kanBefore, 'รูปของคุณกานต์กลับมาครบ');
    }

    // ── S22: วิธีใช้ — เปิดจากท้ายเมนูซ้าย · เปิดตรงหัวข้อ · ข้อมูลวินิจฉัยไม่มีชื่อคน กิจกรรม หรือไฟล์ แล้วบันทึกลงโฟลเดอร์ที่เลือก (DECISIONS ข้อ 55–56)
    await click(tid('nav-help'), 'ปุ่มวิธีใช้ท้ายเมนูซ้าย');
    await see('help-faq-folder-missing', 'หน้าวิธีใช้');
    expect(text(tid('help-shortcuts')).includes('100%'), 'หน้าวิธีใช้มีแป้นพิมพ์ลัด');
    location.hash = '#/help?topic=no-faces';
    await waitFor(() => tid('help-faq-no-faces')?.querySelector('[aria-expanded="true"]'), 'เปิดตรงหัวข้อจากลิงก์');
    await click(await see('help-tab-diagnostics'), 'แท็บข้อมูลวินิจฉัย');
    await waitFor(() => tids('diagnostics-section').length >= 5 && tid('diagnostics-text'), 'รายงานวินิจฉัย');
    const diagnostics = text(tid('diagnostics-text'));
    const eventTitles = (await rpc('list_events', {})).map((e) => e.title);
    for (const secret of ['คุณกานต์', 'คุณเมย์', 'IMG_0250', 'DSC_0101', 'กล้อง A', ...eventTitles]) {
      expect(!diagnostics.includes(secret), `รายงานวินิจฉัยต้องไม่มี “${secret}”`);
    }
    expect(diagnostics.includes(`รุ่นแอป: ${caps.appVersion}`), 'รายงานบอกรุ่นแอป');
    await click(tid('diagnostics-save'), 'บันทึกรายงานเป็นไฟล์');
    const saved = await see('diagnostics-saved', 'บันทึกรายงานแล้ว');
    expect(text(saved).includes('PuriPhotoSearch-diagnostics-'), `ตำแหน่งไฟล์ที่บันทึก: ${text(saved)}`);
    await stage('help', { events: eventTitles.length });

    // ── ตารางรูปเลื่อนภาพย่อตามใบหน้า (DECISIONS ข้อ 72): รูปแนวตั้งในช่อง 3:2 ที่มีใบหน้าอยู่ขอบบน ต้องแสดงตั้งแต่ขอบบนของภาพ
    //    รูปแนวนอน 3:2 พอดีช่อง ไม่เลื่อนแม้มีใบหน้า · อยู่ท้ายเทสต์ เพราะเพิ่มใบหน้าหนึ่งใบให้คุณกานต์
    {
      location.hash = `#/events/${ai.id}`;
      const thumb = (name) => photoCard(name)?.querySelector('img');
      const placed = (name) => getComputedStyle(thumb(name)).objectPosition;
      await waitFor(() => thumb('แนวตั้ง') && thumb('IMG_0248.jpg'), 'ตารางรูปของงานอบรม AI');
      expect(placed('แนวตั้ง') === '50% 50%', `ยังไม่มีใบหน้า: จัดกึ่งกลาง (${placed('แนวตั้ง')})`);
      const photoId = photoCard('แนวตั้ง').dataset.photoId;
      await rpc('create_manual_face', { requestId: crypto.randomUUID(), photoId, bbox: { x: 0.35, y: 0.04, w: 0.3, h: 0.18 }, personId: kan.id });
      await waitFor(() => placed('แนวตั้ง') === '50% 0%', 'ภาพย่อของรูปแนวตั้งเลื่อนขึ้นตามใบหน้า');
      expect(placed('IMG_0248.jpg') === '50% 50%', `รูป 3:2 พอดีช่อง ไม่เลื่อน (${placed('IMG_0248.jpg')})`);
      await stage('grid-face-focus');
    }

    // ── โฟลเดอร์ของกิจกรรมถูกลบ (DECISIONS ข้อ 68): กลับมาที่หน้าต่าง → แอปนำกิจกรรมออกจากคลังเองและแจ้ง → "ดูรายการ" → รายการบอกเหตุผล
    //    → โฟลเดอร์กลับมาที่เดิม → กลับเข้าคลังเองพร้อมรูปและป้ายเดิม · โฟลเดอร์ถูกคืนชื่อเดิมก่อนจบ (ตัวรันตรวจว่าโฟลเดอร์ต้นฉบับไม่ถูกแตะ)
    {
      const events = await rpc('list_events', {});
      const leaf = (e) => e.sourceAvailable && e.photoCount > 0 && !events.some((o) => o.id !== e.id && o.folderPath.startsWith(e.folderPath));
      const target = events.find((e) => leaf(e) && e.tags.length > 0) ?? events.find(leaf);
      const tagNames = (e) => e.tags.map((t) => t.name).join();
      const toastWith = (part) => all('[data-sonner-toast]').find((t) => text(t).includes(part));
      // การตรวจเกิดเมื่อกลับมาที่หน้าต่าง (ไม่ถี่กว่า 5 วินาที): ส่งสัญญาณซ้ำจนรอบตรวจถัดไปทำงาน
      const afterFocus = (find) => () => {
        window.dispatchEvent(new Event('focus'));
        return find();
      };
      const unnamedBefore = (await rpc('get_library_summary', {})).unnamedFaceCount;
      expect(await invoke('e2e_hide_file', { path: target.folderPath, hidden: true }), `ซ่อนโฟลเดอร์ของ “${target.title}” เพื่อจำลองโฟลเดอร์ที่ถูกลบ`);
      // แถบแจ้งของการนำออกด้วยมือ (ขั้นก่อนหน้า) ขึ้นต้นเหมือนกัน: ของแอปบอกเหตุว่าโฟลเดอร์ถูกลบ
      const autoRemoved = () => all('[data-sonner-toast]').find((t) => text(t).includes(`นำ “${target.title}” ออกจากคลังแล้ว`) && text(t).includes('โฟลเดอร์ถูกลบหรือย้ายไปแล้ว'));
      const removedToast = await waitFor(afterFocus(autoRemoved), 'แถบแจ้งว่าแอปนำกิจกรรมออกเอง', 30000);
      expect(text(removedToast).includes('กิจกรรมที่นำออก') && text(removedToast).includes('ไม่มีไฟล์ใดถูกแตะ'), `แถบแจ้งบอกทางนำกลับ: ${text(removedToast)}`);
      expect(!(await rpc('list_events', {})).some((e) => e.id === target.id), 'กิจกรรมไม่อยู่ในคลังแล้ว');
      const archived = (await rpc('list_events', { archived: true })).find((e) => e.id === target.id);
      expect(archived?.archivedReason === 'folder_deleted' && archived.archivedAt && !archived.sourceAvailable && !archived.sourceOffline, `เหตุที่นำออก: ${JSON.stringify(archived)}`);
      await click(all('button', removedToast).find((b) => text(b) === 'ดูรายการ'), 'ดูรายการ');
      const row = await waitFor(() => tids('removed-event').find((r) => r.dataset.eventId === target.id), 'แถวของกิจกรรมในรายการที่นำออก');
      expect(text(tid('removed-event-reason', row) ?? row).includes('แอปนำออกให้'), `แถวบอกว่าแอปนำออกให้: ${text(row)}`);
      await stage('source-deleted', { title: target.title });
      // เลือกแถวนี้เพื่อนำกลับ: กล่องยืนยันเตือนว่าโฟลเดอร์ยังไม่อยู่ (กลับมาพร้อมป้าย "ไม่พบโฟลเดอร์" และแอปไม่นำออกเองอีก) — ยกเลิก ไม่นำกลับ
      await click(tid('removed-event-select', row), 'ช่องเลือกของกิจกรรมที่แอปนำออกให้');
      await click(await see('removed-selection-restore'), 'นำกลับ…');
      const missingNote = await see('removed-bulk-restore-missing', 'คำเตือนเรื่องไม่พบโฟลเดอร์ในกล่องยืนยัน');
      expect(text(missingNote).startsWith('1 กิจกรรมไม่พบโฟลเดอร์ในเครื่อง') && text(missingNote).includes('ไม่นำกิจกรรมเหล่านี้ออกให้เองอีก'), `คำเตือน: ${text(missingNote)}`);
      await click(all('[role="dialog"] button').find((b) => text(b) === 'ยกเลิก'), 'ยกเลิกการนำกลับ');
      await waitFor(() => !tid('removed-bulk-restore-effects'), 'กล่องยืนยันปิด');
      await click(tid('removed-selection-clear'), 'ล้างที่เลือก');
      expect((await rpc('list_events', { archived: true })).some((e) => e.id === target.id), 'ยกเลิกแล้วกิจกรรมยังอยู่ในรายการที่นำออก');

      expect(await invoke('e2e_hide_file', { path: target.folderPath, hidden: false }), 'คืนโฟลเดอร์ที่ซ่อนไว้');
      await waitFor(afterFocus(() => toastWith(`พบโฟลเดอร์ของ “${target.title}” อีกครั้ง`)), 'แถบแจ้งว่านำกิจกรรมกลับเข้าคลัง', 30000);
      const back = (await rpc('list_events', {})).find((e) => e.id === target.id);
      expect(
        back?.sourceAvailable && back.photoCount === target.photoCount && tagNames(back) === tagNames(target) && back.archivedReason === null,
        `กิจกรรมกลับเข้าคลังพร้อมรูปและป้ายเดิม: ${JSON.stringify(back)}`,
      );
      expect((await rpc('get_library_summary', {})).unnamedFaceCount === unnamedBefore, 'จำนวนใบหน้าที่ยังไม่มีชื่อกลับมาเท่าเดิม');
      await waitFor(() => !tids('removed-event').some((r) => r.dataset.eventId === target.id), 'แถวหายจากรายการที่นำออก');
      location.hash = '#/events';
      await waitFor(() => tids('event-card').some((c) => c.dataset.eventId === target.id), 'การ์ดของกิจกรรมกลับมาในหน้ากิจกรรม');
      await stage('source-restored', { tags: tagNames(back) });
      // ขั้นถัดไปต้องเปิดหน้ากิจกรรมใหม่ (รายการโหลดใหม่ตอนเปิดหน้า): ออกจากหน้านี้ก่อน
      location.hash = '#/help';
      await waitFor(() => location.hash === '#/help' && tids('event-card').length === 0, 'ออกจากหน้ากิจกรรม');
    }

    // ── ไฟล์รูปถูกลบโดยโฟลเดอร์ยังอยู่ (DECISIONS ข้อ 62): การ์ดมีป้าย "มีรูปที่ไฟล์หาย" + แถบเตือน → เลือก → "นำรูปที่หายออก…" → การ์ดได้ปกใหม่ทันที
    // อยู่ท้ายสุดของเทสต์ เพราะทำให้คลังมีรูปน้อยลงหนึ่งรูป · ไฟล์ถูกคืนที่เดิมตอนจบ (ตัวรันตรวจว่าโฟลเดอร์ต้นฉบับไม่ถูกแตะ)
    {
      const target = (await rpc('list_events', {})).find((e) => e.coverPhotoId && e.sourceAvailable && e.photoCount > 1 && !e.coverFileMissing);
      const { path } = await rpc('get_photo_details', { photoId: target.coverPhotoId });
      expect(await invoke('e2e_hide_file', { path, hidden: true }), `ซ่อนไฟล์รูปปกของ “${target.title}” เพื่อจำลองไฟล์ที่ถูกลบ`);
      const flagged = (await rpc('list_events', {})).find((e) => e.id === target.id);
      expect(flagged.coverFileMissing && flagged.sourceAvailable && flagged.coverPhotoId === target.coverPhotoId, `รายการกิจกรรมบอกว่าไฟล์รูปปกหาย: ${JSON.stringify(flagged)}`);
      // รายการในหน้าจอโหลดใหม่เมื่อข้อมูลเก่ากว่า 5 วินาที (ไฟล์ถูกลบนอกแอป ไม่มีสัญญาณข้อมูลเปลี่ยน)
      await new Promise((r) => setTimeout(r, 5500));
      location.hash = '#/events';
      const card = () => tids('event-card').find((c) => c.dataset.eventId === target.id);
      await waitFor(() => card() && tid('event-photos-missing', card()), 'ป้าย “มีรูปที่ไฟล์หาย” บนการ์ด');
      const notice = await see('events-files-missing-notice', 'แถบเตือนกิจกรรมที่มีรูปที่ไฟล์หาย');
      expect(text(notice).startsWith('1 กิจกรรมมีรูปที่ไฟล์หาย') && !tid('events-missing-notice'), `แถบเตือน: ${text(notice)}`);
      await stage('events-files-missing');
      await click(tid('events-select-files-missing'), 'เลือกกิจกรรมที่มีรูปที่ไฟล์หาย');
      await waitFor(() => text(tid('event-selection-count') ?? document.createElement('i')) === 'เลือก 1 กิจกรรม', 'แถบบอกว่าเลือก 1 กิจกรรม');
      await click(tid('event-selection-remove-missing'), 'นำรูปที่หายออก… (หลายกิจกรรม)');
      const effects = await see('event-bulk-remove-missing-effects', 'กล่องยืนยันนำรูปที่ไม่พบไฟล์ออก');
      expect(text(effects).includes('นำออกเฉพาะรูปที่ไม่พบไฟล์') && text(effects).includes('ไม่ลบไฟล์ใด'), `ผลของการนำรูปที่หายออก: ${text(effects)}`);
      await click(all('[role="dialog"] button').find((b) => text(b) === 'ตรวจแล้วนำออก'), 'ตรวจแล้วนำออก');
      await waitFor(() => all('[data-sonner-toast]').some((t) => text(t).includes('นำ 1 รูปที่ไม่พบไฟล์ออกจาก 1 กิจกรรมแล้ว')), 'แถบแจ้งผลนำรูปที่หายออก');
      await waitFor(() => card() && !tid('event-photos-missing', card()) && !tid('event-selection-bar') && !tid('events-files-missing-notice'), 'ป้าย แถบเตือน และแถบของที่เลือกหายไป');
      const healed = (await rpc('list_events', {})).find((e) => e.id === target.id);
      expect(
        healed.photoCount === target.photoCount - 1 && healed.coverPhotoId && healed.coverPhotoId !== target.coverPhotoId && !healed.coverFileMissing,
        `กิจกรรมได้ปกใหม่จากรูปที่เหลือ: ${JSON.stringify(healed)}`,
      );
      await waitFor(() => card().querySelector('img')?.naturalWidth > 0, 'การ์ดแสดงภาพปกใหม่');
      await stage('events-files-missing-removed');
      expect(await invoke('e2e_hide_file', { path, hidden: false }), 'คืนไฟล์รูปปกที่ซ่อนไว้');
    }

    // ── คัดทีละชุดด้วยรูปใหญ่ (DECISIONS ข้อ 37): งานที่กดถ่ายต่อกันห้าใบ = ชุดเดียว · เปลี่ยนเองในภาพรวม → เทียบรูปใหญ่ → ตรึง/เลื่อน → เก็บหลายใบ → ใช้ผล
    {
      const plan = await rpc('preview_import', { path: '__BURST__' });
      const draft = plan.single;
      const made = await rpc('commit_import', {
        previewId: plan.previewId, requestId: crypto.randomUUID(), mode: 'single_event', watch: false, analyzeFaces: false, includeRaw: false,
        drafts: [{ draftId: draft.draftId, title: 'ถ่ายต่อกัน', eventDate: draft.suggestedDate }],
      });
      await jobsIdle();
      const eventId = made.eventIds[0];
      location.hash = `#/events/${eventId}`;
      await waitFor(() => tids('photo-card').length === 5, 'ห้ารูปของงานที่ถ่ายต่อกัน');
      await click(await see('event-cull-open'), 'ปุ่ม AI ช่วยคัด');
      await see('cull-levels', 'ผลการคัดพร้อม', 60000);
      const keeps = (n) => waitFor(() => text(tid('cull-summary')).includes(`เก็บ ${n} รูป`), `สรุปว่าเก็บ ${n} รูป`);
      await keeps(1);
      // ภาพรวม: กดเก็บเพิ่ม แล้วกดซ้ำเพื่อกลับ
      const smallId = (await see('cull-drop')).dataset.photoId;
      const small = () => all('[data-photo-id]').find((b) => b.dataset.photoId === smallId && /^cull-(keep|drop)$/.test(b.dataset.testid));
      await click(small(), 'กดเก็บรูปที่ AI ไม่เอา');
      await keeps(2);
      expect(tid('cull-changed'), 'สรุปนับรูปที่เปลี่ยนเอง');
      await click(small(), 'กดซ้ำเพื่อกลับ');
      await waitFor(() => !tid('cull-changed'), 'กลับเป็นที่ AI เสนอ');

      await click(tid('cull-group-compare'), 'ดูใหญ่');
      await see('cull-compare', 'มุมมองเทียบรูปใหญ่');
      const big = (n) => tid('cull-stage').querySelector(`[data-cull-photo="${n}"]`);
      await waitFor(() => big(1)?.querySelector('img[data-sharp="ready"]'), 'ภาพใหญ่ใบแรกโหลดเสร็จ');
      expect(tid('cull-pinned') && big(1).getAttribute('aria-pressed') === 'true', 'ใบที่ AI เก็บตรึงอยู่ซ้ายสุด');
      const named = tids('cull-filename').map(text);
      expect(named.length === 5 && new Set(named).size === 5 && named.every((n) => /^IMG_040[1-5]\.jpg$/.test(n)), `ชื่อไฟล์ใต้รูปใหญ่ (ได้ ${named})`);
      // ล้อเมาส์บนใบที่ตรึง = ใบที่เหลือเลื่อนซ้ายขวา ใบที่ตรึงอยู่กับที่
      const scroller = tid('cull-scroller');
      expect(scroller.scrollWidth > scroller.clientWidth, 'มีรูปล้นออกไปให้เลื่อน');
      const pinnedAt = big(1).getBoundingClientRect().left;
      big(1).dispatchEvent(new WheelEvent('wheel', { deltaY: 240, bubbles: true, cancelable: true }));
      await waitFor(() => scroller.scrollLeft > 100, 'ล้อเมาส์เลื่อนรูปที่เหลือ');
      expect(big(1).getBoundingClientRect().left === pinnedAt, 'ใบที่ตรึงไม่ขยับ');
      // เก็บเพิ่มสองใบในชุดเดียวกัน: คลิก และปุ่มเลข
      const extra = [big(2), big(3)].map((b) => b.dataset.photoId);
      await click(big(2), 'เก็บใบที่ 2');
      await keeps(2);
      document.body.dispatchEvent(new KeyboardEvent('keydown', { code: 'Digit3', key: '3', bubbles: true, cancelable: true }));
      await keeps(3);
      // ไม่มีชุดถัดไป: ↓ อยู่ที่เดิม ไม่พัง
      document.body.dispatchEvent(new KeyboardEvent('keydown', { code: 'ArrowDown', key: 'ArrowDown', bubbles: true, cancelable: true }));
      expect(text(tid('cull-set-title')).includes('ชุดที่ 1 จาก 1'), 'ชุดเดียว ไม่เลื่อนไปไหน');
      // ตรึงใบอื่น: ขึ้นมาซ้ายสุด เลขประจำรูปไม่เปลี่ยน
      const pinId = big(4).dataset.photoId;
      await click(tid('cull-pin', big(4).parentElement), 'ตรึงใบที่ 4');
      await waitFor(() => tid('cull-stage').querySelector('[data-cull-photo]').dataset.photoId === pinId, 'ใบที่ 4 มาอยู่ซ้ายสุด');
      expect(big(4).dataset.photoId === pinId, 'เลขของรูปไม่เปลี่ยนเมื่อตรึง');
      await stage('cull-compare', { columns: tid('cull-stage').dataset.columns });
      await click(tid('cull-view-overview'), 'กลับมาภาพรวม');
      await waitFor(() => tid('cull-levels') && tids('cull-keep').length === 3, 'ภาพรวมเห็นสามใบที่เก็บ');
      await click(tid('cull-apply'), 'ใช้ผลการคัดนี้');
      await waitFor(() => !tid('cull-levels'), 'ปิดหน้าต่างหลังใช้ผล');
      const culled = (await rpc('query_photos', { eventIds: [eventId], limit: 50 })).items;
      expect(
        culled.filter((i) => i.flag === 'pick').length === 3 && extra.every((id) => culled.some((i) => i.id === id && i.flag === 'pick' && !i.flagAi)),
        `เก็บสามใบของชุดเดียว สองใบเป็นของผู้ใช้ (ได้ ${JSON.stringify(culled.map((i) => [i.filename, i.flag, i.flagAi?.reason]))})`,
      );
      await stage('cull-compare-applied');

      // ส่งออกเป็นกิจกรรม (DECISIONS ข้อ 104): งานที่คัดเสร็จ → โฟลเดอร์ในปีของงาน → กิจกรรมที่มีเฉพาะรูปที่เก็บ
      const eventsBefore = (await rpc('list_events', {})).length;
      await rpc('set_event_root', { path: '__PHOTOS__', skipped: [] });
      await rpc('set_event_kind', { eventIds: [eventId], kind: 'edit' });
      location.hash = `#/edit-jobs/${eventId}`;
      await click(await see('event-export-open'), 'ส่งออกเป็นกิจกรรม');
      const confirmExport = () => tid('event-export-confirm');
      const planned = (n) => waitFor(() => text(confirmExport()) === `ส่งออก ${n} รูป` && !confirmExport().disabled, `แผนส่งออก ${n} รูป`);
      await planned(3);
      expect(/2570$/.test(text(tid('event-export-year'))) && tid('event-export-name').value === '701201 ถ่ายต่อกัน', `ปลายทางที่เสนอ: ${text(tid('event-export-year'))} · ${tid('event-export-name').value}`);
      expect(text(tid('event-export-event')).includes('“ถ่ายต่อกัน” · 1 ธ.ค. 2570'), `กิจกรรมที่จะได้: ${text(tid('event-export-event'))}`);
      await stage('event-export');
      await click(tid('event-export-photos-not_rejected'), 'ทุกรูปที่ไม่ได้คัดออก');
      await type(tid('event-export-name'), '701201 ถ่ายรูปหมู่');
      await waitFor(() => text(tid('event-export-event')).includes('“ถ่ายรูปหมู่”'), 'ชื่อกิจกรรมตามชื่อโฟลเดอร์');
      // ปิดแล้วเปิดใหม่: ที่แก้ไว้ยังอยู่
      await click(all('[role="dialog"] button').find((b) => text(b) === 'ยกเลิก'), 'ยกเลิก');
      await waitFor(() => !tid('event-export'), 'ปิดหน้าต่าง');
      await click(tid('event-export-open'), 'ส่งออกเป็นกิจกรรม');
      await see('event-export-name');
      expect(tid('event-export-name').value === '701201 ถ่ายรูปหมู่' && tid('event-export-photos-not_rejected').getAttribute('aria-checked') === 'true', 'จำชื่อและรูปที่เลือกไว้');
      await click(tid('event-export-photos-picked'), 'ที่คัดไว้');
      await planned(3);
      await click(confirmExport(), 'ส่งออก');
      await see('export-report', 'รายงานการส่งออก', 30000);
      expect(text(tid('export-report-event')).includes('“ถ่ายรูปหมู่”'), `รายงานบอกกิจกรรม: ${text(tid('export-report'))}`);
      await stage('event-export-report');
      await click(tid('export-open-event'), 'เปิดกิจกรรม');
      await waitFor(() => location.hash.startsWith('#/events/') && text(tid('event-title') ?? document.body) === 'ถ่ายรูปหมู่' && !tid('export-report'), 'หน้ากิจกรรมใหม่ ไม่มีหน้าต่างค้าง');
      await waitFor(() => tids('photo-card').length === 3, 'มีเฉพาะสามรูปที่เก็บ', 30000);
      await stage('event-export-event');
      // กลับไปที่งาน: เสร็จแล้ว เปิดกิจกรรมที่ได้ได้ · ส่งออกอีกครั้ง = บอกว่าครบแล้ว
      location.hash = `#/edit-jobs/${eventId}`;
      await see('job-output-event', 'ลิงก์ไปกิจกรรมที่ส่งออกไว้');
      await click(await see('event-export-open'), 'ส่งออกเป็นกิจกรรม');
      await see('event-export-complete', 'บอกว่าส่งออกครบแล้ว');
      expect(tid('event-export-name').value === '701201 ถ่ายรูปหมู่' && confirmExport().disabled, 'เสนอโฟลเดอร์ของกิจกรรมเดิม ไม่มีอะไรให้ส่งออก');
      await stage('event-export-complete');
      await click(all('[role="dialog"] button').find((b) => text(b) === 'ยกเลิก'), 'ยกเลิก');
      expect((await rpc('list_events', {})).length === eventsBefore, 'งานแต่งภาพไม่นับเป็นกิจกรรม กิจกรรมใหม่นับหนึ่ง');
      await rpc('clear_event_root', {});
    }

    // ── รูป HEIC ของ iPhone (DECISIONS ข้อ 106): หน้าจอได้ JPEG ที่ตั้งตรงแล้ว — WebView ของ Windows เปิด HEIC เองไม่ได้
    {
      const plan = await rpc('preview_import', { path: '__PHOTOS__'.replace(/[^/\\]+$/, 'iphone/700103 จากไอโฟน') });
      expect(plan.single.photoCount === 1 && plan.single.unsupportedCount === 0, `นับ HEIC เป็นรูป: ${JSON.stringify(plan.single)}`);
      const made = await rpc('commit_import', {
        previewId: plan.previewId, requestId: crypto.randomUUID(), mode: 'single_event', watch: false, analyzeFaces: false, includeRaw: false,
        drafts: [{ draftId: plan.single.draftId, title: 'จากไอโฟน', eventDate: plan.single.suggestedDate }],
      });
      await jobsIdle();
      location.hash = `#/events/${made.eventIds[0]}`;
      await waitFor(() => photoCard('IMG_0001.HEIC')?.querySelector('img')?.naturalWidth > 0, 'ภาพย่อของรูป HEIC');
      await click(tid('photo-card-open', photoCard('IMG_0001.HEIC')), 'เปิดรูป HEIC');
      await see('photo-viewer');
      const shown = () => all('[data-testid="viewer-image-box"] img').some((i) => i.naturalWidth === 360 && i.naturalHeight === 480);
      await waitFor(shown, 'รูป HEIC แสดงเป็นแนวตั้ง 360×480');
      await stage('heic');
    }

    expect(problems.length === 0, `มีปัญหาระหว่างรัน: ${problems.join(' | ')}`);
    await report('done', { summary });
  } catch (error) {
    await report('FAILED', { error: String(error?.message ?? error), hash: location.hash, at: log.at(-1)?.stage ?? 'เริ่มต้น' });
  }
})();
