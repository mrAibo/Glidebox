import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { SyncLimits, SyncSettings } from '../../../types/sync';

const toTime = (minute: number) => `${String(Math.floor(minute / 60)).padStart(2, '0')}:${String(minute % 60).padStart(2, '0')}`;
const toMinute = (value: string) => { const [hour, minute] = value.split(':').map(Number); return hour * 60 + minute; };

/** When Folder Sync works and how fast. Saved together with one button. */
export function SyncLimitsForm({ settings, disabled, onSave }: { settings: SyncSettings; disabled: boolean; onSave: (limits: SyncLimits) => void }) {
  const { t } = useTranslation();
  const window = settings.window ?? null;
  const savedSpeed = String(settings.speedLimitKbs ?? 0);
  const [limited, setLimited] = useState(window !== null);
  const [start, setStart] = useState(toTime(window?.startMinute ?? 22 * 60));
  const [end, setEnd] = useState(toTime(window?.endMinute ?? 6 * 60));
  const [speed, setSpeed] = useState(savedSpeed);
  useEffect(() => {
    setLimited(window !== null);
    if (window) { setStart(toTime(window.startMinute)); setEnd(toTime(window.endMinute)); }
    setSpeed(savedSpeed);
  }, [window?.startMinute, window?.endMinute, savedSpeed]);

  const kbs = Number(speed);
  const valid = speed !== '' && Number.isInteger(kbs) && kbs >= 0 && kbs <= 65536 && (!limited || (!!start && !!end && start !== end));
  const changed = limited !== (window !== null) || speed !== savedSpeed
    || (limited && window !== null && (start !== toTime(window.startMinute) || end !== toTime(window.endMinute)));
  const field = 'quiet-control border border-app-border bg-app-surface px-2 py-1 text-xs text-app-text';

  return <form className="quiet-surface space-y-3 p-4 text-xs leading-5 text-app-text" onSubmit={event => {
    event.preventDefault();
    if (valid) onSave({ window: limited ? { startMinute: toMinute(start), endMinute: toMinute(end) } : null, speedLimitKbs: kbs });
  }}>
    <div>
      <label className="flex items-start gap-2"><input type="checkbox" disabled={disabled} checked={limited} onChange={event => setLimited(event.target.checked)} aria-describedby="sync-hours-help" className="mt-1 accent-app-accent" />{t('syncPreview.hours')}</label>
      <p id="sync-hours-help" className="mt-1 text-app-text-tertiary">{t('syncPreview.hours_help')}</p>
    </div>
    {limited && <div className="flex flex-wrap gap-4">
      <label className="flex items-center gap-2">{t('settings.window_start')}<input type="time" required disabled={disabled} value={start} onChange={event => setStart(event.target.value)} className={field} /></label>
      <label className="flex items-center gap-2">{t('settings.window_end')}<input type="time" required disabled={disabled} value={end} onChange={event => setEnd(event.target.value)} className={field} /></label>
    </div>}
    <div className="flex flex-wrap items-center justify-between gap-3">
      <label className="flex items-center gap-2">{t('syncPreview.speed_limit')}<input type="number" min={0} max={65536} step={1} disabled={disabled} value={speed} onChange={event => setSpeed(event.target.value)} className={`${field} w-24`} /></label>
      <button type="submit" disabled={disabled || !changed || !valid} className="quiet-control border border-app-accent px-3 py-1 text-app-accent disabled:opacity-40">{t('common.save')}</button>
    </div>
  </form>;
}
