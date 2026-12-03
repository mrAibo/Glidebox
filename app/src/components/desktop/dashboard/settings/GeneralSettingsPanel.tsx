import i18n from '../../../../i18n';
import { Download, Upload, Trash2, HardDrive, Globe, Key, Copy, Check, RefreshCw, Folder, FolderArchive, Zap, Gauge, Sparkles, Info, Monitor, Languages, Play, Tag, Database } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { LANGUAGES, type LanguagePreference } from '../../../../i18n/languages';
import { CacheEntry } from '../../../../types';
import { clearImageMemoryCaches } from '../../../../services/imagePreviewCache';
import { formatBytes } from '../../../../utils';
import { SettingsRow, SettingsStepper, SettingsToggle } from './SettingsControls';
import { GeneralSettingsTab } from './SettingsTabs';
import { FfmpegInstallNotice } from '../../../shared/FfmpegInstallNotice';
import { DesktopBehaviorSettings } from './DesktopBehaviorSettings';
import type { SettingsModalState } from './useSettingsModalState';

export function GeneralSettingsPanel({ state }: { state: SettingsModalState }) {
    const { apiLoading, apiPort, apiSettings, cacheError, cacheLoading, clearing, clearingVariant, confirm, fetchOfflineCache, fetchTranscodeCache, generatedKey, handleApiToggle, handleCheckForUpdates, handleCopyKey, handleGenerateKey, handleInstallUpdate, handlePortApply, keyCopied, managedByPackageManager, offlineCache, offlineCacheError, offlineCacheLoading, reducedMotion, setAccessTransparency, setActiveTab, setApiPort, setClearing, setClearingVariant, setOfflineCacheLoading, settings, showGeneralAdvanced, t, transcodeCache, transcodeCapabilities, updateAvailable, updateChecking, updateDownloading, updateProgress, updateSetting, updateVersion } = state;
    return (
        <GeneralSettingsTab>

            <section className="settings-group">
                <h3 className="flex items-center gap-2"><Languages className="h-3.5 w-3.5" aria-hidden="true" />{t('settings.language_region')}</h3>
                <SettingsRow icon={<Globe className="h-4 w-4" />} title={t('settings.app_language')} description={t('settings.choose_language')} control={(
                    <select value={settings.language} onChange={event => updateSetting('language', event.target.value as LanguagePreference)} aria-label={t('settings.app_language')} className="settings-select">
                        {LANGUAGES.map(lang => <option key={lang.code} value={lang.code}>{lang.nativeLabel}</option>)}
                    </select>
                )} />
            </section>
            <div className="settings-group p-4"><DesktopBehaviorSettings /></div>
            <section className="settings-group">
                <h3 className="flex items-center gap-2"><Zap className="h-3.5 w-3.5" aria-hidden="true" />{t('settings.performance_mode')}</h3>
                <SettingsRow icon={<Zap className="h-4 w-4 text-telegram-subtext" />} title={t('settings.performance_mode')} description={t('settings.performance_mode_desc')} control={<SettingsToggle checked={settings.performanceMode} label={t('settings.performance_mode')} onChange={() => updateSetting('performanceMode', !settings.performanceMode)} />} />
                <SettingsRow icon={<Monitor className="h-4 w-4 text-telegram-subtext" />} title={t('settings.linux_rendering_fix')} description={t('settings.linux_rendering_desc')} control={<SettingsToggle checked={settings.linuxRenderingFix} label={t('settings.linux_rendering_fix')} onChange={() => { updateSetting('linuxRenderingFix', !settings.linuxRenderingFix); toast.info(t('settings.restart_app_toast'), { duration: 5000 }); }} />} />
            </section>
            {/* Transfers Section */}
            <section className="settings-group">
                <h3 className="text-xs font-semibold text-telegram-subtext uppercase tracking-wider flex items-center gap-2">
                    <Upload className="w-3.5 h-3.5" />
                    {t('settings.transfers')}
                </h3>

                <SettingsRow
                    title={t('settings.strict_upload_order')}
                    description={t('settings.strict_upload_order_desc')}
                    control={<SettingsToggle checked={settings.strictUploadOrder} label={t('settings.strict_upload_order')} onChange={() => updateSetting('strictUploadOrder', !settings.strictUploadOrder)} />}
                />

                {!settings.strictUploadOrder && (
                    <SettingsRow
                        icon={<Upload className="h-4 w-4 text-telegram-subtext" />}
                        title={t('settings.concurrent_uploads')}
                        description={t('settings.max_uploads_desc')}
                        control={<SettingsStepper value={settings.maxConcurrentUploads} minimum={1} maximum={10} label={t('settings.concurrent_uploads')} onChange={value => updateSetting('maxConcurrentUploads', value)} />}
                    />
                )}

                <SettingsRow
                    icon={<Download className="h-4 w-4 text-telegram-subtext" />}
                    title={t('settings.concurrent_downloads')}
                    description={t('settings.max_downloads_desc')}
                    control={<SettingsStepper value={settings.maxConcurrentDownloads} minimum={1} maximum={10} label={t('settings.concurrent_downloads')} onChange={value => updateSetting('maxConcurrentDownloads', value)} />}
                />

                <SettingsRow icon={<FolderArchive className="h-4 w-4 text-telegram-subtext" />} title={t('settings.zip_before_upload')} description={t('settings.zip_folders_desc')} control={<SettingsToggle checked={settings.zipFolders} label={t('settings.zip_before_upload')} onChange={() => updateSetting('zipFolders', !settings.zipFolders)} />} />

                <SettingsRow
                    icon={<Play className="h-4 w-4 text-telegram-subtext" />}
                    title={t('settings.video_upload_default')}
                    description={t('settings.video_upload_desc')}
                    control={(
                        <select
                            value={settings.videoUploadMode}
                            onChange={event => updateSetting('videoUploadMode', event.target.value as 'file' | 'media')}
                            aria-label={t('settings.video_upload_default')}
                            className="settings-select"
                        >
                            <option value="file">{t('settings.video_upload_file')}</option>
                            <option value="media">{t('settings.video_upload_media')}</option>
                        </select>
                    )}
                />

                <SettingsRow icon={<Play className="h-4 w-4" />} title={t('settings.videoFilenameCaption')} description={t('settings.videoFilenameCaptionDesc')} control={<SettingsToggle checked={settings.videoFilenameCaption} label={t('settings.videoFilenameCaption')} onChange={() => updateSetting('videoFilenameCaption', !settings.videoFilenameCaption)} />} />
            </section>
            <section className="settings-group" aria-labelledby="general-folders-title">
                <h3 id="general-folders-title" className="flex items-center gap-2">
                    <Folder className="h-3.5 w-3.5" aria-hidden="true" />{t('common.folders')}
                </h3>
                <SettingsRow icon={<Tag className="h-4 w-4 text-telegram-subtext" />} title={t('common.hide_groups')} description={t('common.hide_groups_desc')} control={<SettingsToggle checked={settings.hideGroups} label={t('common.hide_groups')} onChange={() => updateSetting('hideGroups', !settings.hideGroups)} />} />
                <SettingsRow
                    title={t('settings.show_existing_folder_tip')}
                    description={t('settings.show_existing_folder_tip_desc')}
                    control={<SettingsToggle
                        checked={settings.showExistingFolderTip}
                        label={t('settings.show_existing_folder_tip')}
                        onChange={() => updateSetting('showExistingFolderTip', !settings.showExistingFolderTip)}
                    />}
                />
            </section>

            {!showGeneralAdvanced && (
                <button type="button" onClick={() => setActiveTab('advanced')} className="quiet-surface flex w-full items-center justify-between p-4 text-start hover:border-app-accent/30 hover:bg-app-hover"><span><strong className="block text-sm text-app-text">{i18n.t('ui_copy.advanced_settings')}</strong><span className="mt-1 block text-xs text-app-text-secondary">REST API, WebDAV, proxy, VPN, and network tuning</span></span><Gauge className="h-5 w-5 text-app-accent" /></button>
            )}

            {/* REST API Section */}
            <section className={`${showGeneralAdvanced ? '' : 'hidden'} space-y-3`}>
                <h3 className="text-xs font-semibold text-telegram-subtext uppercase tracking-wider flex items-center gap-2">
                    <Globe className="w-3.5 h-3.5" />
                    {t('settings.rest_api')}
                </h3>

                {/* Enable Toggle */}
                <div className="flex items-center justify-between p-3 rounded-lg bg-telegram-hover/50">
                    <div className="flex items-center gap-2">
                        <div className={`w-2 h-2 rounded-full ${apiSettings.running ? 'bg-green-400 shadow-[0_0_6px_rgba(74,222,128,0.5)]' : 'bg-gray-500'}`} />
                        <div>
                            <p className="text-sm text-telegram-text font-medium">{t('settings.enable_api_server')}</p>
                            <p className="text-xs text-telegram-subtext">
                                {apiSettings.running ? t('settings.api_running', { port: apiSettings.port }) : t('settings.api_stopped')}
                            </p>
                        </div>
                    </div>
                    <button
                        type="button" role="switch" aria-checked={apiSettings.enabled} aria-label={t('settings.enable_api_server')}
                        onClick={handleApiToggle}
                        disabled={apiLoading}
                        className={`relative w-11 h-6 rounded-full transition-colors duration-200 ${apiSettings.enabled ? 'bg-telegram-primary' : 'bg-telegram-border'} disabled:opacity-50`}
                    >
                        <span className={`absolute top-0.5 start-0.5 w-5 h-5 rounded-full bg-white shadow transition-transform duration-200 ${apiSettings.enabled ? 'translate-x-5 rtl:-translate-x-5' : 'translate-x-0'}`} />
                    </button>
                </div>

                {apiSettings.last_error && (
                    <div className="rounded-lg border border-red-500/20 bg-red-500/5 p-3">
                        <p className="text-xs font-medium text-red-300">{t('settings.webdav_last_error')}</p>
                        <p className="mt-1 break-words font-mono text-[11px] text-red-300/80">{apiSettings.last_error}</p>
                    </div>
                )}

                {/* Port */}
                <div className="flex items-center justify-between p-3 rounded-lg bg-telegram-hover/50">
                    <div>
                        <p className="text-sm text-telegram-text font-medium">{t('common.port')}</p>
                        <p className="text-xs text-telegram-subtext">1024 - 65535</p>
                    </div>
                    <div className="flex items-center gap-2">
                        <input
                            type="number"
                            min="1024"
                            max="65535"
                            aria-label={t('common.port')}
                            value={apiPort}
                            onChange={e => setApiPort(e.target.value)}
                            onBlur={handlePortApply}
                            onKeyDown={e => { if (e.key === 'Enter') handlePortApply(); }}
                            className="w-20 bg-telegram-bg border border-telegram-border rounded-md px-2 py-1 text-sm text-telegram-text text-center focus:outline-none focus:border-telegram-primary/50 transition"
                        />
                    </div>
                </div>

                {/* API Key */}
                <div className="p-3 rounded-lg bg-telegram-hover/50 space-y-2.5">
                    <div className="flex items-center justify-between">
                        <div className="flex items-center gap-2">
                            <Key className="w-4 h-4 text-telegram-subtext" />
                            <div>
                                <p className="text-sm text-telegram-text font-medium">{t('settings.api_key')}</p>
                                <p className="text-xs text-telegram-subtext">
                                    {apiSettings.key_set ? t('settings.api_key_configured') : t('settings.api_key_unset')}
                                </p>
                            </div>
                        </div>
                        <button
                            onClick={handleGenerateKey}
                            className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium bg-telegram-primary/10 text-telegram-primary hover:bg-telegram-primary/20 transition"
                        >
                            <RefreshCw className="w-3 h-3" />
                            {apiSettings.key_set ? t('settings.regenerate') : t('settings.generate')}
                        </button>
                    </div>

                    {/* One-time key reveal */}
                    {generatedKey && (
                        <div className="mt-2 p-2.5 bg-telegram-bg rounded-lg border border-yellow-500/20">
                            <p className="text-[10px] text-yellow-400/80 uppercase tracking-wider font-semibold mb-1.5">
                                {t('settings.api_copy_alert')}
                            </p>
                            <div className="flex items-center gap-2">
                                <code className="flex-1 text-xs text-telegram-text font-mono bg-telegram-hover rounded px-2 py-1.5 overflow-x-auto select-all">
                                    {generatedKey}
                                </code>
                                <button
                                    onClick={handleCopyKey}
                                    className="p-1.5 rounded-md hover:bg-telegram-hover text-telegram-subtext hover:text-telegram-text transition flex-shrink-0"
                                    title="Copy to clipboard"
                                >
                                    {keyCopied ? <Check className="w-4 h-4 text-green-400" /> : <Copy className="w-4 h-4" />}
                                </button>
                            </div>
                        </div>
                    )}
                </div>
                <button type="button" onClick={() => setAccessTransparency('rest')} className="quiet-control flex w-full items-center justify-center gap-2 border border-app-border-subtle px-3 py-2 text-xs font-medium text-app-accent"><Info className="h-3.5 w-3.5" aria-hidden="true" />{t('access_copy.rest_open')}</button>
            </section>

            {/* Storage Section */}
            <section className="space-y-3">
                <h3 className="text-xs font-semibold text-telegram-subtext uppercase tracking-wider flex items-center gap-2">
                    <HardDrive className="w-3.5 h-3.5" />
                    {t('settings.storage')}
                </h3>

                {/* Transcode Cache Size */}
                <div className="p-3 rounded-lg bg-telegram-hover/50 space-y-2">
                    <div className="flex items-center justify-between">
                        <div className="flex items-center gap-2">
                            <HardDrive className="w-4 h-4 text-telegram-subtext" />
                            <div>
                                <p className="text-sm text-telegram-text font-medium">{t('settings.transcode_cache_limit')}</p>
                                <p className="text-xs text-telegram-subtext">{t('settings.transcode_cache_desc')}</p>
                            </div>
                        </div>
                        <span className="text-sm text-telegram-primary font-mono font-medium">{settings.transcodeCacheMaxGb} GB</span>
                    </div>
                    <input type="range" min="1" max="50" step="1" value={settings.transcodeCacheMaxGb}
                        aria-label={t('settings.transcode_cache_limit')}
                        onChange={e => {
                            const gb = parseInt(e.target.value);
                            updateSetting('transcodeCacheMaxGb', gb);
                            invoke('cmd_set_transcode_cache_limit', { maxGb: gb }).catch(() => {});
                        }}
                        className="w-full h-1.5 rounded-full appearance-none bg-telegram-border accent-telegram-primary cursor-pointer" />
                </div>

                <div className="flex items-center justify-between gap-3 rounded-lg bg-telegram-hover/50 p-3">
                    <div className="flex min-w-0 items-center gap-2">
                        <Database className="h-4 w-4 shrink-0 text-telegram-subtext" />
                        <div className="min-w-0">
                            <p className="text-sm font-medium text-telegram-text">{t('common.offline_files')}</p>
                            <p className="text-xs text-telegram-subtext">{t('settings.offline_cache_desc')}</p>
                            <p className="mt-1 text-xs font-mono text-telegram-primary">
                                {offlineCacheError
                                    ? <span role="alert" className="text-red-400">{t('settings.failed_prefix', { error: offlineCacheError })}</span>
                                    : offlineCache
                                    ? t('settings.offline_cache_usage', {
                                        count: offlineCache.file_count,
                                        used: formatBytes(offlineCache.total_bytes),
                                        limit: formatBytes(offlineCache.max_bytes),
                                    })
                                    : t('common.loading')}
                            </p>
                        </div>
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5">
                        <button
                            type="button"
                            onClick={fetchOfflineCache}
                            disabled={offlineCacheLoading}
                            className="rounded-md p-1.5 text-telegram-subtext transition hover:bg-telegram-hover hover:text-telegram-text disabled:opacity-50"
                            title={t('settings.refresh_offline_cache')}
                        >
                            <RefreshCw className={`h-3.5 w-3.5 ${offlineCacheLoading ? 'animate-spin' : ''}`} />
                        </button>
                        <button
                            type="button"
                            disabled={offlineCacheLoading || !offlineCache || offlineCache.file_count === 0}
                            onClick={async () => {
                                const ok = await confirm({
                                    title: t('settings.clear_offline_cache_title'),
                                    message: t('settings.clear_offline_cache_desc'),
                                    confirmText: t('settings.clear'),
                                    variant: 'danger',
                                });
                                if (!ok) return;
                                setOfflineCacheLoading(true);
                                try {
                                    await invoke('cmd_clean_preview_cache');
                                    clearImageMemoryCaches();
                                    await fetchOfflineCache();
                                    toast.success(t('settings.offline_cache_cleared'));
                                } catch {
                                    toast.error(t('settings.cache_clear_failed'));
                                } finally {
                                    setOfflineCacheLoading(false);
                                }
                            }}
                            className="rounded-lg bg-red-500/10 px-3 py-1.5 text-xs font-medium text-red-400 transition hover:bg-red-500/20 disabled:cursor-not-allowed disabled:opacity-50"
                        >
                            {t('settings.clear')}
                        </button>
                    </div>
                </div>

                <div className="flex items-center justify-between p-3 rounded-lg bg-telegram-hover/50">
                    <div className="flex items-center gap-2">
                        <Trash2 className="w-4 h-4 text-telegram-subtext" />
                        <div>
                            <p className="text-sm text-telegram-text font-medium">{t('settings.clear_local_cache')}</p>
                            <p className="text-xs text-telegram-subtext">{t('settings.clear_local_cache_desc')}</p>
                        </div>
                    </div>
                    <button
                        disabled={clearing}
                        onClick={async () => {
                            const ok = await confirm({
                                title: t('settings.clear_cache_title'),
                                message: t('settings.clear_cache_desc'),
                                confirmText: t('settings.clear'),
                                variant: 'danger',
                            });
                            if (!ok) return;
                            setClearing(true);
                            try {
                                await invoke('cmd_clean_cache');
                                clearImageMemoryCaches();
                                await fetchOfflineCache();
                                toast.success(t('settings.cache_cleared'));
                            } catch {
                                toast.error(t('settings.cache_clear_failed'));
                            } finally {
                                setClearing(false);
                            }
                        }}
                        className="px-3 py-1.5 rounded-lg text-xs font-medium bg-red-500/10 text-red-400 hover:bg-red-500/20 transition disabled:opacity-50 disabled:cursor-not-allowed"
                    >
                        {clearing ? t('settings.clearing') : t('settings.clear')}
                    </button>
                </div>

                {/* Transcode Cache */}
                <div className="p-3 rounded-lg bg-telegram-hover/50 space-y-3">
                    <div className="flex items-center justify-between">
                        <div className="flex items-center gap-2">
                            <HardDrive className="w-4 h-4 text-telegram-subtext" />
                            <div>
                                <p className="text-sm text-telegram-text font-medium">{t('settings.transcode_cache')}</p>
                                <p className="text-xs text-telegram-subtext">
                                    {transcodeCache
                                        ? `${(transcodeCache.total_bytes / 1048576).toFixed(1)} MB / ${(transcodeCache.max_bytes / 1073741824).toFixed(1)} GB${transcodeCache.scan_in_progress ? ' · Inspecting…' : ''}`
                                        : cacheLoading
                                            ? t('common.loading')
                                            : cacheError
                                                ? t('settings.failed_prefix', { error: cacheError })
                                                : t('settings.no_transcoded_cached')}
                                </p>
                            </div>
                        </div>
                        <div className="flex items-center gap-1.5">
                            <button
                                onClick={() => void fetchTranscodeCache(true)}
                                disabled={cacheLoading || transcodeCache?.scan_in_progress || clearingVariant !== null}
                                className="p-1.5 rounded-md hover:bg-telegram-hover text-telegram-subtext hover:text-telegram-text transition"
                                title={t('settings.refresh_links')}
                            >
                                <RefreshCw className={`w-3 h-3 ${cacheLoading || transcodeCache?.scan_in_progress ? 'animate-spin' : ''}`} />
                            </button>
                            <button
                                disabled={cacheLoading || clearingVariant !== null || (!cacheError && (!transcodeCache || transcodeCache.entries.length === 0))}
                                onClick={async () => {
                                    const ok = await confirm({
                                        title: t('settings.clear_transcode_title'),
                                        message: t('settings.clear_transcode_message'),
                                        confirmText: t('settings.clear_all'),
                                        variant: 'danger',
                                    });
                                    if (!ok) return;
                                    setClearingVariant('__all__');
                                    try {
                                        const msg = await invoke<string>('cmd_clear_transcode_cache', {});
                                        toast.success(msg);
                                        await fetchTranscodeCache(true);
                                    } catch (e) {
                                        toast.error(t('settings.failed_prefix', { error: e }));
                                    } finally {
                                        setClearingVariant(null);
                                    }
                                }}
                                className="px-2.5 py-1 rounded-md text-[10px] font-medium bg-red-500/10 text-red-400 hover:bg-red-500/20 transition disabled:opacity-50 disabled:cursor-not-allowed"
                            >
                                {clearingVariant === '__all__' ? t('settings.clearing') : t('settings.clear_all')}
                            </button>
                        </div>
                    </div>

                    <FfmpegInstallNotice available={transcodeCapabilities?.available} />

                    {/* Cache entries list */}
                    {cacheLoading && !transcodeCache ? (
                        <div className="flex items-center justify-center py-2" role="status" aria-label={t('common.loading')}>
                            <RefreshCw className="w-3 h-3 text-telegram-subtext animate-spin" />
                        </div>
                    ) : cacheError ? (
                        <div className="rounded-md border border-red-500/20 bg-red-500/5 p-2.5 text-center" role="alert">
                            <p className="break-words text-[11px] text-red-300">{t('settings.failed_prefix', { error: cacheError })}</p>
                            <button type="button" onClick={() => void fetchTranscodeCache(true)} className="quiet-control mt-2 px-2.5 py-1 text-[10px] text-app-text">
                                <RefreshCw className="h-3 w-3" />
                                {t('settings.retry_encryption_check')}
                            </button>
                        </div>
                    ) : transcodeCache && transcodeCache.entries.length > 0 ? (
                        <div className="space-y-1.5 max-h-[200px] overflow-y-auto pr-1 custom-scrollbar">
                            {/* Group HLS variants by file_key (exclude originals, which are cleared via per-file Clear or Clear All) */}
                            {(() => {
                                const grouped: Record<string, CacheEntry[]> = {};
                                for (const e of transcodeCache.entries) {
                                    // Skip original entries — they're cleared via per-file or Clear All only
                                    if (e.quality === 'original') continue;
                                    if (!grouped[e.file_key]) grouped[e.file_key] = [];
                                    grouped[e.file_key].push(e);
                                }
                                return Object.entries(grouped).map(([fileKey, entries]) => (
                                    <div key={fileKey} className="p-2 rounded bg-telegram-bg/50 border border-telegram-border/30">
                                        <div className="flex items-center justify-between mb-1">
                                            <span className="text-[10px] font-mono text-telegram-subtext truncate max-w-[180px]" title={fileKey}>
                                                {fileKey}
                                            </span>
                                            <button
                                                disabled={clearingVariant !== null}
                                                onClick={async () => {
                                                    setClearingVariant(fileKey);
                                                    try {
                                                        const msg = await invoke<string>('cmd_clear_transcode_cache', { fileKey });
                                                        toast.success(msg);
                                                        await fetchTranscodeCache();
                                                    } catch (e) {
                                                        toast.error(t('settings.failed_prefix', { error: e }));
                                                    } finally {
                                                        setClearingVariant(null);
                                                    }
                                                }}
                                                className="text-[9px] text-red-400/60 hover:text-red-400 transition px-1 py-0.5 rounded hover:bg-red-500/10 disabled:opacity-30"
                                                title={t('settings.clear_variants_for', { key: fileKey })}
                                            >
                                                {clearingVariant === fileKey ? '...' : t('settings.clear')}
                                            </button>
                                        </div>
                                        <div className="flex flex-wrap gap-1">
                                            {entries.map(e => (
                                                <button
                                                    key={`${e.file_key}:${e.quality}`}
                                                    disabled={clearingVariant !== null}
                                                    onClick={async () => {
                                                        const variantKey = `${e.file_key}:${e.quality}`;
                                                        setClearingVariant(variantKey);
                                                        try {
                                                            const msg = await invoke<string>('cmd_clear_transcode_cache', { fileKey: e.file_key, quality: e.quality });
                                                            toast.success(msg);
                                                            await fetchTranscodeCache();
                                                        } catch (err) {
                                                            toast.error(t('settings.failed_prefix', { error: err }));
                                                        } finally {
                                                            setClearingVariant(null);
                                                        }
                                                    }}
                                                    className={`flex items-center gap-1 px-1.5 py-0.5 rounded text-[9px] font-medium transition ${
                                                        e.playlist_exists
                                                            ? 'bg-emerald-500/10 text-emerald-400 hover:bg-red-500/10 hover:text-red-400 border border-emerald-500/20'
                                                            : 'bg-amber-500/10 text-amber-400/60 border border-amber-500/20'
                                                    } disabled:opacity-30`}
                                                    title={`${e.quality} — ${(e.size_bytes / 1048576).toFixed(2)} MB${e.playlist_exists ? ' (ready)' : ' (partial)'}`}
                                                >
                     {e.quality === 'original' ? t('settings.original') : e.quality}
                                                    <span className="text-[8px] opacity-60">{e.playlist_exists ? '✓' : '~'}</span>
                                                </button>
                                            ))}
                                        </div>
                                    </div>
                                ));
                            })()}
                        </div>
                    ) : transcodeCache && transcodeCache.entries.length === 0 ? (
                        <p className="text-[11px] text-telegram-subtext/50 text-center py-2">{t('settings.no_transcoded_cached')}</p>
                    ) : null}
                </div>
            </section>

            {/* Updates Section */}
            <section className="space-y-3">
                <h3 className="text-xs font-semibold text-telegram-subtext uppercase tracking-wider flex items-center gap-2">
                    <Sparkles className="w-3.5 h-3.5" />
                    {t('settings.updates')}
                </h3>

                <div className="p-3 rounded-lg bg-telegram-hover/50 space-y-3">
                    <div className="flex items-center justify-between">
                        <div className="flex items-center gap-2">
                            <Download className="w-4 h-4 text-telegram-subtext" />
                            <div>
                                <p className="text-sm text-telegram-text font-medium">{t('settings.check_for_updates')}</p>
                                <p className="text-xs text-telegram-subtext">
                                    {updateVersion ? t('settings.update_available', { version: updateVersion }) : t('settings.check_updates_desc')}
                                </p>
                            </div>
                        </div>
                        {updateAvailable && !updateDownloading ? (
                            <button
                                onClick={handleInstallUpdate}
                                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium bg-app-accent text-app-accent-contrast hover:bg-app-accent-hover transition"
                            >
                                <Download className="w-3 h-3" />
                                {managedByPackageManager ? t('files.open') : t('settings.update_restart')}
                            </button>
                        ) : updateDownloading ? (
                            <div className="flex items-center gap-2">
                                <RefreshCw className="w-3.5 h-3.5 text-telegram-primary animate-spin" />
                                <span className="text-xs text-telegram-primary font-mono">{updateProgress}%</span>
                            </div>
                        ) : (
                            <button
                                onClick={handleCheckForUpdates}
                                disabled={updateChecking}
                                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-medium bg-telegram-primary/10 text-telegram-primary hover:bg-telegram-primary/20 transition disabled:opacity-50"
                            >
                                <RefreshCw className={`w-3 h-3 ${updateChecking ? 'animate-spin' : ''}`} />
                                {updateChecking ? t('settings.checking') : t('settings.check_now')}
                            </button>
                        )}
                    </div>
                    {updateDownloading && (
                        <div className="w-full h-1.5 bg-telegram-border rounded-full overflow-hidden">
                            <div
                                className="h-full bg-app-accent rounded-full"
                                style={{ width: `${updateProgress}%`, transition: reducedMotion ? 'none' : 'width 120ms linear' }}
                            />
                        </div>
                    )}
                </div>
            </section>

        </GeneralSettingsTab>
    );
}
