import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AccountWizard } from "./components/AccountWizard";
import { CommandPalette } from "./components/CommandPalette";
import { Emblem } from "./components/Emblem";
import { Icon } from "./components/icons";
import { COMPACT_ROW_HEIGHT, MESSAGE_ROW_HEIGHT, MessageList } from "./components/MessageList";
import { ReadingPane } from "./components/ReadingPane";
import { SettingsDialog } from "./components/SettingsDialog";
import { Sidebar } from "./components/Sidebar";
import { createTranslator, resolveLocale } from "./i18n";
import { api, isTauri } from "./lib/api";
import {
  createNewDraft,
  createReplyDraft,
  type ComposeAttachmentDraft,
  type ReplyMode,
} from "./lib/compose";
import { findThread, groupThreads } from "./lib/threads";
import type { OutgoingInput, SavedSearch } from "./lib/types";
import { useCompose } from "./store/compose";
import { useFeatures } from "./store/features";
import { useShortcuts } from "./store/shortcuts";
import { useMail, visibleMessages } from "./store/mail";
import { useSettings } from "./store/settings";
import { useUi } from "./store/ui";

// The rich-text editor (TipTap / ProseMirror) is split out of the initial
// bundle and only fetched the first time the user opens the composer.
const ComposeDialog = lazy(() =>
  import("./components/ComposeDialog").then((module) => ({
    default: module.ComposeDialog,
  })),
);

export default function App() {
  const language = useUi((state) => state.language);
  const setLanguage = useUi((state) => state.setLanguage);
  const locale = useMemo(() => resolveLocale(language), [language]);
  const t = useMemo(() => createTranslator(locale), [locale]);

  const { settings, load, setCloseToTray, setAppearance, quit } = useSettings();
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [wizardOpen, setWizardOpen] = useState(false);
  const [commandOpen, setCommandOpen] = useState(false);
  const [savedSearches, setSavedSearches] = useState<SavedSearch[]>([]);
  const [activeSavedSearchId, setActiveSavedSearchId] = useState<number | null>(null);
  const [savingSearch, setSavingSearch] = useState(false);
  const [searchName, setSearchName] = useState("");
  const [undoBanner, setUndoBanner] = useState<{
    id: number;
    seconds: number;
    notice?: string;
  } | null>(null);
  const [searchInput, setSearchInput] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);

  const accounts = useMail((state) => state.accounts);
  const bootstrapped = useMail((state) => state.bootstrapped);
  const folders = useMail((state) => state.folders);
  const messages = useMail((state) => state.messages);
  const searchResults = useMail((state) => state.searchResults);
  const view = useMail((state) => state.view);
  const searching = useMail((state) => state.searching);
  const searchQuery = useMail((state) => state.searchQuery);
  const selectedAccountId = useMail((state) => state.selectedAccountId);
  const selectedFolderId = useMail((state) => state.selectedFolderId);
  const selectedMessageId = useMail((state) => state.selectedMessageId);
  const body = useMail((state) => state.body);
  const bodyLoading = useMail((state) => state.bodyLoading);
  const bodyError = useMail((state) => state.bodyError);
  const attachments = useMail((state) => state.attachments);
  const cidMap = useMail((state) => state.cidMap);
  const threadMessages = useMail((state) => state.threadMessages);
  const syncStates = useMail((state) => state.syncStates);
  const unreadCounts = useMail((state) => state.unreadCounts);
  const totalUnread = useMail((state) => state.totalUnread);
  const applyUnreadSummary = useMail((state) => state.applyUnreadSummary);
  const error = useMail((state) => state.error);
  const bootstrap = useMail((state) => state.bootstrap);
  const selectAccount = useMail((state) => state.selectAccount);
  const selectFolder = useMail((state) => state.selectFolder);
  const selectMessage = useMail((state) => state.selectMessage);
  const runSearch = useMail((state) => state.runSearch);
  const clearSearch = useMail((state) => state.clearSearch);
  const toggleStar = useMail((state) => state.toggleStar);
  const setRead = useMail((state) => state.setRead);
  const addAccount = useMail((state) => state.addAccount);
  const addOAuthAccount = useMail((state) => state.addOAuthAccount);
  const reauthOAuth = useMail((state) => state.reauthOAuth);
  const removeAccount = useMail((state) => state.removeAccount);
  const syncAccount = useMail((state) => state.syncAccount);
  const setSyncState = useMail((state) => state.setSyncState);
  const handleMailUpdated = useMail((state) => state.handleMailUpdated);
  const refreshMessages = useMail((state) => state.refreshMessages);
  const clearError = useMail((state) => state.clearError);

  const features = useFeatures((state) => state.flags);
  const threading = features.threading;
  const loadFeatures = useFeatures((state) => state.load);
  const loadShortcuts = useShortcuts((state) => state.load);
  const composeDraft = useCompose((state) => state.draft);
  const openCompose = useCompose((state) => state.open);
  const closeCompose = useCompose((state) => state.close);

  const listMessages = useMemo(
    () => (view === "search" ? searchResults : messages),
    [view, searchResults, messages],
  );
  const threads = useMemo(() => groupThreads(listMessages), [listMessages]);
  const activeThread = useMemo(
    () => findThread(threads, selectedMessageId),
    [threads, selectedMessageId],
  );
  const selectedMessage = useMemo(
    () =>
      listMessages.find((message) => message.id === selectedMessageId) ??
      threadMessages.find((message) => message.id === selectedMessageId) ??
      null,
    [listMessages, threadMessages, selectedMessageId],
  );

  const runNamedSearch = async (query: string, name: string, id: number | null = null) => {
    setSearchInput(name);
    setActiveSavedSearchId(id);
    await runSearch(query);
  };

  const saveCurrentSearch = async () => {
    const trimmed = searchName.trim() || searchInput.trim();
    if (!trimmed || !searchQuery) return;
    try {
      const created = await api.addSavedSearch(trimmed, searchQuery);
      setSavedSearches((list) => [...list, created]);
      setActiveSavedSearchId(created.id);
      setSavingSearch(false);
      setSearchName("");
    } catch {
      // Ignore storage errors; the search itself still works.
    }
  };

  const deleteSavedSearch = async (id: number) => {
    try {
      await api.deleteSavedSearch(id);
      setSavedSearches((list) => list.filter((item) => item.id !== id));
      if (activeSavedSearchId === id) setActiveSavedSearchId(null);
    } catch {
      // Ignore storage errors.
    }
  };

  const openNewCompose = () => {
    const accountId = selectedAccountId ?? accounts[0]?.id;
    if (accountId == null) return;
    openCompose(createNewDraft(accountId));
  };

  const openReplyCompose = async (mode: ReplyMode) => {
    if (!selectedMessage) return;
    const account =
      accounts.find((item) => item.id === selectedMessage.accountId) ??
      accounts.find((item) => item.id === selectedAccountId);
    if (!account) return;
    const carried: ComposeAttachmentDraft[] = [];
    for (const attachment of attachments) {
      if (attachment.isInline) continue;
      try {
        const data = await api.getAttachmentData(
          selectedMessage.id,
          attachment.id,
        );
        if (!data || !data.dataBase64) continue;
        carried.push({
          id: `orig-${attachment.id}`,
          filename: attachment.filename,
          contentType: attachment.contentType || data.contentType,
          size: attachment.size,
          dataBase64: data.dataBase64,
        });
      } catch {
        // Skip attachments whose bytes cannot be read.
      }
    }
    openCompose(
      createReplyDraft({
        mode,
        account,
        message: selectedMessage,
        body,
        attachments: carried,
        locale,
      }),
    );
  };

  const handleComposeSend = async (input: OutgoingInput, undoSeconds: number) => {
    const result = await api.sendMessage(input, undoSeconds);
    closeCompose();
    if (result.queuedId != null && result.undoSeconds > 0) {
      setUndoBanner({ id: result.queuedId, seconds: result.undoSeconds });
    } else {
      void refreshMessages();
    }
  };

  useEffect(() => {
    if (!undoBanner || undoBanner.notice) return undefined;
    const timer = window.setTimeout(() => {
      setUndoBanner(null);
      void refreshMessages();
    }, undoBanner.seconds * 1000);
    return () => window.clearTimeout(timer);
  }, [undoBanner, refreshMessages]);

  const cancelUndoSend = async () => {
    if (!undoBanner) return;
    try {
      const ok = await api.cancelPendingSend(undoBanner.id);
      setUndoBanner({
        ...undoBanner,
        notice: ok ? t("compose.undoDone") : t("compose.undoFailed"),
      });
    } catch {
      setUndoBanner({ ...undoBanner, notice: t("compose.undoFailed") });
    }
  };

  const handleComposeSaveDraft = async (input: OutgoingInput) => {
    await api.saveDraft(input);
    void refreshMessages();
  };

  useEffect(() => {
    document.documentElement.lang = locale;
    void api.setUiLanguage(locale);
  }, [locale]);

  useEffect(() => {
    document.title = totalUnread > 0 ? `Senara Mail (${totalUnread})` : "Senara Mail";
  }, [totalUnread]);

  useEffect(() => {
    void load();
    void loadFeatures();
    void loadShortcuts();
    void bootstrap();
  }, [load, loadFeatures, loadShortcuts, bootstrap]);

  useEffect(() => {
    if (!isTauri) return;
    void api.listSavedSearches().then(setSavedSearches).catch(() => undefined);
  }, [isTauri]);

  // Backend events (Tauri only; no-ops in browser preview).
  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const register = (promise: Promise<() => void>) => {
      void promise.then((fn) => {
        if (disposed) fn();
        else unlisteners.push(fn);
      });
    };
    if (isTauri) {
      register(
        listen<string>("senara://navigate", (event) => {
          if (event.payload === "settings") setSettingsOpen(true);
        }),
      );
    }
    register(
      api.onSyncState((event) => {
        setSyncState(event);
        if (event.state === "idle") void refreshMessages();
      }),
    );
    register(
      api.onMailUpdated((event) => {
        void handleMailUpdated(event);
      }),
    );
    register(
      api.onUnreadChanged((summary) => {
        applyUnreadSummary(summary);
      }),
    );
    return () => {
      disposed = true;
      for (const fn of unlisteners) fn();
    };
  }, [setSyncState, handleMailUpdated, refreshMessages, applyUnreadSummary]);

  // Keyboard shortcuts: Gmail-style single keys, disabled while typing.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const mod = event.ctrlKey || event.metaKey;
      if (mod && event.key.toLowerCase() === "q") {
        event.preventDefault();
        void quit();
        return;
      }
      if (mod && event.key.toLowerCase() === "k" && features.commandPalette) {
        event.preventDefault();
        setCommandOpen(true);
        return;
      }
      if (composeDraft || commandOpen) return;
      if (event.key === "Escape") {
        if (commandOpen) {
          setCommandOpen(false);
          return;
        }
        if (settingsOpen || wizardOpen) {
          setSettingsOpen(false);
          setWizardOpen(false);
          return;
        }
        if (view === "search") {
          setSearchInput("");
          clearSearch();
          return;
        }
        if (selectedMessageId != null) {
          void selectMessage(null);
        }
        return;
      }
      const target = event.target as HTMLElement | null;
      const typing = Boolean(
        target &&
          (target.tagName === "INPUT" ||
            target.tagName === "TEXTAREA" ||
            target.tagName === "SELECT" ||
            target.isContentEditable),
      );
      if (typing || settingsOpen || wizardOpen) return;

      const action = useShortcuts.getState().actionForKey(event.key);
      if (action === "compose") {
        event.preventDefault();
        openNewCompose();
        return;
      }
      if (action === "reply" && selectedMessage) {
        event.preventDefault();
        void openReplyCompose("reply");
        return;
      }
      if (action === "replyAll" && selectedMessage) {
        event.preventDefault();
        void openReplyCompose("replyAll");
        return;
      }
      if (action === "forward" && selectedMessage) {
        event.preventDefault();
        void openReplyCompose("forward");
        return;
      }
      if (action === "search") {
        event.preventDefault();
        searchRef.current?.focus();
        return;
      }
      if (action === "next" || action === "prev") {
        event.preventDefault();
        const all = visibleMessages(useMail.getState());
        const list = useFeatures.getState().flags.threading
          ? groupThreads(all)
          : all.map((message) => ({
              key: `message:${message.id}`,
              subject: message.subject,
              messages: [message],
              latest: message,
              count: 1,
              unreadCount: message.isRead ? 0 : 1,
              hasStarred: message.isStarred,
              hasAttachments: message.hasAttachments,
              participants: [],
            }));
        if (list.length === 0) return;
        const currentIndex = list.findIndex((thread) =>
          thread.messages.some((item) => item.id === selectedMessageId),
        );
        let nextIndex: number;
        if (currentIndex === -1) {
          nextIndex = action === "next" ? 0 : list.length - 1;
        } else {
          nextIndex =
            action === "next"
              ? Math.min(list.length - 1, currentIndex + 1)
              : Math.max(0, currentIndex - 1);
        }
        const next = list[nextIndex];
        if (next) void selectMessage(next.latest.id);
        return;
      }
      if (action === "star" && selectedMessage) {
        event.preventDefault();
        void toggleStar(selectedMessage);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    clearSearch,
    composeDraft,
    commandOpen,
    setCommandOpen,
    features.commandPalette,
    openNewCompose,
    openReplyCompose,
    quit,
    selectMessage,
    selectedMessage,
    selectedMessageId,
    settingsOpen,
    toggleStar,
    view,
    wizardOpen,
  ]);

  const dialogs = (
    <>
      <SettingsDialog
        open={settingsOpen}
        closeToTray={settings.closeToTray}
        language={language}
        accounts={accounts}
        folders={folders}
        t={t}
        onClose={() => setSettingsOpen(false)}
        onToggleCloseToTray={(enabled) => void setCloseToTray(enabled)}
        density={settings.density}
        readingWidth={settings.readingWidth}
        onSetAppearance={(density, width) => void setAppearance(density, width)}
        onChangeLanguage={setLanguage}
        onRemoveAccount={(id) => void removeAccount(id)}
        onReauthAccount={reauthOAuth}
        onQuit={() => void quit()}
      />
      <AccountWizard
        open={wizardOpen}
        t={t}
        locale={locale}
        onClose={() => setWizardOpen(false)}
        onSubmit={addAccount}
        onOAuthLogin={addOAuthAccount}
      />
      {composeDraft && (
        <Suspense fallback={null}>
          <ComposeDialog
            key={composeDraft.key}
            t={t}
            locale={locale}
            draft={composeDraft}
            accounts={accounts}
            onClose={closeCompose}
            onSend={handleComposeSend}
            onSaveDraft={handleComposeSaveDraft}
          />
        </Suspense>
      )}
      {features.commandPalette && (
        <CommandPalette
          open={commandOpen}
          t={t}
          folders={folders}
          savedSearches={savedSearches}
          onClose={() => setCommandOpen(false)}
          onCompose={openNewCompose}
          onRefresh={() => {
            if (selectedAccountId != null) void syncAccount(selectedAccountId);
          }}
          onSettings={() => setSettingsOpen(true)}
          onSelectFolder={(id) => void selectFolder(id)}
          onRunSearch={(query, name) => void runNamedSearch(query, name)}
        />
      )}
      {undoBanner && (
        <div
          role="status"
          className="fixed right-4 bottom-4 z-40 flex items-center gap-3 rounded-sm border border-line-strong bg-paper-0 px-3.5 py-2 text-[12px] text-ink-900 shadow-[0_12px_30px_-12px_rgba(30,28,25,0.35)]"
        >
          <span>{undoBanner.notice ?? `${t("compose.undoSent")} · ${undoBanner.seconds}s`}</span>
          {!undoBanner.notice && (
            <button
              type="button"
              onClick={() => void cancelUndoSend()}
              className="rounded-sm border border-brass-600 px-2 py-0.5 text-brass-700 transition-colors hover:bg-brass-100"
            >
              {t("compose.undo")}
            </button>
          )}
          <button
            type="button"
            aria-label={t("compose.close")}
            onClick={() => setUndoBanner(null)}
            className="text-ink-400 hover:text-ink-900"
          >
            <Icon name="close" size={11} />
          </button>
        </div>
      )}
      {error && (
        <div
          role="alert"
          className="fixed right-4 top-4 z-40 flex max-w-[420px] items-start gap-3 rounded-sm border border-danger-600/40 bg-paper-0 px-3 py-2 text-[12px] text-danger-600 shadow-[0_12px_30px_-12px_rgba(30,28,25,0.35)]"
        >
          <span className="min-w-0 break-words">{error}</span>
          <button
            type="button"
            onClick={clearError}
            aria-label={t("settings.close")}
            className="shrink-0 rounded-sm p-0.5 hover:bg-paper-2"
          >
            <Icon name="close" size={12} />
          </button>
        </div>
      )}
    </>
  );

  if (!bootstrapped) {
    return (
      <div className="paper-grain flex h-full items-center justify-center text-[13px] text-ink-400">
        {t("reading.loading")}
      </div>
    );
  }

  // First run: no account yet.
  if (accounts.length === 0) {
    return (
      <div className="paper-grain flex h-full flex-col">
        <main className="flex flex-1 flex-col items-center justify-center px-12 text-center">
          <div className="rounded-[6px] border border-line bg-paper-0/72 px-14 py-14 shadow-[0_1px_0_rgba(30,28,25,0.04)] backdrop-blur-[2px]">
            <Emblem size={92} className="mx-auto text-ink-900" />
            <h1 className="mt-6 font-display text-[42px] leading-tight font-normal text-ink-900">
              {t("home.headline")}
            </h1>
            <p className="mx-auto mt-4 max-w-[30em] font-body text-[17px] leading-relaxed text-ink-600">
              {t("home.lede")}
            </p>
            <button
              type="button"
              onClick={() => setWizardOpen(true)}
              className="mt-7 inline-flex items-center gap-2 rounded-sm border border-brass-600 bg-brass-600 px-5 py-2.5 text-[13px] tracking-wide text-paper-0 transition-colors hover:bg-brass-700"
            >
              <Icon name="plus" size={15} />
              {t("home.addFirst")}
            </button>
          </div>
        </main>
        <footer className="flex items-center justify-between border-t border-line/80 px-6 py-2.5 text-[11px] tracking-wide text-ink-300">
          <span>
            Senara Mail · {t("brand.version")} {__APP_VERSION__}
          </span>
          <span>{t("app.footerRight")}</span>
        </footer>
        {dialogs}
      </div>
    );
  }

  const emptyText =
    view === "search"
      ? searching
        ? t("list.searching")
        : t("list.searchEmpty")
      : selectedFolderId == null
        ? t("list.selectFolder")
        : t("list.empty");

  return (
    <div className="grid h-full min-h-0 grid-cols-[236px_minmax(320px,420px)_1fr] bg-paper-0 text-[13px] text-ink-900">
      <Sidebar
        t={t}
        accounts={accounts}
        selectedAccountId={selectedAccountId}
        folders={folders}
        selectedFolderId={selectedFolderId}
        syncStates={syncStates}
        unreadCounts={unreadCounts}
        savedSearches={features.savedSearches ? savedSearches : []}
        activeSavedSearchId={activeSavedSearchId}
        onSelectSavedSearch={(search) =>
          void runNamedSearch(search.query, search.name, search.id)
        }
        onDeleteSavedSearch={(id) => void deleteSavedSearch(id)}
        onSelectAccount={(id) => void selectAccount(id)}
        onSelectFolder={(id) => void selectFolder(id)}
        onCompose={openNewCompose}
        onAddAccount={() => setWizardOpen(true)}
        onRefresh={() => {
          if (selectedAccountId != null) void syncAccount(selectedAccountId);
        }}
        onOpenSettings={() => setSettingsOpen(true)}
      />

      <section className="flex min-h-0 min-w-0 flex-col border-r border-line bg-paper-1/40">
        <div className="flex items-center gap-2 border-b border-line px-4 py-3">
          <div className="relative min-w-0 flex-1">
            <Icon
              name="search"
              size={14}
              className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-ink-400"
            />
            <input
              ref={searchRef}
              value={searchInput}
              onChange={(event) => setSearchInput(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") void runSearch(searchInput);
              }}
              placeholder={t("list.searchPlaceholder")}
              aria-label={t("list.searchPlaceholder")}
              title={t("list.searchSyntax")}
              className="w-full rounded-sm border border-line bg-paper-0 py-1.5 pr-2.5 pl-8 text-[12.5px] text-ink-900 outline-none transition-colors placeholder:text-ink-300 focus:border-brass-600"
            />
          </div>
          {view === "search" && (
            <span className="flex shrink-0 items-center gap-1">
              {features.savedSearches && (
                <button
                  type="button"
                  onClick={() => setSavingSearch((value) => !value)}
                  title={t("list.saveSearch")}
                  className="rounded-sm px-1.5 py-1 text-[11px] text-ink-600 transition-colors hover:text-brass-700"
                >
                  + {t("list.saveSearch")}
                </button>
              )}
              <button
                type="button"
                onClick={() => {
                  setSearchInput("");
                  setActiveSavedSearchId(null);
                  clearSearch();
                }}
                className="rounded-sm px-2 py-1 text-[11px] text-ink-600 transition-colors hover:text-ink-900"
              >
                {t("list.clearSearch")}
              </button>
            </span>
          )}
        </div>

        {view === "search" && savingSearch && features.savedSearches && (
          <div className="flex items-center gap-2 border-b border-line bg-paper-1/60 px-4 py-1.5">
            <input
              value={searchName}
              onChange={(event) => setSearchName(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") void saveCurrentSearch();
              }}
              placeholder={t("list.saveSearchPrompt")}
              aria-label={t("list.saveSearchPrompt")}
              className="min-w-0 flex-1 rounded-sm border border-line bg-paper-0 px-2 py-1 text-[11.5px] outline-none focus:border-brass-600"
            />
            <button
              type="button"
              onClick={() => void saveCurrentSearch()}
              className="rounded-sm border border-brass-600 bg-brass-600 px-2 py-1 text-[11px] text-paper-0"
            >
              {t("rules.save")}
            </button>
          </div>
        )}
        {view === "search" && (
          <div className="flex items-center justify-between gap-3 border-b border-line px-4 py-1.5 text-[11px] text-ink-400">
            <span className="shrink-0">
              {t("list.searchResults")} · {searchResults.length}
            </span>
            <span className="min-w-0 truncate">{searchQuery}</span>
          </div>
        )}

        <MessageList
          t={t}
          locale={locale}
          messages={listMessages}
          threading={threading}
          rowHeight={settings.density === "compact" ? COMPACT_ROW_HEIGHT : MESSAGE_ROW_HEIGHT}
          selectedMessageId={selectedMessageId}
          loading={searching}
          emptyText={emptyText}
          onSelect={(id) => void selectMessage(id)}
          onToggleStar={(message) => void toggleStar(message)}
        />
      </section>

      <div
        className={
          settings.readingWidth === "full"
            ? "flex min-h-0 min-w-0 flex-1"
            : settings.readingWidth === "wide"
              ? "mx-auto flex min-h-0 w-full max-w-[1080px] flex-1"
              : "mx-auto flex min-h-0 w-full max-w-[760px] flex-1"
        }
      >
      <ReadingPane
        t={t}
        locale={locale}
        message={selectedMessage}
        body={body}
        loading={bodyLoading}
        error={bodyError}
        attachments={attachments}
        cidMap={cidMap}
        threadMessages={
          threading
            ? threadMessages.length > 0
              ? threadMessages
              : (activeThread?.messages ?? [])
            : []
        }
        onSelectThreadMessage={(messageId) => void selectMessage(messageId)}
        onToggleStar={(message) => void toggleStar(message)}
        onSetRead={(message, read) => void setRead(message, read)}
        onReply={() => void openReplyCompose("reply")}
        onReplyAll={() => void openReplyCompose("replyAll")}
        onForward={() => void openReplyCompose("forward")}
        onOpenExternal={(url) => void api.openExternal(url)}
        onRetry={() => {
          if (selectedMessageId != null) void selectMessage(selectedMessageId);
        }}
      />
      </div>

      {dialogs}
    </div>
  );
}
