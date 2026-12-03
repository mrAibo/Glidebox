import { Share2, Link, Copy, Check, X, Loader2 } from 'lucide-react';
import i18n from '../../../i18n';
import type { MobileDashboardState } from './useMobileDashboardState';

export function MobileBulkShareDialog({ state }: { state: MobileDashboardState }) {
  const { bulkShareCopied, bulkShareLinks, bulkShareLoading, handleCopyBulkLink, handleNativeShareBulkLink, setBulkShareLinks } = state;
  if (!bulkShareLinks) return null;
  return (
    <>
      <div
        className="fixed inset-0 z-[150] flex items-end justify-center bg-black/50 backdrop-blur-sm"
        onClick={() => setBulkShareLinks(null)}
      >
        <div
          className="w-full max-w-lg bg-[#1c1c1e] border border-white/10 rounded-t-3xl p-5 pb-8 shadow-2xl animate-in slide-in-from-bottom duration-300 max-h-[70vh] flex flex-col"
          onClick={e => e.stopPropagation()}
        >
          {/* Drag handle */}
          <div className="flex justify-center mb-4">
            <div className="w-10 h-1 rounded-full bg-white/20" />
          </div>

          <div className="flex items-center justify-between mb-4">
            <h3 className="text-sm font-bold text-white flex items-center gap-2">
              <Link className="w-4 h-4 text-telegram-primary" />
              {i18n.t('common.action_count', { action: i18n.t('files.share_link'), count: bulkShareLinks.length })}
            </h3>
            <button
              onClick={() => setBulkShareLinks(null)}
              className="p-1.5 rounded-lg hover:bg-white/10 text-telegram-subtext"
            >
              <X className="w-4 h-4" />
            </button>
          </div>

          {bulkShareLoading ? (
            <div className="flex flex-col items-center justify-center py-12 space-y-3">
              <Loader2 className="w-8 h-8 text-telegram-primary animate-spin" />
              <p className="text-xs text-telegram-subtext">{i18n.t('navigation_copy.generating_links')}</p>
            </div>
          ) : (
            <div className="flex-1 overflow-y-auto space-y-2 min-h-0">
              {bulkShareLinks.map(({ file, link }) => {
                const isCopied = bulkShareCopied.has(link);
                return (
                  <div
                    key={file.id}
                    className="p-3 rounded-xl bg-white/5 border border-white/5 space-y-2"
                  >
                    <p className="text-xs font-semibold text-white truncate">{file.name}</p>
                    <div className="flex gap-2">
                      <input
                        type="text"
                        readOnly
                        value={link}
                        className="flex-1 bg-black/30 border border-white/10 rounded-lg px-2.5 py-1.5 text-[11px] text-telegram-subtext focus:outline-none select-all truncate"
                      />
                      <button
                        onClick={() => handleCopyBulkLink(link)}
                        className={`px-2.5 py-1.5 rounded-lg flex items-center justify-center transition-all flex-shrink-0 ${
                          isCopied
                            ? 'bg-emerald-500 border-emerald-500 text-white'
                            : 'bg-white/10 border border-white/10 text-telegram-subtext hover:bg-white/20'
                        }`}
                      >
                        {isCopied ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
                      </button>
                      {typeof navigator !== 'undefined' && typeof navigator.share === 'function' && (
                        <button
                          onClick={() => handleNativeShareBulkLink(file, link)}
                          className="px-2.5 py-1.5 rounded-lg bg-telegram-primary/20 hover:bg-telegram-primary/30 text-telegram-primary border border-telegram-primary/30 transition-all flex items-center justify-center flex-shrink-0"
                        >
                          <Share2 className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          <button
            onClick={() => setBulkShareLinks(null)}
            className="w-full mt-3 flex items-center justify-center gap-2 px-4 py-3 rounded-2xl text-sm font-semibold bg-white/5 text-telegram-subtext hover:bg-white/10 border border-white/5 transition-all duration-200 active:scale-[0.98] flex-shrink-0"
          >
            {i18n.t("settings.done")}
          </button>
        </div>
      </div>
    </>
  );
}
