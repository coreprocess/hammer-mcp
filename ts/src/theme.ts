import { type BrandVariants, createDarkTheme, createLightTheme, type Theme } from '@fluentui/react-components';
import { useSyncExternalStore } from 'react';
import { type Appearance, isDark, readAppearance } from './appearance.ts';

const brand: BrandVariants = {
    10: '#020505',
    20: '#0b1c1c',
    30: '#0e2f2f',
    40: '#0f3d3d',
    50: '#0f4c4c',
    60: '#0e5b5b',
    70: '#0c6a6b',
    80: '#0a7a7b',
    90: '#1f898a',
    100: '#3f9899',
    110: '#5aa6a7',
    120: '#74b5b5',
    130: '#8dc3c4',
    140: '#a7d2d2',
    150: '#c1e0e0',
    160: '#dbefef',
};

const light: Theme = {
    ...createLightTheme(brand),
    colorNeutralBackground2: '#f4f7f7',
    colorNeutralForeground1: '#1b2525',
    colorNeutralForeground2: '#526161',
    colorNeutralStroke1: '#b9c6c6',
    colorNeutralStroke2: '#d5dede',
};
const dark: Theme = {
    ...createDarkTheme(brand),
    colorBrandForeground1: brand[120],
    colorBrandForeground2: brand[130],
    colorBrandForegroundLink: brand[120],
    // the library's own is too dark for text on the page
    colorStatusDangerForeground1: '#eeacb2',
};

/** Where the browser keeps what the person chose; nothing is kept as long as the system decides. */
const STORED = 'hammer.appearance';

const prefersDark = window.matchMedia('(prefers-color-scheme: dark)');
const listeners = new Set<() => void>();
let appearance = readAppearance(localStorage.getItem(STORED));

/** The page behind the app and what the browser draws itself follow the choice (`index.css`). */
function show() {
    if (appearance === 'system') {
        delete document.documentElement.dataset.appearance;
    } else {
        document.documentElement.dataset.appearance = appearance;
    }
    for (const onChange of listeners) {
        onChange();
    }
}

function subscribe(onChange: () => void) {
    listeners.add(onChange);
    return () => listeners.delete(onChange);
}

prefersDark.addEventListener('change', show);
// the choice made in another tab of the browser
window.addEventListener('storage', (event) => {
    if (event.key === STORED) {
        appearance = readAppearance(event.newValue);
        show();
    }
});
show();

/** Light, dark, or as the system is set. */
export function chooseAppearance(chosen: Appearance) {
    appearance = chosen;
    if (chosen === 'system') {
        localStorage.removeItem(STORED);
    } else {
        localStorage.setItem(STORED, chosen);
    }
    show();
}

/** What the person chose. */
export function useAppearance(): Appearance {
    return useSyncExternalStore(subscribe, () => appearance);
}

/** Light or dark, as the person chose or as the system is set. */
export function useTheme(): Theme {
    const isAppDark = useSyncExternalStore(subscribe, () => isDark(appearance, prefersDark.matches));
    return isAppDark ? dark : light;
}
