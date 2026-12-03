import type { CustomTheme } from './themeEngine';

export type StyleId = 'warm' | 'light' | 'dark' | 'graphite' | 'midnight' | 'pastel';
/** 'legacy' = the user's pre-styles theme selection, left untouched. */
export type StyleChoice = StyleId | 'system' | 'legacy';
export type StylePair = { light: StyleId; dark: StyleId };

export interface AppStyle {
  id: StyleId;
  isDark: boolean;
  radius: number;
  compact: boolean;
  view: 'grid' | 'list';
  theme: CustomTheme;
}

function style(
  id: StyleId, isDark: boolean, radius: number, compact: boolean, view: 'grid' | 'list',
  [bg, sidebar, surface, primary, text, subtext, border]: [string, string, string, string, string, string, string],
): AppStyle {
  const hover = isDark ? 'rgba(255, 255, 255, 0.05)' : 'rgba(0, 0, 0, 0.04)';
  return {
    id, isDark, radius, compact, view,
    theme: { id: `style-${id}`, name: id, isDark, palette: {
      bg, sidebar, surface, primary, secondary: primary, text, subtext, border, hover,
      // Quiet text and sunken fields must stay readable (4.5:1) on every surface.
      tertiary: subtext,
      sunken: `color-mix(in srgb, ${bg} ${isDark ? 88 : 94}%, #000000)`,
    } },
  };
}

export const APP_STYLES: AppStyle[] = [
  style('warm', false, 18, false, 'grid', ['#fbfaf7', '#fbfaf7', '#ffffff', '#0f6446', '#1c1b19', '#5c5850', '#ebe7df']),
  style('light', false, 14, false, 'grid', ['#ffffff', '#f4f7fb', '#ffffff', '#175cab', '#17202b', '#5b6879', '#e4e9f0']),
  style('dark', true, 12, false, 'list', ['#111418', '#0b0d10', '#171b21', '#3d9bff', '#eef1f5', '#8a94a3', '#232831']),
  style('graphite', false, 6, true, 'list', ['#ffffff', '#ffffff', '#ffffff', '#0a0a0a', '#0a0a0a', '#5e5e5e', '#e2e2e2']),
  style('midnight', true, 14, false, 'grid', ['#0f1730', '#0b1126', '#141d3a', '#6f9bff', '#e8ecff', '#97a1c7', '#222c4d']),
  style('pastel', false, 22, false, 'grid', ['#fff7f3', '#ffefe7', '#ffffff', '#a03415', '#2b1f1c', '#6a5852', '#f3dfd6']),
];

export const DEFAULT_STYLE: StyleId = 'warm';
export const DEFAULT_STYLE_PAIR: StylePair = { light: 'warm', dark: 'dark' };
export const getStyle = (id: StyleId) => APP_STYLES.find(s => s.id === id)!;
export const isStyleId = (v: unknown): v is StyleId => APP_STYLES.some(s => s.id === v);

/** Radius scale + density tokens consumed by the shared UI (see App.css). */
export function applyStyleTokens(s: AppStyle | null): void {
  const root = document.documentElement;
  if (!s) {
    delete root.dataset.style;
    for (const v of ['--radius-control', '--radius-container', '--radius-overlay', '--metric-list-row', '--metric-grid-gap']) root.style.removeProperty(v);
    return;
  }
  root.dataset.style = s.id;
  root.style.setProperty('--radius-control', `${Math.round(s.radius * 0.6)}px`);
  root.style.setProperty('--radius-container', `${s.radius}px`);
  root.style.setProperty('--radius-overlay', `${s.radius + 4}px`);
  root.style.setProperty('--metric-list-row', s.compact ? '2rem' : '2.5rem');
  root.style.setProperty('--metric-grid-gap', s.compact ? '0.5rem' : '0.75rem');
}
