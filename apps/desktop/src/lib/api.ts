/**
 * Typed bridge to the Rust backend. Outside Tauri (browser preview) every call
 * falls back to the in-memory demo backend in `mock.ts`.
 */

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import * as mock from "./mock";
import type {
  Account,
  AccountInput,
  Attachment,
  AttachmentData,
  FlagPatch,
  Folder,
  FolderUnread,
  MailUpdatedEvent,
  Message,
  MessageBody,
  NewRule,
  ComposeSettings,
  ExportResult,
  OutgoingInput,
  Rule,
  SavedSearch,
  SendResult,
  ShortcutMap,
  ProviderPreset,
  SyncStateEvent,
  UnreadSummary,
  OAuthConfig,
  OAuthConfigInput,
  OAuthProviderInfo,
} from "./types";

export const isTauri =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const api = {
  listAccounts(): Promise<Account[]> {
    return isTauri ? invoke<Account[]>("list_accounts") : mock.listAccounts();
  },

  addAccount(input: AccountInput): Promise<Account> {
    return isTauri
      ? invoke<Account>("add_account", { input })
      : mock.addAccount(input);
  },

  removeAccount(accountId: number): Promise<void> {
    return isTauri
      ? invoke<void>("remove_account", { accountId })
      : mock.removeAccount(accountId);
  },

  listFolders(accountId: number): Promise<Folder[]> {
    return isTauri
      ? invoke<Folder[]>("list_folders", { accountId })
      : mock.listFolders(accountId);
  },

  listMessages(folderId: number, limit = 200, offset = 0): Promise<Message[]> {
    return isTauri
      ? invoke<Message[]>("list_messages", { folderId, limit, offset })
      : mock.listMessages(folderId, limit, offset);
  },

  listThreadMessages(threadId: number): Promise<Message[]> {
    return isTauri
      ? invoke<Message[]>("list_thread_messages", { threadId })
      : mock.listThreadMessages(threadId);
  },

  getMessage(messageId: number): Promise<Message | null> {
    return isTauri
      ? invoke<Message | null>("get_message", { messageId })
      : mock.getMessage(messageId);
  },

  getMessageBody(messageId: number): Promise<MessageBody | null> {
    return isTauri
      ? invoke<MessageBody | null>("get_message_body", { messageId })
      : mock.getMessageBody(messageId);
  },

  listAttachments(messageId: number): Promise<Attachment[]> {
    return isTauri
      ? invoke<Attachment[]>("list_attachments", { messageId })
      : mock.listAttachments(messageId);
  },

  getAttachmentData(
    messageId: number,
    attachmentId: number,
  ): Promise<AttachmentData | null> {
    return isTauri
      ? invoke<AttachmentData | null>("get_attachment_data", {
          messageId,
          attachmentId,
        })
      : mock.getAttachmentData(messageId, attachmentId);
  },

  searchMessages(
    query: string,
    accountId?: number | null,
    folderId?: number | null,
    limit = 200,
  ): Promise<Message[]> {
    return isTauri
      ? invoke<Message[]>("search_messages", {
          query,
          accountId: accountId ?? null,
          folderId: folderId ?? null,
          limit,
        })
      : mock.searchMessages(query, accountId, folderId, limit);
  },

  setMessageFlags(messageId: number, patch: FlagPatch): Promise<boolean> {
    return isTauri
      ? invoke<boolean>("set_message_flags", { messageId, patch })
      : mock.setMessageFlags(messageId, patch);
  },

  syncAccount(accountId: number): Promise<void> {
    return isTauri
      ? invoke<void>("sync_account", { accountId })
      : Promise.resolve();
  },

  providerPresets(): Promise<ProviderPreset[]> {
    return isTauri
      ? invoke<ProviderPreset[]>("provider_presets")
      : mock.providerPresets();
  },

  guessProvider(email: string): Promise<ProviderPreset> {
    return isTauri
      ? invoke<ProviderPreset>("guess_provider", { email })
      : mock.guessProvider(email);
  },

  oauthProviders(): Promise<OAuthProviderInfo[]> {
    return isTauri
      ? invoke<OAuthProviderInfo[]>("oauth_providers")
      : mock.oauthProviders();
  },

  startOAuthLogin(provider: string): Promise<Account> {
    return isTauri
      ? invoke<Account>("start_oauth_login", { provider })
      : mock.startOAuthLogin(provider);
  },

  reauthOAuth(accountId: number): Promise<Account> {
    return isTauri
      ? invoke<Account>("reauth_oauth", { accountId })
      : mock.reauthOAuth(accountId);
  },

  getOAuthConfig(): Promise<OAuthConfig> {
    return isTauri ? invoke<OAuthConfig>("get_oauth_config") : mock.getOAuthConfig();
  },

  setOAuthConfig(input: OAuthConfigInput): Promise<OAuthConfig> {
    return isTauri
      ? invoke<OAuthConfig>("set_oauth_config", { input })
      : mock.setOAuthConfig(input);
  },

  sendMessage(input: OutgoingInput, undoSeconds = 0): Promise<SendResult> {
    return isTauri
      ? invoke<SendResult>("send_message", { input, undoSeconds })
      : mock.sendMessage(input, undoSeconds);
  },

  cancelPendingSend(id: number): Promise<boolean> {
    return isTauri
      ? invoke<boolean>("cancel_pending_send", { id })
      : mock.cancelPendingSend(id);
  },

  getComposeSettings(): Promise<ComposeSettings> {
    return isTauri
      ? invoke<ComposeSettings>("get_compose_settings")
      : mock.getComposeSettings();
  },

  setComposeSettings(settings: ComposeSettings): Promise<void> {
    return isTauri
      ? invoke<void>("set_compose_settings", { settings })
      : mock.setComposeSettings(settings);
  },

  exportMessage(
    messageId: number,
    format: "eml" | "html" | "md",
  ): Promise<ExportResult> {
    return isTauri
      ? invoke<ExportResult>("export_message", { messageId, format })
      : mock.exportMessage(messageId, format);
  },

  listContacts(limit = 100): Promise<Array<[string, string]>> {
    return isTauri
      ? invoke<Array<[string, string]>>("list_contacts", { limit })
      : mock.listContacts(limit);
  },

  saveDraft(input: OutgoingInput): Promise<void> {
    return isTauri
      ? invoke<void>("save_draft", { input })
      : mock.saveDraft(input);
  },

  getFeatures(): Promise<Record<string, boolean>> {
    return isTauri ? invoke<Record<string, boolean>>("get_features") : mock.getFeatures();
  },

  setFeature(key: string, enabled: boolean): Promise<Record<string, boolean>> {
    return isTauri
      ? invoke<Record<string, boolean>>("set_feature", { key, enabled })
      : mock.setFeature(key, enabled);
  },

  listRules(): Promise<Rule[]> {
    return isTauri ? invoke<Rule[]>("list_rules") : mock.listRules();
  },

  addRule(input: NewRule): Promise<Rule> {
    return isTauri ? invoke<Rule>("add_rule", { input }) : mock.addRule(input);
  },

  setRuleEnabled(ruleId: number, enabled: boolean): Promise<boolean> {
    return isTauri
      ? invoke<boolean>("set_rule_enabled", { ruleId, enabled })
      : mock.setRuleEnabled(ruleId, enabled);
  },

  deleteRule(ruleId: number): Promise<boolean> {
    return isTauri
      ? invoke<boolean>("delete_rule", { ruleId })
      : mock.deleteRule(ruleId);
  },

  getPatternList(key: "blocklist" | "allowlist"): Promise<string[]> {
    return isTauri
      ? invoke<string[]>("get_pattern_list", { key })
      : mock.getPatternList(key);
  },

  setPatternList(key: "blocklist" | "allowlist", patterns: string[]): Promise<void> {
    return isTauri
      ? invoke<void>("set_pattern_list", { key, patterns })
      : mock.setPatternList(key, patterns);
  },

  listSavedSearches(): Promise<SavedSearch[]> {
    return isTauri ? invoke<SavedSearch[]>("list_saved_searches") : mock.listSavedSearches();
  },

  addSavedSearch(name: string, query: string): Promise<SavedSearch> {
    return isTauri
      ? invoke<SavedSearch>("add_saved_search", { name, query })
      : mock.addSavedSearch(name, query);
  },

  deleteSavedSearch(id: number): Promise<boolean> {
    return isTauri
      ? invoke<boolean>("delete_saved_search", { id })
      : mock.deleteSavedSearch(id);
  },

  getShortcuts(): Promise<Partial<ShortcutMap>> {
    return isTauri
      ? invoke<Partial<ShortcutMap>>("get_shortcuts")
      : mock.getShortcuts();
  },

  setShortcuts(shortcuts: Partial<ShortcutMap>): Promise<void> {
    return isTauri
      ? invoke<void>("set_shortcuts", { shortcuts })
      : mock.setShortcuts(shortcuts);
  },

  unreadCounts(): Promise<FolderUnread[]> {
    return isTauri ? invoke<FolderUnread[]>("unread_counts") : mock.unreadCounts();
  },

  setUiLanguage(locale: string): Promise<void> {
    return isTauri
      ? invoke<void>("set_ui_language", { locale })
      : mock.setUiLanguage(locale);
  },

  openExternal(url: string): Promise<void> {
    if (isTauri) {
      return openUrl(url).catch(() => undefined);
    }
    if (typeof window !== "undefined") {
      window.open(url, "_blank", "noopener,noreferrer");
    }
    return Promise.resolve();
  },

  onSyncState(callback: (event: SyncStateEvent) => void): Promise<UnlistenFn> {
    if (!isTauri) return Promise.resolve(() => {});
    return listen<SyncStateEvent>("senara://sync-state", (event) =>
      callback(event.payload),
    );
  },

  onMailUpdated(
    callback: (event: MailUpdatedEvent) => void,
  ): Promise<UnlistenFn> {
    if (!isTauri) return Promise.resolve(() => {});
    return listen<MailUpdatedEvent>("senara://mail-updated", (event) =>
      callback(event.payload),
    );
  },

  onUnreadChanged(
    callback: (summary: UnreadSummary) => void,
  ): Promise<UnlistenFn> {
    if (!isTauri) return Promise.resolve(() => {});
    return listen<UnreadSummary>("senara://unread-changed", (event) =>
      callback(event.payload),
    );
  },
};
