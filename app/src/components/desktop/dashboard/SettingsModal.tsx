import { motion, AnimatePresence } from 'framer-motion';
import { X, RotateCcw, Check, Search } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { version as appVersion } from '../../../../package.json';
import { AccessTransparencyDialog } from '../../shared/AccessTransparencyDialog';
import { AboutSettingsTab, AdvancedSettingsTab, EncryptionSettingsTab, PrivacySettingsTab, ThemeSettingsTab } from './settings/SettingsTabs';
import { SyncSettingsPanel } from '../sync/SyncSettingsPanel';
import { MotionPane } from '../../shared/MotionPane';
import { useSettingsModalState, type SettingsModalProps, type SettingsTab } from './settings/useSettingsModalState';
import { GeneralSettingsPanel } from './settings/GeneralSettingsPanel';
import { ProxySettingsPanel } from './settings/ProxySettingsPanel';
import { VpnSettingsPanel } from './settings/VpnSettingsPanel';
import { WebDavSettingsPanel } from './settings/WebDavSettingsPanel';
import { SharingSettingsPanel } from './settings/SharingSettingsPanel';

export type { SettingsTab };

export function SettingsModal(props: SettingsModalProps) {
    return <OwnedSettingsModal key={props.ownerId ?? 'signed-out'} {...props} />;
}

function OwnedSettingsModal(props: SettingsModalProps) {
    const { isOpen, onClose } = props;
    const state = useSettingsModalState(props);
    const { accessTransparency, activeTab, categoryGroups, diagLoading, matchesCategory, modalRef, networkApplyFailed, persistenceStatus, reducedMotion, resetSettings, setAccessTransparency, setActiveTab, setCrashReportingConsent, setDiagLoading, setNetworkRetry, setSettingsSearch, setShowGeneralAdvanced, settings, settingsSearch, t, tabLabel, transition, updateSetting, updateSettings } = state;
    return (
        <AnimatePresence initial={false}>
            {isOpen && (
                <MotionPane overlay
                    className="fixed inset-0 z-[100] flex items-center justify-center bg-app-overlay p-3 sm:p-6 backdrop-blur-sm"
                    onClick={onClose}
                >
                    <motion.div
                        ref={modalRef}
                        role="dialog"
                        aria-modal="true"
                        aria-labelledby="settings-dialog-title"
                        tabIndex={-1}
                        initial={{ opacity: reducedMotion ? 1 : 0 }}
                        animate={{ opacity: 1 }}
                        exit={{ opacity: 0 }}
                        transition={transition(160)}
                        data-ui-motion="settings-dialog"
                        className="quiet-raised settings-modal flex h-[min(760px,calc(100dvh-1.5rem))] w-[min(920px,calc(100vw-1.5rem))] flex-col overflow-hidden sm:h-[min(760px,calc(100dvh-3rem))] sm:w-[min(920px,calc(100vw-3rem))]"
                        onClick={e => e.stopPropagation()}
                    >
                        {/* Header */}
                        <div className="flex min-h-16 items-center justify-between border-b border-app-border-subtle px-4 py-4 sm:px-6">
                            <div>
                                <h2 id="settings-dialog-title" className="text-base font-semibold text-app-text">{t('settings.title')}</h2>
                                <p className="mt-0.5 text-xs text-app-text-tertiary">{tabLabel(activeTab)}</p>
                            </div>
                            <button
                                onClick={onClose}
                                aria-label={t('common.close')}
                                className="quiet-control p-2 text-app-text-secondary hover:text-app-text"
                            >
                                <X className="w-4 h-4" />
                            </button>
                        </div>

                        <div className="flex min-h-0 flex-1 flex-col sm:flex-row">
                        {/* Settings navigation */}
                        <aside className="settings-navigation max-h-52 shrink-0 overflow-y-auto border-b border-app-border-subtle bg-app-sidebar p-3 sm:max-h-none sm:w-56 sm:border-b-0 sm:border-e">
                            <nav aria-label={t('settings.title')}>
                            <div className="relative mb-3">
                                <Search className="pointer-events-none absolute start-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-app-text-tertiary" />
                                <input value={settingsSearch} onChange={(event) => setSettingsSearch(event.target.value)} type="search" placeholder={t('settings.find_category')} aria-label={t('settings.find_category')} className="quiet-control h-9 w-full border border-app-border bg-app-surface-sunken ps-8 pe-2 text-sm text-app-text outline-none focus:border-app-accent" />
                            </div>
                            {categoryGroups.map(([group, items]) => {
                                const visibleItems = items.filter(([key, , keywords]) => matchesCategory(key, keywords));
                                if (visibleItems.length === 0) return null;
                                return (
                                    <div key={group} role="group" aria-label={group} data-testid="settings-group" className="mb-3">
                                        <div className="mb-1 px-2 text-[10px] font-semibold uppercase tracking-wider text-app-text-tertiary">{group}</div>
                                        {visibleItems.map(([key, Icon]) => (
                                            <button key={key} type="button" aria-current={activeTab === key ? 'page' : undefined} onClick={() => setActiveTab(key)} className={`quiet-control mb-0.5 flex w-full items-center gap-2.5 px-3 py-2 text-start text-sm font-medium ${activeTab === key ? 'bg-app-selected text-app-text' : 'text-app-text-secondary hover:text-app-text'}`}>
                                                <Icon className={`h-4 w-4 shrink-0 ${activeTab === key ? 'text-app-accent' : ''}`} />
                                                {tabLabel(key)}
                                            </button>
                                        ))}
                                    </div>
                                );
                            })}
                            {categoryGroups.every(([, items]) => items.every(([key, , keywords]) => !matchesCategory(key, keywords))) && (
                                <p role="status" className="px-2 py-3 text-metadata text-app-text-secondary">{t('settings.no_categories')}</p>
                            )}
                            </nav>
                        </aside>

                        {/* Body */}
                        <div className="relative min-w-0 flex-1 overflow-y-auto overflow-x-hidden px-4 py-5 sm:px-6 sm:py-6">
                            {((activeTab === 'proxy' && networkApplyFailed.proxy) || (activeTab === 'vpn' && networkApplyFailed.vpn)) && (
                                <div role="alert" className="mb-4 flex items-center justify-between gap-3 rounded-lg border border-app-danger/30 p-3 text-sm text-app-text">
                                    {activeTab === 'proxy' && networkApplyFailed.proxy === 'legacy' ? (
                                        <span>{t('settings.legacy_proxy_clear', { clear: t('settings.clear') })}</span>
                                    ) : (
                                        <>
                                            <span>{t('common.operation_failed')}</span>
                                            <button type="button" onClick={() => setNetworkRetry(value => value + 1)} className="quiet-control px-3 py-1.5">{t('common.retry')}</button>
                                        </>
                                    )}
                                </div>
                            )}
                            <AnimatePresence mode="sync" initial={false}>
                                <MotionPane key={activeTab} label={tabLabel(activeTab)} className="w-full">
                                    <h3 className="mb-4 text-app-title font-semibold text-app-text">{tabLabel(activeTab)}</h3>

                                {activeTab === 'general' && <GeneralSettingsPanel state={state} />}


                                {activeTab === 'privacy' && (
                                    <PrivacySettingsTab
                                        crashReportingEnabled={settings.crashReportingEnabled}
                                        onCrashReportingChange={() => setCrashReportingConsent(!settings.crashReportingEnabled)}
                                        settings={settings}
                                        onSettingsChange={updateSettings}
                                        onSettingsSyncEnabledChange={enabled => updateSetting('telegramSettingsSyncEnabled', enabled)}
                                    />
                                )}

                                {activeTab === 'advanced' && (
                                    <AdvancedSettingsTab
                                        onOpenApi={() => { setShowGeneralAdvanced(true); setActiveTab('general'); }}
                                        onOpenWebDav={() => setActiveTab('webdav')}
                                        onOpenProxy={() => setActiveTab('proxy')}
                                        onOpenVpn={() => setActiveTab('vpn')}
                                    />
                                )}

                                {activeTab === 'proxy' && <ProxySettingsPanel state={state} />}

                                {activeTab === 'vpn' && <VpnSettingsPanel state={state} />}

                                {activeTab === 'webdav' && <WebDavSettingsPanel state={state} />}

                                {activeTab === 'encryption' && <EncryptionSettingsTab />}

                                {activeTab === 'sharing' && <SharingSettingsPanel state={state} />}
                                {activeTab === 'themes' && <ThemeSettingsTab />}
                                {activeTab === 'sync' && <SyncSettingsPanel />}
                                {activeTab === 'about' && (
                                    <AboutSettingsTab
                                        appVersion={appVersion}
                                        diagnosticsLoading={diagLoading}
                                        t={t}
                                        onCopyDiagnostics={async () => {
                                            setDiagLoading(true);
                                            try {
                                                const diagnostics = await invoke<string>('cmd_get_system_diagnostics');
                                                await navigator.clipboard.writeText(diagnostics);
                                                toast.success(t('settings.diagnostics_copied'));
                                            } catch (error) {
                                                toast.error(t('settings.failed_prefix', { error }));
                                            } finally {
                                                setDiagLoading(false);
                                            }
                                        }}
                                    />
                                )}
                                </MotionPane>
                            </AnimatePresence>
                        </div>
                        </div>

                        {/* Footer */}
                        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-app-border-subtle px-4 py-3 sm:px-6">
                            <button
                                onClick={resetSettings}
                                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs text-telegram-subtext hover:text-red-400 hover:bg-red-500/10 transition font-medium"
                            >
                                <RotateCcw className="w-3.5 h-3.5" />
                                {t('settings.reset_defaults')}
                            </button>
                            <span role="status" className="flex items-center gap-1.5 text-metadata text-app-text-secondary">
                                {persistenceStatus === 'saved' && <Check className="h-3.5 w-3.5" aria-hidden="true" />}
                                {t(persistenceStatus === 'saved' ? 'settings.saved' : persistenceStatus === 'saving' ? 'settings.saving' : persistenceStatus === 'error' ? 'common.operation_failed' : 'common.loading')}
                            </span>
                            <button
                                onClick={onClose}
                                className="px-4 py-1.5 rounded-lg text-xs font-medium bg-telegram-primary text-app-accent-contrast hover:bg-telegram-primary/90 transition"
                            >
                                {t('settings.done')}
                            </button>
                        </div>
                    </motion.div>
                </MotionPane>
            )}
            {isOpen && accessTransparency && <AccessTransparencyDialog service={accessTransparency} onClose={() => setAccessTransparency(null)} />}
        </AnimatePresence>
    );
}
