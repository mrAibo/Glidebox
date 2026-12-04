import { useState, useEffect, useCallback, useRef } from 'react';
import { Globe, Shield, Gauge, Link, Info, Palette, Bug, FolderSync } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { openUrl } from '@tauri-apps/plugin-opener';
import { RELEASES_URL } from '../../../../services/installationInfo';
import { IN_APP_UPDATES_ENABLED } from '../../../../services/updatePolicy';
import { useSettings } from '../../../../context/SettingsContext';
import { useConfirm } from '../../../../context/ConfirmContext';
import { useTranslation } from 'react-i18next';
import { ShareInfo, DetailedCacheInfo, OfflineCacheStatus, TranscodeCapabilities } from '../../../../types';
import { useModalFocus } from '../../../../hooks/useModalFocus';
import { type LocalAccessService } from '../../../shared/AccessTransparencyDialog';
import { getDetailedTranscodeCache, transcodeCacheErrorMessage } from '../../../../services/transcodeCacheClient';
import { useActionScope } from '../../../../hooks/useActionScope';
import { useUpdates } from '../../../../context/UpdateContext';
import { applyProxySettings, applyVpnSettings } from '../../../../services/networkSettings';
import { useMotionPolicy } from '../../../../context/MotionContext';

export interface SettingsModalProps {
    ownerId: string | null;
    isOpen: boolean;
    onClose: () => void;
    initialTab?: SettingsTab;
}

interface ApiSettings {
    enabled: boolean;
    port: number;
    key_set: boolean;
    running: boolean;
    last_error: string | null;
}

interface WebDavSettings {
    supported: boolean;
    enabled: boolean;
    port: number;
    write_enabled: boolean;
    token_set: boolean;
    running: boolean;
    last_error: string | null;
}

interface WebDavTokenResponse {
    token: string;
    url: string;
}

export type SettingsTab = 'general' | 'privacy' | 'advanced' | 'webdav' | 'themes' | 'proxy' | 'vpn' | 'encryption' | 'sharing' | 'sync' | 'about';

export function useSettingsModalState({ ownerId, isOpen, onClose, initialTab = 'general' }: SettingsModalProps) {
    const { settings, updateSetting, updateSettings, setCrashReportingConsent, resetSettings, isLoaded, persistenceStatus } = useSettings();
    const { confirm } = useConfirm();
    const { reducedMotion, transition } = useMotionPolicy();
    const { t } = useTranslation();
    const tabLabel = (tab: SettingsTab) => t(`settings.tab_${tab}`);
    const [clearing, setClearing] = useState(false);

    // Transcode cache state
    const [transcodeCache, setTranscodeCache] = useState<DetailedCacheInfo | null>(null);
    const [cacheLoading, setCacheLoading] = useState(false);
    const [cacheError, setCacheError] = useState<string | null>(null);
    const [transcodeCapabilities, setTranscodeCapabilities] = useState<TranscodeCapabilities | null>(null);
    const cacheRequestId = useRef(0);
    const [offlineCache, setOfflineCache] = useState<OfflineCacheStatus | null>(null);
    const [offlineCacheLoading, setOfflineCacheLoading] = useState(false);
    const [offlineCacheError, setOfflineCacheError] = useState<string | null>(null);
    const [clearingVariant, setClearingVariant] = useState<string | null>(null); // file_key:quality being cleared
    const [activeTab, setActiveTab] = useState<SettingsTab>('general');
    const [settingsSearch, setSettingsSearch] = useState('');
    const categoryGroups = [
        [t('settings.tab_general'), [['general', Globe, 'General transfers language desktop behaviour notifications updates']] as const],
        [t('shell.settings.group_appearance'), [['themes', Palette, 'Appearance colors themes']] as const],
        [t('ui_copy.nav_security'), [['privacy', Bug, 'Privacy telemetry crash reports consent'], ['encryption', Shield, 'Encryption vault security auto lock']] as const],
        [t('ui_copy.nav_connections'), [['sync', FolderSync, 'Folder sync backups local directories Telegram channels'], ['sharing', Link, 'Sharing links local server'], ['advanced', Gauge, 'REST API local API proxy VPN WebDAV network integration Finder token port']] as const],
        [t('settings.tab_about'), [['about', Info, 'About diagnostics version updates']] as const],
    ] as const;
    const matchesCategory = (key: SettingsTab, keywords: string) =>
        `${key} ${keywords} ${tabLabel(key)}`.toLowerCase().includes(settingsSearch.trim().toLowerCase());
    const [showGeneralAdvanced, setShowGeneralAdvanced] = useState(false);
    const [accessTransparency, setAccessTransparency] = useState<LocalAccessService | null>(null);
    const modalRef = useRef<HTMLDivElement>(null);
    useModalFocus(modalRef, onClose, isOpen, !!accessTransparency);
    useEffect(() => {
        if (isOpen) {
            setActiveTab(initialTab);
        } else {
            setAccessTransparency(null);
        }
    }, [initialTab, isOpen]);
    const [latencyMs, setLatencyMs] = useState<number | null>(null);
    const [vpnDetected, setVpnDetected] = useState<boolean | null>(null);
    const [proxyStatus, setProxyStatus] = useState<{ reachable: boolean; latency_ms: number } | null>(null);
    const [isTestingProxy, setIsTestingProxy] = useState(false);

    const {
        checking: updateChecking,
        available: updateAvailable,
        version: updateVersion,
        downloading: updateDownloading,
        progress: updateProgress,
        managedByPackageManager,
        checkForUpdates,
        downloadAndInstall,
    } = useUpdates();
    const [networkApplyFailed, setNetworkApplyFailed] = useState<{ proxy: 'apply' | 'legacy' | null; vpn: boolean }>({ proxy: null, vpn: false });
    const [clearingProxyPassword, setClearingProxyPassword] = useState(false);
    const [networkRetry, setNetworkRetry] = useState(0);
    const networkSettingsReady = isLoaded && persistenceStatus !== 'loading' && persistenceStatus !== 'error';

    // Reconnect state
    const [reconnecting, setReconnecting] = useState(false);

    // Diagnostics state
    const [diagLoading, setDiagLoading] = useState(false);

    const handleCheckForUpdates = useCallback(async () => {
        if (!IN_APP_UPDATES_ENABLED) {
            await openUrl(RELEASES_URL).catch(() => toast.error(t('common.operation_failed')));
            return;
        }
        const result = await checkForUpdates();
        if (result.error) {
            if (result.error.includes('dev') || result.error.includes('no current version')) {
                toast.info(t('settings.update_prod_only_toast'));
            } else {
                toast.error(t('settings.update_check_failed_toast', { error: result.error }));
            }
        } else if (result.version) {
            toast.success(t('settings.update_available_toast', { version: result.version }));
        } else {
            toast.success(t('settings.latest_version_toast'));
        }
    }, [checkForUpdates, t]);

    const handleInstallUpdate = useCallback(async () => {
        const result = await downloadAndInstall();
        if (result.error) toast.error(t('settings.update_failed_toast', { error: result.error }));
    }, [downloadAndInstall, t]);

    // Sharing settings state
    const [shares, setShares] = useState<ShareInfo[]>([]);
    const [refreshing, setRefreshing] = useState(false);
    const [copiedId, setCopiedId] = useState<string | null>(null);
    const [globalDomain, setGlobalDomain] = useState('');
    const captureShareScope = useActionScope(isOpen ? ownerId : null);
    const shareRequest = useRef(0);

    const fetchShares = useCallback(async () => {
        const isCurrent = captureShareScope();
        if (!ownerId || !isCurrent()) return;
        const request = ++shareRequest.current;
        setRefreshing(true);
        try {
            const list = await invoke<ShareInfo[]>('cmd_list_shares', { ownerId });
            if (isCurrent() && request === shareRequest.current) setShares(list.filter(share => share.owner_id === ownerId));
        } catch (e) {
            if (isCurrent() && request === shareRequest.current) toast.error(t('settings.load_shares_failed', { error: e }));
        } finally {
            if (isCurrent() && request === shareRequest.current) setRefreshing(false);
        }
    }, [captureShareScope, ownerId, t]);

    useEffect(() => {
        if (isOpen && activeTab === 'sharing') {
            fetchShares();
        }
    }, [isOpen, activeTab, fetchShares]);

    const handleRevokeShare = async (id: string) => {
        const isCurrent = captureShareScope();
        if (!ownerId || !isCurrent() || !shares.some(share => share.id === id && share.owner_id === ownerId)) return;
        const ok = await confirm({
            title: t('settings.revoke_link_title'),
            message: t('settings.revoke_link_desc'),
            confirmText: t('settings.revoke'),
            variant: 'danger',
        });
        if (!ok || !isCurrent()) return;

        try {
            await invoke('cmd_revoke_share', { id, ownerId });
            if (!isCurrent()) return;
            toast.success(t('settings.link_revoked'));
            fetchShares();
        } catch (e) {
            if (isCurrent()) toast.error(t('settings.link_revoke_failed', { error: e }));
        }
    };

    const handleCopyShare = (id: string) => {
        const isCurrent = captureShareScope();
        const share = shares.find(s => s.id === id && s.owner_id === ownerId);
        if (!share || !isCurrent()) return;
        
        // The backend builds the loopback link with the port that is really bound.
        let link = share.link || `http://127.0.0.1:14201/d/${share.id}`;
        if (globalDomain.trim()) {
            link = `http://${globalDomain.trim()}/d/${share.id}`;
        }
        
        navigator.clipboard.writeText(link);
        setCopiedId(share.id);
        setTimeout(() => { if (isCurrent()) setCopiedId(null); }, 2000);
    };

    // API settings state
    const [apiSettings, setApiSettings] = useState<ApiSettings>({ enabled: false, port: 8550, key_set: false, running: false, last_error: null });
    const [apiPort, setApiPort] = useState('8550');
    const [apiLoading, setApiLoading] = useState(false);
    const [generatedKey, setGeneratedKey] = useState<string | null>(null);
    const [keyCopied, setKeyCopied] = useState(false);

    // WebDAV settings state
    const [webDavSettings, setWebDavSettings] = useState<WebDavSettings>({
        supported: true,
        enabled: false,
        port: 8551,
        write_enabled: false,
        token_set: false,
        running: false,
        last_error: null,
    });
    const [webDavPort, setWebDavPort] = useState('8551');
    const [webDavLoading, setWebDavLoading] = useState(false);
    const [webDavGenerating, setWebDavGenerating] = useState(false);
    const [generatedWebDavUrl, setGeneratedWebDavUrl] = useState<string | null>(null);
    const [webDavUrlCopied, setWebDavUrlCopied] = useState(false);

    const fetchApiSettings = useCallback(async () => {
        try {
            const apiStatus = await invoke<ApiSettings>('cmd_get_api_settings');
            setApiSettings(apiStatus);
            setApiPort(apiStatus.port.toString());
        } catch {
            // API settings not available
        }
    }, []);

    const fetchWebDavSettings = useCallback(async (syncPort = true) => {
        try {
            const webDavStatus = await invoke<WebDavSettings>('cmd_get_webdav_settings');
            setWebDavSettings(webDavStatus);
            if (syncPort) setWebDavPort(webDavStatus.port.toString());
        } catch {
            setWebDavSettings(previous => ({ ...previous, supported: false }));
        }
    }, []);

    // Load API settings when modal opens
    useEffect(() => {
        if (isOpen) {
            fetchApiSettings();
            fetchWebDavSettings();
            setGeneratedKey(null);
            setKeyCopied(false);
            setGeneratedWebDavUrl(null);
            setWebDavUrlCopied(false);
        }
    }, [isOpen, fetchApiSettings, fetchWebDavSettings]);

    // Fetch transcode cache info
    const fetchTranscodeCache = useCallback(async (refresh = false) => {
        const requestId = ++cacheRequestId.current;
        setCacheLoading(true);
        setCacheError(null);
        try {
            const cacheDetails = await getDetailedTranscodeCache(refresh);
            if (cacheRequestId.current === requestId) {
                setTranscodeCache(cacheDetails);
                setCacheError(cacheDetails.last_error && cacheDetails.entries.length === 0
                    ? cacheDetails.last_error
                    : null);
            }
        } catch (error) {
            if (cacheRequestId.current === requestId) {
                setTranscodeCache(null);
                setCacheError(transcodeCacheErrorMessage(error));
            }
        } finally {
            if (cacheRequestId.current === requestId) {
                setCacheLoading(false);
            }
        }
    }, []);

    const fetchTranscodeCapabilities = useCallback(async () => {
        try {
            setTranscodeCapabilities(await invoke<TranscodeCapabilities>('cmd_get_transcode_capabilities'));
        } catch {
            setTranscodeCapabilities(null);
        }
    }, []);

    const fetchOfflineCache = useCallback(async () => {
        setOfflineCacheLoading(true);
        setOfflineCacheError(null);
        try {
            const cacheStatus = await invoke<OfflineCacheStatus>('cmd_get_offline_cache_status');
            setOfflineCache(cacheStatus);
        } catch (error) {
            setOfflineCache(null);
            setOfflineCacheError(error instanceof Error ? error.message : String(error));
        } finally {
            setOfflineCacheLoading(false);
        }
    }, []);

    // Load transcode cache when on general tab
    useEffect(() => {
        if (isOpen && activeTab === 'general') {
            fetchTranscodeCache();
            fetchTranscodeCapabilities();
            fetchOfflineCache();
        }
    }, [isOpen, activeTab, fetchOfflineCache, fetchTranscodeCache, fetchTranscodeCapabilities]);

    useEffect(() => {
        if (!isOpen || activeTab !== 'general' || !transcodeCache?.scan_in_progress) return;
        const interval = window.setInterval(() => void fetchTranscodeCache(false), 1_000);
        return () => window.clearInterval(interval);
    }, [activeTab, fetchTranscodeCache, isOpen, transcodeCache?.scan_in_progress]);

    // Poll API status while modal is open and API is enabled
    useEffect(() => {
        if (!isOpen || !apiSettings.enabled) return;
        const interval = setInterval(fetchApiSettings, 3000);
        return () => clearInterval(interval);
    }, [isOpen, apiSettings.enabled, fetchApiSettings]);

    // Poll WebDAV runtime state while its tab is visible.
    useEffect(() => {
        if (!isOpen || activeTab !== 'webdav') return;
        const interval = setInterval(() => void fetchWebDavSettings(false), 3000);
        return () => clearInterval(interval);
    }, [isOpen, activeTab, fetchWebDavSettings]);

    // Apply only loaded settings; startup defaults must not overwrite native state.
    useEffect(() => {
        if (!networkSettingsReady) return;
        let cancelled = false;
        void applyProxySettings(settings).then(
            () => { if (!cancelled) setNetworkApplyFailed(current => ({ ...current, proxy: null })); },
            error => {
                if (!cancelled) setNetworkApplyFailed(current => ({
                    ...current, proxy: error === 'proxy_legacy_password_requires_clear' ? 'legacy' : 'apply',
                }));
            },
        );
        return () => { cancelled = true; };
    }, [
        networkSettingsReady, networkRetry,
        settings.proxyEnabled, settings.proxyType, settings.proxyHost,
        settings.proxyPort, settings.proxyUsername, settings.proxyPassword,
    ]);

    useEffect(() => {
        if (!networkSettingsReady) return;
        let cancelled = false;
        void applyVpnSettings(settings).then(
            () => { if (!cancelled) setNetworkApplyFailed(current => ({ ...current, vpn: false })); },
            () => { if (!cancelled) setNetworkApplyFailed(current => ({ ...current, vpn: true })); },
        );
        return () => { cancelled = true; };
    }, [
        networkSettingsReady, networkRetry,
        settings.vpnMode, settings.timeoutMultiplier, settings.retryAttempts,
        settings.retryBaseBackoffSec, settings.retryMaxBackoffSec, settings.adaptivePolling,
        settings.pollingMinSec, settings.pollingMaxSec, settings.preferredDC,
        settings.dcFallbackAttempts, settings.floodWaitRespect, settings.peerCacheSize,
        settings.bandwidthLimitUpKBs, settings.bandwidthLimitDownKBs, settings.bandwidth_schedule, settings.bandwidthWindows, settings.chunkSizeKb,
        settings.keepAliveIntervalSec, settings.autoDetectVpn, settings.archiveMaxBytes,
    ]);

    // Poll latency when VPN tab is active
    useEffect(() => {
        if (!isOpen || activeTab !== 'vpn') return;
        const check = async () => {
            try {
                const ms = await invoke<number>('cmd_check_latency');
                setLatencyMs(ms);
            } catch { setLatencyMs(null); }
        };
        check();
        const interval = setInterval(check, 5000);
        return () => clearInterval(interval);
    }, [isOpen, activeTab]);

    // Poll proxy status when Proxy tab is active
    useEffect(() => {
        if (!isOpen || activeTab !== 'proxy') return;
        const checkProxy = async () => {
            if (!settings.proxyEnabled || !settings.proxyLiveStateEnabled) {
                setProxyStatus(null);
                return;
            }
            try {
                const status = await invoke<{ reachable: boolean; latency_ms: number }>('cmd_get_proxy_status');
                setProxyStatus(status);
            } catch {
                setProxyStatus({ reachable: false, latency_ms: -1 });
            }
        };
        checkProxy();
        const interval = setInterval(checkProxy, 5000);
        return () => clearInterval(interval);
    }, [isOpen, activeTab, settings.proxyEnabled, settings.proxyLiveStateEnabled]);

    // Detect VPN interfaces when VPN tab opens
    useEffect(() => {
        if (!isOpen || activeTab !== 'vpn') return;
        const detect = async () => {
            try {
                const found = await invoke<boolean>('cmd_detect_vpn');
                setVpnDetected(found);
            } catch { setVpnDetected(null); }
        };
        detect();
    }, [isOpen, activeTab]);

    const handleApiToggle = async () => {
        if (!apiSettings.enabled && !settings.restPermissionExplained) {
            const understood = await confirm({
                title: 'Before enabling REST access',
                message: 'The REST server opens a local automation endpoint on the port shown below. Anyone who can reach that address still needs the generated API key. Keep the key private, bind only to networks you trust, and disable the server when it is no longer needed.',
                confirmText: 'I understand — enable',
                variant: 'info',
            });
            if (!understood) return;
            updateSetting('restPermissionExplained', true);
        }
        setApiLoading(true);
        try {
            const port = parseInt(apiPort, 10);
            if (isNaN(port) || port < 1024 || port > 65535) {
                toast.error(t('settings.port_range_error'));
                setApiLoading(false);
                return;
            }
            const updatedSettings = await invoke<ApiSettings>('cmd_update_api_settings', {
                enabled: !apiSettings.enabled,
                port,
            });
            setApiSettings(updatedSettings);
            if (updatedSettings.last_error) {
                toast.error(updatedSettings.last_error);
            } else {
                toast.success(updatedSettings.enabled ? t('settings.api_server_started') : t('settings.api_server_stopped'));
            }
        } catch (e) {
            toast.error(t('settings.api_update_failed', { error: e }));
        } finally {
            setApiLoading(false);
        }
    };

    const handlePortApply = async () => {
        const port = parseInt(apiPort, 10);
        if (isNaN(port) || port < 1024 || port > 65535) {
            toast.error(t('settings.port_range_error'));
            return;
        }
        if (port === apiSettings.port) return;
        setApiLoading(true);
        try {
            const updatedSettings = await invoke<ApiSettings>('cmd_update_api_settings', {
                enabled: apiSettings.enabled,
                port,
            });
            setApiSettings(updatedSettings);
            if (updatedSettings.last_error) {
                toast.error(updatedSettings.last_error);
            } else {
                toast.success(t('settings.api_port_updated', { port }));
            }
        } catch (e) {
            toast.error(t('settings.api_port_update_failed', { error: e }));
        } finally {
            setApiLoading(false);
        }
    };

    const handleGenerateKey = async () => {
        const ok = await confirm({
            title: t('settings.generate_api_key_title'),
            message: apiSettings.key_set
                ? t('settings.regenerate_api_key_desc')
                : t('settings.generate_api_key_desc'),
            confirmText: apiSettings.key_set ? t('settings.regenerate') : t('settings.generate'),
            variant: apiSettings.key_set ? 'danger' : 'info',
        });
        if (!ok) return;
        try {
            const key = await invoke<string>('cmd_regenerate_api_key');
            setGeneratedKey(key);
            setKeyCopied(false);
            setApiSettings(prev => ({ ...prev, key_set: true }));
            toast.success(t('settings.api_key_generated'));
        } catch (e) {
            toast.error(t('settings.api_key_generate_failed', { error: e }));
        }
    };

    const handleCopyKey = async () => {
        if (!generatedKey) return;
        try {
            await navigator.clipboard.writeText(generatedKey);
            setKeyCopied(true);
            setTimeout(() => setKeyCopied(false), 2000);
        } catch {
            toast.error(t('settings.copy_clipboard_failed'));
        }
    };

    const parseWebDavPort = () => {
        const port = Number.parseInt(webDavPort, 10);
        if (!Number.isInteger(port) || port < 1024 || port > 65535) {
            toast.error(t('settings.port_range_error'));
            return null;
        }
        return port;
    };

    const generateWebDavLink = async (askBeforeReplacing = true) => {
        if (askBeforeReplacing && webDavSettings.token_set) {
            const ok = await confirm({
                title: t('settings.webdav_regenerate_title'),
                message: t('settings.webdav_regenerate_desc'),
                confirmText: t('settings.regenerate'),
                variant: 'danger',
            });
            if (!ok) return null;
        }
        setWebDavGenerating(true);
        try {
            const generatedLink = await invoke<WebDavTokenResponse>('cmd_regenerate_webdav_token');
            setGeneratedWebDavUrl(generatedLink.url);
            setWebDavUrlCopied(false);
            setWebDavSettings(previous => ({ ...previous, token_set: true }));
            toast.success(t('settings.webdav_link_generated'));
            return generatedLink;
        } catch (error) {
            toast.error(t('settings.webdav_generate_failed', { error }));
            return null;
        } finally {
            setWebDavGenerating(false);
        }
    };

    const handleWebDavToggle = async () => {
        const port = parseWebDavPort();
        if (port === null || !webDavSettings.supported) return;
        if (!webDavSettings.enabled && !settings.webdavPermissionExplained) {
            const understood = await confirm({
                title: 'Before enabling WebDAV access',
                message: 'WebDAV lets Finder and file managers browse your Telegram Drive through the complete token URL. The token is the credential: Guest or anonymous login has no access. Read-only mode is safest; enabling changes also permits uploads, moves, renames, and deletes.',
                confirmText: 'I understand — enable',
                variant: 'info',
            });
            if (!understood) return;
            updateSetting('webdavPermissionExplained', true);
        }
        setWebDavLoading(true);
        try {
            if (!webDavSettings.enabled && !webDavSettings.token_set) {
                const generated = await generateWebDavLink(false);
                if (!generated) return;
            }
            const updatedSettings = await invoke<WebDavSettings>('cmd_update_webdav_settings', {
                enabled: !webDavSettings.enabled,
                port,
                writeEnabled: webDavSettings.write_enabled,
            });
            setWebDavSettings(updatedSettings);
            if (updatedSettings.last_error) {
                toast.error(updatedSettings.last_error);
            } else {
                toast.success(updatedSettings.enabled ? t('settings.webdav_started') : t('settings.webdav_stopped_toast'));
            }
        } catch (error) {
            toast.error(t('settings.webdav_update_failed', { error }));
        } finally {
            setWebDavLoading(false);
        }
    };

    const handleWebDavPortApply = async () => {
        const port = parseWebDavPort();
        if (port === null || port === webDavSettings.port || !webDavSettings.supported) return;
        setWebDavLoading(true);
        try {
            const updatedSettings = await invoke<WebDavSettings>('cmd_update_webdav_settings', {
                enabled: webDavSettings.enabled,
                port,
                writeEnabled: webDavSettings.write_enabled,
            });
            setWebDavSettings(updatedSettings);
            setGeneratedWebDavUrl(previous => {
                if (!previous) return previous;
                try {
                    const updated = new URL(previous);
                    updated.port = port.toString();
                    return updated.toString();
                } catch {
                    return previous;
                }
            });
            if (updatedSettings.last_error) {
                toast.error(updatedSettings.last_error);
            } else {
                toast.success(t('settings.webdav_port_updated', { port }));
            }
        } catch (error) {
            setWebDavPort(webDavSettings.port.toString());
            toast.error(t('settings.webdav_update_failed', { error }));
        } finally {
            setWebDavLoading(false);
        }
    };

    const handleWebDavWriteToggle = async () => {
        if (!webDavSettings.supported) return;
        const port = parseWebDavPort();
        if (port === null) return;
        const nextWriteEnabled = !webDavSettings.write_enabled;
        if (nextWriteEnabled) {
            const ok = await confirm({
                title: t('settings.webdav_enable_changes_title'),
                message: t('settings.webdav_enable_changes_confirm'),
                confirmText: t('common.confirm'),
                variant: 'danger',
            });
            if (!ok) return;
        }
        setWebDavLoading(true);
        try {
            const updatedSettings = await invoke<WebDavSettings>('cmd_update_webdav_settings', {
                enabled: webDavSettings.enabled,
                port,
                writeEnabled: nextWriteEnabled,
            });
            setWebDavSettings(updatedSettings);
            if (updatedSettings.last_error) {
                toast.error(updatedSettings.last_error);
            }
        } catch (error) {
            toast.error(t('settings.webdav_update_failed', { error }));
        } finally {
            setWebDavLoading(false);
        }
    };

    const handleCopyWebDavUrl = async () => {
        if (!generatedWebDavUrl) return;
        try {
            await navigator.clipboard.writeText(generatedWebDavUrl);
            setWebDavUrlCopied(true);
            setTimeout(() => setWebDavUrlCopied(false), 2000);
        } catch {
            toast.error(t('settings.copy_clipboard_failed'));
        }
    };
    return { accessTransparency, activeTab, apiLoading, apiPort, apiSettings, cacheError, cacheLoading, categoryGroups, clearing, clearingProxyPassword, clearingVariant, confirm, copiedId, diagLoading, fetchOfflineCache, fetchShares, fetchTranscodeCache, generateWebDavLink, generatedKey, generatedWebDavUrl, globalDomain, handleApiToggle, handleCheckForUpdates, handleCopyKey, handleCopyShare, handleCopyWebDavUrl, handleGenerateKey, handleInstallUpdate, handlePortApply, handleRevokeShare, handleWebDavPortApply, handleWebDavToggle, handleWebDavWriteToggle, isTestingProxy, keyCopied, latencyMs, managedByPackageManager, matchesCategory, modalRef, networkApplyFailed, offlineCache, offlineCacheError, offlineCacheLoading, persistenceStatus, proxyStatus, reconnecting, reducedMotion, refreshing, resetSettings, setAccessTransparency, setActiveTab, setApiPort, setClearing, setClearingProxyPassword, setClearingVariant, setCrashReportingConsent, setDiagLoading, setGlobalDomain, setIsTestingProxy, setNetworkRetry, setOfflineCacheLoading, setReconnecting, setSettingsSearch, setShowGeneralAdvanced, setWebDavPort, settings, settingsSearch, shares, showGeneralAdvanced, t, tabLabel, transcodeCache, transcodeCapabilities, transition, updateAvailable, updateChecking, updateDownloading, updateProgress, updateSetting, updateSettings, updateVersion, vpnDetected, webDavGenerating, webDavLoading, webDavPort, webDavSettings, webDavUrlCopied };
}

export type SettingsModalState = ReturnType<typeof useSettingsModalState>;
