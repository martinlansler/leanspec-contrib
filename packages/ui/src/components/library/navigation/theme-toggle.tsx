/**
 * Theme Toggle component
 * Switches between light and dark themes
 * Framework-agnostic - no dependency on next-themes
 */

import { Moon, Sun } from 'lucide-react';
import { Button } from '../ui/button';
import { cn } from '@/lib/utils';

import type { Theme } from './use-theme';

export type { Theme };

export interface ThemeToggleProps {
  /** Current theme */
  theme?: Theme;
  /** Callback when theme changes */
  onThemeChange?: (theme: Theme) => void;
  /** Additional CSS classes */
  className?: string;
  /** Size variant */
  size?: 'default' | 'sm' | 'lg' | 'icon';
}

export function ThemeToggle({
  theme = 'light',
  onThemeChange,
  className,
  size = 'icon',
}: ThemeToggleProps) {
  const isDark = theme === 'dark';

  const toggleTheme = () => {
    const newTheme = isDark ? 'light' : 'dark';
    onThemeChange?.(newTheme);
  };

  return (
    <Button
      variant="ghost"
      size={size}
      onClick={toggleTheme}
      className={cn('relative', className)}
      aria-label={`Switch to ${isDark ? 'light' : 'dark'} theme`}
    >
      <Sun
        className={cn(
          'h-5 w-5 transition-all',
          isDark ? '-rotate-90 scale-0' : 'rotate-0 scale-100'
        )}
      />
      <Moon
        className={cn(
          'absolute h-5 w-5 transition-all',
          isDark ? 'rotate-0 scale-100' : 'rotate-90 scale-0'
        )}
      />
    </Button>
  );
}
