import { Link, NavLink } from 'react-router';
import { CircleHelp, Folder, HardDrive, House, Moon, PanelLeft, ScanFace, Search, Settings, SlidersHorizontal, Sparkles, Sun, Users, type LucideIcon } from 'lucide-react';
import { Tooltip } from '@/components/ui/Overlay';
import { UpdateNotice } from '@/features/update/UpdateNotice';
import { cn } from '@/lib/cn';
import { formatCount } from '@/lib/format';
import { isTauri } from '@/lib/ipc/client';
import { isMac } from '@/lib/platform';
import { useSummary } from '@/lib/queries';
import { resolveTheme, useSettings } from '@/stores/settings';
import { useUi } from '@/stores/ui';
import { Wordmark } from './Logo';
import { useBackgroundLocation } from './navigation';

interface NavItem {
  to: string;
  label: string;
  icon: LucideIcon;
  /** path อื่นที่ถือว่าอยู่ในหมวดเดียวกัน */
  also?: string[];
  testId: string;
}

const NAV: NavItem[] = [
  { to: '/home', label: 'หน้าหลัก', icon: House, testId: 'nav-home' },
  { to: '/search', label: 'ค้นหารูป', icon: Search, testId: 'nav-search' },
  { to: '/people', label: 'บุคคล', icon: Users, testId: 'nav-people' },
  { to: '/events', label: 'กิจกรรม', icon: Folder, also: ['/import'], testId: 'nav-events' },
  { to: '/edit-jobs', label: 'งานแต่งภาพ', icon: SlidersHorizontal, testId: 'nav-edit-jobs' },
  { to: '/review', label: 'ตรวจสอบใบหน้า', icon: ScanFace, testId: 'nav-review' },
  { to: '/settings', label: 'ตั้งค่า', icon: Settings, testId: 'nav-settings' },
];

export function Sidebar({ collapsed }: { collapsed: boolean }) {
  // เมนูที่เลือกตามหน้าที่มาจริง แม้เปิดตัวดูภาพหรือ dialog ทับอยู่
  const background = useBackgroundLocation();
  const setCollapsed = useSettings((s) => s.setSidebarCollapsed);
  // ใบหน้าที่ตรวจพบแล้วแต่ยังไม่มีชื่อที่ยืนยัน — ตัวเลขจริงจากคลัง ซ่อนเมื่อไม่มี
  const unnamed = useSummary().data?.unnamedFaceCount ?? 0;

  return (
    <nav
      aria-label="เมนูหลัก"
      className={cn(
        'flex h-full shrink-0 flex-col border-r border-line bg-surface transition-[width] duration-150',
        collapsed ? 'w-[72px]' : 'w-[236px]',
      )}
    >
      {/* แถบบนลากหน้าต่างได้ และเว้นที่ให้ปุ่มไฟจราจรของ macOS */}
      <div data-tauri-drag-region className={cn('shrink-0', isTauri && isMac ? 'h-11' : 'h-4')} />
      <div data-tauri-drag-region="deep" className={cn('flex shrink-0 items-center pb-5', collapsed ? 'justify-center px-2' : 'justify-between pr-2 pl-5')}>
        <Wordmark compact={collapsed} />
        {!collapsed && (
          <button
            type="button"
            aria-label="ยุบเมนู"
            title="ยุบเมนู"
            onClick={() => setCollapsed(true)}
            className="inline-flex size-8 items-center justify-center rounded-lg text-faint hover:bg-sunken hover:text-ink"
          >
            <PanelLeft className="size-[18px]" aria-hidden />
          </button>
        )}
      </div>

      <ul className={cn('flex flex-1 flex-col gap-1', collapsed ? 'px-2.5' : 'px-3')}>
        {collapsed && (
          <li>
            <Tooltip label="ขยายเมนู" side="right">
              <button
                type="button"
                aria-label="ขยายเมนู"
                onClick={() => setCollapsed(false)}
                className="mb-1 flex h-10 w-full items-center justify-center rounded-control text-faint hover:bg-sunken hover:text-ink"
              >
                <PanelLeft className="size-[18px]" aria-hidden />
              </button>
            </Tooltip>
          </li>
        )}
        {NAV.map((item) => {
          const active = [item.to, ...(item.also ?? [])].some((p) => background.pathname === p || background.pathname.startsWith(`${p}/`));
          const badge = item.to === '/review' && unnamed > 0 ? unnamed : 0;
          const link = (
            <NavLink
              to={item.to}
              data-testid={item.testId}
              aria-current={active ? 'page' : undefined}
              aria-label={collapsed ? (badge ? `${item.label} — รอตรวจ ${formatCount(badge)} ใบหน้า` : item.label) : undefined}
              className={cn(
                'relative flex h-11 items-center rounded-control text-[15px] font-semibold transition-colors',
                collapsed ? 'justify-center' : 'gap-3 px-3',
                active ? 'bg-selected text-action' : 'text-ink hover:bg-sunken',
              )}
            >
              <item.icon className="size-[22px] shrink-0" strokeWidth={active ? 2.3 : 1.9} aria-hidden />
              {!collapsed && <span className="min-w-0 flex-1 truncate">{item.label}</span>}
              {badge > 0 &&
                (collapsed ? (
                  <span className="absolute top-1.5 right-2 size-2.5 rounded-full bg-brand ring-2 ring-surface" aria-hidden />
                ) : (
                  // ชิดขอบกว่าช่องไฟปกติ: เลขหลักพันต้องไม่เบียดชื่อเมนูจนถูกตัด
                  <span className="-mr-1.5 -ml-2 shrink-0 rounded-full bg-sunken px-1.5 py-0.5 text-[12.5px] font-bold text-ink" data-testid="nav-review-badge">
                    <span className="sr-only">รอตรวจ </span>
                    {formatCount(badge)}
                    <span className="sr-only"> ใบหน้า</span>
                  </span>
                ))}
            </NavLink>
          );
          return (
            <li key={item.to}>
              {collapsed ? (
                <Tooltip label={badge ? `${item.label} · รอตรวจ ${formatCount(badge)} ใบหน้า` : item.label} side="right">
                  {link}
                </Tooltip>
              ) : (
                link
              )}
            </li>
          );
        })}
        <li className="mt-2 border-t border-line pt-2">
          <AssistantToggle collapsed={collapsed} />
        </li>
      </ul>

      <UpdateNotice collapsed={collapsed} />
      <div className={cn('shrink-0 border-t border-line py-4', collapsed ? 'px-2.5' : 'mx-3 px-2')}>
        {collapsed ? (
          <div className="flex flex-col items-center gap-1">
            <HelpButton collapsed />
            <ThemeToggle collapsed />
            <Tooltip label="ข้อมูลอยู่ในเครื่อง · ส่งออกไปเฉพาะสิ่งที่ผู้ช่วย AI ใช้ เมื่อคุยกับ AI" side="right">
              <div className="flex h-9 items-center justify-center text-muted" role="img" aria-label="ข้อมูลอยู่ในเครื่อง">
                <HardDrive className="size-5" aria-hidden />
              </div>
            </Tooltip>
          </div>
        ) : (
          <div className="flex items-center justify-between gap-1">
            <div className="flex min-w-0 items-center gap-2 text-sm whitespace-nowrap text-muted" title="รูปและชื่อบุคคลอยู่ในเครื่อง · ส่งออกไปเฉพาะสิ่งที่ผู้ช่วย AI ใช้ เมื่อคุยกับ AI">
              <HardDrive className="size-5 shrink-0" aria-hidden />
              ข้อมูลอยู่ในเครื่อง
            </div>
            <div className="flex shrink-0 items-center gap-0.5">
              <HelpButton />
              <ThemeToggle />
            </div>
          </div>
        )}
      </div>
    </nav>
  );
}

/** เปิด/ปิดแผงผู้ช่วย AI ด้านขวา (ไม่ใช่หน้าแยก — เปิดค้างไว้ระหว่างดูรูปได้) · มีปุ่มเปิดที่มุมขวาบนด้วย (`AssistantButton`) */
function AssistantToggle({ collapsed }: { collapsed: boolean }) {
  const open = useUi((s) => s.assistantOpen);
  const setOpen = useUi((s) => s.setAssistantOpen);
  const button = (
    <button
      type="button"
      aria-pressed={open}
      aria-label={collapsed ? 'ผู้ช่วย AI' : undefined}
      onClick={() => setOpen(!open)}
      className={cn(
        'flex h-11 w-full items-center rounded-control text-[15px] font-semibold transition-colors',
        collapsed ? 'justify-center' : 'gap-3 px-3',
        open ? 'bg-selected text-action' : 'text-ink hover:bg-sunken',
      )}
      data-testid="nav-assistant"
    >
      <Sparkles className="size-[22px] shrink-0" strokeWidth={open ? 2.3 : 1.9} aria-hidden />
      {!collapsed && <span className="min-w-0 flex-1 truncate text-left">ผู้ช่วย AI</span>}
    </button>
  );
  return collapsed ? (
    <Tooltip label="ผู้ช่วย AI" side="right">
      {button}
    </Tooltip>
  ) : (
    button
  );
}

/** วิธีใช้ (S22) — เครื่องมือส่วนกลางท้ายเมนู ไม่ใช่เมนูหลักรายการที่เจ็ด (Blueprint 21.1) และไม่เพิ่มความกว้างแถบบนของทุกหน้า (ปุ่มเดียวที่เพิ่มในแถบบนคือผู้ช่วย AI — DECISIONS ข้อ 71) */
function HelpButton({ collapsed }: { collapsed?: boolean }) {
  const active = useBackgroundLocation().pathname.startsWith('/help');
  return (
    <Tooltip label="วิธีใช้" side={collapsed ? 'right' : 'top'}>
      <Link
        to="/help"
        aria-label="วิธีใช้"
        aria-current={active ? 'page' : undefined}
        data-testid="nav-help"
        className={cn(
          'inline-flex size-8 shrink-0 items-center justify-center rounded-lg hover:bg-sunken hover:text-ink',
          active ? 'bg-selected text-action' : 'text-muted',
        )}
      >
        <CircleHelp className="size-[18px]" aria-hidden />
      </Link>
    </Tooltip>
  );
}

/** สลับธีมสว่าง/มืดได้จากทุกหน้า (ตัวเลือก "ตามระบบ" อยู่ในหน้าตั้งค่า) */
function ThemeToggle({ collapsed }: { collapsed?: boolean }) {
  const theme = useSettings((s) => s.theme);
  const setTheme = useSettings((s) => s.setTheme);
  const dark = resolveTheme(theme) === 'dark';
  const label = dark ? 'เปลี่ยนเป็นธีมสว่าง' : 'เปลี่ยนเป็นธีมมืด';
  const Icon = dark ? Sun : Moon;
  return (
    <Tooltip label={label} side={collapsed ? 'right' : 'top'}>
      <button
        type="button"
        aria-label={label}
        onClick={() => setTheme(dark ? 'light' : 'dark')}
        data-testid="theme-toggle"
        className="inline-flex size-8 shrink-0 items-center justify-center rounded-lg text-muted hover:bg-sunken hover:text-ink"
      >
        <Icon className="size-[18px]" aria-hidden />
      </button>
    </Tooltip>
  );
}
