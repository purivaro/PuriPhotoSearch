import { useEffect, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { HashRouter, Navigate, Route, Routes, useLocation } from 'react-router';
import { Toaster } from 'sonner';
import { ErrorState, LoadingBlock } from '@/components/ui/Feedback';
import { TooltipProvider } from '@/components/ui/Overlay';
import { EditJobsPage } from '@/features/events/EditJobsPage';
import { EventDetailPage } from '@/features/events/EventDetailPage';
import { EventsPage } from '@/features/events/EventsPage';
import { HomePage } from '@/features/home/HomePage';
import { ImportReviewPage } from '@/features/import/ImportReviewPage';
import { ActivityPage } from '@/features/jobs/ActivityPage';
import { PeoplePage } from '@/features/people/PeoplePage';
import { PersonGroupsPage } from '@/features/people/PersonGroupsPage';
import { PersonDetailPage } from '@/features/people/PersonDetailPage';
import { PhotoViewer } from '@/features/photos/PhotoViewer';
import { ReviewPage } from '@/features/review/ReviewPage';
import { HelpPage } from '@/features/help/HelpPage';
import { FaceSearchPage } from '@/features/search/FaceSearchPage';
import { SearchPage } from '@/features/search/SearchPage';
import { SettingsPage } from '@/features/settings/SettingsPage';
import { SetupDialog } from '@/features/setup/SetupDialog';
import { UpdateDialog } from '@/features/update/UpdateDialog';
import { useUpdateRuntime } from '@/features/update/updates';
import { onFolderDropped } from '@/lib/ipc/client';
import { isMac } from '@/lib/platform';
import { useSourceSync } from '@/features/events/useSourceSync';
import { useJobWatcher, useSummary } from '@/lib/queries';
import { resolveTheme, useSettings } from '@/stores/settings';
import { useUi } from '@/stores/ui';
import { AppShell } from './AppShell';
import { CommandPalette } from './CommandPalette';
import { FolderChooserProvider } from './FolderChooser';
import { NotFoundPage } from './NotFoundPage';
import { HISTORY_EVENT, isTextField, RealLocationProvider, selectAllOnPage, useBackgroundLocation, useHistoryNav, useStartImport, ViewerProvider, type HistoryDirection } from './navigation';
import { WelcomePage } from './WelcomePage';

const queryClient = new QueryClient({
  defaultOptions: {
    // ไม่ลองซ้ำเงียบ ๆ: แสดงสาเหตุและปุ่ม "ลองใหม่" ให้ผู้ใช้เห็นแทน skeleton ค้าง
    queries: { retry: false, staleTime: 5_000, refetchOnWindowFocus: true },
    mutations: { retry: false },
  },
});

/** เปิดแอป: มีกิจกรรมแล้วไปหน้าหลัก ยังไม่มีไปหน้าเริ่มต้นใช้งาน */
function Boot() {
  const summary = useSummary();
  if (summary.isPending) {
    return (
      <div className="flex h-full items-center justify-center" data-tauri-drag-region>
        <LoadingBlock label="กำลังเปิดคลังภาพ…" />
      </div>
    );
  }
  if (summary.isError) {
    return (
      <div className="flex h-full items-center justify-center" data-tauri-drag-region>
        <ErrorState error={summary.error} title="เปิดคลังภาพไม่สำเร็จ" onRetry={() => void summary.refetch()} />
      </div>
    );
  }
  return <Navigate to={summary.data.eventCount + summary.data.editJobCount === 0 ? '/welcome' : '/home'} replace />;
}

/** ส่วนที่ต้องอยู่ใน router: เฝ้างาน, แป้นลัดทั้งแอป, รับโฟลเดอร์ที่ลากมาวาง, ตรวจรุ่นใหม่ของแอป */
function AppRuntime() {
  useJobWatcher();
  useSourceSync();
  useUpdateRuntime();
  const startImport = useStartImport();
  const setPaletteOpen = useUi((s) => s.setPaletteOpen);
  const goHistory = useHistoryNav();

  useEffect(() => {
    // ปุ่มข้างของเมาส์บน macOS: ฝั่ง native ดักแล้วส่งมาเป็นเหตุการณ์นี้ (Windows — WebView2 ย้อน history ให้เอง)
    const onHistory = (event: Event) => {
      const direction = (event as CustomEvent<HistoryDirection>).detail;
      if (direction === 'back' || direction === 'forward') goHistory(direction);
    };
    window.addEventListener(HISTORY_EVENT, onHistory);
    return () => window.removeEventListener(HISTORY_EVENT, onHistory);
  }, [goHistory]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey) return;
      // ⌘[ / ⌘] ย้อนกลับ/ไปข้างหน้าแบบ Safari และ Finder (ดูจากตำแหน่งแป้น ใช้ได้ทั้งตอนพิมพ์ไทย)
      if (isMac && event.metaKey && (event.code === 'BracketLeft' || event.code === 'BracketRight')) {
        event.preventDefault();
        goHistory(event.code === 'BracketLeft' ? 'back' : 'forward');
        return;
      }
      const key = event.key.toLowerCase();
      // ⌘A เลือกรูป (หรือรายการของหน้านั้น) ทั้งหมด ไม่ใช่ข้อความในแอป · แป้นไทยดูจากตำแหน่งปุ่ม
      if ((isMac ? event.metaKey : event.ctrlKey) && (key === 'a' || (event.code === 'KeyA' && !/^[a-z]$/.test(key)))) {
        if (isTextField(event.target)) return;
        event.preventDefault();
        if (!event.repeat) selectAllOnPage();
        return;
      }
      if (key === 'k') {
        event.preventDefault();
        setPaletteOpen(!useUi.getState().paletteOpen);
      } else if (key === 'f') {
        // ⌘F: ไปช่องค้นหาของหน้าปัจจุบันถ้ามี ไม่มีก็เปิดค้นทั้งคลัง
        event.preventDefault();
        const local = document.querySelector<HTMLInputElement>('[data-page-search]');
        if (local && !local.closest('[inert]')) local.focus();
        else setPaletteOpen(true);
      } else if (key === 'o') {
        event.preventDefault();
        void startImport();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [setPaletteOpen, startImport, goHistory]);

  useEffect(() => {
    // เมนู แก้ไข › เลือกทั้งหมด ของ macOS ไม่ผ่านแป้น: WebKit เริ่มเลือกที่ body ทั้งหน้า (ในช่องพิมพ์เริ่มที่ช่องนั้น)
    // กดเมาส์ก็เริ่มเลือกที่ html ได้: คลิกข้างนอกเพื่อปิดเมนู (Radix ให้ทั้งหน้าไม่รับเมาส์ระหว่างเมนูเปิด) — ไม่ใช่คำสั่งนี้
    let pressed = false;
    const press = () => (pressed = true);
    const release = () => (pressed = false);
    const releases = ['pointerup', 'pointercancel', 'blur'] as const;
    const onSelectStart = (event: Event) => {
      if (event.target !== document.body && event.target !== document.documentElement) return;
      event.preventDefault();
      if (!pressed) selectAllOnPage();
    };
    window.addEventListener('pointerdown', press, true);
    releases.forEach((name) => window.addEventListener(name, release, true));
    document.addEventListener('selectstart', onSelectStart);
    return () => {
      window.removeEventListener('pointerdown', press, true);
      releases.forEach((name) => window.removeEventListener(name, release, true));
      document.removeEventListener('selectstart', onSelectStart);
    };
  }, []);

  useEffect(() => {
    let dispose: (() => void) | undefined;
    let cancelled = false;
    // ลากโฟลเดอร์มาวาง = ใช้ขั้นตรวจรายการชุดเดียวกับการเลือกจาก picker ไม่ข้ามหน้าตรวจสอบ
    void onFolderDropped((path) => void startImport({ path })).then((off) => {
      if (cancelled) off();
      else dispose = off;
    });
    return () => {
      cancelled = true;
      dispose?.();
    };
  }, [startImport]);

  return null;
}

/** วางตัวดูภาพทับพื้นที่เนื้อหาของ AppShell (เมนูซ้ายยังอยู่) โดยยังอยู่ใต้ router ตำแหน่งจริง */
function ViewerPortal({ children }: { children: ReactNode }) {
  const [host, setHost] = useState<HTMLElement | null>(null);
  useEffect(() => {
    // #app-main ถูกสร้างโดย AppShell ใน render รอบเดียวกัน จึงหาได้หลัง mount
    setHost(document.getElementById('app-main'));
  }, []);
  return host ? createPortal(children, host) : null;
}

function AppRoutes() {
  const location = useLocation();
  const background = useBackgroundLocation();
  const viewerOpen = location.pathname.startsWith('/photos/');
  return (
    <RealLocationProvider value={location}>
      <Routes location={background}>
        <Route path="/" element={<Boot />} />
        <Route path="/welcome" element={<WelcomePage />} />
        <Route element={<AppShell />}>
          <Route path="/home" element={<HomePage />} />
          <Route path="/search" element={<SearchPage />} />
          <Route path="/search/face" element={<FaceSearchPage />} />
          <Route path="/people" element={<PeoplePage />} />
          <Route path="/people/groups" element={<PersonGroupsPage />} />
          <Route path="/people/:personId" element={<PersonDetailPage />} />
          <Route path="/events" element={<EventsPage />} />
          <Route path="/events/:eventId" element={<EventDetailPage kind="event" />} />
          <Route path="/edit-jobs" element={<EditJobsPage />} />
          <Route path="/edit-jobs/:eventId" element={<EventDetailPage kind="edit" />} />
          <Route path="/import/review" element={<ImportReviewPage />} />
          <Route path="/review" element={<ReviewPage />} />
          <Route path="/activity" element={<ActivityPage />} />
          <Route path="/settings" element={<SettingsPage />} />
          <Route path="/help" element={<HelpPage section="guide" />} />
          <Route path="/help/diagnostics" element={<HelpPage section="diagnostics" />} />
          <Route path="/help/about" element={<HelpPage section="about" />} />
          <Route path="*" element={<NotFoundPage />} />
        </Route>
      </Routes>
      {viewerOpen && (
        <ViewerPortal>
          <Routes>
            <Route path="/photos/:photoId" element={<PhotoViewer />} />
          </Routes>
        </ViewerPortal>
      )}
    </RealLocationProvider>
  );
}

export function App() {
  const theme = useSettings((s) => s.theme);
  return (
    <QueryClientProvider client={queryClient}>
      <TooltipProvider delayDuration={350}>
        <HashRouter>
          <FolderChooserProvider>
            <ViewerProvider>
              <AppRuntime />
              <AppRoutes />
              <CommandPalette />
              <UpdateDialog />
              <SetupDialog />
            </ViewerProvider>
          </FolderChooserProvider>
        </HashRouter>
        <Toaster
          position="bottom-center"
          theme={resolveTheme(theme)}
          closeButton
          toastOptions={{
            style: { fontFamily: 'var(--font-sans)', fontSize: '14px', borderRadius: '12px' },
            actionButtonStyle: { background: 'var(--action)', color: 'var(--on-action)', fontWeight: 600 },
          }}
        />
      </TooltipProvider>
    </QueryClientProvider>
  );
}
