import { createContext, useContext } from 'react';
import type { ChatThread } from '../lib/chat-api';

export interface ChatContextType {
  isOpen: boolean;
  sidebarWidth: number;
  activeConversationId: string | null;
  conversations: ChatThread[];
  showHistory: boolean;

  toggleSidebar: () => void;
  setSidebarWidth: (width: number) => void;
  selectConversation: (id: string | null) => void;
  createConversation: () => Promise<void>;
  deleteConversation: (id: string) => Promise<void>;
  toggleHistory: () => void;
  refreshConversations: () => Promise<void>;

  // Legacy support
  isChatOpen: boolean;
  openChat: () => void;
  closeChat: () => void;
  toggleChat: () => void;
}

export const ChatContext = createContext<ChatContextType | undefined>(undefined);

export function useChat() {
  const context = useContext(ChatContext);
  if (!context) {
    throw new Error('useChat must be used within a ChatProvider');
  }
  return context;
}
