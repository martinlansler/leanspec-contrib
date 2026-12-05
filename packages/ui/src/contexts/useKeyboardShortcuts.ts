import { createContext, useContext } from 'react';

/**
 * Context value for keyboard shortcuts help dialog state.
 */
export interface KeyboardShortcutsContextValue {
  /** Whether the keyboard shortcuts help dialog is visible */
  showHelp: boolean;
  /** Toggle the keyboard shortcuts help dialog */
  toggleHelp: () => void;
}

export const KeyboardShortcutsContext = createContext<KeyboardShortcutsContextValue | undefined>(
  undefined
);

/**
 * Hook to access keyboard shortcuts context.
 * Must be used within a KeyboardShortcutsProvider.
 */
export function useKeyboardShortcuts() {
  const context = useContext(KeyboardShortcutsContext);
  if (context === undefined) {
    throw new Error('useKeyboardShortcuts must be used within a KeyboardShortcutsProvider');
  }
  return context;
}
