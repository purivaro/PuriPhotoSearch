import { useContext, useEffect, useState } from 'react';
import { Smile } from 'lucide-react';
import { cn } from '@/lib/cn';
import { formatCount } from '@/lib/format';
import { useRemembered } from '@/lib/useRemembered';
import type { FaceBox, Retouch } from '@/lib/ipc/types';
import { Collapsible, SliderRow } from './AdjustControls';
import { NO_RETOUCH, RETOUCH_ITEMS, RETOUCH_LEVELS, bodyAmount, describeRetouch, faceBoxes, retouchIsActive, type RetouchKey } from './retouch';
import { FillModelsInstall } from './FillModelsInstall';
import { KeySliderContext } from './keySliders';
import { ToolGrid, ToolTile } from './ToolTile';
import { BodyIcon, SlimIcon, SmoothIcon, ThinIcon, WrinkleIcon } from './toolIcons';
import { bodyReady, type SubjectMapState } from './useSubjectMap';

interface RetouchPanelProps {
  retouch: Retouch | null;
  faces: FaceBox[];
  onChange: (retouch: Retouch | null) => void;
  /** ตัวแยกตัวคน/ตัวเติมฉากหลัง (ตัวผอม) */
  subject: SubjectMapState;
}

type ToolKey = RetouchKey | 'body';
const ICONS = { smooth: SmoothIcon, wrinkles: WrinkleIcon, slim: SlimIcon, thin: ThinIcon, body: BodyIcon };
const TOOLS: { key: ToolKey; label: string; description: string }[] = [...RETOUCH_ITEMS, { key: 'body', label: 'ตัวผอม', description: 'ลำตัวแคบลงทุกคนในรูป แอปเติมฉากหลังให้' }];
const sliderId = (key: ToolKey) => `retouch-${key}-slider`;

/**
 * หน้าและรูปร่าง (DECISIONS ข้อ 31, 41, 96): เลือกเครื่องมือจากตาราง แถบข้างล่างเป็นของเครื่องมือที่เลือก — มีผลกับทุกคนในรูป
 * · ตัวผอมใช้ตัวแยกตัวคน + ตัวเติมฉากหลัง: ยังไม่มี = ถามดาวน์โหลดก่อน แล้วตั้งระดับที่เลือกไว้ให้เองเมื่อเสร็จ
 */
export function RetouchPanel({ retouch, faces, onChange, subject }: RetouchPanelProps) {
  const current = retouch ?? NO_RETOUCH;
  const [tool, setTool] = useRemembered<ToolKey>('editor.beautyTool', 'smooth', (v) => TOOLS.some((t) => t.key === v));
  const { choose } = useContext(KeySliderContext);
  const valueOf = (key: ToolKey) => (key === 'body' ? bodyAmount(current) : current[key]);
  // ใช้ใบหน้าของรูปตอนนี้ทุกครั้งที่ปรับ (ใบหน้าที่เพิ่ง/ลบในตัวดูภาพก็ตามทัน — ตัวผอมใช้หาคอของแต่ละคน)
  const set = (key: ToolKey, value: number) => {
    const next = { ...current, faces: faceBoxes(faces), [key]: value };
    onChange(retouchIsActive(next) ? next : null);
  };

  const status = subject.status;
  const ready = bodyReady(status);
  const unsupported = !!status && (status.state === 'unsupported' || status.fill.state === 'unsupported');
  // ระดับของตัวผอมที่เลือกไว้ระหว่างรอดาวน์โหลด
  const [want, setWant] = useState<number | null>(null);
  useEffect(() => {
    if (ready && want !== null) {
      set('body', want);
      setWant(null);
    }
    // set เปลี่ยนทุกครั้งที่วาดใหม่ — รอเฉพาะตอนพร้อม
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready, want]);

  const { label } = TOOLS.find((t) => t.key === tool)!;
  const isBody = tool === 'body';
  const noFaces = !isBody && faces.length === 0;
  const pick = (v: number) => {
    if (!isBody || ready || v === 0) {
      setWant(null);
      set(tool, v);
    } else {
      setWant(v);
    }
  };
  const value = isBody ? (want ?? valueOf(tool)) : valueOf(tool);

  return (
    <Collapsible
      title="หน้าและรูปร่าง"
      icon={<Smile className="size-4 shrink-0 text-muted" aria-hidden />}
      tip={faces.length > 0 ? `มีผลกับทุกคนในรูป (${formatCount(faces.length)} คน)` : undefined}
      active={retouchIsActive(retouch)}
      summary={describeRetouch(retouch)}
      onReset={() => {
        setWant(null);
        onChange(null);
      }}
      startOpen
      testId="retouch"
    >
      <ToolGrid label="เครื่องมือแต่งหน้าและรูปร่าง">
        {TOOLS.map((t) => {
          const Icon = ICONS[t.key];
          const v = valueOf(t.key);
          return (
            <ToolTile
              key={t.key}
              icon={<Icon />}
              label={t.label}
              tip={t.description}
              selected={tool === t.key}
              value={v > 0 && (t.key === 'body' || faces.length > 0) ? formatCount(v) : null}
              onClick={() => {
                setTool(t.key);
                choose(sliderId(t.key));
              }}
              testId={`retouch-tool-${t.key}`}
            />
          );
        })}
      </ToolGrid>
      <div className="space-y-2 rounded-xl bg-sunken/60 p-3" data-testid={`retouch-${tool}`}>
        {noFaces ? (
          <p className="text-[12.5px] text-muted" data-testid="retouch-no-faces">
            ยังไม่มีใบหน้าในรูปนี้ — เพิ่มกรอบใบหน้าได้ในตัวดูภาพ
          </p>
        ) : isBody && unsupported ? (
          <p className="text-[12.5px] text-muted" data-testid="body-unsupported">
            {status.state === 'unsupported' ? status.reason : status.fill.reason}
          </p>
        ) : (
          <>
            {(!isBody || ready) && (
              <SliderRow key={tool} id={sliderId(tool)} label={label} value={valueOf(tool)} min={0} max={100} step={1} defaultValue={0} format={(v) => formatCount(v)} onChange={(v) => set(tool, v)} />
            )}
            <div className="grid grid-cols-4 gap-1" role="group" aria-label={`ระดับ${label}`}>
              {RETOUCH_LEVELS.map((level) => (
                <button
                  key={level.label}
                  type="button"
                  onClick={() => pick(level.value)}
                  disabled={isBody && !status}
                  aria-pressed={value === level.value}
                  className={cn(
                    'h-7 rounded-lg border text-[12.5px] font-semibold transition-colors disabled:cursor-not-allowed disabled:opacity-50',
                    value !== level.value
                      ? 'border-line-strong bg-surface text-ink enabled:hover:border-action enabled:hover:text-action'
                      : level.value === 0
                        ? 'border-line-strong bg-line-strong/50 text-ink'
                        : 'border-action bg-action text-on-action',
                  )}
                  data-testid={`retouch-${tool}-level`}
                >
                  {level.label}
                </button>
              ))}
            </div>
            {isBody && !ready && want !== null && (
              <FillModelsInstall
                subject={subject}
                onCancel={() => setWant(null)}
                title="ตัวผอมต้องดาวน์โหลดก่อน (ครั้งเดียว)"
                after="เสร็จแล้วแอปตั้งตัวผอมตามที่เลือกไว้ให้เอง"
                testId="body"
              />
            )}
          </>
        )}
      </div>
    </Collapsible>
  );
}
