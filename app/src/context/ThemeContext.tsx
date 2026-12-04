import { createContext, useContext, useState, ReactNode, useLayoutEffect, useCallback } from 'react';
import { CustomTheme, applyTheme as applyThemeToDOM, removeCustomTheme as removeCustomThemeFromDOM } from '../theme/themeEngine';
import { BUILTIN_THEMES } from '../theme/presets';
import { applyStyleTokens, getStyle, type AppStyle, type StyleChoice, type StylePair } from '../theme/styles';
import { triggerHaptic } from '../services/feedback';
import {
    readActiveCustomTheme,
    readStyleChoice,
    readStylePair,
    readThemePreference,
    readUserThemes,
    writeActiveCustomTheme,
    writeBaseTheme,
    writeStyleChoice,
    writeStylePair,
    writeUserThemes,
} from '../services/themePersistence';
import type { Theme, ThemePreference } from '../types/settings';

interface ThemeContextType {
    theme: Theme;
    themePreference: ThemePreference;
    toggleTheme: () => void;
    setTheme: (theme: Theme) => void;
    setThemePreference: (theme: ThemePreference) => void;
    // Custom theme engine
    customThemes: CustomTheme[];
    activeCustomThemeId: string | null;
    setActiveCustomTheme: (id: string | null) => void;
    addCustomTheme: (theme: CustomTheme) => void;
    deleteCustomTheme: (id: string) => void;
    updateCustomTheme: (id: string, patch: Partial<CustomTheme>) => void;
    // Design styles (palette + shape tokens)
    styleChoice: StyleChoice;
    setStyleChoice: (choice: StyleChoice) => void;
    stylePair: StylePair;
    setStylePair: (pair: StylePair) => void;
    appStyle: AppStyle | null;
    /** File view a style prefers; null for legacy theme selections. */
    defaultViewMode: 'grid' | 'list' | null;
}

const ThemeContext = createContext<ThemeContextType | undefined>(undefined);

function getSystemTheme(): Theme {
    return typeof window !== 'undefined' && window.matchMedia('(prefers-color-scheme: light)').matches
        ? 'light'
        : 'dark';
}

function getInitialPreference(): ThemePreference {
    return readThemePreference();
}

function resolveTheme(preference: ThemePreference, systemTheme: Theme): Theme {
    if (preference === 'system') return systemTheme;
    if (preference === 'default') return 'dark';
    return preference;
}

function applyBaseTheme(theme: Theme) {
    const root = document.documentElement;
    if (theme === 'light') {
        root.classList.add('light');
        root.classList.remove('dark');
    } else {
        root.classList.add('dark');
        root.classList.remove('light');
    }
}

function resolveStyle(choice: StyleChoice, pair: StylePair, systemTheme: Theme): AppStyle | null {
    if (choice === 'legacy') return null;
    return getStyle(choice === 'system' ? pair[systemTheme] : choice);
}

// Read before anything writes theme keys: that is how a saved legacy theme is told apart from a first run.
const initialStyleChoice: StyleChoice = typeof window !== 'undefined' ? readStyleChoice() : 'legacy';

if (typeof window !== 'undefined') {
    const initialStyle = resolveStyle(initialStyleChoice, readStylePair(), getSystemTheme());
    applyBaseTheme(initialStyle ? (initialStyle.isDark ? 'dark' : 'light') : resolveTheme(getInitialPreference(), getSystemTheme()));
    applyStyleTokens(initialStyle);
}

export function ThemeProvider({ children }: { children: ReactNode }) {
    const [themePreference, setThemePreferenceState] = useState<ThemePreference>(getInitialPreference);
    const [systemTheme, setSystemTheme] = useState<Theme>(getSystemTheme);
    const [styleChoice, setStyleChoiceState] = useState<StyleChoice>(initialStyleChoice);
    const [stylePair, setStylePairState] = useState<StylePair>(readStylePair);
    const appStyle = resolveStyle(styleChoice, stylePair, systemTheme);
    const baseTheme: Theme = resolveTheme(themePreference, systemTheme);
    const [userThemes, setUserThemes] = useState<CustomTheme[]>(() => readUserThemes());
    const [activeCustomThemeId, setActiveCustomThemeIdState] = useState<string | null>(
        () => readActiveCustomTheme()
    );

    const theme: Theme = appStyle && !activeCustomThemeId ? (appStyle.isDark ? 'dark' : 'light') : baseTheme;

    const allThemes = [...BUILTIN_THEMES, ...userThemes];

    useLayoutEffect(() => {
        const query = window.matchMedia('(prefers-color-scheme: light)');
        const handleChange = (event: MediaQueryListEvent) => setSystemTheme(event.matches ? 'light' : 'dark');
        query.addEventListener('change', handleChange);
        return () => query.removeEventListener('change', handleChange);
    }, []);

    useLayoutEffect(() => {
        if (!activeCustomThemeId) {
            if (appStyle) {
                applyThemeToDOM(appStyle.theme);
            } else {
                removeCustomThemeFromDOM();
                applyBaseTheme(theme);
            }
        }
        writeBaseTheme(baseTheme, themePreference);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [theme, baseTheme, themePreference, activeCustomThemeId, appStyle?.id]);

    useLayoutEffect(() => { applyStyleTokens(appStyle); }, [appStyle?.id]); // eslint-disable-line react-hooks/exhaustive-deps

    useLayoutEffect(() => {
        if (activeCustomThemeId) {
            const found = allThemes.find(t => t.id === activeCustomThemeId);
            if (found) {
                applyThemeToDOM(found);
            } else {
                setActiveCustomThemeIdState(null);
                writeActiveCustomTheme(null);
                removeCustomThemeFromDOM();
                applyBaseTheme(theme);
            }
        }
    }, [activeCustomThemeId, allThemes, theme]);

    const setStyleChoice = useCallback((choice: StyleChoice) => {
        setStyleChoiceState(choice);
        writeStyleChoice(choice);
        // A style brings its own palette; picking one drops any accent palette on top.
        setActiveCustomThemeIdState(null);
        writeActiveCustomTheme(null);
    }, []);

    const setStylePair = useCallback((pair: StylePair) => {
        setStylePairState(pair);
        writeStylePair(pair);
    }, []);

    // Plain light/dark/system/default are the pre-styles base modes, so they leave the style layer.
    const leaveStyles = useCallback(() => {
        setStyleChoiceState('legacy');
        writeStyleChoice('legacy');
    }, []);

    const toggleTheme = useCallback(() => {
        triggerHaptic('selection');
        if (appStyle && !activeCustomThemeId) {
            setStyleChoice(appStyle.isDark ? stylePair.light : stylePair.dark);
        } else if (activeCustomThemeId) {
            const activeTheme = allThemes.find(t => t.id === activeCustomThemeId);
            const nextBase: Theme = activeTheme?.isDark ? 'light' : 'dark';
            setActiveCustomThemeIdState(null);
            writeActiveCustomTheme(null);
            removeCustomThemeFromDOM();
            setThemePreferenceState(nextBase);
        } else {
            setThemePreferenceState(theme === 'dark' ? 'light' : 'dark');
        }
    }, [activeCustomThemeId, allThemes, theme, appStyle, stylePair, setStyleChoice]);

    const setTheme = useCallback((newTheme: Theme) => {
        leaveStyles();
        setActiveCustomThemeIdState(null);
        writeActiveCustomTheme(null);
        removeCustomThemeFromDOM();
        setThemePreferenceState(newTheme);
    }, [leaveStyles]);

    const setThemePreference = useCallback((newTheme: ThemePreference) => {
        leaveStyles();
        setActiveCustomThemeIdState(null);
        writeActiveCustomTheme(null);
        removeCustomThemeFromDOM();
        setThemePreferenceState(newTheme);
    }, [leaveStyles]);

    const setActiveCustomTheme = useCallback((id: string | null) => {
        setActiveCustomThemeIdState(id);
        writeActiveCustomTheme(id);
        if (!id) {
            removeCustomThemeFromDOM();
            applyBaseTheme(theme);
        }
    }, [theme]);

    const addCustomTheme = useCallback((t: CustomTheme) => {
        setUserThemes(prev => {
            const next = [...prev, t];
            writeUserThemes(next);
            return next;
        });
    }, []);

    const deleteCustomTheme = useCallback((id: string) => {
        setUserThemes(prev => {
            const next = prev.filter(t => t.id !== id);
            writeUserThemes(next);
            return next;
        });
        setActiveCustomThemeIdState(prev => {
            if (prev === id) {
                writeActiveCustomTheme(null);
                removeCustomThemeFromDOM();
                applyBaseTheme(theme);
                return null;
            }
            return prev;
        });
    }, [theme]);

    const updateCustomTheme = useCallback((id: string, patch: Partial<CustomTheme>) => {
        setUserThemes(prev => {
            const next = prev.map(t => t.id === id ? { ...t, ...patch, id } : t);
            writeUserThemes(next);
            return next;
        });
    }, []);

    return (
        <ThemeContext.Provider value={{
            theme,
            themePreference,
            toggleTheme,
            setTheme,
            setThemePreference,
            customThemes: allThemes,
            activeCustomThemeId,
            setActiveCustomTheme,
            addCustomTheme,
            deleteCustomTheme,
            updateCustomTheme,
            styleChoice,
            setStyleChoice,
            stylePair,
            setStylePair,
            appStyle,
            defaultViewMode: appStyle?.view ?? null,
        }}>
            {children}
        </ThemeContext.Provider>
    );
}

export const useTheme = () => {
    const context = useContext(ThemeContext);
    if (!context) throw new Error('useTheme must be used within a ThemeProvider');
    return context;
};
