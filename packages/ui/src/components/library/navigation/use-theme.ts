import * as React from 'react';

export type Theme = 'light' | 'dark' | 'system';

/**
 * Hook for managing theme state with localStorage persistence
 */
export function useTheme(defaultTheme: Theme = 'system') {
  const [theme, setThemeState] = React.useState<Theme>(defaultTheme);
  const [mounted, setMounted] = React.useState(false);

  React.useEffect(() => {
    setMounted(true);
    // Get stored theme or detect system preference
    const stored = localStorage.getItem('theme') as Theme | null;
    if (stored) {
      setThemeState(stored);
    } else {
      // Safely check for matchMedia (SSR-safe)
      try {
        if (typeof window !== 'undefined' && window.matchMedia) {
          if (window.matchMedia('(prefers-color-scheme: dark)').matches) {
            setThemeState('dark');
          }
        }
      } catch {
        // Ignore errors in SSR or unsupported environments
      }
    }
  }, []);

  React.useEffect(() => {
    if (!mounted) return;

    const root = document.documentElement;
    root.classList.remove('light', 'dark');

    if (theme === 'system') {
      try {
        const systemTheme =
          typeof window !== 'undefined' &&
          window.matchMedia &&
          window.matchMedia('(prefers-color-scheme: dark)').matches
            ? 'dark'
            : 'light';
        root.classList.add(systemTheme);
      } catch {
        root.classList.add('light');
      }
    } else {
      root.classList.add(theme);
    }

    localStorage.setItem('theme', theme);
  }, [theme, mounted]);

  const setTheme = React.useCallback((newTheme: Theme) => {
    setThemeState(newTheme);
  }, []);

  return { theme, setTheme, mounted };
}
