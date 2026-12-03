export function MobileSettingToggle({ checked, label, description, onChange }: {
  checked: boolean;
  label: string;
  description: string;
  onChange: () => void;
}) {
  return (
    <div className="flex items-center justify-between gap-4 border-b border-telegram-border/20 py-3 last:border-b-0">
      <div>
        <p className="text-xs font-medium text-telegram-text">{label}</p>
        <p className="mt-0.5 text-[10px] leading-4 text-telegram-subtext">{description}</p>
      </div>
      <button type="button" role="switch" aria-checked={checked} aria-label={label} onClick={onChange} className={`relative h-6 w-11 shrink-0 rounded-full transition-colors ${checked ? 'bg-telegram-primary' : 'bg-telegram-border'}`}>
        <span className={`absolute start-0.5 top-0.5 h-5 w-5 rounded-full bg-white shadow transition-transform ${checked ? 'translate-x-5 rtl:-translate-x-5' : ''}`} />
      </button>
    </div>
  );
}
