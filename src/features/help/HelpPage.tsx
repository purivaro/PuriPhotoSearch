import { useEffect, useState, type ReactNode } from 'react';
import { Link, useLocation, useNavigate, useSearchParams } from 'react-router';
import { ArrowLeft, ChevronDown, FileSearch, FolderPlus, ScanFace, Share2, Users } from 'lucide-react';
import { Page, PageHeader, useDocumentTitle } from '@/app/PageLayout';
import { useStartImport } from '@/app/navigation';
import { Button } from '@/components/ui/Button';
import { InlineNotice } from '@/components/ui/Feedback';
import { Tabs } from '@/components/ui/Form';
import { cn } from '@/lib/cn';
import { isHelpReturn, type HelpTopic } from '@/lib/helpTopics';
import { FILE_MANAGER, isMac, MOD_KEY } from '@/lib/platform';
import { useCapabilities } from '@/lib/queries';
import { AboutView } from './AboutView';
import { DiagnosticsView } from './DiagnosticsView';
import { HELP_CARD } from './helpStyles';
import { SHORTCUT_GROUPS } from './shortcuts';

export type HelpSection = 'guide' | 'diagnostics' | 'about';

const SECTION_PATH: Record<HelpSection, string> = { guide: '/help', diagnostics: '/help/diagnostics', about: '/help/about' };
const SECTION_TITLE: Record<HelpSection, string> = { guide: 'วิธีใช้', diagnostics: 'ข้อมูลวินิจฉัย', about: 'เกี่ยวกับแอป' };
/** ฉบับของเนื้อหาคู่มือ — เปลี่ยนเมื่อแก้คำตอบหรือขั้นตอนในหน้านี้ ผู้ช่วยดูแลจะรู้ว่าผู้ใช้อ่านฉบับไหน */
const HELP_CONTENT_VERSION = '2 ม.ค. 2570';

/**
 * S22 วิธีใช้ ช่วยเหลือ และวินิจฉัยปัญหา: /help · /help/diagnostics · /help/about
 * เนื้อหาอยู่ในแอปทั้งหมด อ่านได้โดยไม่ต้องต่ออินเทอร์เน็ต · เปิดจากลิงก์ "วิธีแก้" แล้วกลับไปที่เดิมได้ (DECISIONS ข้อ 56)
 */
export function HelpPage({ section }: { section: HelpSection }) {
  useDocumentTitle(SECTION_TITLE[section]);
  const location = useLocation();
  const navigate = useNavigate();
  const canReturn = isHelpReturn(location.state);
  return (
    <Page>
      <PageHeader
        title="วิธีใช้"
        subtitle="คู่มือในแอป อ่านได้แม้ไม่มีอินเทอร์เน็ต"
        // มีปุ่ม "กลับไปที่ทำงานอยู่" ที่บอกปลายทางชัดกว่าอยู่แล้ว ไม่ต้องมีปุ่มย้อนกลับซ้อนอีกปุ่ม
        hideBack={canReturn}
        // อยู่บนแถบบนที่ค้างอยู่เสมอ: เห็นได้แม้เลื่อนลงไปที่หัวข้อแล้ว
        actions={
          canReturn && (
            <Button icon={<ArrowLeft className="size-[18px]" aria-hidden />} onClick={() => navigate(-1)} data-testid="help-return">
              กลับไปที่ทำงานอยู่
            </Button>
          )
        }
      />
      <Tabs<HelpSection>
        label="หมวดวิธีใช้"
        testId="help-tab"
        value={section}
        // สลับหมวดแทนที่ history เดิม: ปุ่มกลับยังพากลับไปหน้าที่เปิดวิธีใช้มา
        onChange={(value) => navigate(SECTION_PATH[value], { replace: true, state: location.state })}
        items={[
          { value: 'guide', label: 'วิธีใช้' },
          { value: 'diagnostics', label: 'ข้อมูลวินิจฉัย' },
          { value: 'about', label: 'เกี่ยวกับแอป' },
        ]}
        className="mb-5"
      />
      <div className="max-w-[880px] space-y-4">
        {section === 'guide' && <GuideView />}
        {section === 'diagnostics' && <DiagnosticsView />}
        {section === 'about' && <AboutView />}
      </div>
    </Page>
  );
}

function GuideView() {
  const [params] = useSearchParams();
  const topic = (params.get('topic') as HelpTopic | null) ?? null;

  // เปิดจากลิงก์ "วิธีแก้": เลื่อนไปหัวข้อนั้นและย้ายโฟกัสไปที่หัวข้อ
  useEffect(() => {
    if (!topic) return;
    const frame = requestAnimationFrame(() => {
      const target = document.getElementById(`help-topic-${topic}`);
      if (!target) return;
      // หัวหน้าที่ติดจอสูงไม่คงที่ (จอแคบ + ปุ่มกลับ + สถานะงาน = สองแถว): เผื่อความสูงจริง หัวข้อจะไม่ถูกบัง
      const header = target.closest('main')?.querySelector('header');
      if (header) target.style.scrollMarginTop = `${header.offsetHeight + 12}px`;
      target.scrollIntoView({ block: 'start' });
      target.querySelector<HTMLElement>('[data-help-heading]')?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(frame);
  }, [topic]);

  return (
    <>
      <GettingStarted />
      <section className={HELP_CARD} aria-labelledby="help-faq-title">
        <h2 id="help-faq-title" className="text-lg font-bold text-ink">
          คำถามที่พบบ่อย
        </h2>
        <div className="mt-2 divide-y divide-line">
          {FAQ.map((item) => (
            <FaqItem key={item.id} item={item} initiallyOpen={item.id === topic} />
          ))}
        </div>
      </section>
      <Glossary />
      <Shortcuts />
      <InlineNotice tone="info" icon={<FileSearch aria-hidden />}>
        ยังแก้ไม่ได้? สร้าง <Link to="/help/diagnostics" className="font-semibold text-action hover:underline">ข้อมูลวินิจฉัย</Link> แล้วส่งไฟล์ให้ผู้ที่ช่วยดูแลแอป —
        รายงานมีแต่รุ่น สถานะ และจำนวน ไม่มีรูปหรือชื่อคน
      </InlineNotice>
      <p className="text-center text-[12.5px] text-faint" data-testid="help-content-version">
        เนื้อหาคู่มือฉบับ {HELP_CONTENT_VERSION}
      </p>
    </>
  );
}

// ───────────────────────── เริ่มต้นใช้งาน ─────────────────────────

function GettingStarted() {
  const startImport = useStartImport();
  const capabilities = useCapabilities();
  const faceReady = capabilities.data?.faceAnalysis.available;
  const steps: { icon: typeof FolderPlus; title: string; text: ReactNode; action: ReactNode }[] = [
    {
      icon: FolderPlus,
      title: 'เพิ่มโฟลเดอร์กิจกรรม',
      text: 'เลือกโฟลเดอร์ของงาน แอปแสดงรายการให้ตรวจก่อนเพิ่ม ไฟล์รูปอยู่ที่เดิม แอปไม่ย้ายและไม่แก้ไฟล์',
      action: (
        <Button size="sm" icon={<FolderPlus className="size-4" aria-hidden />} onClick={() => void startImport()} data-testid="help-start-add">
          เพิ่มโฟลเดอร์กิจกรรม
        </Button>
      ),
    },
    {
      icon: ScanFace,
      title: 'ตรวจใบหน้า',
      text: (
        <>
          ตั้งชื่อใบหน้าที่ยังไม่ทราบชื่อ แล้ว AI จะจัดรูปอื่นของคนเดียวกันให้เอง แจ้งเฉพาะรูปที่ผิด
          {faceReady === false && (
            <span className="mt-1 block text-warn">
              ตัววิเคราะห์ใบหน้ายังไม่พร้อม —{' '}
              <Link to="/settings?tab=ai" className="font-semibold underline">
                ดาวน์โหลดในตั้งค่า
              </Link>
            </span>
          )}
        </>
      ),
      action: <ActionLink to="/review">ไปหน้าตรวจสอบใบหน้า</ActionLink>,
    },
    {
      icon: Users,
      title: 'ค้นคน',
      text: `เปิดหน้าบุคคลเพื่อดูรูปทั้งหมดของคนหนึ่ง หรือกด ${MOD_KEY} K แล้วพิมพ์ชื่อจากหน้าไหนก็ได้`,
      action: <ActionLink to="/people">ไปหน้าบุคคล</ActionLink>,
    },
    {
      icon: Share2,
      title: 'ส่งออก',
      text: 'กด “ส่งออก … รูป” เหนือตารางรูป = ทุกรูปตามตัวกรองตอนนี้ (ติ๊กไว้ = เฉพาะที่ติ๊ก) แล้วเลือกโฟลเดอร์ ชื่อไฟล์ (ตั้งเองพร้อมเลขรันได้) ขนาดหรือคุณภาพ และลายน้ำ · ไฟล์ RAW และรูปที่แต่งได้เป็น JPEG ต้นฉบับไม่ถูกแตะ · อยากได้โฟลเดอร์ละคน ให้ติ๊กเลือกบุคคลในหน้าบุคคล หรือในแท็บ “บุคคลที่พบ” ของกิจกรรม แล้วกด “ส่งออกสำเนา”',
      action: <ActionLink to="/search">ไปหน้าค้นหารูป</ActionLink>,
    },
  ];
  return (
    <section className={HELP_CARD} aria-labelledby="help-start-title">
      <h2 id="help-start-title" className="text-lg font-bold text-ink">
        เริ่มต้นใช้งาน
      </h2>
      <ol className="mt-3 grid gap-3 sm:grid-cols-2">
        {steps.map((step, index) => (
          <li key={step.title} className="flex flex-col rounded-control border border-line bg-canvas p-4">
            <div className="flex items-center gap-2.5">
              <span className="flex size-7 shrink-0 items-center justify-center rounded-full bg-brand-soft text-sm font-bold text-action" aria-hidden>
                {index + 1}
              </span>
              <h3 className="font-bold text-ink">{step.title}</h3>
              <step.icon className="ml-auto size-5 text-muted" aria-hidden />
            </div>
            <p className="mt-2 flex-1 text-sm text-ink">{step.text}</p>
            <div className="mt-3">{step.action}</div>
          </li>
        ))}
      </ol>
    </section>
  );
}

function ActionLink({ to, children }: { to: string; children: ReactNode }) {
  return (
    <Link
      to={to}
      className="inline-flex h-9 items-center rounded-control border border-line-strong bg-surface px-3 text-sm font-semibold text-ink shadow-card hover:bg-sunken"
    >
      {children}
    </Link>
  );
}

// ───────────────────────── คำถามที่พบบ่อย ─────────────────────────

interface FaqEntry {
  id: HelpTopic;
  question: string;
  answer: ReactNode;
}

function Steps({ children }: { children: ReactNode }) {
  return <ol className="mt-2 list-decimal space-y-1.5 pl-5">{children}</ol>;
}

function Note({ children }: { children: ReactNode }) {
  return <p className="mt-2.5 text-[13.5px] text-muted">{children}</p>;
}

const FAQ: FaqEntry[] = [
  {
    id: 'folder-missing',
    question: 'ขึ้นว่า “ไดรฟ์ไม่ได้ต่อ” หรือ “ไม่พบโฟลเดอร์” · กิจกรรมหายไปเพราะลบโฟลเดอร์',
    answer: (
      <>
        <p>
          แอปตรวจโฟลเดอร์ของทุกกิจกรรมตอนเปิดแอปและทุกครั้งที่กลับมาที่หน้าต่าง แล้วแยกเป็นสองกรณี — <b>ไดรฟ์ไม่ได้ต่อ</b> (หรือแอปไม่มีสิทธิ์อ่านโฟลเดอร์):
          กิจกรรมยังอยู่ในคลัง ดูภาพย่อ ค้นหา และดูชื่อบุคคลได้ตามเดิม แต่เปิดต้นฉบับ แต่งภาพ ส่งออก ตรวจรูปใหม่ และสแกนใบหน้าไม่ได้
          และใบหน้าของกิจกรรมนั้นไม่ขึ้นในหน้าตรวจสอบใบหน้าจนกว่าจะต่อไดรฟ์ · <b>โฟลเดอร์ถูกลบหรือย้ายไปแล้ว</b> (ไดรฟ์ต่ออยู่ แต่ไม่มีโฟลเดอร์ที่ตำแหน่งเดิม):
          แอปนำกิจกรรมนั้นออกจากคลังให้เอง พร้อมแจ้งให้ทราบ — ไม่มีไฟล์ใดถูกลบ ชื่อบุคคลบนรูปถูกเก็บไว้
        </p>
        <Steps>
          <li>
            <b>อยู่ในไดรฟ์ภายนอก:</b> เชื่อมต่อไดรฟ์แล้วกลับมาที่แอป ป้ายจะกลับเป็น “ต้นทางพร้อมใช้” เอง ไม่ต้องเพิ่มใหม่
          </li>
          <li>
            <b>กิจกรรมที่แอปนำออกให้เพราะโฟลเดอร์ถูกลบ:</b> อยู่ที่{' '}
            <Link to="/events?removed=1" className="font-semibold text-action hover:underline">
              กิจกรรม › กิจกรรมที่นำออก
            </Link>{' '}
            — กู้โฟลเดอร์กลับมาที่ตำแหน่งเดิม (เช่นจากถังขยะ) แอปนำกลับเข้าคลังเองพร้อมชื่อบุคคลเดิม · ถ้าย้ายโฟลเดอร์ไปที่อื่น กด “นำกลับเข้าคลัง”
            แล้วเปิดกิจกรรมเพื่อ “ระบุตำแหน่งใหม่…” · กิจกรรมที่นำกลับเองทั้งที่โฟลเดอร์ยังไม่อยู่ แอปจะเก็บไว้ ไม่นำออกซ้ำ · <b>นำกลับหลายกิจกรรมพร้อมกัน:</b> ติ๊กช่องหน้าแถว
            หรือกด “เลือกทั้งหมด” แล้วกด “นำกลับ…” ในแถบด้านล่าง
          </li>
          <li>
            <b>ย้ายหรือเปลี่ยนชื่อโฟลเดอร์:</b> เปิดกิจกรรม กด “ระบุตำแหน่งใหม่…” เลือกโฟลเดอร์ที่ตำแหน่งใหม่ ตรวจจำนวนรูปที่พบ แล้วกด “เชื่อมตำแหน่งใหม่” —
            ชื่อบุคคลและใบหน้าที่ยืนยันไว้ไม่เปลี่ยน ไฟล์รูปไม่ถูกแตะ
          </li>
          <li>
            <b>ลบโฟลเดอร์หรือลบรูปไปแล้ว:</b> กดเมนู ⋮ ที่มุมการ์ดของกิจกรรมนั้น (ไม่ต้องเปิดเข้าไปก่อน) หรือเมนู ⋮ ในหน้าของกิจกรรม — ถ้าลบทั้งโฟลเดอร์ เลือก
            “นำกิจกรรมออกจากคลัง…” ถ้าลบแค่บางรูป เลือก “นำรูปที่ไม่พบไฟล์ออก…” แอปจะตรวจไฟล์อีกครั้งแล้วนำออกเฉพาะรูปที่ไม่พบ · ไม่มีไฟล์ใดถูกลบ
            ชื่อบุคคลบนรูปถูกเก็บไว้ และนำกิจกรรมกลับได้ที่{' '}
            <Link to="/events?removed=1" className="font-semibold text-action hover:underline">
              กิจกรรม › กิจกรรมที่นำออก
            </Link>{' '}
            หรือเพิ่มโฟลเดอร์เดิมอีกครั้ง · <b>หลายกิจกรรมพร้อมกัน:</b> ในหน้ากิจกรรม ติ๊กช่องที่มุมซ้ายบนของการ์ด (หรือกด “เลือกทั้ง … กิจกรรม” ในแถบที่บอกว่าไม่พบโฟลเดอร์)
            แล้วกด “นำออกจากคลัง…” ในแถบด้านล่าง
          </li>
          <li>
            <b>การ์ดขึ้นป้าย “มีรูปที่ไฟล์หาย”:</b> โฟลเดอร์ยังอยู่ แต่แอปไม่พบไฟล์ของบางรูป (เช่นรูปปก) เพราะถูกลบหรือย้ายออกไป — ในหน้ากิจกรรม กด “เลือกทั้ง … กิจกรรม”
            ในแถบที่บอกว่ามีรูปที่ไฟล์หาย (หรือติ๊กเลือกกิจกรรมที่ต้องการตรวจเอง) แล้วกด “นำรูปที่หายออก…” แอปจะตรวจไฟล์ของทุกรูปในกิจกรรมที่เลือก
            แล้วนำออกเฉพาะรูปที่ไม่พบไฟล์ กิจกรรมจะได้ภาพปกจากรูปที่เหลือ · กิจกรรมที่ไม่เหลือรูปเลยจะถูกเลือกค้างไว้ให้กด “นำออกจากคลัง…” ต่อ
          </li>
          <li>
            <b>งานค้างที่ “รอแก้ไขก่อนทำต่อ”:</b> หลังเชื่อมต่อไดรฟ์แล้ว เปิด <Link to="/activity" className="font-semibold text-action hover:underline">งานและประวัติ</Link> แล้วกด
            “ทำต่อ” (แอปไม่ทำต่อเอง)
          </li>
          {isMac ? (
            <li>
              <b>ขึ้นว่าไม่มีสิทธิ์เข้าถึง:</b> เปิด System Settings › Privacy &amp; Security › Files and Folders แล้วอนุญาตให้ Puri Photo Search เข้าถึงไดรฟ์หรือโฟลเดอร์นั้น
              แล้วลองอีกครั้ง
            </li>
          ) : (
            <li>
              <b>ขึ้นว่าไม่มีสิทธิ์เข้าถึง:</b> ตรวจว่าบัญชีผู้ใช้นี้เปิดโฟลเดอร์นั้นใน {FILE_MANAGER} ได้ แล้วลองอีกครั้ง
            </li>
          )}
        </Steps>
        <Note>ป้าย “ต้นฉบับไม่พร้อม” บนภาพย่อของแต่ละรูปจะหายหลังกด “ตรวจรูปใหม่” ที่กิจกรรม</Note>
        <div className="mt-3">
          <ActionLink to="/events">ไปหน้ากิจกรรม</ActionLink>
        </div>
      </>
    ),
  },
  {
    id: 'new-photos',
    question: 'เพิ่มรูปในโฟลเดอร์แล้ว แต่รูปใหม่ไม่ขึ้นในแอป',
    answer: (
      <>
        <p>
          ผูก <b>โฟลเดอร์กิจกรรม</b> ไว้ครั้งเดียว แล้วแอปดูให้เองทุกครั้งที่เปิดแอปหรือกลับมาที่หน้าต่าง โฟลเดอร์ที่ไม่ได้ผูกต้องสั่งให้ตรวจเอง
        </p>
        <Steps>
          <li>
            <b>ผูกโฟลเดอร์กิจกรรม:</b> หน้ากิจกรรม กด “ผูกโฟลเดอร์กิจกรรม” แล้วเลือกโฟลเดอร์ที่ข้างในแยกเป็นปี เช่น Photos ที่มี 2569 และ 2570 —
            งานใหม่ในโฟลเดอร์ปีเข้าคลังเอง รูปที่เพิ่มในงานเดิมก็เข้าเอง ปีหน้าสร้างโฟลเดอร์ 2571 แล้วใช้ต่อได้เลย · โฟลเดอร์ที่ชื่อไม่ใช่ปี แอปไม่อ่าน
          </li>
          <li>
            <b>รูปใหม่ในโฟลเดอร์ของกิจกรรมเดิม:</b> เปิดกิจกรรมแล้วกด “ตรวจรูปใหม่” แอปเพิ่มเฉพาะรูปที่ยังไม่มี ไฟล์ที่ถูกแก้จะเตรียมข้อมูลใหม่ ไฟล์ที่หายไปไม่ถูกลบจากคลัง
            แต่ขึ้นว่าต้นฉบับไม่พร้อม และชื่อบุคคลที่ยืนยันไว้ไม่เปลี่ยน
          </li>
          <li>
            <b>โฟลเดอร์งานใหม่ข้างโฟลเดอร์เดิม</b> (ที่เคยเพิ่มแบบหลายงาน): “ตรวจรูปใหม่” ไม่เห็นโฟลเดอร์ใหม่ ให้กด “เพิ่มโฟลเดอร์กิจกรรม” แล้วเลือกโฟลเดอร์แม่เดิมอีกครั้ง
            กิจกรรมที่มีอยู่แล้วจะขึ้นว่า “อยู่ในคลังแล้ว” และไม่ถูกสร้างซ้ำ
          </li>
          <li>
            <b>ไฟล์ RAW:</b> เข้าคลังเฉพาะกิจกรรมที่เลือก “รวมไฟล์ RAW” ตอนเพิ่มโฟลเดอร์ · ภาพที่เห็นคือ RAW ที่แอปล้างให้ เริ่มที่ความคม 40 และลดนอยส์สี 25 แบบ Lightroom ·
            ส่งออกเป็น JPEG
          </li>
        </Steps>
      </>
    ),
  },
  {
    id: 'edit-jobs',
    question: 'ถ่ายเป็น RAW แล้วจะแต่งและทำเป็นกิจกรรมอย่างไร',
    answer: (
      <>
        <p>
          ใช้เมนู <b>งานแต่งภาพ</b> — โฟลเดอร์ที่เปิดในนี้คัด แต่ง และตั้งชื่อใบหน้าได้ครบ แต่ยังไม่นับเป็นกิจกรรม และไม่ขึ้นในหน้าบุคคลกับผลค้นหา
        </p>
        <Steps>
          <li>
            กด “เปิดโฟลเดอร์” แล้วเลือกโฟลเดอร์ RAW อยู่ที่ไหนก็ได้ เช่นบน Desktop
          </li>
          <li>คัดและแต่งให้เสร็จ</li>
          <li>
            กด “ส่งออกเป็นกิจกรรม” แอปเสนอโฟลเดอร์ปีและชื่อโฟลเดอร์ให้ แก้ได้ · เลือกชื่อไฟล์ ขนาด และคุณภาพ แล้วกด “ส่งออก” —
            ได้โฟลเดอร์ JPEG ที่เป็นกิจกรรมในคลังทันที ชื่อคนที่ยืนยันไว้ตามไปด้วย
          </li>
        </Steps>
        <Note>
          แต่งเพิ่มทีหลังแล้วส่งออกอีกครั้งได้ แอปทำเฉพาะรูปที่ยังไม่ได้ส่งหรือแต่งเพิ่ม ไม่ทับไฟล์เดิม · แอปไม่ย้ายและไม่ลบไฟล์ RAW —
          ส่งออกเสร็จแล้วจะเก็บหรือลบโฟลเดอร์ RAW เป็นเรื่องของคุณ (ลบแล้วแก้การแต่งต่อไม่ได้) · JPEG ในกิจกรรมแต่งต่อได้ตามปกติ
        </Note>
        <div className="mt-3">
          <ActionLink to="/edit-jobs">ไปหน้างานแต่งภาพ</ActionLink>
        </div>
      </>
    ),
  },
  {
    id: 'no-faces',
    question: 'รูปนี้ไม่มีใบหน้า หรือแอปหาใบหน้าไม่เจอ',
    answer: (
      <>
        <Steps>
          <li>
            <b>ตัววิเคราะห์ใบหน้ายังไม่พร้อม:</b> ดาวน์โหลดครั้งเดียวที่ <Link to="/settings?tab=ai" className="font-semibold text-action hover:underline">ตั้งค่า › AI และความเป็นส่วนตัว</Link>{' '}
            (Mac ชิป Intel ยังวิเคราะห์อัตโนมัติไม่ได้ เพิ่มกรอบใบหน้าเองได้)
          </li>
          <li>
            <b>กิจกรรมที่เพิ่มแบบ “แต่งก่อน สแกนใบหน้าทีหลัง”:</b> ยังไม่ถูกสแกน เปิดกิจกรรมแล้วกด “สแกนใบหน้า” หรือ “สแกนใบหน้าที่เหลือ”
          </li>
          <li>
            <b>ใบหน้าเล็กมากในภาพหมู่ หันข้าง ถูกบัง หรือเบลอ:</b> AI อาจหาไม่เจอ ให้เพิ่มเอง — เปิดรูป กด “เพิ่มกรอบใบหน้า” ในแผงรายละเอียด ลากกรอบรอบใบหน้า
            แล้วเลือกว่าเป็นใคร ใบหน้านี้นับเป็นยืนยันแล้วทันที
          </li>
          <li>
            <b>มีใบหน้าแต่ไม่เห็นกรอบ:</b> ตรวจว่าปุ่ม “แสดงใบหน้า” ในตัวดูภาพเปิดอยู่
          </li>
        </Steps>
      </>
    ),
  },
  {
    id: 'wrong-person',
    question: 'AI จัดรูปให้ผิดคน',
    answer: (
      <>
        <p>แอปให้ AI จัดรูปให้บุคคลเอง ผู้ใช้แจ้งเฉพาะรูปที่ผิด</p>
        <Steps>
          <li>
            <b>ในหน้าบุคคล:</b> รูปที่มีไอคอนประกายคือรูปที่ AI จัดให้และยังไม่มีคนตรวจ ติ๊กรูปที่ไม่ใช่ แล้วกด “ไม่ใช่ (ชื่อ)” — มี “เลิกทำ” ·
            รูปที่แจ้งไปแล้วดูได้ที่ “ที่แจ้งว่าไม่ใช่” และกด “คืนให้ (ชื่อ)” ได้
          </li>
          <li>
            <b>รู้ว่าเป็นใคร หรือเป็นรูปที่ยืนยันไว้แล้ว:</b> ในหน้าบุคคล ติ๊กรูปแล้วกด “ย้ายไปคนอื่น” ตัดใบหน้าที่ไม่ได้ตั้งใจออก แล้วเลือกคนที่ถูก บุคคลใหม่ หรือ “ยังไม่รู้ว่าเป็นใคร” — ย้ายหลายรูปในขั้นเดียว มี “เลิกทำ”
          </li>
          <li>
            <b>ในตัวดูภาพ</b> (ใช้กับใบหน้าที่ยืนยันแล้วด้วย): กดแถวใบหน้าในแผงรายละเอียด แล้วกด “เปลี่ยนบุคคล” หรือ “ไม่ใช่บุคคลนี้” — มี “เลิกทำ” ที่คืนชื่อเดิมให้ · สะกดชื่อผิด กด ⋮ แล้ว “แก้ไขชื่อ” · ใบหน้าที่ AI จับคู่ให้ กด
            “ใช่” “ไม่ใช่” หรือ “คนอื่น…”
          </li>
          <li>
            <b>คนที่ไม่ได้สนใจ หรือกรอบที่ไม่ใช่ใบหน้า:</b> ในตัวดูภาพ กด ✕ ท้ายแถวเพื่อเอากรอบออก หรือตั้งชื่อคนที่สนใจก่อน แล้วกด “เอากรอบที่ไม่มีชื่อออก” ล่างสุดของแผง — มี “เลิกทำ” นำกรอบกลับมาทั้งหมด
          </li>
          <li>
            <b>ตรวจทีละกลุ่ม:</b> หน้าตรวจสอบใบหน้า แท็บ “AI เสนอชื่อ” เลือกใบหน้าแล้วกด “ใช่ … · ยืนยัน” “ไม่ใช่ …” หรือ “เป็นคนอื่น…” — ยืนยันผิดกลุ่มกด “เลิกทำ” ได้ ใบหน้ากลับมารอตรวจสอบ
          </li>
        </Steps>
        <div className="mt-3">
          <ActionLink to="/review">ไปหน้าตรวจสอบใบหน้า</ActionLink>
        </div>
        <Note>
          “เลิกทำ” อยู่ในแถบแจ้งผล 10 วินาที พลาดแล้วย้อนได้ที่{' '}
          <Link to="/activity?tab=edits" className="font-semibold text-action hover:underline">
            งานและประวัติ › การแก้ข้อมูล
          </Link>{' '}
          กด “ย้อน” ที่รายการนั้น ใบหน้ากลับไปเป็นอย่างก่อนแก้ (ชื่อเดิม หรือยังไม่มีชื่อ) ทั้งชุดของรายการนั้น — ถ้ามีใบหน้าถูกแก้ต่อแล้ว แอปจะไม่ย้อนและบอกให้ทราบ
        </Note>
      </>
    ),
  },
  {
    id: 'same-name',
    question: 'คนชื่อซ้ำ หรือคนเดียวกันแยกเป็นสองรายชื่อ',
    answer: (
      <>
        <Steps>
          <li>
            <b>คนละคนแต่ชื่อเหมือนกัน:</b> บันทึกชื่อซ้ำได้ แอปเตือนแต่ไม่บังคับ ใส่ “ชื่อเล่น / ชื่อรอง” เพื่อแยกสองคนนี้ออกจากกันและใช้ค้นหาได้
          </li>
          <li>
            <b>คนเดียวกันมีสองรายชื่อ:</b> เปิดหน้าบุคคลของคนที่จะเก็บไว้ › เมนู ⋮ › “รวมกับบุคคลที่ซ้ำ…” (หรือกด “รวมเป็นคนเดียว” เมื่อแอปพบชื่อเดียวกัน) รูป ใบหน้าตัวอย่าง และกลุ่มย้ายมารวม
            ชื่อที่ต่างกันกลายเป็นชื่ออื่นของคนนี้
          </li>
        </Steps>
        <Note>
          ย้ายใบหน้าหรือรวมบุคคลผิด ย้อนทีหลังได้ที่{' '}
          <Link to="/activity?tab=edits" className="font-semibold text-action hover:underline">
            งานและประวัติ › การแก้ข้อมูล
          </Link>{' '}
          กด “ย้อน” ที่รายการนั้น — การย้ายใบหน้าย้อนทั้งชุด (ถ้ามีใบหน้าถูกแก้ต่อแล้ว แอปจะไม่ย้อนและบอกให้ทราบ) ส่วนการรวมบุคคลแยกคนกลับออกมา แต่สิ่งที่แก้หลังรวมจะไม่ถูกย้อนตาม
          จึงควรตรวจให้แน่ใจว่าเป็นคนเดียวกันก่อนกดรวม
        </Note>
        <div className="mt-3">
          <ActionLink to="/people">ไปหน้าบุคคล</ActionLink>
        </div>
      </>
    ),
  },
  {
    id: 'slow-scan',
    question: 'สแกนรูปช้า',
    answer: (
      <>
        <Steps>
          <li>ครั้งแรกแอปอ่านทุกรูปหนึ่งรอบ เพื่อทำภาพย่อ อ่านวันที่ และหาใบหน้า ครั้งต่อไปทำเฉพาะรูปใหม่หรือรูปที่ถูกแก้</li>
          <li>แอปใช้แกน CPU ไม่เกินครึ่งเครื่อง ให้ยังใช้งานอย่างอื่นได้ ระหว่างสแกนดูและค้นรูปที่เตรียมเสร็จแล้วได้เลย</li>
          <li>ไฟล์บนไดรฟ์ภายนอกหรือบนเครือข่ายช้ากว่าไฟล์ในเครื่อง และไฟล์ RAW ใช้เวลามากกว่า JPEG</li>
          <li>อยากดูรูปเร็ว ๆ ก่อน: ตอนเพิ่มโฟลเดอร์เลือก “แต่งก่อน สแกนใบหน้าทีหลัง” แล้วค่อยกด “สแกนใบหน้า” ที่กิจกรรม</li>
          <li>
            หยุดหรือยกเลิกได้ที่ <Link to="/activity" className="font-semibold text-action hover:underline">งานและประวัติ</Link>: “หยุดชั่วคราว” · “ทำต่อ” · “ยกเลิกงานนี้” — ปิดแอประหว่างสแกน
            เปิดใหม่แล้วแอปทำต่อเอง ส่วนงานที่หยุดชั่วคราวไว้ยังหยุดอยู่
          </li>
        </Steps>
      </>
    ),
  },
  {
    id: 'restore-backup',
    question: 'คืนข้อมูลจากชุดสำรอง',
    answer: (
      <>
        <p>
          แอปสำรองคลังเองวันละครั้ง (เก็บ 3 ชุดล่าสุด) และก่อนกู้คืนหรืออัปเกรดแอป ชุดสำรองมีชื่อบุคคล ใบหน้าที่ยืนยัน และกิจกรรม แต่ไม่มีไฟล์รูปต้นฉบับ — สำรองรูปแยกเอง
        </p>
        <Steps>
          <li>เปิด ตั้งค่า › คลังข้อมูลและสำรอง</li>
          <li>กด “กู้คืนชุดนี้” ที่ชุดที่ต้องการ หรือ “กู้คืนจากชุดสำรองในโฟลเดอร์อื่น…” (โฟลเดอร์ที่ชื่อขึ้นต้นด้วย PuriPhotoSearch-backup-)</li>
          <li>เทียบ “ชุดสำรอง” กับ “คลังตอนนี้” แล้วกด “กู้คืนเมื่อเปิดแอปครั้งถัดไป” จากนั้นกด “เปิดแอปใหม่ตอนนี้”</li>
        </Steps>
        <Note>งานที่ทำหลังวันที่ของชุดสำรองจะหายไป แต่คลังตอนนี้ถูกเก็บเป็น “คลังก่อนกู้คืน” ก่อนเสมอ จึงกู้กลับได้ · ไฟล์รูปไม่ถูกแตะ</Note>
        <div className="mt-3">
          <ActionLink to="/settings?tab=library">เปิดตั้งค่าคลังข้อมูลและสำรอง</ActionLink>
        </div>
      </>
    ),
  },
];

function FaqItem({ item, initiallyOpen }: { item: FaqEntry; initiallyOpen: boolean }) {
  const [open, setOpen] = useState(initiallyOpen);
  // เปิดตรงหัวข้อจากลิงก์ใหม่ขณะอยู่ในหน้านี้อยู่แล้ว
  useEffect(() => {
    if (initiallyOpen) setOpen(true);
  }, [initiallyOpen]);
  const panelId = `help-answer-${item.id}`;
  return (
    <div id={`help-topic-${item.id}`} className="scroll-mt-28" data-testid={`help-faq-${item.id}`}>
      <h3>
        <button
          type="button"
          data-help-heading
          aria-expanded={open}
          aria-controls={panelId}
          onClick={() => setOpen(!open)}
          className="flex w-full items-center gap-3 rounded py-3.5 text-left text-[15px] font-semibold text-ink hover:text-action"
        >
          <span className="min-w-0 flex-1">{item.question}</span>
          <ChevronDown className={cn('size-5 shrink-0 text-muted transition-transform', open && 'rotate-180')} aria-hidden />
        </button>
      </h3>
      {open && (
        <div id={panelId} className="pb-4 text-sm leading-relaxed text-ink">
          {item.answer}
        </div>
      )}
    </div>
  );
}

// ───────────────────────── คำศัพท์ ─────────────────────────

const GLOSSARY: [string, string][] = [
  ['กิจกรรม', 'อัลบั้มของงานหนึ่งงาน ผูกกับโฟลเดอร์ของงาน มีชื่อและวันที่ของตัวเอง แก้ชื่อได้โดยไม่แตะโฟลเดอร์'],
  ['โฟลเดอร์ต้นทาง', 'โฟลเดอร์ที่เพิ่มเข้าแอป ไฟล์รูปจริงอยู่ที่นี่ แอปอ่านอย่างเดียว ไม่ย้ายและไม่แก้ไฟล์ (ยกเว้นเมื่อสั่ง “ย่อไฟล์ต้นฉบับ” เอง)'],
  ['ข้อมูลรูปพร้อม', 'แอปทำภาพย่อและอ่านวันที่ของรูปเสร็จแล้ว ดูและค้นได้ ยังไม่เกี่ยวกับการหาใบหน้า'],
  ['วิเคราะห์ใบหน้าแล้ว', 'แอปหาใบหน้าในรูปนั้นเสร็จแล้ว รวมรูปที่ไม่มีใบหน้าด้วย'],
  ['AI จับคู่ให้', 'AI เห็นว่าใบหน้านี้เหมือนคนที่ตั้งชื่อไว้มาก นับเป็นรูปของคนนั้นแล้ว · ถ้าเหมือนไม่มากจะขึ้นว่า “อาจเป็น … · ควรตรวจสอบ” · กด “ใช่” เพื่อยืนยัน หรือ “ไม่ใช่” แล้ว AI จะไม่เสนอชื่อนั้นให้ใบหน้านี้อีก'],
  ['AI จัดให้', 'รูปที่ AI ใส่ไว้ในหน้าบุคคลให้แล้ว (ไอคอนประกาย) นับเป็นรูปของคนนั้น แต่ยังไม่มีคนตรวจ แจ้ง “ไม่ใช่” ได้'],
  ['หน้าที่เห็นไม่ชัด', 'หน้าที่เบลอ เกือบหันหลัง หรือถูกบัง แอปไม่ขึ้นป้ายและไม่นับว่ารอตั้งชื่อ · ถ้าอยากตั้งชื่อเอง กด “แสดงหน้าที่เห็นไม่ชัด” ในแผงรายละเอียดภาพ'],
  ['ยืนยันแล้ว', 'คนตั้งชื่อ หรือกด “ใช่” ให้ใบหน้านี้แล้ว AI จะไม่เปลี่ยนเอง'],
];

function Glossary() {
  return (
    <section className={HELP_CARD} aria-labelledby="help-glossary-title">
      <h2 id="help-glossary-title" className="text-lg font-bold text-ink">
        คำศัพท์ในแอป
      </h2>
      <dl className="mt-3 divide-y divide-line">
        {GLOSSARY.map(([term, meaning]) => (
          <div key={term} className="grid gap-1 py-2.5 text-sm sm:grid-cols-[170px_1fr] sm:gap-3">
            <dt className="font-semibold text-ink">{term}</dt>
            <dd className="text-ink">{meaning}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

// ───────────────────────── แป้นพิมพ์ลัด ─────────────────────────

export function Keys({ keys }: { keys: string[] }) {
  return (
    <span className="inline-flex flex-wrap items-center gap-1">
      {keys.map((key, index) => (
        <span key={`${key}-${index}`} className="inline-flex items-center gap-1">
          {/* Mac เขียนติดกัน (⌘ K) · Windows คั่นด้วย + (Ctrl + K) */}
          {index > 0 && !isMac && <span className="text-muted">+</span>}
          <kbd className="rounded-md border border-line bg-sunken px-2 py-0.5 font-sans text-[12.5px] font-semibold whitespace-nowrap text-ink">{key}</kbd>
        </span>
      ))}
    </span>
  );
}

function Shortcuts() {
  return (
    <section id="help-topic-shortcuts" className={cn(HELP_CARD, 'scroll-mt-28')} aria-labelledby="help-shortcuts-title" data-testid="help-shortcuts">
      <h2 id="help-shortcuts-title" data-help-heading tabIndex={-1} className="text-lg font-bold text-ink outline-none">
        แป้นพิมพ์ลัด
      </h2>
      <p className="mt-0.5 text-sm text-muted">แสดงตามเครื่องนี้ ({isMac ? 'Mac ใช้ปุ่ม ⌘' : 'Windows ใช้ปุ่ม Ctrl'})</p>
      <div className="mt-2 space-y-4">
        {SHORTCUT_GROUPS.map((group) => (
          <div key={group.title}>
            <h3 className="mt-3 font-bold text-ink">
              {group.title}
              {group.when && <span className="ml-2 text-[13px] font-normal text-muted">{group.when}</span>}
            </h3>
            <dl className="mt-1 divide-y divide-line">
              {group.items.map((item) => (
                <div key={`${item.keys.join('+')}-${item.text}`} className="grid items-center gap-1 py-2 text-sm sm:grid-cols-[170px_1fr] sm:gap-4">
                  <dt>
                    <Keys keys={item.keys} />
                  </dt>
                  <dd className="text-ink">{item.text}</dd>
                </div>
              ))}
            </dl>
          </div>
        ))}
      </div>
    </section>
  );
}
