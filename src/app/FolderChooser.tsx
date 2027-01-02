import { createContext, useCallback, useContext, useMemo, useRef, useState, type ReactNode } from 'react';
import { toast } from 'sonner';
import { Wrench } from 'lucide-react';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { StatusBadge } from '@/components/ui/Feedback';
import { Field, TextInput } from '@/components/ui/Form';
import { pickFolder, pickImage, pickPreset } from '@/lib/ipc/client';
import { useCapabilities } from '@/lib/queries';

interface ChooseOptions {
  title: string;
  hint?: string;
  /** เลือกโฟลเดอร์ (ค่าเริ่มต้น) ไฟล์โลโก้ (PNG/JPEG) รูปถ่ายหนึ่งรูป (ทุกชนิดที่แอปเปิดได้) หรือไฟล์ preset ของ Lightroom */
  kind?: 'folder' | 'image' | 'photo' | 'preset';
}

type ChooseFolder = (options: ChooseOptions) => Promise<string | null>;

const FolderChooserContext = createContext<ChooseFolder | null>(null);

/**
 * เลือกโฟลเดอร์ผ่าน native picker ของระบบ
 * เมื่อรัน UI ในเบราว์เซอร์กับ dev bridge (ไม่มี picker) จะใช้กล่องพิมพ์ path ของแอปแทน และติดป้าย "โหมดพัฒนา"
 */
export function FolderChooserProvider({ children }: { children: ReactNode }) {
  const { data: capabilities } = useCapabilities();
  const [request, setRequest] = useState<ChooseOptions | null>(null);
  const [path, setPath] = useState('');
  const resolver = useRef<((value: string | null) => void) | null>(null);

  const finish = useCallback((value: string | null) => {
    resolver.current?.(value);
    resolver.current = null;
    setRequest(null);
    setPath('');
  }, []);

  const choose = useCallback<ChooseFolder>(
    async (options) => {
      // ยังไม่รู้ (กดทันทีที่แอปเพิ่งเปิด) = แบบของแอปจริง ไม่ใช่กล่องของโหมดพัฒนา
      if (capabilities?.folderPicker !== 'dev_path_input') {
        try {
          if (options.kind === 'image' || options.kind === 'photo') return await pickImage(options.title, options.kind === 'photo');
          return await (options.kind === 'preset' ? pickPreset : pickFolder)(options.title);
        } catch {
          toast.error(options.kind && options.kind !== 'folder' ? 'เปิดหน้าต่างเลือกไฟล์ไม่สำเร็จ กรุณาลองใหม่' : 'เปิดหน้าต่างเลือกโฟลเดอร์ไม่สำเร็จ กรุณาลองใหม่');
          return null;
        }
      }
      resolver.current?.(null);
      return new Promise<string | null>((resolve) => {
        resolver.current = resolve;
        setRequest(options);
      });
    },
    [capabilities?.folderPicker],
  );

  const value = useMemo(() => choose, [choose]);
  const trimmed = path.trim();
  const image = request !== null && request.kind !== undefined && request.kind !== 'folder';

  return (
    <FolderChooserContext.Provider value={value}>
      {children}
      <Dialog
        open={request !== null}
        onOpenChange={(open) => !open && finish(null)}
        title={request?.title ?? ''}
        description={request?.hint}
        footer={
          <>
            <Button onClick={() => finish(null)}>ยกเลิก</Button>
            <Button variant="primary" form="dev-folder-form" type="submit" disabled={!trimmed}>
              {image ? 'ใช้ไฟล์นี้' : 'ใช้โฟลเดอร์นี้'}
            </Button>
          </>
        }
      >
        <form
          id="dev-folder-form"
          onSubmit={(event) => {
            event.preventDefault();
            if (trimmed) finish(trimmed);
          }}
          className="space-y-3"
        >
          <StatusBadge tone="info" icon={<Wrench aria-hidden />}>
            โหมดพัฒนา
          </StatusBadge>
          <p className="text-sm text-muted">
            หน้านี้กำลังรันในเบราว์เซอร์ จึงไม่มีหน้าต่างเลือก{image ? 'ไฟล์' : 'โฟลเดอร์'}ของระบบ ในแอปจริงจะเปิดหน้าต่างเลือก{image ? 'ไฟล์' : 'โฟลเดอร์'}ให้โดยอัตโนมัติ
          </p>
          <Field label={image ? 'ตำแหน่งไฟล์บนเครื่อง' : 'ตำแหน่งโฟลเดอร์บนเครื่อง'}>
            {(props) => (
              <TextInput
                {...props}
                data-autofocus
                data-testid="dev-folder-input"
                value={path}
                onChange={(event) => setPath(event.target.value)}
                placeholder={request?.kind === 'preset' ? '/Users/…/Presets/PuriBright.xmp' : image ? '/Users/…/Pictures/logo.png' : '/Users/…/Photos/2569/691118 งานอบรม AI'}
                spellCheck={false}
                autoComplete="off"
              />
            )}
          </Field>
        </form>
      </Dialog>
    </FolderChooserContext.Provider>
  );
}

export function useFolderChooser(): ChooseFolder {
  const value = useContext(FolderChooserContext);
  if (!value) throw new Error('useFolderChooser ต้องอยู่ใน FolderChooserProvider');
  return value;
}
