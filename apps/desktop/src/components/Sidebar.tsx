import type { MessageKey, Translator } from "../i18n";
import type { Account, Folder, SavedSearch, SyncPhase, SyncStateEvent } from "../lib/types";
import { Emblem } from "./Emblem";
import { Icon, type IconName } from "./icons";

const ROLE_ICON: Record<string, IconName> = {
  inbox: "inbox",
  sent: "sent",
  drafts: "drafts",
  archive: "archive",
  spam: "spam",
  trash: "trash",
  all: "all",
};

const ROLE_KEY: Record<string, MessageKey> = {
  inbox: "nav.inbox",
  sent: "nav.sent",
  drafts: "nav.drafts",
  archive: "nav.archive",
  spam: "nav.spam",
  trash: "nav.trash",
  all: "nav.all",
};

const SYNC_KEY: Record<SyncPhase | "never", MessageKey> = {
  connecting: "sync.connecting",
  syncing: "sync.syncing",
  idle: "sync.idle",
  offline: "sync.offline",
  error: "sync.error",
  stopped: "sync.stopped",
  never: "sync.never",
};

const SYNC_DOT: Record<SyncPhase | "never", string> = {
  connecting: "bg-brass-300",
  syncing: "bg-brass-600",
  idle: "bg-brass-600",
  offline: "bg-danger-600",
  error: "bg-danger-600",
  stopped: "bg-ink-300",
  never: "bg-ink-300",
};

interface SidebarProps {
  t: Translator;
  accounts: Account[];
  selectedAccountId: number | null;
  folders: Folder[];
  selectedFolderId: number | null;
  syncStates: Record<number, SyncStateEvent>;
  unreadCounts: Record<number, number>;
  savedSearches?: SavedSearch[];
  activeSavedSearchId?: number | null;
  onSelectSavedSearch?: (search: SavedSearch) => void;
  onDeleteSavedSearch?: (id: number) => void;
  onSelectAccount: (accountId: number) => void;
  onSelectFolder: (folderId: number) => void;
  onCompose: () => void;
  onAddAccount: () => void;
  onRefresh: () => void;
  onOpenSettings: () => void;
}

export function Sidebar({
  t,
  accounts,
  selectedAccountId,
  folders,
  selectedFolderId,
  syncStates,
  unreadCounts,
  savedSearches = [],
  activeSavedSearchId = null,
  onSelectSavedSearch,
  onDeleteSavedSearch,
  onSelectAccount,
  onSelectFolder,
  onCompose,
  onAddAccount,
  onRefresh,
  onOpenSettings,
}: SidebarProps) {
  const syncEvent = selectedAccountId != null ? syncStates[selectedAccountId] : undefined;
  const phase: SyncPhase | "never" = syncEvent?.state ?? "never";

  return (
    <aside className="flex min-h-0 flex-col border-r border-line bg-paper-2/50">
      <div className="flex items-center gap-3 border-b border-line px-5 py-4">
        <Emblem size={32} className="text-ink-900" />
        <div className="leading-tight">
          <div className="font-display text-[21px] tracking-wide">
            {t("brand.name")}
            <span className="ml-1 font-body text-ink-600 italic">{t("brand.product")}</span>
          </div>
          <div className="mt-0.5 text-[10.5px] tracking-wide text-ink-400">
            {t("brand.tagline")}
          </div>
        </div>
      </div>

      <div className="border-b border-line px-3 py-3">
        <button
          type="button"
          onClick={onCompose}
          title={`${t("compose.titleNew")} (c)`}
          className="flex w-full items-center justify-center gap-2 rounded-sm border border-brass-600 bg-brass-600 px-3 py-2 text-[12.5px] tracking-wide text-paper-0 transition-colors hover:bg-brass-700"
        >
          <Icon name="plus" size={14} />
          {t("compose.titleNew")}
        </button>
      </div>

      <div className="border-b border-line px-3 py-3">
        <div className="px-2 pb-1.5 text-[10px] tracking-[0.22em] text-ink-300 uppercase">
          {t("nav.accounts")}
        </div>
        <div className="space-y-0.5">
          {accounts.map((account) => {
            const active = account.id === selectedAccountId;
            return (
              <button
                key={account.id}
                type="button"
                onClick={() => onSelectAccount(account.id)}
                title={account.email}
                className={[
                  "flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left transition-colors",
                  active
                    ? "bg-paper-0 text-ink-900 ring-1 ring-line"
                    : "text-ink-600 hover:bg-paper-0/70 hover:text-ink-900",
                ].join(" ")}
              >
                <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full border border-line-strong bg-paper-0 font-body text-[12px] text-brass-700">
                  {(account.displayName || account.email).slice(0, 1).toUpperCase()}
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate">{account.displayName || account.email}</span>
                  <span className="block truncate text-[10.5px] text-ink-400">
                    {account.email}
                  </span>
                </span>
              </button>
            );
          })}
        </div>
        <button
          type="button"
          onClick={onAddAccount}
          className="mt-2 flex w-full items-center justify-center gap-1.5 rounded-sm border border-dashed border-line-strong px-3 py-1.5 text-[12px] text-ink-600 transition-colors hover:border-brass-600 hover:text-brass-700"
        >
          <Icon name="plus" size={13} />
          {t("nav.addAccount")}
        </button>
      </div>

      <nav className="min-h-0 flex-1 space-y-0.5 overflow-y-auto px-3 py-3">
        {folders.map((folder) => {
          const active = folder.id === selectedFolderId;
          const key = folder.role ? ROLE_KEY[folder.role] : undefined;
          const label = key ? t(key) : folder.name;
          const icon: IconName = (folder.role && ROLE_ICON[folder.role]) || "folder";
          const unread = unreadCounts[folder.id] ?? 0;
          return (
            <button
              key={folder.id}
              type="button"
              onClick={() => onSelectFolder(folder.id)}
              aria-current={active ? "page" : undefined}
              title={unread > 0 ? `${folder.name} · ${unread}` : folder.name}
              className={[
                "flex w-full items-center gap-2.5 rounded-sm px-3 py-2 text-left tracking-wide transition-colors",
                active
                  ? "bg-paper-0 text-ink-900 ring-1 ring-line"
                  : unread > 0
                    ? "text-ink-900 hover:bg-paper-0/70"
                    : "text-ink-600 hover:bg-paper-0/70 hover:text-ink-900",
              ].join(" ")}
            >
              <Icon name={icon} size={15} className={active ? "text-brass-700" : "text-ink-400"} />
              <span className={["min-w-0 flex-1 truncate", unread > 0 ? "font-medium" : ""].join(" ")}>
                {label}
              </span>
              {unread > 0 && (
                <span
                  aria-label={`${unread} unread`}
                  className="shrink-0 text-[11px] tabular-nums text-brass-700"
                >
                  {unread}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      {savedSearches.length > 0 && (
        <div className="border-t border-line px-3 py-2">
          <div className="px-3 pb-1 text-[10px] tracking-[0.22em] text-ink-300 uppercase">
            {t("nav.savedSearches")}
          </div>
          {savedSearches.map((search) => (
            <button
              key={search.id}
              type="button"
              onClick={() => onSelectSavedSearch?.(search)}
              title={search.query}
              className={[
                "flex w-full items-center gap-2 rounded-sm px-3 py-1.5 text-left text-[12px] transition-colors",
                activeSavedSearchId === search.id
                  ? "bg-paper-0 text-ink-900 ring-1 ring-line"
                  : "text-ink-600 hover:bg-paper-0/70 hover:text-ink-900",
              ].join(" ")}
            >
              <Icon name="search" size={13} className="text-ink-400" />
              <span className="min-w-0 flex-1 truncate">{search.name}</span>
              {onDeleteSavedSearch && (
                <span
                  role="button"
                  tabIndex={0}
                  aria-label={`× ${search.name}`}
                  onClick={(event) => {
                    event.stopPropagation();
                    onDeleteSavedSearch(search.id);
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.stopPropagation();
                      onDeleteSavedSearch(search.id);
                    }
                  }}
                  className="shrink-0 text-[11px] text-ink-300 hover:text-danger-600"
                >
                  ×
                </span>
              )}
            </button>
          ))}
        </div>
      )}

      <div className="space-y-1 border-t border-line px-3 py-3">
        <div className="flex items-center justify-between gap-2 px-2 text-[11px]">
          <span className="flex min-w-0 items-center gap-2 text-ink-600">
            <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${SYNC_DOT[phase]}`} />
            <span className="truncate">{t(SYNC_KEY[phase])}</span>
          </span>
          <button
            type="button"
            onClick={onRefresh}
            disabled={selectedAccountId == null}
            title={t("nav.refresh")}
            aria-label={t("nav.refresh")}
            className="rounded-sm p-1 text-ink-400 transition-colors hover:text-ink-900 disabled:opacity-40"
          >
            <Icon name="refresh" size={14} />
          </button>
        </div>
        <button
          type="button"
          onClick={onOpenSettings}
          className="flex w-full items-center gap-2.5 rounded-sm px-2 py-2 text-ink-600 transition-colors hover:bg-paper-0 hover:text-ink-900"
        >
          <Icon name="settings" size={15} />
          <span>{t("nav.settings")}</span>
        </button>
      </div>
    </aside>
  );
}
