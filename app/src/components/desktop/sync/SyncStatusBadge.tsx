import { AlertTriangle, CheckCircle2, Clock3, CloudOff, RefreshCw, ShieldCheck } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useSync } from '../../../context/SyncContext';

/** The sidebar's Backups entry; its second line is the Folder Sync status. */
export function SyncStatusBadge({ collapsed = false, onClick }: { collapsed?: boolean; onClick: () => void }) {
  const { t } = useTranslation();
  const { status } = useSync();
  const value = status.data;
  const waiting = value?.pairs.some(pair => pair.phase === 'waiting');
  const waitingForTelegram = value?.pairs.some(pair => pair.phase === 'waiting' && pair.waitReason === 'telegram');
  const state = !value?.enabled || value.activePairs === 0 ? 'disabled'
    : value.conflicts > 0 || value.lastError ? 'warning'
      : value.running ? 'syncing' : waiting ? 'waiting' : 'synced';
  const details = {
    disabled: { label: t('sync.status.disabled'), icon: CloudOff, className: 'text-app-text-tertiary' },
    warning: { label: t('sync.status.conflicts'), icon: AlertTriangle, className: 'text-app-warning' },
    syncing: { label: t('sync.status.syncing'), icon: RefreshCw, className: 'text-app-accent' },
    waiting: { label: t(waitingForTelegram ? 'syncPreview.waiting_telegram' : 'syncPreview.waiting'), icon: Clock3, className: 'text-app-text-secondary' },
    synced: { label: t('sync.status.synced'), icon: CheckCircle2, className: 'text-app-success' },
  }[state];
  const Icon = details.icon;
  return (
    <button type="button" onClick={onClick} className={`quiet-control flex min-h-8 w-full items-center ${collapsed ? 'justify-center' : 'gap-2 px-2.5 py-1'} text-ui font-medium text-app-text-secondary hover:text-app-text`} title={`${t('backups.title')}: ${details.label}`} aria-label={collapsed ? `${t('backups.title')}: ${details.label}` : undefined}>
      <ShieldCheck className="h-4 w-4 shrink-0" />
      {!collapsed && <span className="min-w-0 flex-1 text-start"><span className="block">{t('backups.title')}</span><span className={`flex items-center gap-1 text-badge font-normal ${details.className}`}><Icon className={`h-3 w-3 ${state === 'syncing' ? 'animate-spin' : ''}`} />{details.label}</span></span>}
      {collapsed && <Icon className={`h-3 w-3 ${details.className}`} />}
    </button>
  );
}
