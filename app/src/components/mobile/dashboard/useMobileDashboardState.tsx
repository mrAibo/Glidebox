import { useState, useCallback, useMemo, useEffect, useRef } from 'react';
import { Trash2, Pencil, Link, Eye, EyeOff } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { onOpenUrl } from '@tauri-apps/plugin-deep-link';
import { listen } from '@tauri-apps/api/event';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { toast } from 'sonner';
import { ActionItem } from '../ActionPopover';
import { usePlatform } from '../../../hooks/usePlatform';
import { useTelegramConnection } from '../../../hooks/useTelegramConnection';
import { useFileUpload } from '../../../hooks/useFileUpload';
import { useFileDownload } from '../../../hooks/useFileDownload';
import { useFileOperations } from '../../../hooks/useFileOperations';
import { formatBytes, isMediaFile, isPdfFile, isImageFile, nativeShareOrCopy, copyToClipboard } from '../../../utils';
import { useTheme } from '../../../context/ThemeContext';
import { TelegramFile, TelegramFolder, ShareInfo, BandwidthStats } from '../../../types';
import { useSettings } from '../../../context/SettingsContext';
import { useTranslation } from 'react-i18next';
import { useConfirm } from '../../../context/ConfirmContext';
import { OfflineCacheStatus } from '../../../types';
import { evaluateAndroidTransferPolicy, type AndroidTransferEnvironment } from '../../../services/androidTransferPolicy';
import { effectiveVideoUploadMode } from '../../../services/videoUploadMode';
import i18n from '../../../i18n';

interface AndroidPlaybackHistoryEntry {
  mediaId: string;
  title: string;
  positionMs: number;
  durationMs: number;
  completed: boolean;
  lastPlayedAt: number;
}

export interface MobileDashboardProps { onLogout?: () => void }

export function useMobileDashboardState({ onLogout }: MobileDashboardProps) {
  const scrollRootRef = useRef<HTMLElement>(null);
  const { t } = useTranslation();
  const { confirm } = useConfirm();
  const queryClient = useQueryClient();
  const [activeTab, setActiveTab] = useState<'files' | 'downloads' | 'settings'>('files');
  const [isSidebarOpen, setIsSidebarOpen] = useState(false);
  const { isAndroid, isTelevision } = usePlatform();
  const { theme } = useTheme();
  const { settings, updateSetting, isLoaded: settingsLoaded } = useSettings();
  const [showHelp, setShowHelp] = useState(false);

  // ── Android deep-link listener (https://t.me/ links) ──────────────────
  useEffect(() => {
    if (!isAndroid) return;
    let unlisten: (() => void) | undefined;
    (async () => {
      try {
        unlisten = await onOpenUrl((urls) => {
          if (urls.length > 0) {
            const url = urls[0];
            toast.success(`Telegram link received: ${url}`, { duration: 5000 });
          }
        });
      } catch (e) {
        console.warn('[DeepLink] Failed to register listener:', e);
      }
    })();
    return () => { unlisten?.(); };
  }, [isAndroid]);

  // ── Android share-received listener (warm start) ──────────────────────
  useEffect(() => {
    if (!isAndroid) return;
    let unlisten: (() => void) | undefined;
    (async () => {
      try {
        unlisten = await listen<{ count: number }>('share-received', (event) => {
          const count = event.payload?.count ?? 0;
          if (count > 0) {
            void queryClient.invalidateQueries({ queryKey: ['cached-files'] });
            const label = count === 1 ? '1 file' : `${count} files`;
            toast.success(`${label} received! Ready to upload.`, { duration: 4000 });
          }
        });
      } catch (e) {
        console.warn('[Share] Failed to register listener:', e);
      }
    })();
    return () => { unlisten?.(); };
  }, [isAndroid, queryClient]);

  // ── Android cold-start share check ────────────────────────────────────
  useEffect(() => {
    if (!isAndroid) return;
    (async () => {
      try {
        const count = await invoke<number>('cmd_get_pending_share_count');
        if (count > 0) {
          void queryClient.invalidateQueries({ queryKey: ['cached-files'] });
          const label = count === 1 ? '1 file' : `${count} files`;
          toast.success(`${label} received! Ready to upload.`, { duration: 4000 });
        }
      } catch (e) {
        // Best-effort; JNI cache may not be ready on very early mount
        console.warn('[Share] Cold-start check failed (may be expected):', e);
      }
    })();
  }, [isAndroid, queryClient]);

  // Sync proxy settings to backend whenever they change
  useEffect(() => {
    const applyProxy = async () => {
      try {
        await invoke('cmd_apply_proxy_settings', {
          enabled: settings.proxyEnabled,
          proxyType: settings.proxyType,
          host: settings.proxyHost,
          port: settings.proxyPort,
          username: settings.proxyUsername,
          password: settings.proxyPassword,
        });
      } catch {
        // best-effort sync
      }
    };
    applyProxy();
  }, [
    settings.proxyEnabled, settings.proxyType, settings.proxyHost,
    settings.proxyPort, settings.proxyUsername, settings.proxyPassword,
  ]);

  const logoutHandler = useMemo(() => onLogout || (() => {}), [onLogout]);

  const {
    store, folders, activeFolderId, setActiveFolderId, isSyncing, isConnected,
    handleLogout, handleSyncFolders, handleCreateFolder, handleFolderDelete,
    handleFolderRename, handleFolderToggleVisibility, handleExportFolderInvite
  } = useTelegramConnection(logoutHandler);

  const { data: androidTransferEnvironment } = useQuery({
    queryKey: ['android-transfer-environment'],
    queryFn: () => invoke<AndroidTransferEnvironment>('cmd_get_android_transfer_environment'),
    enabled: isAndroid,
    refetchInterval: isAndroid ? 60_000 : false,
    refetchOnWindowFocus: true,
  });
  useEffect(() => {
    if (!isAndroid) return;
    const handleEnvironmentChange = (event: Event) => {
      const environment = (event as CustomEvent<AndroidTransferEnvironment>).detail;
      if (environment && typeof environment.connected === 'boolean') {
        queryClient.setQueryData(['android-transfer-environment'], environment);
      } else {
        void queryClient.invalidateQueries({ queryKey: ['android-transfer-environment'] });
      }
    };
    window.addEventListener('android-environment-change', handleEnvironmentChange);
    return () => window.removeEventListener('android-environment-change', handleEnvironmentChange);
  }, [isAndroid, queryClient]);
  const androidTransferGate = useMemo(
    () => evaluateAndroidTransferPolicy(androidTransferEnvironment, settings),
    [androidTransferEnvironment, settings],
  );
  const transferAllowed = !isAndroid || (isConnected && androidTransferGate.allowed);
  const transferWaitingReason = !isConnected
    ? 'Waiting for the Telegram connection'
    : androidTransferGate.reason ?? 'Waiting for Android transfer conditions';

  useEffect(() => {
    if (!isAndroid || !settingsLoaded) return;
    void invoke('cmd_configure_android_transfer_recovery', {
      wifiOnly: settings.androidWifiOnlyTransfers,
      allowRoaming: settings.androidAllowRoaming,
      requireCharging: settings.androidRequireCharging,
      pauseOnLowBattery: settings.androidPauseOnLowBattery,
    }).catch(error => console.warn('[Transfer] Unable to configure Android recovery:', error));
  }, [
    isAndroid,
    settings.androidAllowRoaming,
    settings.androidPauseOnLowBattery,
    settings.androidRequireCharging,
    settings.androidWifiOnlyTransfers,
    settingsLoaded,
  ]);

  const {
    uploadQueue, setUploadQueue, handleManualUpload, clearFinished: clearUploads,
    cancelAll: cancelUploads, pauseAll: pauseUploads, resumeAll: resumeUploads,
    cancelItem: cancelUpload, retryItem: retryUpload,
  } = useFileUpload(activeFolderId, store, transferAllowed, transferWaitingReason);
  const {
    downloadQueue, queueDownload, queueBulkDownload, clearFinished: clearDownloads,
    cancelAll: cancelDownloads, pauseAll: pauseDownloads, resumeAll: resumeDownloads,
    cancelItem: cancelDownload, retryItem: retryDownload,
  } = useFileDownload(store, transferAllowed, transferWaitingReason);

  const [playingFile, setPlayingFile] = useState<TelegramFile | null>(null);
  const [pdfFile, setPdfFile] = useState<TelegramFile | null>(null);
  const [previewFile, setPreviewFile] = useState<TelegramFile | null>(null);
  const [shareFile, setShareFile] = useState<TelegramFile | null>(null);
  const [bulkShareLinks, setBulkShareLinks] = useState<Array<{ file: TelegramFile; link: string }> | null>(null);
  const [bulkShareLoading, setBulkShareLoading] = useState(false);
  const [bulkShareCopied, setBulkShareCopied] = useState<Set<string>>(new Set());
  const [uploadingCacheFiles, setUploadingCacheFiles] = useState<Set<string>>(new Set());
  const transferIdCounter = useRef(0);
  const transferServiceRunningRef = useRef(false);
  const transferNotificationTimerRef = useRef<number | null>(null);
  const transferNotificationStateRef = useRef({ active: 0, progress: 0, speed: 0, paused: false });

  // ── Connection diagnostics state ──────────────────────────────────────
  const [checkingLatency, setCheckingLatency] = useState(false);
  const [copyingDiagnostics, setCopyingDiagnostics] = useState(false);
  const [latencyMs, setLatencyMs] = useState<number | null>(null);

  const { data: bandwidth } = useQuery({
    queryKey: ['bandwidth'],
    queryFn: () => invoke<BandwidthStats>('cmd_get_bandwidth'),
    refetchInterval: activeTab === 'settings' ? 5000 : false,
  });

  const {
    data: offlineCache,
    isFetching: offlineCacheLoading,
    refetch: refetchOfflineCache,
  } = useQuery({
    queryKey: ['offline-cache-status'],
    queryFn: () => invoke<OfflineCacheStatus>('cmd_get_offline_cache_status'),
    enabled: activeTab === 'settings',
  });

  const clearOfflineCache = useCallback(async () => {
    const accepted = await confirm({
      title: t('settings.clear_offline_cache_title'),
      message: t('settings.clear_offline_cache_desc'),
      confirmText: t('settings.clear'),
      variant: 'danger',
    });
    if (!accepted) return;
    try {
      await invoke('cmd_clean_preview_cache');
      await refetchOfflineCache();
      toast.success(t('settings.offline_cache_cleared'));
    } catch {
      toast.error(t('settings.cache_clear_failed'));
    }
  }, [confirm, refetchOfflineCache, t]);

  useEffect(() => {
    if (!isAndroid || !settingsLoaded) return;
    void invoke('cmd_set_preview_cache_limit', { maxGb: settings.androidMediaCacheMaxGb })
      .then(() => refetchOfflineCache())
      .catch(error => console.warn('[Media] Unable to configure offline cache:', error));
  }, [isAndroid, refetchOfflineCache, settings.androidMediaCacheMaxGb, settingsLoaded]);

  const handleCheckLatency = useCallback(async () => {
    setCheckingLatency(true);
    setLatencyMs(null);
    try {
      const ms = await invoke<number>('cmd_check_latency');
      setLatencyMs(ms);
      if (ms >= 0) {
        const emoji = ms < 100 ? '🟢' : ms < 250 ? '🟡' : '🔴';
        toast.success(`${emoji} Ping: ${ms}ms to Telegram DC`);
      } else {
        toast.error('Unable to reach Telegram servers');
      }
    } catch (e) {
      console.warn('Ping check failed:', e);
      toast.error('Unable to reach Telegram servers');
      setLatencyMs(-1);
    } finally {
      setCheckingLatency(false);
    }
  }, []);

  const handleCopyDiagnostics = useCallback(async () => {
    setCopyingDiagnostics(true);
    try {
      const diagnostics = await invoke<string>('cmd_get_system_diagnostics');
      await copyToClipboard(diagnostics);
      toast.success(t('settings.diagnostics_copied'));
    } catch (error) {
      toast.error(t('settings.failed_prefix', { error: String(error) }));
    } finally {
      setCopyingDiagnostics(false);
    }
  }, [t]);

  const handleBiometricLockToggle = useCallback(async () => {
    if (settings.androidBiometricLock) {
      updateSetting('androidBiometricLock', false);
      return;
    }
    try {
      const available = await invoke<boolean>('cmd_get_android_authentication_available');
      if (!available) {
        toast.error('Set a device PIN, pattern, password, or supported biometric before enabling app lock.');
        return;
      }
      const authenticated = await invoke<boolean>('cmd_android_authenticate', { reason: 'Authenticate to enable Telegram Drive app lock' });
      if (authenticated) updateSetting('androidBiometricLock', true);
    } catch (error) {
      toast.error(`Could not enable Android app lock: ${error}`);
    }
  }, [settings.androidBiometricLock, updateSetting]);

  useEffect(() => {
    if (!isAndroid || !settingsLoaded) return;
    void invoke<boolean>('cmd_configure_android_privacy', {
      biometricLock: settings.androidBiometricLock,
      privacyScreen: settings.androidPrivacyScreen,
      timeoutMinutes: settings.androidLockAfterBackgroundMinutes,
    }).then(available => {
      if (!available && settings.androidBiometricLock) updateSetting('androidBiometricLock', false);
    }).catch(error => console.warn('[Privacy] Unable to configure Android privacy:', error));
  }, [
    isAndroid,
    settings.androidBiometricLock,
    settings.androidLockAfterBackgroundMinutes,
    settings.androidPrivacyScreen,
    settingsLoaded,
    updateSetting,
  ]);

  const activeUploadCount = uploadQueue.filter(item => ['pending', 'uploading', 'downloading', 'encrypting', 'verifying'].includes(item.status)).length;
  const activeDownloadCount = downloadQueue.filter(item => ['pending', 'cooldown', 'downloading', 'decrypting', 'verifying'].includes(item.status)).length;
  const pausedUploadCount = uploadQueue.filter(item => item.status === 'paused').length;
  const pausedDownloadCount = downloadQueue.filter(item => item.status === 'paused').length;
  const networkWaitingCount = [...uploadQueue, ...downloadQueue].filter(item => item.status === 'waiting_for_network').length;
  const aggregateTransferSpeed = [...uploadQueue, ...downloadQueue].reduce((sum, item) => sum + (item.speedBytesPerSec || 0), 0);
  const foregroundItems = [...uploadQueue, ...downloadQueue].filter(item =>
    ['pending', 'uploading', 'downloading', 'encrypting', 'decrypting', 'verifying'].includes(item.status)
  );
  const aggregateTransferProgress = foregroundItems.length > 0
    ? Math.round(foregroundItems.reduce((sum, item) => sum + (item.progress || 0), 0) / foregroundItems.length)
    : 0;

  useEffect(() => {
    if (!isAndroid) return;
    const hasRunningTransfers = [...uploadQueue, ...downloadQueue]
      .some(item => ['pending', 'uploading', 'downloading', 'encrypting', 'decrypting', 'verifying'].includes(item.status));
    if (hasRunningTransfers && !transferServiceRunningRef.current) {
      transferServiceRunningRef.current = true;
      void invoke('cmd_start_foreground_service').catch(() => {
        transferServiceRunningRef.current = false;
      });
    } else if (!hasRunningTransfers && settingsLoaded && transferServiceRunningRef.current) {
      transferServiceRunningRef.current = false;
      void invoke('cmd_stop_foreground_service').catch(() => undefined);
    }
  }, [downloadQueue, isAndroid, settingsLoaded, uploadQueue]);

  useEffect(() => {
    if (!isAndroid || !transferServiceRunningRef.current) return;
    transferNotificationStateRef.current = {
      active: foregroundItems.length,
      progress: aggregateTransferProgress,
      speed: Math.round(aggregateTransferSpeed),
      paused: foregroundItems.length === 0 && pausedUploadCount + pausedDownloadCount > 0,
    };
    if (transferNotificationTimerRef.current !== null) return;
    transferNotificationTimerRef.current = window.setTimeout(() => {
      transferNotificationTimerRef.current = null;
      void invoke('cmd_update_foreground_service', transferNotificationStateRef.current).catch(() => undefined);
    }, 750);
  }, [aggregateTransferProgress, aggregateTransferSpeed, foregroundItems.length, isAndroid, pausedDownloadCount, pausedUploadCount]);

  useEffect(() => () => {
    if (transferNotificationTimerRef.current !== null) {
      window.clearTimeout(transferNotificationTimerRef.current);
      transferNotificationTimerRef.current = null;
    }
  }, []);

  useEffect(() => {
    if (!isAndroid) return;
    const applyTransferAction = (action: string) => {
      if (action === 'pause' || action === 'timeout') {
        pauseUploads();
        pauseDownloads();
        if (action === 'timeout') toast.info('Android paused long-running transfers. Open Transfers to resume.');
      } else if (action === 'resume') {
        resumeUploads();
        resumeDownloads();
      } else if (action === 'cancel') {
        cancelUploads();
        cancelDownloads();
      }
    };
    const handleTransferAction = (event: Event) => applyTransferAction((event as CustomEvent<string>).detail);
    window.addEventListener('android-transfer-action', handleTransferAction);
    void invoke<string>('cmd_get_pending_android_transfer_action')
      .then(action => { if (action) applyTransferAction(action); })
      .catch(() => undefined);
    return () => window.removeEventListener('android-transfer-action', handleTransferAction);
  }, [cancelDownloads, cancelUploads, isAndroid, pauseDownloads, pauseUploads, resumeDownloads, resumeUploads]);

  useEffect(() => () => {
    if (isAndroid && transferServiceRunningRef.current) {
      transferServiceRunningRef.current = false;
      void invoke('cmd_stop_foreground_service').catch(() => undefined);
    }
  }, [isAndroid]);

  // ── Android cached shared files ───────────────────────────────────────
  interface CachedFileEntry {
    uri: string;
    cached_path: string;
    file_name: string;
    file_size: number;
  }

  const { data: cachedFiles = [], refetch: refetchCachedFiles } = useQuery({
    queryKey: ['cached-files'],
    queryFn: () => invoke<CachedFileEntry[]>('cmd_list_cached_files'),
    enabled: isAndroid,
    refetchOnWindowFocus: true,
  });

  const handleUploadCachedFile = useCallback(async (entry: CachedFileEntry) => {
    const tid = `cache-upload-${++transferIdCounter.current}-${Date.now()}`;
    setUploadingCacheFiles(prev => new Set(prev).add(entry.cached_path));
    try {
      const stagedPath = await invoke<string>('cmd_stage_android_upload', { path: entry.cached_path });
      setUploadQueue(queue => [...queue, {
        id: tid,
        path: stagedPath,
        folderId: activeFolderId,
        status: 'pending',
        androidStaged: true,
        protection: { mode: 'standard' },
        videoUploadMode: effectiveVideoUploadMode(entry.file_name, { mode: 'standard' }, settings.videoUploadMode),
      }]);
      await invoke('cmd_remove_cached_path', { uri: entry.uri }).catch(() => undefined);
      await refetchCachedFiles();
      toast.success(`Queued: ${entry.file_name}`);
    } catch (e) {
      toast.error(`Could not preserve the shared file for upload: ${e}`);
    } finally {
      setUploadingCacheFiles(prev => {
        const next = new Set(prev);
        next.delete(entry.cached_path);
        return next;
      });
    }
  }, [activeFolderId, refetchCachedFiles, setUploadQueue, settings.videoUploadMode]);

  const handleClearCachedFiles = useCallback(async () => {
    try {
      await Promise.all(cachedFiles.map(entry =>
        invoke('cmd_remove_cached_path', { uri: entry.uri }).catch(() => {})
      ));
      refetchCachedFiles();
      toast.success('Shared files cleared');
    } catch (e) {
      toast.error(`Failed to clear: ${e}`);
    }
  }, [cachedFiles, refetchCachedFiles]);

  // Real files loader
  const { data: allFiles = [], isLoading } = useQuery({
    queryKey: ['files', activeFolderId],
    queryFn: async () => {
      let accumulatedFiles: any[] = [];
      queryClient.setQueryData(['files', activeFolderId], []);

      const unlisten = await listen<any>('folder-load-chunk', (event) => {
        const payload = event.payload;
        if (payload.folderId === activeFolderId) {
          const newChunk = payload.files.map((f: any) => ({
            ...f,
            sizeStr: formatBytes(f.size),
            type: f.icon_type || (f.name.endsWith('/') ? 'folder' : 'file')
          }));
          accumulatedFiles = [...accumulatedFiles, ...newChunk];
          queryClient.setQueryData(['files', activeFolderId], accumulatedFiles);
        }
      });

      try {
        await invoke('cmd_get_files', { folderId: activeFolderId });
        return accumulatedFiles;
      } finally {
        unlisten();
      }
    },
    enabled: !!store,
  });

  const { data: playbackHistory = [] } = useQuery({
    queryKey: ['android-playback-history'],
    queryFn: () => invoke<AndroidPlaybackHistoryEntry[]>('cmd_get_android_playback_history'),
    enabled: isAndroid && activeTab === 'files',
    refetchOnWindowFocus: true,
  });
  useEffect(() => {
    if (!isAndroid) return;
    const refreshHistory = () => void queryClient.invalidateQueries({ queryKey: ['android-playback-history'] });
    window.addEventListener('android-playback-history-change', refreshHistory);
    return () => window.removeEventListener('android-playback-history-change', refreshHistory);
  }, [isAndroid, queryClient]);
  const continueWatching = useMemo(() => {
    const folderKey = String(activeFolderId ?? 'home');
    return playbackHistory.flatMap(entry => {
      if (entry.completed || entry.positionMs < 10_000 || !entry.mediaId.startsWith(`${folderKey}:`)) return [];
      const messageId = Number(entry.mediaId.slice(folderKey.length + 1));
      const file = allFiles.find(candidate => candidate.id === messageId);
      if (!file) return [];
      const progress = entry.durationMs > 0 ? Math.min(100, Math.round(entry.positionMs / entry.durationMs * 100)) : 0;
      return [{ entry, file, progress }];
    }).slice(0, 5);
  }, [activeFolderId, allFiles, playbackHistory]);

  const [selectedIds, setSelectedIds] = useState<number[]>([]);
  const [fileRenames, setFileRenames] = useState<Map<number, string>>(new Map());
  const { handleDelete: handleDeleteOp, handleBulkDelete, handleBulkDownload, handleBulkMove } = useFileOperations(activeFolderId, selectedIds, setSelectedIds, allFiles, queueBulkDownload);

  const activeFolder = activeFolderId === null
    ? 'Saved Messages'
    : folders.find(f => f.id === activeFolderId)?.name || 'Unknown Channel';

  // Folder action menu state (replaces swipe-to-reveal)
  const [folderActionMenu, setFolderActionMenu] = useState<TelegramFolder | null>(null);
  const [renameFolder, setRenameFolder] = useState<{ id: number; name: string } | null>(null);

  const handleFolderVisibilityToggle = useCallback(async (folder: TelegramFolder) => {
    const isPublic = folder.is_public || !!folder.username;
    if (isPublic) {
      // Make private
      try {
        await handleFolderToggleVisibility(folder.id, false);
      } catch { /* error already toasted */ }
    } else {
      // Make public — prompt for optional username
      const defaultUsername = folder.name.toLowerCase().replace(/[^a-z0-9_]/g, '').slice(0, 30);
      const username = prompt(`Make "${folder.name}" public. Enter a username (leave empty for auto-generated):`, defaultUsername)?.trim();
      if (username === undefined) return; // cancelled
      try {
        await handleFolderToggleVisibility(folder.id, true, username || undefined);
      } catch { /* error already toasted */ }
    }
  }, [handleFolderToggleVisibility]);

  const handleFolderShareInvite = useCallback(async (folder: TelegramFolder) => {
    try {
      const info = await handleExportFolderInvite(folder.id);
      try {
        await copyToClipboard(info.link);
        toast.success(i18n.t('navigation_copy.invite_copied', { link: info.link }));
      } catch (e) {
        toast.error(i18n.t('navigation_copy.clipboard_error', { error: String(e) }));
      }
    } catch { /* backend error already toasted in hook */ }
  }, [handleExportFolderInvite]);

  const buildFolderActions = useCallback((folder: TelegramFolder): ActionItem[] => {
    const isPublic = folder.is_public || !!folder.username;
    return [
      {
        label: 'Rename',
        icon: <Pencil className="w-4 h-4" />,
        onClick: () => {
          setFolderActionMenu(null);
          setRenameFolder({ id: folder.id, name: folder.name });
        },
      },
      {
        label: isPublic ? 'Make Private' : 'Make Public',
        icon: isPublic ? <EyeOff className="w-4 h-4" /> : <Eye className="w-4 h-4" />,
        onClick: () => handleFolderVisibilityToggle(folder),
      },
      {
        label: 'Copy Invite Link',
        icon: <Link className="w-4 h-4" />,
        onClick: () => handleFolderShareInvite(folder),
      },
      {
        label: 'Delete',
        icon: <Trash2 className="w-4 h-4" />,
        onClick: () => handleFolderDelete(folder.id, folder.name),
        destructive: true,
      },
    ];
  }, [handleFolderDelete, handleFolderVisibilityToggle, handleFolderShareInvite]);

  const handleSelectAll = useCallback(() => {
    if (selectedIds.length === allFiles.length) {
      setSelectedIds([]);
    } else {
      setSelectedIds(allFiles.map(f => f.id));
    }
  }, [selectedIds.length, allFiles]);

  const handleClearSelection = useCallback(() => setSelectedIds([]), []);

  const handleToggleSelection = useCallback((id: number) => {
    setSelectedIds(prev => prev.includes(id) ? prev.filter(i => i !== id) : [...prev, id]);
  }, []);

  const handleDownload = useCallback((file: TelegramFile) => {
    queueDownload(file.id, file.name, activeFolderId);
  }, [queueDownload, activeFolderId]);

  const handleDeleteFile = useCallback((file: TelegramFile) => {
    handleDeleteOp(file.id);
  }, [handleDeleteOp]);

  const handlePreview = useCallback((file: TelegramFile) => {
    if (isMediaFile(file.name, file.mime_type)) {
      setPlayingFile(file);
    } else if (isPdfFile(file.name)) {
      setPdfFile(file);
    } else if (isImageFile(file.name)) {
      setPreviewFile(file);
    } else {
      toast.info(`Preview not supported for ${file.name}`);
    }
  }, []);

  const handleKeepOffline = useCallback(async (file: TelegramFile) => {
    const toastId = toast.loading(`Saving ${file.name} for offline use…`);
    const folderId = file.folder_id ?? activeFolderId;
    try {
      await invoke('cmd_get_preview', { messageId: file.id, folderId });
      await invoke('cmd_set_preview_pinned', { messageId: file.id, folderId, pinned: true });
      await Promise.all([refetchOfflineCache(), queryClient.invalidateQueries({ queryKey: ['files', activeFolderId] })]);
      toast.success(`${file.name} will be kept offline`, { id: toastId });
    } catch (error) {
      toast.error(`Could not keep this file offline: ${error}`, { id: toastId });
    }
  }, [activeFolderId, queryClient, refetchOfflineCache]);

  const handleRemoveOffline = useCallback(async (file: TelegramFile) => {
    const folderId = file.folder_id ?? activeFolderId;
    try {
      await invoke('cmd_set_preview_pinned', { messageId: file.id, folderId, pinned: false });
      await invoke('cmd_delete_preview_for_message', { messageId: file.id, folderId });
      await Promise.all([refetchOfflineCache(), queryClient.invalidateQueries({ queryKey: ['files', activeFolderId] })]);
      toast.success(`Removed the offline copy of ${file.name}`);
    } catch (error) {
      toast.error(`Could not remove the offline copy: ${error}`);
    }
  }, [activeFolderId, queryClient, refetchOfflineCache]);

  const handleRenameFile = useCallback((file: TelegramFile) => {
    const currentName = fileRenames.get(file.id) || file.name;
    const newName = prompt(`Rename "${currentName}":`, currentName);
    if (!newName || !newName.trim() || newName.trim() === currentName) return;
    setFileRenames(prev => {
      const next = new Map(prev);
      next.set(file.id, newName.trim());
      return next;
    });
    toast.success(i18n.t('operations.renamed',{name:newName.trim()}));
  }, [fileRenames]);

  // Bulk share: generate links for all selected non-folder files
  const handleBulkShare = useCallback(async () => {
    const shareFiles = allFiles.filter(f => selectedIds.includes(f.id) && f.type !== 'folder');
    if (shareFiles.length === 0) {
      toast.info(i18n.t('operations.no_shareable_files'));
      return;
    }
    // Open modal immediately with spinner
    setBulkShareLinks([]);
    setBulkShareLoading(true);
    setBulkShareCopied(new Set());
    try {
      const results = await Promise.all(
        shareFiles.map(async (file) => {
          try {
            const info = await invoke<ShareInfo>('cmd_create_share', {
              folderId: null,
              messageId: file.id,
              fileName: file.name,
              fileSize: file.size,
              password: null,
              expiryHours: 24, // default 1 day
            });
            return { file, link: info.link };
          } catch (e) {
            toast.error(i18n.t('operations.share_failed',{name:file.name,error:String(e)}));
            return null;
          }
        })
      );
      const valid = results.filter((r): r is { file: TelegramFile; link: string } => r !== null);
      if (valid.length > 0) {
        setBulkShareLinks(valid);
        setSelectedIds([]); // Clear selection after successful bulk share
      } else {
        setBulkShareLinks(null);
        toast.error(i18n.t('operations.share_links_failed'));
      }
    } finally {
      setBulkShareLoading(false);
    }
  }, [allFiles, selectedIds]);

  const handleCopyBulkLink = useCallback((link: string) => {
    navigator.clipboard.writeText(link);
    setBulkShareCopied(prev => new Set(prev).add(link));
    setTimeout(() => setBulkShareCopied(prev => {
      const next = new Set(prev);
      next.delete(link);
      return next;
    }), 2000);
  }, []);

  const handleNativeShareBulkLink = useCallback((file: TelegramFile, link: string) => {
    nativeShareOrCopy(file.name, file.sizeStr, link, () => {
      handleCopyBulkLink(link);
    });
  }, [handleCopyBulkLink]);

  // ── Copy Telegram native t.me link ────────────────────────────────────
  const handleCopyTelegramLink = useCallback((file: TelegramFile) => {
    const folder = folders.find(f => f.id === file.folder_id) || folders.find(f => f.id === activeFolderId);
    const username = folder?.username || (folder as any)?.chat?.username || (folder as any)?.channel?.username;
    if (!username) {
      toast.error(i18n.t('navigation_copy.public_only'));
      return;
    }
    const url = `https://t.me/${username}/${file.id}`;
    navigator.clipboard.writeText(url).then(() => {
      toast.success(i18n.t("notifications.telegram_link_copied"));
    }).catch(() => {
      toast.error(i18n.t("notifications.copy_link_failed"));
    });
  }, [folders, activeFolderId]);

  const displayFiles = useMemo(() => {
    if (fileRenames.size === 0) return allFiles;
    return allFiles.map(f =>
      fileRenames.has(f.id) ? { ...f, name: fileRenames.get(f.id)! } : f
    );
  }, [allFiles, fileRenames]);

  useEffect(() => {
    if (!isAndroid) return;
    const androidWindow = window as typeof window & { __telegramDriveHandleAndroidBack?: () => boolean };
    androidWindow.__telegramDriveHandleAndroidBack = () => {
      if (playingFile) { setPlayingFile(null); return true; }
      if (pdfFile) { setPdfFile(null); return true; }
      if (previewFile) { setPreviewFile(null); return true; }
      if (shareFile) { setShareFile(null); return true; }
      if (bulkShareLinks) { setBulkShareLinks(null); return true; }
      if (showHelp) { setShowHelp(false); return true; }
      if (folderActionMenu) { setFolderActionMenu(null); return true; }
      if (renameFolder) { setRenameFolder(null); return true; }
      if (isSidebarOpen) { setIsSidebarOpen(false); return true; }
      if (selectedIds.length > 0) { setSelectedIds([]); return true; }
      if (activeTab !== 'files') { setActiveTab('files'); return true; }
      if (activeFolderId !== null) { setActiveFolderId(null); return true; }
      return false;
    };
    return () => { delete androidWindow.__telegramDriveHandleAndroidBack; };
  }, [activeFolderId, activeTab, bulkShareLinks, folderActionMenu, isAndroid, isSidebarOpen, pdfFile, playingFile, previewFile, renameFolder, selectedIds.length, setActiveFolderId, shareFile, showHelp]);
  return { activeDownloadCount, activeFolder, activeFolderId, activeTab, activeUploadCount, aggregateTransferSpeed, allFiles, androidTransferEnvironment, bandwidth, buildFolderActions, bulkShareCopied, bulkShareLinks, bulkShareLoading, cachedFiles, cancelDownload, cancelDownloads, cancelUpload, cancelUploads, checkingLatency, clearDownloads, clearOfflineCache, clearUploads, continueWatching, copyingDiagnostics, displayFiles, downloadQueue, folderActionMenu, folders, handleBiometricLockToggle, handleBulkDelete, handleBulkDownload, handleBulkMove, handleBulkShare, handleCheckLatency, handleClearCachedFiles, handleClearSelection, handleCopyBulkLink, handleCopyDiagnostics, handleCopyTelegramLink, handleCreateFolder, handleDeleteFile, handleDownload, handleFolderRename, handleKeepOffline, handleLogout, handleManualUpload, handleNativeShareBulkLink, handlePreview, handleRemoveOffline, handleRenameFile, handleSelectAll, handleSyncFolders, handleToggleSelection, handleUploadCachedFile, isAndroid, isConnected, isLoading, isSidebarOpen, isSyncing, isTelevision, latencyMs, networkWaitingCount, offlineCache, offlineCacheLoading, pauseDownloads, pauseUploads, pausedDownloadCount, pausedUploadCount, pdfFile, playingFile, previewFile, refetchOfflineCache, renameFolder, resumeDownloads, resumeUploads, retryDownload, retryUpload, scrollRootRef, selectedIds, setActiveFolderId, setActiveTab, setBulkShareLinks, setFolderActionMenu, setIsSidebarOpen, setPdfFile, setPlayingFile, setPreviewFile, setRenameFolder, setShareFile, setShowHelp, settings, settingsLoaded, shareFile, showHelp, t, theme, transferAllowed, transferWaitingReason, updateSetting, uploadQueue, uploadingCacheFiles };
}

export type MobileDashboardState = ReturnType<typeof useMobileDashboardState>;
