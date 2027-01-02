import { useMutation, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { Info, SlidersHorizontal } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { EmptyState, ErrorState, LoadingBlock } from '@/components/ui/Feedback';
import { errorMessage, formatCount } from '@/lib/format';
import { useRemembered } from '@/lib/useRemembered';
import { call } from '@/lib/ipc/client';
import type { Id, SelectionSpec } from '@/lib/ipc/types';
import { IDENTITY } from './editGeometry';
import { usePresets } from './EditPresets';
import { PresetChoices } from './PresetChoices';

interface ApplyPresetDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  selection: SelectionSpec;
  /** จำนวนรูปที่ผู้ใช้เห็นว่าเลือกไว้ */
  count: number;
}

/** ใช้ preset กับรูปที่เลือกทั้งหมดในครั้งเดียว: แทนค่าแสงและสี ไม่แตะการตัด/หมุนของแต่ละรูป (DECISIONS ข้อ 20) */
export function ApplyPresetDialog({ open, onOpenChange, selection, count }: ApplyPresetDialogProps) {
  const qc = useQueryClient();
  const presets = usePresets();
  const list = presets.data ?? [];
  // ตั้งไว้ที่ preset ที่ใช้ล่าสุด (ยังต้องกดยืนยัน) · ลบไปแล้ว = ไม่มีอันไหนถูกเลือก
  const [chosen, setChosen] = useRemembered<Id>('preset.last', '');
  const preset = list.find((p) => p.id === chosen) ?? null;

  const apply = useMutation({
    mutationFn: () =>
      call('apply_photo_edits', {
        selection,
        settings: { ...IDENTITY, adjust: preset!.adjust, masks: preset!.masks },
        // Mask ตัวคนของ preset เพิ่มเข้าไป Mask อื่นของแต่ละรูปอยู่ครบ (DECISIONS ข้อ 40)
        parts: { geometry: false, light: true, color: true, masks: false, retouch: false, makeup: false, filter: false, addMasks: preset!.masks.length > 0 },
      }),
    onSuccess: (result) => {
      void qc.invalidateQueries({ queryKey: ['photos'] });
      void qc.invalidateQueries({ queryKey: ['photo'] });
      const skipped = result.notReady > 0 ? ` · ข้าม ${formatCount(result.notReady)} รูปที่ยังเตรียมข้อมูลไม่เสร็จ` : '';
      toast.success(
        result.updated > 0
          ? `ใช้ “${preset?.name}” กับ ${formatCount(result.updated)} รูปแล้ว ไฟล์ต้นฉบับไม่ถูกแตะ${skipped}`
          : `ทุกรูปใช้ “${preset?.name}” อยู่แล้ว${skipped}`,
      );
      onOpenChange(false);
    },
    onError: (e) => toast.error(errorMessage(e)),
  });

  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title="ใช้ preset"
      description={`กับ ${formatCount(count)} รูปที่เลือก`}
      dismissible={!apply.isPending}
      footer={
        <>
          <Button onClick={() => onOpenChange(false)} disabled={apply.isPending}>
            ยกเลิก
          </Button>
          <Button
            variant="primary"
            icon={<SlidersHorizontal className="size-4" aria-hidden />}
            disabled={!preset}
            busy={apply.isPending}
            onClick={() => apply.mutate()}
            data-testid="apply-preset-confirm"
          >
            ใช้กับ {formatCount(count)} รูป
          </Button>
        </>
      }
    >
      {presets.isPending ? (
        <LoadingBlock />
      ) : presets.isError ? (
        <ErrorState compact error={presets.error} onRetry={() => void presets.refetch()} />
      ) : list.length === 0 ? (
        <EmptyState
          compact
          icon={<SlidersHorizontal aria-hidden />}
          title="ยังไม่มี preset"
          description="เปิดรูปแล้วกด “แต่งภาพ” → แท็บ Preset เพื่อบันทึกค่าที่ปรับไว้ หรือนำเข้า preset .xmp จาก Lightroom"
        />
      ) : (
        <div className="space-y-3" data-testid="apply-preset">
          <PresetChoices presets={list} chosen={chosen} onChoose={setChosen} testId="apply-preset-option" />
          <p className="flex items-start gap-1.5 text-[13px] text-muted">
            <Info className="mt-0.5 size-4 shrink-0" aria-hidden />
            แทนค่าแสงและสีของทุกรูปที่เลือก การตัดและหมุนของแต่ละรูปคงเดิม (Mask ตัวคนของ preset ถูกเพิ่มเข้าไป) · เก็บในแอป ไฟล์ต้นฉบับไม่ถูกแตะ ย้อนได้ด้วย “กลับเป็นภาพต้นฉบับ”
          </p>
        </div>
      )}
    </Dialog>
  );
}
