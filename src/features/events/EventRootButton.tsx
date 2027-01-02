import { FolderSync } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { Tooltip } from '@/components/ui/Overlay';
import { useEventRoot } from '@/lib/queries';
import { useEventRootDialog } from './EventRootDialog';

/** โฟลเดอร์กิจกรรมที่ผูกไว้ กดเพื่อดูหรือเปลี่ยน · ยังไม่ได้ผูก = ปุ่มเลือกโฟลเดอร์ (DECISIONS ข้อ 103) */
export function EventRootButton() {
  const root = useEventRoot();
  const { pick, open, dialog } = useEventRootDialog();
  if (root.data === undefined) return null;
  const bound = root.data;
  const button = (
    <Button
      size="sm"
      variant={bound ? 'ghost' : 'secondary'}
      icon={<FolderSync className="size-4" aria-hidden />}
      onClick={() => (bound?.available ? open(bound.path) : pick())}
      data-testid="event-root-button"
    >
      {bound ? <span className="max-w-[220px] truncate">{bound.path.split(/[\\/]/).filter(Boolean).pop()}</span> : 'ผูกโฟลเดอร์กิจกรรม'}
    </Button>
  );
  return (
    <>
      {bound ? <Tooltip label={bound.available ? `โฟลเดอร์กิจกรรม ${bound.path}` : `เปิดโฟลเดอร์กิจกรรมไม่ได้ ${bound.path}`}>{button}</Tooltip> : button}
      {dialog}
    </>
  );
}
