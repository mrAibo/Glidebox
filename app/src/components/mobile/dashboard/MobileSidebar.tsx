import { MoreVertical, Globe, Lock } from 'lucide-react';
import { BandwidthWidget } from '../../desktop/dashboard/BandwidthWidget';
import i18n from '../../../i18n';
import type { MobileDashboardState } from './useMobileDashboardState';

export function MobileSidebar({ state }: { state: MobileDashboardState }) {
  const { activeFolderId, bandwidth, folders, handleCreateFolder, isConnected, isSidebarOpen, setActiveFolderId, setFolderActionMenu, setIsSidebarOpen } = state;
  return (
    <>
      {isSidebarOpen && (
        <div
          className="fixed inset-0 bg-black/60 z-[100] backdrop-blur-sm transition-opacity duration-300 md:hidden"
          onClick={() => setIsSidebarOpen(false)}
        />
      )}

      {/* Slide-out Sidebar Drawer Panel */}
      <div
        className={`fixed top-0 left-0 bottom-0 w-[280px] bg-telegram-surface border-r border-telegram-border/60 z-[110] shadow-2xl flex flex-col pt-[calc(1rem+env(safe-area-inset-top,24px))] pb-[calc(1rem+env(safe-area-inset-bottom,0px))] transition-transform duration-300 ease-out transform md:translate-x-0 ${isSidebarOpen ? 'translate-x-0' : '-translate-x-full'
          }`}
        onClick={e => e.stopPropagation()}
      >
        <div className="p-4 flex items-center justify-between border-b border-telegram-border/30">
          <div className="flex items-center gap-2">
            <img src="/logo.svg" className="w-8 h-8 drop-shadow-lg" alt={i18n.t('common.app_title')} />
            <span className="font-bold text-base text-telegram-text tracking-tight">{i18n.t("common.app_title")}</span>
          </div>
          <button
            onClick={() => setIsSidebarOpen(false)}
            className="min-h-11 min-w-11 p-1 rounded-lg bg-telegram-hover/30 hover:bg-telegram-hover/60 text-telegram-subtext text-xs md:hidden"
            aria-label={i18n.t('ui_copy.close_folders')}
          >
            ✕
          </button>
        </div>

        {/* Scrollable Folder List */}
        <nav className="flex-1 px-3 py-4 space-y-1.5 overflow-y-auto min-h-0">
          <button
            onClick={() => {
              setActiveFolderId(null);
              setIsSidebarOpen(false);
            }}
            className={`w-full flex items-center justify-between px-3.5 py-2.5 rounded-xl text-xs font-semibold transition-all duration-200 ${activeFolderId === null
                ? 'bg-telegram-primary/15 text-telegram-primary border border-telegram-primary/15'
                : 'text-telegram-subtext hover:bg-telegram-hover/40 hover:text-telegram-text border border-transparent'
              }`}
          >
            <span>{i18n.t("common.saved_messages")}</span>
          </button>

          {folders.map(folder => {
            const isPublic = folder.is_public || !!folder.username;
            return (
            <div key={folder.id} className="flex items-center gap-1">
              <button
                onClick={() => {
                  setActiveFolderId(folder.id);
                  setIsSidebarOpen(false);
                }}
                className={`flex-1 text-left px-3.5 py-2.5 rounded-xl text-xs font-semibold transition-all duration-200 ${
                  activeFolderId === folder.id
                    ? 'bg-telegram-primary/15 text-telegram-primary border border-telegram-primary/15'
                    : 'text-telegram-subtext hover:bg-telegram-hover/40 hover:text-telegram-text border border-transparent'
                }`}
              >
                <span className="flex items-center gap-1.5 max-w-[150px]">
                  <span className="truncate">{folder.name}</span>
                  {isPublic ? (
                    <Globe className="w-3 h-3 text-emerald-400 flex-shrink-0" />
                  ) : (
                    <Lock className="w-3 h-3 text-amber-400/60 flex-shrink-0" />
                  )}
                </span>
              </button>
              <button
                onClick={(e) => {
                  e.stopPropagation();
                  setFolderActionMenu(folder);
                }}
                className="flex-shrink-0 p-2 rounded-xl hover:bg-telegram-hover/40 active:bg-telegram-hover/60 text-telegram-subtext/60 hover:text-telegram-subtext transition-all duration-200"
                aria-label={i18n.t('ui_copy.folder_actions')}
              >
                <MoreVertical className="w-3.5 h-3.5" />
              </button>
            </div>
            );
          })}
        </nav>

        {/* Action Panel & Connection Status */}
        <div className="px-4 py-3 border-t border-telegram-border/30 space-y-3">
          <BandwidthWidget bandwidth={bandwidth ?? null} />
          <button
            onClick={async () => {
              const name = prompt(i18n.t('files.folder_name'));
              if (name && name.trim()) {
                await handleCreateFolder(name.trim());
              }
            }}
            className="w-full flex items-center justify-center gap-2 py-2.5 rounded-xl text-xs font-bold text-telegram-subtext hover:text-telegram-text border border-dashed border-telegram-border/60 hover:bg-telegram-hover/20 transition-all duration-200"
          >
            + {i18n.t('common.create_folder')}
          </button>
          <div className="flex items-center gap-2 text-telegram-subtext text-[10px] font-semibold uppercase tracking-wider">
            <span className={`w-1.5 h-1.5 rounded-full ${isConnected ? 'bg-green-500 animate-pulse' : 'bg-red-500'}`} />
            <span>{isConnected ? i18n.t("settings.proxy_status_connected") : i18n.t("settings.offline")}</span>
          </div>
        </div>
      </div>
    </>
  );
}
