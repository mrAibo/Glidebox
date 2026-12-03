import { Menu } from 'lucide-react';
import { BottomNavBar } from './BottomNavBar';
import { ThemeToggle } from '../shared/ThemeToggle';
import { DriveConceptTour } from '../desktop/dashboard/DriveConceptTour';
import { ActionPopover } from './ActionPopover';
import { ShareDialog } from '../desktop/dashboard/ShareDialog';
import { RenameFolderSheet } from './RenameFolderSheet';
import { LazyFeatureBoundary } from '../shared/LazyFeatureBoundary';
import i18n from '../../i18n';
import { useMobileDashboardState, type MobileDashboardProps } from './dashboard/useMobileDashboardState';
import { MobileFilesTab } from './dashboard/MobileFilesTab';
import { MobileDownloadsTab } from './dashboard/MobileDownloadsTab';
import { MobileSettingsTab } from './dashboard/MobileSettingsTab';
import { MobileSidebar } from './dashboard/MobileSidebar';
import { MobileBulkShareDialog } from './dashboard/MobileBulkShareDialog';

const LazyHelpCenterDialog = lazy(() => import('../desktop/dashboard/HelpCenterDialog').then((module) => ({ default: module.HelpCenterDialog })));
const LazyMobileMediaPlayer = lazy(() => import('./MobileMediaPlayer').then((module) => ({ default: module.MobileMediaPlayer })));
const LazyPdfViewer = lazy(() => import('../desktop/dashboard/PdfViewer').then((module) => ({ default: module.PdfViewer })));
const LazyPreviewModal = lazy(() => import('../desktop/dashboard/PreviewModal').then((module) => ({ default: module.PreviewModal })));

export default function MobileDashboard(props: MobileDashboardProps) {
  const state = useMobileDashboardState(props);
  const { activeFolderId, activeTab, buildFolderActions, folderActionMenu, folders, handleFolderRename, isAndroid, isTelevision, pdfFile, playingFile, previewFile, renameFolder, scrollRootRef, setActiveTab, setFolderActionMenu, setIsSidebarOpen, setPdfFile, setPlayingFile, setPreviewFile, setRenameFolder, setShareFile, setShowHelp, settings, settingsLoaded, shareFile, showHelp, theme, updateSetting } = state;
  return (
    <div className={`absolute inset-0 flex flex-col bg-telegram-bg text-telegram-text overflow-hidden select-none font-sans ${isTelevision ? 'tv-shell' : ''}`}>
      {/* Premium Gradient Top Header */}
      <header className="flex items-center justify-between px-5 pb-4 pt-[calc(1rem+env(safe-area-inset-top,24px))] bg-gradient-to-r from-telegram-hover/40 to-telegram-bg border-b border-telegram-border/60 shadow-lg backdrop-blur-md sticky top-0 z-40 md:ml-[280px]">
        <div className="flex items-center gap-3">
          <img src="/logo.svg" className="w-8 h-8 drop-shadow-lg" alt={i18n.t('common.app_title')} />
          <div>
            <h1 className={`text-base font-bold tracking-tight ${theme === 'light' ? 'text-[#1c1c1e]' : 'bg-gradient-to-r from-white to-telegram-subtext bg-clip-text text-transparent'}`}>{i18n.t("common.app_title")}</h1>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <ThemeToggle />
          <button
            onClick={() => setIsSidebarOpen(true)}
            className="min-h-12 min-w-12 p-2 rounded-xl bg-telegram-hover/30 hover:bg-telegram-hover/60 border border-telegram-border/40 text-telegram-subtext transition-all duration-300 md:hidden"
            aria-label={i18n.t('ui_copy.open_folders')}
          >
            <Menu className="mx-auto w-5 h-5" aria-hidden="true" />
          </button>
        </div>
      </header>

      {/* Main Viewport Container */}
      <main ref={scrollRootRef} className="flex-1 overflow-y-auto px-4 py-3 space-y-4 pb-40 scroll-smooth md:ml-[280px] md:px-8 lg:px-12">
        {activeTab === 'files' && <MobileFilesTab state={state} />}

        {activeTab === 'downloads' && <MobileDownloadsTab state={state} />}

        {activeTab === 'settings' && <MobileSettingsTab state={state} />}
      </main>

      <MobileSidebar state={state} />

      {/* Folder action popover (replaces swipe-to-reveal) */}
      {folderActionMenu && (
        <ActionPopover
          title={folderActionMenu.name}
          actions={buildFolderActions(folderActionMenu)}
          onClose={() => setFolderActionMenu(null)}
        />
      )}

      {/* Rename folder bottom sheet */}
      {renameFolder && (
        <RenameFolderSheet
          folderId={renameFolder.id}
          currentName={renameFolder.name}
          onRename={handleFolderRename}
          onClose={() => setRenameFolder(null)}
        />
      )}

      {/* Floating Bottom Nav Bar */}
      <BottomNavBar activeTab={activeTab} setActiveTab={setActiveTab} isAndroid={isAndroid} isTelevision={isTelevision} />

      {/* Previews Overlays (Media, PDF & Images) */}
      {playingFile && (
        <LazyFeatureBoundary>
          <LazyMobileMediaPlayer
            key={playingFile.id}
            file={playingFile}
            onClose={() => setPlayingFile(null)}
            activeFolderId={activeFolderId}
            preferences={{
              privateMetadata: settings.androidPrivateMediaMetadata,
              privacyScreen: settings.androidPrivacyScreen,
              orientation: settings.androidMediaOrientation,
              subtitleScale: settings.androidSubtitleScale,
              playbackSpeed: settings.androidPlaybackSpeed,
            }}
          />
        </LazyFeatureBoundary>
      )}
      {pdfFile && (
        <div className="fixed inset-0 z-[100] bg-telegram-bg">
          <LazyFeatureBoundary>
            <LazyPdfViewer
              file={pdfFile}
              onClose={() => setPdfFile(null)}
              activeFolderId={activeFolderId}
            />
          </LazyFeatureBoundary>
        </div>
      )}
      {previewFile && (
        <LazyFeatureBoundary>
          <LazyPreviewModal
            file={previewFile}
            activeFolderId={activeFolderId}
            onClose={() => setPreviewFile(null)}
          />
        </LazyFeatureBoundary>
      )}

      {shareFile && (
        <ShareDialog
          file={shareFile}
          onClose={() => setShareFile(null)}
          folders={folders}
          activeFolderId={activeFolderId}
        />
      )}

      {settingsLoaded && !settings.driveTourSeen && (
        <DriveConceptTour
          onFinish={() => updateSetting('driveTourSeen', true)}
          onOpenHelp={() => { updateSetting('driveTourSeen', true); setShowHelp(true); }}
        />
      )}

      {showHelp && <LazyFeatureBoundary><LazyHelpCenterDialog onClose={() => setShowHelp(false)} /></LazyFeatureBoundary>}

      <MobileBulkShareDialog state={state} />
    </div>
  );
}
