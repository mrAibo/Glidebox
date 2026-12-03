import { Folder, RefreshCw, UploadCloud } from 'lucide-react';
import { TouchFileList } from '../TouchFileList';
import i18n from '../../../i18n';
import type { MobileDashboardState } from './useMobileDashboardState';

export function MobileFilesTab({ state }: { state: MobileDashboardState }) {
  const { activeFolder, activeFolderId, allFiles, continueWatching, displayFiles, folders, handleBulkDelete, handleBulkDownload, handleBulkMove, handleBulkShare, handleClearSelection, handleCopyTelegramLink, handleDeleteFile, handleDownload, handleKeepOffline, handleManualUpload, handlePreview, handleRemoveOffline, handleRenameFile, handleSelectAll, handleSyncFolders, handleToggleSelection, isLoading, isSyncing, isTelevision, scrollRootRef, selectedIds, setPlayingFile, setShareFile, settings } = state;
  return (
    <>
      <div className="space-y-4">
        {/* Folder Header Breadcrumb */}
        <div className="flex items-center justify-between bg-telegram-hover/20 p-3 rounded-2xl border border-telegram-border/30">
          <div className="flex items-center gap-2.5">
            <Folder className="w-5 h-5 text-telegram-primary" />
            <span className="text-sm font-semibold truncate max-w-[150px]">{activeFolder}</span>
          </div>
          <div className="flex items-center gap-2">
            <button
              onClick={handleManualUpload}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-semibold bg-telegram-primary text-black hover:bg-telegram-primary/95 border border-telegram-primary/10 active:scale-95 transition-all duration-200"
            >
              <UploadCloud className="w-3.5 h-3.5" />
              {i18n.t("common.upload")}
            </button>
            <button
              onClick={handleSyncFolders}
              disabled={isSyncing}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs font-semibold bg-telegram-primary/15 text-telegram-primary border border-telegram-primary/10 active:scale-95 transition-all duration-200 disabled:opacity-50"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${isSyncing ? 'animate-spin' : ''}`} />
              {i18n.t("common.sync")}
            </button>
          </div>
        </div>

        {continueWatching.length > 0 && (
          <section className="rounded-2xl border border-telegram-border/30 bg-telegram-hover/20 p-3" aria-labelledby="continue-watching-title">
            <h2 id="continue-watching-title" className="mb-2 text-[10px] font-bold uppercase tracking-wide text-telegram-primary">{i18n.t('playback.title')}</h2>
            <div className="flex gap-2 overflow-x-auto pb-1">
              {continueWatching.map(({ entry, file, progress }) => (
                <button key={entry.mediaId} type="button" onClick={() => setPlayingFile(file)} className="w-44 shrink-0 rounded-xl border border-telegram-border/30 bg-telegram-bg/50 p-3 text-left focus-visible:outline focus-visible:outline-2 focus-visible:outline-telegram-primary">
                  <span className="block truncate text-xs font-semibold text-telegram-text">{settings.androidPrivateMediaMetadata ? file.name : entry.title}</span>
                  <span className="mt-1 block text-[10px] text-telegram-subtext">Resume at {Math.floor(entry.positionMs / 60_000)}:{String(Math.floor(entry.positionMs / 1000) % 60).padStart(2, '0')}</span>
                  <span className="mt-2 block h-1 overflow-hidden rounded-full bg-telegram-border/40"><span className="block h-full rounded-full bg-telegram-primary" style={{ width: `${progress}%` }} /></span>
                </button>
              ))}
            </div>
          </section>
        )}

        {/* Dynamic Real File List */}
        <TouchFileList
          files={displayFiles}
          isLoading={isLoading && allFiles.length === 0}
          onDownload={handleDownload}
          onDelete={handleDeleteFile}
          onPreview={handlePreview}
          onRename={handleRenameFile}
          onShare={setShareFile}
          onCopyTelegramLink={handleCopyTelegramLink}
          onKeepOffline={handleKeepOffline}
          onRemoveOffline={handleRemoveOffline}
          onBulkShare={handleBulkShare}
          selectedIds={selectedIds}
          onToggleSelection={handleToggleSelection}
          onSelectAll={handleSelectAll}
          onClearSelection={handleClearSelection}
          onBulkDelete={handleBulkDelete}
          onBulkDownload={handleBulkDownload}
          onBulkMove={handleBulkMove}
          folders={folders}
          activeFolderId={activeFolderId}
          scrollElementRef={scrollRootRef}
          disableVirtualization={isTelevision}
        />
      </div>
    </>
  );
}
