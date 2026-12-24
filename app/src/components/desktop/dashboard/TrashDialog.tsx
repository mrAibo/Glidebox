import { useRef, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { ArchiveRestore, Trash2, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useConfirm } from '../../../context/ConfirmContext';
import { useModalFocus } from '../../../hooks/useModalFocus';
import { listRemovals, purgeRemovals, restoreRemoval } from '../../../services/cleanup';
import { invalidateOwnedFileQueries } from '../../../services/fileListRefresh';
import { formatBytes } from '../../../utils';

/** Files waiting for their deletion deadline, with the way back. */
export function TrashDialog({ ownerId, onClose }: { ownerId: string; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const { confirm } = useConfirm();
  const queryClient = useQueryClient();
  const panelRef = useRef<HTMLDivElement>(null);
  const confirming = useRef(false);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  useModalFocus(panelRef, () => { if (!confirming.current) onClose(); });
  const removals = useQuery({ queryKey: ['removals', ownerId], queryFn: () => listRemovals(ownerId), refetchInterval: 15_000 });
  const files = (removals.data ?? []).filter(item => ['pending', 'deleting', 'failed'].includes(item.status));
  const pending = files.filter(item => item.status === 'pending');

  const perform = async (action: () => Promise<unknown>) => {
    setBusy(true); setFailed(false);
    try { await action(); } catch { setFailed(true); }
    await queryClient.invalidateQueries({ queryKey: ['removals', ownerId] });
    void invalidateOwnedFileQueries(queryClient, ownerId);
    setBusy(false);
  };
  const purge = async (keys: string[]) => {
    confirming.current = true;
    const accepted = await confirm({ title: t('trash.delete_forever'), message: t('trash.forever_question', { count: keys.length }), confirmText: t('trash.delete_forever'), variant: 'danger' });
    confirming.current = false;
    if (accepted) await perform(() => purgeRemovals(ownerId, keys));
  };
  const date = (value: number) => new Intl.DateTimeFormat(i18n.language, { dateStyle: 'medium' }).format(value);

  return (
    <div className="fixed inset-0 z-[200] flex items-center justify-center bg-app-overlay p-4 backdrop-blur-sm" onMouseDown={onClose}>
      <div ref={panelRef} role="dialog" aria-modal="true" aria-labelledby="trash-title" tabIndex={-1} onMouseDown={event => event.stopPropagation()} className="quiet-raised flex max-h-[90vh] w-[min(640px,calc(100vw-2rem))] flex-col overflow-hidden">
        <header className="flex items-center justify-between border-b border-app-border-subtle px-5 py-4">
          <h2 id="trash-title" className="text-base font-semibold text-app-text">{t('trash.title')}</h2>
          <button type="button" onClick={onClose} className="quiet-control p-2 text-app-text-secondary hover:text-app-text" aria-label={t('common.close')}><X className="h-4 w-4" /></button>
        </header>
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto p-5">
          <p className="text-sm leading-6 text-app-text-secondary">{t('trash.description')}</p>
          {(failed || removals.isError) && <p role="alert" className="rounded-md border border-app-danger/30 p-3 text-xs leading-5 text-app-danger">{t('cleanup.error')}</p>}
          {removals.isSuccess && files.length === 0 && <p className="rounded-lg border border-dashed border-app-border p-6 text-center text-sm text-app-text-secondary">{t('trash.empty')}</p>}
          <ul className="space-y-2">{files.map(item => <li key={item.key} className="quiet-surface flex items-center gap-3 p-3">
            <div className="min-w-0 flex-1">
              <p className="truncate text-sm font-medium text-app-text" title={item.file.name}>{item.file.name}</p>
              <p className="truncate text-xs text-app-text-tertiary">{item.file.folderName} · {formatBytes(item.file.size)} · {item.status === 'pending' ? t('cleanup.removal_date', { date: date(item.deleteAfter) }) : t(`cleanup.status.${item.status}`)}</p>
            </div>
            {item.status !== 'deleting' && <button type="button" disabled={busy} onClick={() => void perform(() => restoreRemoval(ownerId, item.key))} className="quiet-control flex items-center gap-1.5 px-2 py-1.5 text-xs font-medium text-app-accent disabled:opacity-50"><ArchiveRestore className="h-4 w-4" />{t('trash.restore')}</button>}
            {item.status === 'pending' && <button type="button" disabled={busy} onClick={() => void purge([item.key])} aria-label={`${t('trash.delete_forever')}: ${item.file.name}`} title={t('trash.delete_forever')} className="quiet-control p-2 text-app-text-secondary hover:text-app-danger disabled:opacity-50"><Trash2 className="h-4 w-4" /></button>}
          </li>)}</ul>
        </div>
        {pending.length > 0 && <footer className="flex justify-end border-t border-app-border-subtle px-5 py-4">
          <button type="button" disabled={busy} onClick={() => void purge(pending.map(item => item.key))} className="quiet-control px-4 py-2 text-sm font-medium text-app-danger disabled:opacity-50">{t('trash.empty_trash')}</button>
        </footer>}
      </div>
    </div>
  );
}
