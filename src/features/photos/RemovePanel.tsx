import { useEffect, useState } from 'react';
import { Brush, Eraser, RotateCcw, SquareDashedMousePointer, TriangleAlert, Undo2 } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { InlineNotice, Spinner } from '@/components/ui/Feedback';
import { cn } from '@/lib/cn';
import { formatCount, newRequestId } from '@/lib/format';
import type { FaceBox, Removal } from '@/lib/ipc/types';
import { FaceAvatar } from '../people/FaceAvatar';
import { SliderRow } from './AdjustControls';
import { FillModelsInstall } from './FillModelsInstall';
import { REMOVE_BRUSH, faceRemoved, personRect } from './removals';
import type { RemovalsState } from './useRemovals';
import { bodyReady, type SubjectMapState } from './useSubjectMap';

/** ลบได้มากสุดต่อรูป (เท่ากับ remove::MAX_REMOVALS ใน Rust) */
export const MAX_REMOVALS = 20;

/** ลากกรอบ (แอปหาสิ่งที่เด่นในกรอบ) หรือระบาย (ลบตรงที่ระบาย) */
export type RemoveTool = 'box' | 'brush';

interface RemovePanelProps {
  removals: Removal[];
  onChange: (removals: Removal[]) => void;
  faces: FaceBox[];
  /** สถานะของตัวแยกตัวคน/ตัวเติมฉากหลัง (ดาวน์โหลด) */
  subject: SubjectMapState;
  state: RemovalsState;
  tool: RemoveTool | null;
  onTool: (tool: RemoveTool | null) => void;
  /** ขนาดแปรง (เส้นผ่านศูนย์กลางบนจอ พิกเซล) */
  brushSize: number;
  onBrushSize: (size: number) => void;
  /** ชี้ที่รายการ: แสดงกรอบนั้นบนภาพ */
  onHover: (id: string | null) => void;
}

/**
 * ลบคนหรือสิ่งของ (DECISIONS ข้อ 42): ลากกรอบบนภาพ หรือเลือกจากใบหน้าที่แอปพบ → แอปหาคน/สิ่งของในกรอบแล้วเติมฉากหลังแทน
 * · เอาคืนได้ทีละส่วน · ไฟล์ต้นฉบับไม่ถูกแตะ
 */
export function RemovePanel({ removals, onChange, faces, subject, state, tool, onTool, brushSize, onBrushSize, onHover }: RemovePanelProps) {
  const status = subject.status;
  const ready = bodyReady(status);
  const unsupported = !!status && (status.state === 'unsupported' || status.fill.state === 'unsupported');
  const full = removals.length >= MAX_REMOVALS;
  // กดเครื่องมือระหว่างที่ยังไม่มีโมเดล: ถามดาวน์โหลดก่อน เสร็จแล้วเข้าเครื่องมือนั้นให้เอง
  const [want, setWant] = useState<RemoveTool | null>(null);
  useEffect(() => {
    if (ready && want) {
      onTool(want);
      setWant(null);
    }
    // onTool เปลี่ยนทุกครั้งที่วาดใหม่ — รอเฉพาะตอนพร้อม
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready, want]);
  const choose = (t: RemoveTool) => (tool === t ? onTool(null) : ready ? onTool(t) : setWant(t));
  const add = (rect: Removal['rect'], anchor: Removal['anchor']) => onChange([...removals, { id: newRequestId(), rect, anchor }]);
  const pickable = faces.filter((f) => !faceRemoved(f.sourceBbox, removals));

  return (
    <section className="space-y-3 border-t border-line pt-4" data-testid="remove-panel">
      <h3 className="flex items-center gap-1.5 text-sm font-semibold text-ink">
        <Eraser className="size-4 text-muted" aria-hidden /> ลบคนหรือสิ่งของ
        {removals.length > 0 && <span className="font-normal text-muted">· {formatCount(removals.length)} ส่วน</span>}
      </h3>
      <p className="text-[12.5px] text-muted">
        ลากกรอบรอบคนหรือสิ่งของ แอปหาสิ่งนั้นในกรอบให้เอง · ของเล็ก ๆ สายไฟ ขยะบนพื้น ใช้ระบายทับ · แอปเติมฉากหลังแทน ไฟล์ต้นฉบับไม่ถูกแตะ
      </p>
      {unsupported ? (
        <p className="text-[12.5px] text-muted" data-testid="remove-unsupported">
          {status.state === 'unsupported' ? status.reason : status.fill.reason}
        </p>
      ) : (
        <>
          <div className="grid grid-cols-2 gap-1.5">
            <Button
              size="sm"
              variant={tool === 'box' ? 'primary' : 'outline'}
              icon={<SquareDashedMousePointer className="size-4" aria-hidden />}
              disabled={!status || full}
              aria-pressed={tool === 'box'}
              onClick={() => choose('box')}
              data-testid="remove-draw"
            >
              ลากกรอบ
            </Button>
            <Button
              size="sm"
              variant={tool === 'brush' ? 'primary' : 'outline'}
              icon={<Brush className="size-4" aria-hidden />}
              disabled={!status || full}
              aria-pressed={tool === 'brush'}
              onClick={() => choose('brush')}
              data-testid="remove-brush"
            >
              ระบาย
            </Button>
          </div>
          {full && <p className="text-[12.5px] text-muted">ลบได้ไม่เกิน {MAX_REMOVALS} ส่วนต่อรูป — เอาคืนบางส่วนก่อน</p>}
          {tool === 'box' && <p className="text-[12.5px] text-muted">ลากกรอบรอบสิ่งที่จะลบบนภาพ · กดปุ่มอีกครั้งหรือ Esc เพื่อเลิก</p>}
          {tool === 'brush' && (
            <div className="space-y-1.5" data-testid="remove-brush-size">
              <SliderRow
                id="remove-brush-size"
                label="ขนาดแปรง"
                value={brushSize}
                min={REMOVE_BRUSH.min}
                max={REMOVE_BRUSH.max}
                step={1}
                defaultValue={36}
                format={(v) => `${formatCount(v)} px`}
                onChange={onBrushSize}
              />
              <p className="text-[12.5px] text-muted">ระบายทับสิ่งที่จะลบให้มิด แล้วปล่อย · ระบายได้หลายเส้น · กดปุ่มอีกครั้งหรือ Esc เพื่อเลิก</p>
            </div>
          )}
          {want && !ready && (
            <FillModelsInstall
              subject={subject}
              onCancel={() => setWant(null)}
              title="ลบคน/สิ่งของต้องดาวน์โหลดก่อน (ครั้งเดียว)"
              after="เสร็จแล้วใช้เครื่องมือที่เลือกได้เลย"
              testId="remove"
            />
          )}
          {ready && pickable.length > 0 && !full && (
            <div className="space-y-1.5">
              <p className="text-[12.5px] text-muted">หรือเลือกคนจากใบหน้าที่พบในรูป</p>
              <div className="flex flex-wrap gap-1.5">
                {pickable.map((f) => (
                  <button
                    key={f.id}
                    type="button"
                    onClick={() => add(personRect(f.sourceBbox), [f.sourceBbox.x + f.sourceBbox.w / 2, f.sourceBbox.y + f.sourceBbox.h / 2])}
                    title={`ลบ${f.person ? ` ${f.person.displayName}` : 'คนนี้'}ออกจากรูป`}
                    aria-label={`ลบ${f.person ? ` ${f.person.displayName}` : 'คนนี้'}ออกจากรูป`}
                    className="group relative rounded-full ring-2 ring-transparent transition hover:ring-danger focus-visible:ring-danger"
                    data-testid="remove-face"
                  >
                    <FaceAvatar asset={`face/${f.id}`} name={f.person?.displayName ?? ''} decorative className="size-10" />
                    <span className="absolute -right-0.5 -bottom-0.5 flex size-4 items-center justify-center rounded-full bg-danger text-white opacity-0 transition group-hover:opacity-100 group-focus-visible:opacity-100">
                      <Eraser className="size-2.5" aria-hidden />
                    </span>
                  </button>
                ))}
              </div>
            </div>
          )}
        </>
      )}
      {removals.length > 0 && (
        <>
          {state.phase === 'preparing' && (
            <InlineNotice tone="info" icon={<Spinner className="size-4" />}>
              <span data-testid="remove-preparing">กำลังลบ… ครั้งแรกของแต่ละส่วนราว 8 วินาที</span>
            </InlineNotice>
          )}
          {state.phase === 'failed' && (
            <InlineNotice
              tone="danger"
              icon={<TriangleAlert aria-hidden />}
              action={
                <Button size="sm" icon={<RotateCcw className="size-4" aria-hidden />} onClick={state.retry}>
                  ลองใหม่
                </Button>
              }
            >
              <span data-testid="remove-failed">{state.error}</span>
            </InlineNotice>
          )}
          {state.phase === 'needs_model' && !want && (
            <InlineNotice tone="warn" icon={<TriangleAlert aria-hidden />}>
              <span data-testid="remove-needs-model">รูปนี้มีส่วนที่ลบ ต้องดาวน์โหลดตัวแยกตัวคนและตัวเติมฉากหลังก่อนจึงจะเห็นผล</span>
            </InlineNotice>
          )}
          <ul className="space-y-1" data-testid="remove-list">
            {removals.map((r, i) => (
              <li
                key={r.id}
                onPointerEnter={() => onHover(r.id)}
                onPointerLeave={() => onHover(null)}
                className="flex items-center gap-2 rounded-lg border border-line bg-surface px-2.5 py-1.5"
                data-testid="remove-item"
              >
                <span className="flex size-5 shrink-0 items-center justify-center rounded-full bg-sunken text-[11.5px] font-bold text-ink tabular-nums">{i + 1}</span>
                <span className={cn('min-w-0 flex-1 truncate text-[12.5px]', state.found[i] === false ? 'text-warn' : 'text-muted')}>
                  {r.brush?.length
                    ? 'ส่วนที่ระบาย'
                    : state.found[i] === false
                      ? 'ไม่พบคน/สิ่งของที่เด่นในกรอบ — ลบทั้งกรอบ'
                      : r.anchor
                        ? 'คนที่เลือกจากใบหน้า'
                        : 'คน/สิ่งของในกรอบ'}
                </span>
                <Button
                  size="sm"
                  variant="ghost"
                  icon={<Undo2 className="size-4" aria-hidden />}
                  onClick={() => {
                    onHover(null);
                    onChange(removals.filter((x) => x.id !== r.id));
                  }}
                  data-testid="remove-undo"
                >
                  เอาคืน
                </Button>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}
