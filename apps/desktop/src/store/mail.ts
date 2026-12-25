import { create } from "zustand";
import { api } from "../lib/api";
import type {
  Account,
  AccountInput,
  Attachment,
  FlagPatch,
  Folder,
  MailUpdatedEvent,
  Message,
  MessageBody,
  SyncStateEvent,
  UnreadSummary,
} from "../lib/types";

export type ListView = "folder" | "search";

export interface MailState {
  bootstrapped: boolean;
  accounts: Account[];
  folders: Folder[];
  messages: Message[];
  selectedAccountId: number | null;
  selectedFolderId: number | null;
  selectedMessageId: number | null;
  body: MessageBody | null;
  bodyLoading: boolean;
  bodyError: string | null;
  attachments: Attachment[];
  cidMap: Record<string, string>;
  threadMessages: Message[];
  activeThreadId: number | null;
  view: ListView;
  searchQuery: string;
  searchResults: Message[];
  searching: boolean;
  syncStates: Record<number, SyncStateEvent>;
  unreadCounts: Record<number, number>;
  totalUnread: number;
  error: string | null;

  bootstrap: () => Promise<void>;
  selectAccount: (accountId: number) => Promise<void>;
  selectFolder: (folderId: number) => Promise<void>;
  selectMessage: (messageId: number | null) => Promise<void>;
  refreshMessages: () => Promise<void>;
  runSearch: (query: string) => Promise<void>;
  clearSearch: () => void;
  updateFlags: (message: Message, patch: FlagPatch) => Promise<void>;
  toggleStar: (message: Message) => Promise<void>;
  setRead: (message: Message, read: boolean) => Promise<void>;
  addAccount: (input: AccountInput) => Promise<Account>;
  /** Browser OAuth sign-in (Gmail / Outlook); creates or refreshes the account. */
  addOAuthAccount: (provider: string) => Promise<Account>;
  /** Re-run the browser OAuth flow for an existing `oauth2` account. */
  reauthOAuth: (accountId: number) => Promise<Account>;
  removeAccount: (accountId: number) => Promise<void>;
  syncAccount: (accountId: number) => Promise<void>;
  setSyncState: (event: SyncStateEvent) => void;
  handleMailUpdated: (event: MailUpdatedEvent) => Promise<void>;
  refreshUnread: () => Promise<void>;
  applyUnreadSummary: (summary: UnreadSummary) => void;
  loadThreadMessages: (threadId: number | null) => Promise<void>;
  clearError: () => void;
}

function patchMessage(list: Message[], id: number, patch: Partial<Message>): Message[] {
  return list.map((item) => (item.id === id ? { ...item, ...patch } : item));
}

function roleOrder(role: string | null): number {
  const order = ["inbox", "sent", "drafts", "archive", "spam", "trash", "all"];
  const index = role ? order.indexOf(role) : -1;
  return index === -1 ? order.length : index;
}

/** Known roles first (inbox → sent → drafts → …), custom folders alphabetically. */
export function sortFolders(folders: Folder[]): Folder[] {
  return [...folders].sort(
    (a, b) => roleOrder(a.role) - roleOrder(b.role) || a.name.localeCompare(b.name),
  );
}

/** Messages currently shown in the list pane (folder view or search results). */
export function visibleMessages(
  state: Pick<MailState, "view" | "messages" | "searchResults">,
): Message[] {
  return state.view === "search" ? state.searchResults : state.messages;
}

const emptyReading: Pick<
  MailState,
  | "selectedMessageId"
  | "body"
  | "bodyError"
  | "attachments"
  | "cidMap"
  | "threadMessages"
  | "activeThreadId"
> = {
  selectedMessageId: null,
  body: null,
  bodyError: null,
  attachments: [],
  cidMap: {},
  threadMessages: [],
  activeThreadId: null,
};

// Generation tokens discard stale async responses when the user switches
// accounts, folders or searches faster than the backend can answer.
let selectionGeneration = 0;
let refreshGeneration = 0;
let searchGeneration = 0;
let threadGeneration = 0;

export const useMail = create<MailState>((set, get) => ({
  bootstrapped: false,
  accounts: [],
  folders: [],
  messages: [],
  selectedAccountId: null,
  selectedFolderId: null,
  selectedMessageId: null,
  body: null,
  bodyLoading: false,
  bodyError: null,
  attachments: [],
  cidMap: {},
  threadMessages: [],
  activeThreadId: null,
  view: "folder",
  searchQuery: "",
  searchResults: [],
  searching: false,
  syncStates: {},
  unreadCounts: {},
  totalUnread: 0,
  error: null,

  bootstrap: async () => {
    try {
      const accounts = await api.listAccounts();
      if (accounts.length === 0) {
        set({
          accounts: [],
          folders: [],
          messages: [],
          selectedAccountId: null,
          selectedFolderId: null,
          ...emptyReading,
          view: "folder",
          bootstrapped: true,
          error: null,
        });
        return;
      }
      const current = get().selectedAccountId;
      const accountId =
        current && accounts.some((account) => account.id === current)
          ? current
          : accounts[0].id;
      set({ accounts, bootstrapped: true, error: null });
      await get().selectAccount(accountId);
    } catch (err) {
      set({ bootstrapped: true, error: String(err) });
    }
  },

  selectAccount: async (accountId) => {
    const gen = ++selectionGeneration;
    ++refreshGeneration;
    ++searchGeneration;
    set({
      selectedAccountId: accountId,
      ...emptyReading,
      view: "folder",
      searchQuery: "",
      searchResults: [],
    });
    try {
      const folders = sortFolders(await api.listFolders(accountId));
      if (gen !== selectionGeneration) return;
      const preferred =
        folders.find((folder) => folder.role === "inbox" && folder.selectable) ??
        folders.find((folder) => folder.selectable) ??
        null;
      set({ folders });
      if (preferred) {
        await get().selectFolder(preferred.id);
      } else {
        set({ selectedFolderId: null, messages: [] });
        void get().refreshUnread();
      }
    } catch (err) {
      if (gen !== selectionGeneration) return;
      set({ error: String(err), folders: [], selectedFolderId: null, messages: [] });
    }
  },

  selectFolder: async (folderId) => {
    ++selectionGeneration;
    ++searchGeneration;
    set({
      selectedFolderId: folderId,
      view: "folder",
      searchQuery: "",
      searchResults: [],
      ...emptyReading,
    });
    await get().refreshMessages();
  },

  refreshMessages: async () => {
    const gen = ++refreshGeneration;
    const { selectedFolderId, view, searchQuery, selectedAccountId } = get();
    try {
      if (view === "search") {
        const results = await api.searchMessages(
          searchQuery,
          selectedAccountId,
          null,
          200,
        );
        if (gen !== refreshGeneration) return;
        set({ searchResults: results });
        return;
      }
      if (selectedFolderId == null) return;
      const messages = await api.listMessages(selectedFolderId, 200, 0);
      if (gen !== refreshGeneration) return;
      set({ messages });
      void get().refreshUnread();
    } catch (err) {
      if (gen !== refreshGeneration) return;
      set({ error: String(err) });
    }
  },

  selectMessage: async (messageId) => {
    if (messageId == null) {
      set({ ...emptyReading, bodyLoading: false });
      return;
    }
    const message =
      visibleMessages(get()).find((item) => item.id === messageId) ??
      get().threadMessages.find((item) => item.id === messageId) ??
      null;
    void get().loadThreadMessages(message?.threadId ?? null);
    set({
      selectedMessageId: messageId,
      body: null,
      bodyError: null,
      attachments: [],
      cidMap: {},
      bodyLoading: true,
    });
    try {
      const body = await api.getMessageBody(messageId);
      const attachments = await api.listAttachments(messageId);
      const cidMap: Record<string, string> = {};
      for (const attachment of attachments) {
        if (!attachment.contentId) continue;
        try {
          const data = await api.getAttachmentData(messageId, attachment.id);
          if (data) {
            cidMap[attachment.contentId] = `data:${data.contentType};base64,${data.dataBase64}`;
          }
        } catch {
          // Inline image unavailable; the reading pane shows a placeholder.
        }
      }
      if (get().selectedMessageId !== messageId) return;
      set({ body, attachments, cidMap, bodyLoading: false });
      if (message && !message.isRead) {
        void get().setRead(message, true);
      }
    } catch (err) {
      if (get().selectedMessageId !== messageId) return;
      set({ bodyLoading: false, bodyError: String(err) });
    }
  },

  runSearch: async (query) => {
    const trimmed = query.trim();
    if (trimmed === "") {
      get().clearSearch();
      return;
    }
    const gen = ++searchGeneration;
    ++refreshGeneration;
    set({ view: "search", searchQuery: trimmed, searching: true });
    try {
      const results = await api.searchMessages(
        trimmed,
        get().selectedAccountId,
        null,
        200,
      );
      if (gen !== searchGeneration) return;
      set({ searchResults: results, searching: false });
    } catch (err) {
      if (gen !== searchGeneration) return;
      set({ searching: false, error: String(err) });
    }
  },

  clearSearch: () => {
    ++searchGeneration;
    ++refreshGeneration;
    set({ view: "folder", searchQuery: "", searchResults: [], searching: false });
  },

  updateFlags: async (message, patch) => {
    const apply = (list: Message[]) =>
      patchMessage(list, message.id, patch as Partial<Message>);
    set((state) => ({
      messages: apply(state.messages),
      searchResults: apply(state.searchResults),
    }));
    try {
      await api.setMessageFlags(message.id, patch);
      void get().refreshUnread();
    } catch (err) {
      set({ error: String(err) });
      void get().refreshMessages();
    }
  },

  toggleStar: async (message) => {
    await get().updateFlags(message, { isStarred: !message.isStarred });
  },

  setRead: async (message, read) => {
    await get().updateFlags(message, { isRead: read });
  },

  addAccount: async (input) => {
    const account = await api.addAccount(input);
    set((state) => ({
      accounts: state.accounts.some((item) => item.id === account.id)
        ? state.accounts.map((item) => (item.id === account.id ? account : item))
        : [...state.accounts, account],
    }));
    await get().selectAccount(account.id);
    return account;
  },

  addOAuthAccount: async (provider) => {
    const account = await api.startOAuthLogin(provider);
    set((state) => ({
      accounts: state.accounts.some((item) => item.id === account.id)
        ? state.accounts.map((item) => (item.id === account.id ? account : item))
        : [...state.accounts, account],
    }));
    await get().selectAccount(account.id);
    return account;
  },

  reauthOAuth: async (accountId) => {
    const account = await api.reauthOAuth(accountId);
    set((state) => ({
      accounts: state.accounts.map((item) => (item.id === account.id ? account : item)),
    }));
    return account;
  },

  removeAccount: async (accountId) => {
    await api.removeAccount(accountId);
    const accounts = get().accounts.filter((item) => item.id !== accountId);
    set({ accounts });
    if (get().selectedAccountId === accountId) {
      set({
        selectedAccountId: null,
        folders: [],
        messages: [],
        selectedFolderId: null,
        ...emptyReading,
      });
      if (accounts.length > 0) {
        await get().selectAccount(accounts[0].id);
      } else {
        set({ unreadCounts: {}, totalUnread: 0 });
      }
    }
    void get().refreshUnread();
  },

  syncAccount: async (accountId) => {
    try {
      await api.syncAccount(accountId);
    } catch (err) {
      set({ error: String(err) });
    }
  },

  setSyncState: (event) => {
    set((state) => ({
      syncStates: { ...state.syncStates, [event.accountId]: event },
    }));
  },

  handleMailUpdated: async (event) => {
    if (event.folderId === get().selectedFolderId && get().view === "folder") {
      await get().refreshMessages();
    }
    void get().refreshUnread();
  },

  refreshUnread: async () => {
    try {
      const folders = await api.unreadCounts();
      const unreadCounts: Record<number, number> = {};
      let totalUnread = 0;
      for (const folder of folders) {
        unreadCounts[folder.folderId] = folder.unread;
        totalUnread += folder.unread;
      }
      set({ unreadCounts, totalUnread });
    } catch {
      // Unread badges are best-effort; never surface an error banner for them.
    }
  },

  applyUnreadSummary: (summary) => {
    const unreadCounts: Record<number, number> = {};
    for (const folder of summary.folders) {
      unreadCounts[folder.folderId] = folder.unread;
    }
    set({ unreadCounts, totalUnread: summary.total });
  },

  loadThreadMessages: async (threadId) => {
    if (threadId == null) {
      ++threadGeneration;
      set({ activeThreadId: null, threadMessages: [] });
      return;
    }
    const gen = ++threadGeneration;
    set({ activeThreadId: threadId, threadMessages: [] });
    try {
      const items = await api.listThreadMessages(threadId);
      if (gen !== threadGeneration || get().activeThreadId !== threadId) return;
      set({ threadMessages: items });
    } catch {
      // Keep the list-local conversation as a fallback.
    }
  },

  clearError: () => set({ error: null }),
}));
