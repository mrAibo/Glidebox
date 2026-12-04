import { useEffect, useRef, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { FolderPlus, Loader2, Plus, X } from 'lucide-react';
import { toast } from 'sonner';
import { useTranslation } from 'react-i18next';
import { useSync } from '../../../context/SyncContext';
import { useModalFocus } from '../../../hooks/useModalFocus';
import { previewSyncPair } from '../../../services/syncService';
import { userFacingError } from '../../../services/userFacingError';
import type { TelegramFolder } from '../../../types';
import type { SyncDirection, SyncPreview } from '../../../types/sync';
import { CreateFolderDialog } from '../dashboard/CreateFolderDialog';
import { DEFAULT_IGNORES } from './SyncSettingsPanel';
import { SyncPlanPreview } from './SyncPlanPreview';

interface BackupsDialogProps {
  folders: TelegramFolder[];
  onCreateFolder: (name: string) => Promise<void>;
  onClose: () => void;
}

/** Backups page and 3-step wizard built on the existing Folder Sync commands. */
export function BackupsDialog({ folders, onCreateFolder, onClose }: BackupsDialogProps) {
  const { t } = useTranslation();
  const { ownerId, settings, pairs, status, setEnabled, addPair } = useSync();
  const panelRef = useRef<HTMLDivElement>(null);
  const [wizard, setWizard] = useState(false);
  const [step, setStep] = useState(1);
  const [path, setPath] = useState<string | null>(null);
  const [channelId, setChannelId] = useState<number | ''>('');
  const [direction, setDirection] = useState<SyncDirection>('upload_only');
  const [propagateDeletions, setPropagateDeletions] = useState(false);
  const [preview, setPreview] = useState<SyncPreview | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [creating, setCreating] = useState(false);
  const [pendingName, setPendingName] = useState<string | null>(null);
  const sequence = useRef(0);
  useModalFocus(panelRef, () => { if (!creating) onClose(); });

  useEffect(() => {
    const created = pendingName === null ? undefined : folders.find(folder => folder.name === pendingName);
    if (created) { setChannelId(created.id); setPendingName(null); }
  }, [folders, pendingName]);

  // The plan is re-read whenever the reviewed choices change.
  useEffect(() => {
    sequence.current += 1;
    setPreview(null); setPreviewError(null);
    if (!wizard || step !== 3 || !ownerId || !path || channelId === '') return;
    const current = sequence.current;
    void previewSyncPair({
      pairId: null, localPath: path, channelId, syncDirection: direction,
      preferences: { ignorePatterns: DEFAULT_IGNORES.split('\n'), propagateDeletions, pauseOnConflicts: true, adoptMatchingFiles: false },
    }, ownerId).then(
      result => { if (current === sequence.current) setPreview(result); },
      error => { if (current === sequence.current) setPreviewError(userFacingError(error, t)); },
    );
  }, [wizard, step, ownerId, path, channelId, direction, propagateDeletions, t]);

  const reset = () => {
    setWizard(false); setStep(1); setPath(null); setChannelId(''); setDirection('upload_only'); setPropagateDeletions(false); setBusy(false);
  };
  const chooseFolder = async () => {
    const selected = await open({ directory: true, multiple: false, title: t('settings.sync.select_folder') });
    if (typeof selected === 'string') setPath(selected);
  };
  const finish = async () => {
    if (!preview || channelId === '') return;
    setBusy(true);
    try {
      await addPair(preview.request.localPath, channelId, folders.find(folder => folder.id === channelId)?.name, {
        syncDirection: preview.request.syncDirection, preferences: preview.request.preferences, previewToken: preview.reviewToken, isActive: true,
      });
      if (!settings.data?.enabled) await setEnabled(true);
      toast.success(t('backups.started'));
      reset();
    } catch (error) {
      setPreview(null); setBusy(false); toast.error(userFacingError(error, t));
    }
  };
  const modes: Array<[SyncDirection, string, string]> = [
    ['upload_only', t('backups.mode_upload'), t('backups.mode_upload_desc')],
    ['download_only', t('backups.mode_download'), t('backups.mode_download_desc')],
    ['bidirectional', t('backups.mode_both'), t('backups.mode_both_desc')],
  ];
  const stateLabel = (pairId: number, isActive: boolean) => {
    const phase = status.data?.pairs?.find(value => value.pairId === pairId)?.phase;
    if (!settings.data?.enabled || !isActive || phase === 'paused') return t('syncPreview.paused');
    return phase === 'syncing' ? t('syncPreview.syncing') : phase === 'scanning' ? t('syncPreview.scanning') : phase === 'ready' ? t('syncPreview.ready') : t('syncPreview.waiting');
  };
  const canNext = step === 1 ? !!path : step === 2 ? channelId !== '' : !!preview && !busy;
  const btn = 'quiet-control px-4 py-2 text-sm font-medium';
  const primary = `${btn} bg-app-accent text-app-accent-contrast hover:bg-app-accent-hover disabled:opacity-50`;
  const secondary = `${btn} text-app-text-secondary hover:text-app-text`;

  return (
    <div className="fixed inset-0 z-[200] flex items-center justify-center bg-app-overlay p-4 backdrop-blur-sm" onMouseDown={onClose}>
      <div ref={panelRef} role="dialog" aria-modal="true" aria-labelledby="backups-title" tabIndex={-1} onMouseDown={event => event.stopPropagation()} className="quiet-raised flex max-h-[90vh] w-[min(640px,calc(100vw-2rem))] flex-col overflow-hidden">
        <header className="flex items-center justify-between border-b border-app-border-subtle px-5 py-4">
          <h2 id="backups-title" className="text-base font-semibold text-app-text">{t('backups.title')}</h2>
          <button type="button" onClick={onClose} className="quiet-control p-2 text-app-text-secondary hover:text-app-text" aria-label={t('common.close')}><X className="h-4 w-4" /></button>
        </header>
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto p-5">
          {!wizard ? <>
            {(pairs.data ?? []).length === 0
              ? <p className="rounded-lg border border-dashed border-app-border p-6 text-center text-sm leading-6 text-app-text-secondary">{t('backups.empty')}</p>
              : <ul className="space-y-2">{(pairs.data ?? []).map(pair => <li key={pair.id} className="quiet-surface flex items-center justify-between gap-3 p-3">
                <div className="min-w-0"><p className="truncate text-sm font-medium text-app-text">{pair.label ?? pair.channelId}</p><p className="break-all text-xs text-app-text-tertiary">{pair.localPath}</p></div>
                <p className="shrink-0 text-xs text-app-text-secondary">{stateLabel(pair.id, pair.isActive)}</p>
              </li>)}</ul>}
            <div className="flex items-center justify-between gap-3">
              <button type="button" onClick={() => { onClose(); window.dispatchEvent(new CustomEvent('telegram-drive-open-settings', { detail: { tab: 'sync' } })); }} className="quiet-control px-2 py-1 text-xs text-app-text-secondary hover:text-app-text">{t('backups.more_options')}</button>
              <button type="button" onClick={() => setWizard(true)} className={`${primary} flex items-center gap-2`}><Plus className="h-4 w-4" />{t('backups.add')}</button>
            </div>
          </> : <>
            <p className="text-xs font-medium text-app-text-tertiary">{t('backups.step_of', { current: step })}</p>
            <h3 className="text-sm font-semibold text-app-text">{[t('backups.step_folder'), t('backups.step_destination'), t('backups.step_mode')][step - 1]}</h3>
            {step === 1 && <button type="button" onClick={() => void chooseFolder().catch(error => toast.error(userFacingError(error, t)))} aria-label={t('settings.sync.select_folder')} title={path ?? undefined} className="quiet-control w-full border border-app-border px-3 py-3 text-start text-sm text-app-text"><span className="block truncate">{path ?? t('settings.sync.add_folder')}</span></button>}
            {step === 2 && <div className="space-y-3">
              <select value={channelId} onChange={event => setChannelId(event.target.value ? Number(event.target.value) : '')} aria-label={t('settings.sync.select_channel')} className="app-select quiet-control w-full border border-app-border bg-app-surface px-3 py-2 text-sm text-app-text">
                <option value="">{t('settings.sync.select_channel')}</option>{folders.map(folder => <option key={folder.id} value={folder.id}>{folder.name}</option>)}
              </select>
              <button type="button" onClick={() => setCreating(true)} className="quiet-control flex items-center gap-2 px-2 py-1 text-sm text-app-accent"><FolderPlus className="h-4 w-4" />{t('common.create_folder')}</button>
            </div>}
            {step === 3 && <div className="space-y-4">
              <div role="radiogroup" aria-label={t('syncPreview.mode')} className="space-y-2">{modes.map(([value, label, description]) => <label key={value} className={`quiet-control flex cursor-pointer items-start gap-3 border p-3 ${direction === value ? 'border-app-accent' : 'border-app-border'}`}>
                <input type="radio" name="backup-mode" checked={direction === value} onChange={() => { setDirection(value); setPropagateDeletions(false); }} className="mt-1 accent-app-accent" />
                <span><span className="block text-sm font-medium text-app-text">{label}</span><span className="block text-xs leading-5 text-app-text-secondary">{description}</span></span>
              </label>)}</div>
              <div><label className="flex items-start gap-2 text-xs leading-5 text-app-text"><input type="checkbox" checked={propagateDeletions} onChange={event => setPropagateDeletions(event.target.checked)} className="mt-1 accent-app-accent" />{direction === 'upload_only' ? t('syncPreview.delete_upload') : direction === 'download_only' ? t('syncPreview.delete_download') : t('syncPreview.delete_both')}</label>
                <p className="mt-1 text-xs leading-5 text-app-text-tertiary">{t('backups.deletions_hint')}</p></div>
              {!preview && !previewError && <p className="flex items-center gap-2 text-xs text-app-text-secondary"><Loader2 className="h-4 w-4 animate-spin" />{t('syncPreview.preview_loading')}</p>}
              {previewError && <p role="alert" className="rounded-md border border-app-danger/30 p-3 text-xs leading-5 text-app-danger">{previewError}</p>}
              {preview && <SyncPlanPreview preview={preview} />}
            </div>}
          </>}
        </div>
        {wizard && <footer className="flex justify-between gap-3 border-t border-app-border-subtle px-5 py-4">
          <button type="button" onClick={reset} disabled={busy} className={secondary}>{t('common.cancel')}</button>
          <div className="flex gap-3">
            {step > 1 && <button type="button" onClick={() => setStep(step - 1)} disabled={busy} className={secondary}>{t('backups.back')}</button>}
            {step < 3
              ? <button type="button" onClick={() => setStep(step + 1)} disabled={!canNext} className={primary}>{t('backups.next')}</button>
              : <button type="button" onClick={() => void finish()} disabled={!canNext} className={primary}>{t('backups.start')}</button>}
          </div>
        </footer>}
      </div>
      {creating && <CreateFolderDialog onClose={() => setCreating(false)} onCreate={async name => { await onCreateFolder(name); setPendingName(name); }} />}
    </div>
  );
}
