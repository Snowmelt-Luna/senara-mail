import { useEffect, useState } from "react";
import type { LanguageSetting, Translator } from "../i18n";
import { api } from "../lib/api";
import type {
  Account,
  ComposeSettings,
  Folder,
  MessageTemplate,
  NewRule,
  OAuthConfig,
  OAuthConfigInput,
  Rule,
  RuleAction,
  RuleCondition,
  Signature,
} from "../lib/types";
import { FEATURE_KEYS, useFeatures, type FeatureKey } from "../store/features";
import { SHORTCUT_ACTIONS, useShortcuts } from "../store/shortcuts";
import type { MessageKey } from "../i18n";
import type { ShortcutAction } from "../lib/types";

interface SettingsDialogProps {
  open: boolean;
  closeToTray: boolean;
  language: LanguageSetting;
  accounts: Account[];
  folders: Folder[];
  t: Translator;
  onClose: () => void;
  onToggleCloseToTray: (enabled: boolean) => void;
  density: "comfortable" | "compact";
  readingWidth: "normal" | "wide" | "full";
  onSetAppearance: (
    density: "comfortable" | "compact",
    readingWidth: "normal" | "wide" | "full",
  ) => void;
  onChangeLanguage: (language: LanguageSetting) => void;
  onRemoveAccount: (accountId: number) => void;
  /** Re-run the browser OAuth flow for an `oauth2` account. */
  onReauthAccount: (accountId: number) => Promise<Account>;
  onQuit: () => void;
}

type Tab = "general" | "features" | "rules" | "compose" | "oauth" | "shortcuts";

function Toggle({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={[
        "relative inline-flex h-6 w-11 shrink-0 items-center rounded-full border transition-colors",
        checked
          ? "border-brass-600 bg-brass-600"
          : "border-line-strong bg-paper-2",
      ].join(" ")}
    >
      <span
        className={[
          "inline-block h-4 w-4 rounded-full bg-paper-0 shadow-sm transition-transform",
          checked ? "translate-x-6" : "translate-x-1",
        ].join(" ")}
      />
    </button>
  );
}

const FIELD_CLASS =
  "w-full rounded-sm border border-line bg-paper-0 px-2 py-1 text-[12.5px] text-ink-900 outline-none focus:border-brass-600";

const EMPTY_CONDITION: RuleCondition = {};
const EMPTY_ACTION: RuleAction = { markRead: false, star: false, delete: false };

export function SettingsDialog({
  open,
  closeToTray,
  language,
  accounts,
  folders,
  t,
  onClose,
  onToggleCloseToTray,
  density,
  readingWidth,
  onSetAppearance,
  onChangeLanguage,
  onRemoveAccount,
  onReauthAccount,
  onQuit,
}: SettingsDialogProps) {
  const [tab, setTab] = useState<Tab>("general");
  const [confirmingId, setConfirmingId] = useState<number | null>(null);
  const [reauthId, setReauthId] = useState<number | null>(null);
  const [reauthError, setReauthError] = useState<string | null>(null);
  const [oauthConfig, setOauthConfig] = useState<OAuthConfig | null>(null);
  const [oauthForm, setOauthForm] = useState<OAuthConfigInput>({
    googleClientId: "",
    googleClientSecret: "",
    microsoftClientId: "",
  });
  const [oauthSaving, setOauthSaving] = useState(false);
  const [oauthNotice, setOauthNotice] = useState(false);
  const [oauthError, setOauthError] = useState<string | null>(null);
  const [rules, setRules] = useState<Rule[]>([]);
  const [blocklist, setBlocklist] = useState("");
  const [allowlist, setAllowlist] = useState("");
  const [adding, setAdding] = useState(false);
  const [ruleName, setRuleName] = useState("");
  const [condition, setCondition] = useState<RuleCondition>(EMPTY_CONDITION);
  const [action, setAction] = useState<RuleAction>(EMPTY_ACTION);
  const [ruleError, setRuleError] = useState<string | null>(null);
  const [savedNotice, setSavedNotice] = useState(false);
  const [composeSettings, setComposeSettings] = useState<ComposeSettings>({
    signatures: [],
    templates: [],
    undoSeconds: 5,
  });
  const [sigName, setSigName] = useState("");
  const [sigText, setSigText] = useState("");
  const [tplName, setTplName] = useState("");
  const [tplSubject, setTplSubject] = useState("");
  const [tplBody, setTplBody] = useState("");
  const features = useFeatures((state) => state.flags);
  const toggleFeature = useFeatures((state) => state.set);
  const shortcuts = useShortcuts((state) => state.shortcuts);
  const rebind = useShortcuts((state) => state.rebind);
  const resetShortcuts = useShortcuts((state) => state.reset);
  const [listening, setListening] = useState<ShortcutAction | null>(null);

  useEffect(() => {
    if (!listening) return undefined;
    const onKey = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
        void rebind(listening, event.key.toLowerCase());
      }
      setListening(null);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [listening, rebind]);

  const loadRules = () => {
    void Promise.all([
      api.listRules(),
      api.getPatternList("blocklist"),
      api.getPatternList("allowlist"),
    ])
      .then(([list, blocked, allowed]) => {
        setRules(list);
        setBlocklist(blocked.join(", "));
        setAllowlist(allowed.join(", "));
      })
      .catch(() => undefined);
  };

  useEffect(() => {
    if (!open) {
      setConfirmingId(null);
      setReauthId(null);
      setReauthError(null);
      setAdding(false);
      setRuleError(null);
      setListening(null);
      setOauthNotice(false);
      setOauthError(null);
      return;
    }
    loadRules();
    void api.getComposeSettings().then(setComposeSettings).catch(() => undefined);
    void api
      .getOAuthConfig()
      .then((config) => {
        setOauthConfig(config);
        setOauthForm({
          googleClientId: config.googleClientId,
          googleClientSecret: config.googleClientSecret,
          microsoftClientId: config.microsoftClientId,
        });
      })
      .catch(() => undefined);
  }, [open]);

  const saveOAuth = async () => {
    setOauthError(null);
    setOauthSaving(true);
    try {
      const config = await api.setOAuthConfig({
        googleClientId: oauthForm.googleClientId.trim(),
        googleClientSecret: oauthForm.googleClientSecret.trim(),
        microsoftClientId: oauthForm.microsoftClientId.trim(),
      });
      setOauthConfig(config);
      setOauthNotice(true);
      window.setTimeout(() => setOauthNotice(false), 2000);
    } catch (err) {
      setOauthError(String(err));
    } finally {
      setOauthSaving(false);
    }
  };

  const reauthAccount = async (accountId: number) => {
    setReauthError(null);
    setReauthId(accountId);
    try {
      await onReauthAccount(accountId);
    } catch (err) {
      setReauthError(typeof err === "string" ? err : String(err));
    } finally {
      setReauthId(null);
    }
  };

  const splitPatterns = (raw: string) =>
    raw
      .split(/[,，\n]+/)
      .map((item) => item.trim())
      .filter(Boolean);

  const saveLists = async () => {
    try {
      await Promise.all([
        api.setPatternList("blocklist", splitPatterns(blocklist)),
        api.setPatternList("allowlist", splitPatterns(allowlist)),
      ]);
      setSavedNotice(true);
      window.setTimeout(() => setSavedNotice(false), 2000);
    } catch (err) {
      setRuleError(String(err));
    }
  };

  const createRule = async () => {
    setRuleError(null);
    if (!ruleName.trim()) {
      setRuleError(t("rules.name"));
      return;
    }
    const input: NewRule = {
      accountId: accounts.length === 1 ? accounts[0].id : null,
      name: ruleName.trim(),
      enabled: true,
      condition: {
        fromContains: condition.fromContains?.trim() || null,
        fromDomain: condition.fromDomain?.trim() || null,
        subjectContains: condition.subjectContains?.trim() || null,
        hasAttachment: condition.hasAttachment ?? null,
        isUnread: condition.isUnread ?? null,
      },
      action: {
        markRead: Boolean(action.markRead),
        star: Boolean(action.star),
        delete: Boolean(action.delete),
        moveToFolderId: action.moveToFolderId ?? null,
      },
    };
    try {
      await api.addRule(input);
      setRuleName("");
      setCondition(EMPTY_CONDITION);
      setAction(EMPTY_ACTION);
      setAdding(false);
      loadRules();
    } catch (err) {
      setRuleError(String(err));
    }
  };

  const saveCompose = async (next: ComposeSettings) => {
    setComposeSettings(next);
    try {
      await api.setComposeSettings(next);
    } catch (err) {
      setRuleError(String(err));
    }
  };

  const addSignature = () => {
    if (!sigName.trim() || !sigText.trim()) return;
    const item: Signature = {
      id: `sig-${Date.now()}`,
      name: sigName.trim(),
      text: sigText.trim(),
    };
    void saveCompose({
      ...composeSettings,
      signatures: [...composeSettings.signatures, item],
      defaultSignatureId: composeSettings.defaultSignatureId ?? item.id,
    });
    setSigName("");
    setSigText("");
  };

  const addTemplate = () => {
    if (!tplName.trim()) return;
    const item: MessageTemplate = {
      id: `tpl-${Date.now()}`,
      name: tplName.trim(),
      subject: tplSubject.trim(),
      body: tplBody.trim(),
    };
    void saveCompose({
      ...composeSettings,
      templates: [...composeSettings.templates, item],
    });
    setTplName("");
    setTplSubject("");
    setTplBody("");
  };

  if (!open) return null;

  const tabs: Array<{ id: Tab; label: string }> = [
    { id: "general", label: t("settings.tabGeneral") },
    { id: "features", label: t("settings.tabFeatures") },
    { id: "compose", label: t("settings.tabCompose") },
    { id: "rules", label: t("settings.tabRules") },
    { id: "oauth", label: t("settings.tabOAuth") },
    { id: "shortcuts", label: t("settings.tabShortcuts") },
  ];

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-ink-900/25 p-6"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t("settings.title")}
        className="flex max-h-[90vh] w-[560px] max-w-full flex-col rounded-lg border border-line bg-paper-0 shadow-[0_24px_60px_-24px_rgba(30,28,25,0.35)]"
      >
        <header className="flex items-baseline justify-between border-b border-line px-6 py-4">
          <h2 className="font-display text-2xl text-ink-900">{t("settings.title")}</h2>
          <button
            type="button"
            onClick={onClose}
            className="text-xs tracking-wide text-ink-400 transition-colors hover:text-ink-900"
          >
            {t("settings.close")} · Esc
          </button>
        </header>

        <nav className="flex gap-1 border-b border-line px-6 pt-2" role="tablist">
          {tabs.map((item) => (
            <button
              key={item.id}
              type="button"
              role="tab"
              aria-selected={tab === item.id}
              onClick={() => setTab(item.id)}
              className={[
                "border-b-2 px-3 py-2 text-[12.5px] tracking-wide transition-colors",
                tab === item.id
                  ? "border-brass-600 text-ink-900"
                  : "border-transparent text-ink-400 hover:text-ink-900",
              ].join(" ")}
            >
              {item.label}
            </button>
          ))}
        </nav>

        <div className="min-h-0 flex-1 overflow-y-auto px-6">
          {tab === "general" && (
            <div className="divide-y divide-line">
              <div className="flex items-center justify-between gap-6 py-4">
                <span className="text-ink-700">{t("settings.appearance")}</span>
                <span className="font-body text-ink-600">{t("settings.appearanceValue")}</span>
              </div>
              <div className="flex items-center justify-between gap-6 py-4">
                <span className="text-ink-700">{t("settings.density")}</span>
                <select
                  value={density}
                  onChange={(event) =>
                    onSetAppearance(
                      event.target.value as "comfortable" | "compact",
                      readingWidth,
                    )
                  }
                  aria-label={t("settings.density")}
                  className="rounded-sm border border-line bg-paper-0 px-2 py-1 text-[13px] text-ink-900 outline-none focus:border-brass-600"
                >
                  <option value="comfortable">{t("settings.densityComfortable")}</option>
                  <option value="compact">{t("settings.densityCompact")}</option>
                </select>
              </div>
              <div className="flex items-center justify-between gap-6 py-4">
                <span className="text-ink-700">{t("settings.readingWidth")}</span>
                <select
                  value={readingWidth}
                  onChange={(event) =>
                    onSetAppearance(
                      density,
                      event.target.value as "normal" | "wide" | "full",
                    )
                  }
                  aria-label={t("settings.readingWidth")}
                  className="rounded-sm border border-line bg-paper-0 px-2 py-1 text-[13px] text-ink-900 outline-none focus:border-brass-600"
                >
                  <option value="normal">{t("settings.widthNormal")}</option>
                  <option value="wide">{t("settings.widthWide")}</option>
                  <option value="full">{t("settings.widthFull")}</option>
                </select>
              </div>
              <div className="flex items-center justify-between gap-6 py-4">
                <div className="min-w-0">
                  <div className="text-ink-900">{t("settings.closeToTray")}</div>
                  <p className="mt-1 text-xs leading-relaxed text-ink-400">
                    {t("settings.closeToTrayHint")}
                  </p>
                </div>
                <Toggle
                  checked={closeToTray}
                  label={t("settings.closeToTray")}
                  onChange={onToggleCloseToTray}
                />
              </div>
              <div className="flex items-center justify-between gap-6 py-4">
                <span className="text-ink-700">{t("settings.language")}</span>
                <select
                  value={language}
                  onChange={(event) =>
                    onChangeLanguage(event.target.value as LanguageSetting)
                  }
                  aria-label={t("settings.language")}
                  className="rounded-sm border border-line bg-paper-0 px-2 py-1 text-[13px] text-ink-900 outline-none focus:border-brass-600"
                >
                  <option value="system">{t("settings.languageValue")}</option>
                  <option value="zh-CN">{t("settings.languageZh")}</option>
                  <option value="en-US">{t("settings.languageEn")}</option>
                </select>
              </div>
              <div className="py-4">
                <div className="text-ink-700">{t("settings.accounts")}</div>
                {accounts.length === 0 ? (
                  <p className="mt-2 text-xs text-ink-400">{t("settings.noAccounts")}</p>
                ) : (
                  <ul className="mt-2 space-y-1.5">
                    {accounts.map((account) => (
                      <li
                        key={account.id}
                        className="flex items-center justify-between gap-3 rounded-sm border border-line bg-paper-1/50 px-3 py-2"
                      >
                        <span className="min-w-0">
                          <span className="block truncate text-[13px] text-ink-900">
                            {account.displayName || account.email}
                          </span>
                          <span className="block truncate text-[11.5px] text-ink-400">
                            {account.email}
                            {account.authKind === "oauth2" && (
                              <span className="ml-1.5 rounded-sm border border-line px-1 py-px text-[10px] text-brass-700">
                                {t("settings.oauthBadge")}
                              </span>
                            )}
                          </span>
                        </span>
                        <span className="flex shrink-0 items-center gap-1.5">
                          {account.authKind === "oauth2" && (
                            <button
                              type="button"
                              disabled={reauthId !== null}
                              onClick={() => void reauthAccount(account.id)}
                              title={t("settings.reauthHint")}
                              className="shrink-0 rounded-sm border border-line-strong px-2 py-1 text-[11px] tracking-wide text-brass-700 transition-colors hover:border-brass-600 disabled:opacity-50"
                            >
                              {reauthId === account.id
                                ? t("settings.reauthBusy")
                                : t("settings.reauth")}
                            </button>
                          )}
                          <button
                            type="button"
                            onClick={() => {
                              if (confirmingId === account.id) {
                                setConfirmingId(null);
                                onRemoveAccount(account.id);
                              } else {
                                setConfirmingId(account.id);
                              }
                            }}
                            title={t("settings.removeHint")}
                            className={[
                              "shrink-0 rounded-sm border px-2 py-1 text-[11px] tracking-wide transition-colors",
                              confirmingId === account.id
                                ? "border-danger-600 bg-danger-600 text-paper-0"
                                : "border-line-strong text-ink-600 hover:border-danger-600 hover:text-danger-600",
                            ].join(" ")}
                          >
                            {confirmingId === account.id
                              ? t("settings.removeConfirm")
                              : t("settings.remove")}
                          </button>
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
                {reauthError && (
                  <p role="alert" className="mt-2 text-[11.5px] text-danger-600">
                    {reauthError}
                  </p>
                )}
              </div>
            </div>
          )}

          {tab === "features" && (
            <div className="py-4">
              <p className="mb-2 text-[11.5px] leading-relaxed text-ink-400">
                {t("settings.featuresHint")}
              </p>
              <ul className="divide-y divide-line">
                {FEATURE_KEYS.map((key: FeatureKey) => (
                  <li
                    key={key}
                    className="flex items-center justify-between gap-4 py-2.5"
                  >
                    <span className="text-[13px] text-ink-800">
                      {t(`feature.${key}` as MessageKey)}
                    </span>
                    <Toggle
                      checked={Boolean(features[key])}
                      label={t(`feature.${key}` as MessageKey)}
                      onChange={(enabled) => void toggleFeature(key, enabled)}
                    />
                  </li>
                ))}
              </ul>
            </div>
          )}

          {tab === "compose" && (
            <div className="space-y-4 py-4">
              <div className="flex items-center justify-between gap-4">
                <span className="text-[12.5px] text-ink-700">
                  {t("composeSettings.undoSeconds")}
                </span>
                <input
                  type="number"
                  min={0}
                  max={60}
                  value={composeSettings.undoSeconds}
                  onChange={(event) =>
                    void saveCompose({
                      ...composeSettings,
                      undoSeconds: Math.max(0, Math.min(60, Number(event.target.value) || 0)),
                    })
                  }
                  className="w-20 rounded-sm border border-line bg-paper-0 px-2 py-1 text-[12.5px] text-ink-900 outline-none focus:border-brass-600"
                />
              </div>

              <div className="border-t border-line pt-3">
                <div className="mb-2 text-[12px] text-ink-700">
                  {t("composeSettings.signatures")}
                </div>
                {composeSettings.signatures.length === 0 ? (
                  <p className="text-[11.5px] text-ink-400">{t("composeSettings.empty")}</p>
                ) : (
                  <ul className="space-y-1.5">
                    {composeSettings.signatures.map((item) => (
                      <li
                        key={item.id}
                        className="flex items-start justify-between gap-2 rounded-sm border border-line bg-paper-1/50 px-2.5 py-1.5"
                      >
                        <div className="min-w-0">
                          <div className="text-[12px] text-ink-900">{item.name}</div>
                          <div className="truncate text-[11px] text-ink-400">{item.text}</div>
                        </div>
                        <span className="flex shrink-0 items-center gap-1.5">
                          <button
                            type="button"
                            onClick={() =>
                              void saveCompose({
                                ...composeSettings,
                                defaultSignatureId:
                                  composeSettings.defaultSignatureId === item.id ? null : item.id,
                              })
                            }
                            className={[
                              "rounded-sm border px-1.5 py-0.5 text-[10px]",
                              composeSettings.defaultSignatureId === item.id
                                ? "border-brass-600 bg-brass-100 text-brass-700"
                                : "border-line-strong text-ink-600",
                            ].join(" ")}
                          >
                            {composeSettings.defaultSignatureId === item.id
                              ? t("composeSettings.isDefault")
                              : t("composeSettings.default")}
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              void saveCompose({
                                ...composeSettings,
                                signatures: composeSettings.signatures.filter((s) => s.id !== item.id),
                                defaultSignatureId:
                                  composeSettings.defaultSignatureId === item.id
                                    ? null
                                    : composeSettings.defaultSignatureId,
                              })
                            }
                            className="text-[11px] text-ink-400 hover:text-danger-600"
                          >
                            ×
                          </button>
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
                <div className="mt-2 grid grid-cols-[120px_1fr] gap-2">
                  <input
                    value={sigName}
                    onChange={(event) => setSigName(event.target.value)}
                    placeholder={t("composeSettings.name")}
                    className={FIELD_CLASS}
                  />
                  <input
                    value={sigText}
                    onChange={(event) => setSigText(event.target.value)}
                    placeholder={t("composeSettings.text")}
                    className={FIELD_CLASS}
                  />
                </div>
                <button
                  type="button"
                  onClick={addSignature}
                  className="mt-2 rounded-sm border border-line-strong px-2.5 py-1 text-[11.5px] text-ink-700 transition-colors hover:border-brass-600 hover:text-brass-700"
                >
                  + {t("composeSettings.addSignature")}
                </button>
              </div>

              <div className="border-t border-line pt-3">
                <div className="mb-2 text-[12px] text-ink-700">
                  {t("composeSettings.templates")}
                </div>
                {composeSettings.templates.length === 0 ? (
                  <p className="text-[11.5px] text-ink-400">{t("composeSettings.empty")}</p>
                ) : (
                  <ul className="space-y-1">
                    {composeSettings.templates.map((item) => (
                      <li
                        key={item.id}
                        className="flex items-center justify-between gap-2 rounded-sm border border-line bg-paper-1/50 px-2.5 py-1.5 text-[12px] text-ink-900"
                      >
                        <span className="truncate">{item.name}</span>
                        <button
                          type="button"
                          onClick={() =>
                            void saveCompose({
                              ...composeSettings,
                              templates: composeSettings.templates.filter((t) => t.id !== item.id),
                            })
                          }
                          className="text-[11px] text-ink-400 hover:text-danger-600"
                        >
                          ×
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
                <div className="mt-2 grid grid-cols-2 gap-2">
                  <input
                    value={tplName}
                    onChange={(event) => setTplName(event.target.value)}
                    placeholder={t("composeSettings.name")}
                    className={FIELD_CLASS}
                  />
                  <input
                    value={tplSubject}
                    onChange={(event) => setTplSubject(event.target.value)}
                    placeholder={t("composeSettings.subject")}
                    className={FIELD_CLASS}
                  />
                  <input
                    value={tplBody}
                    onChange={(event) => setTplBody(event.target.value)}
                    placeholder={t("composeSettings.body")}
                    className={`${FIELD_CLASS} col-span-2`}
                  />
                </div>
                <button
                  type="button"
                  onClick={addTemplate}
                  className="mt-2 rounded-sm border border-line-strong px-2.5 py-1 text-[11.5px] text-ink-700 transition-colors hover:border-brass-600 hover:text-brass-700"
                >
                  + {t("composeSettings.addTemplate")}
                </button>
              </div>
            </div>
          )}

          {tab === "shortcuts" && (
            <div className="py-4">
              <p className="mb-3 text-[11.5px] leading-relaxed text-ink-400">
                {t("shortcuts.hint")}
              </p>
              <ul className="divide-y divide-line">
                {SHORTCUT_ACTIONS.map((action) => (
                  <li
                    key={action}
                    className="flex items-center justify-between gap-4 py-2.5"
                  >
                    <span className="text-[12.5px] text-ink-800">
                      {t(`shortcut.${action}` as MessageKey)}
                    </span>
                    <button
                      type="button"
                      onClick={() =>
                        setListening(listening === action ? null : action)
                      }
                      className={[
                        "min-w-14 rounded-sm border px-2.5 py-1 text-center font-mono text-[12px] transition-colors",
                        listening === action
                          ? "border-brass-600 bg-brass-100 text-brass-700"
                          : "border-line-strong bg-paper-0 text-ink-900 hover:border-brass-600",
                      ].join(" ")}
                    >
                      {listening === action
                        ? t("shortcut.listening")
                        : shortcuts[action]}
                    </button>
                  </li>
                ))}
              </ul>
              <button
                type="button"
                onClick={() => void resetShortcuts()}
                className="mt-3 rounded-sm border border-line-strong px-2.5 py-1 text-[11.5px] text-ink-600 transition-colors hover:border-brass-600 hover:text-brass-700"
              >
                {t("shortcuts.reset")}
              </button>
            </div>
          )}

          {tab === "rules" && (
            <div className="space-y-4 py-4">
              <p className="text-[11.5px] leading-relaxed text-ink-400">
                {t("rules.hint")}
              </p>
              <div className="space-y-2">
                <label className="block">
                  <span className="mb-1 block text-[11px] text-ink-400">
                    {t("rules.blocklist")}
                  </span>
                  <input
                    value={blocklist}
                    onChange={(event) => setBlocklist(event.target.value)}
                    className={FIELD_CLASS}
                  />
                </label>
                <label className="block">
                  <span className="mb-1 block text-[11px] text-ink-400">
                    {t("rules.allowlist")}
                  </span>
                  <input
                    value={allowlist}
                    onChange={(event) => setAllowlist(event.target.value)}
                    className={FIELD_CLASS}
                  />
                </label>
                <div className="flex items-center gap-3">
                  <button
                    type="button"
                    onClick={() => void saveLists()}
                    className="rounded-sm border border-brass-600 bg-brass-600 px-3 py-1 text-[11.5px] text-paper-0 transition-colors hover:bg-brass-700"
                  >
                    {t("rules.save")}
                  </button>
                  {savedNotice && (
                    <span className="text-[11px] text-brass-700">{t("rules.saved")}</span>
                  )}
                </div>
              </div>

              <div className="flex items-center justify-between border-t border-line pt-3">
                <span className="text-[12px] text-ink-700">{t("rules.title")}</span>
                <button
                  type="button"
                  onClick={() => setAdding((value) => !value)}
                  className="rounded-sm border border-line-strong px-2.5 py-1 text-[11.5px] text-ink-700 transition-colors hover:border-brass-600 hover:text-brass-700"
                >
                  {adding ? t("rules.cancel") : `+ ${t("rules.add")}`}
                </button>
              </div>

              {adding && (
                <div className="space-y-2.5 rounded-sm border border-line bg-paper-1/50 p-3">
                  <label className="block">
                    <span className="mb-1 block text-[11px] text-ink-400">{t("rules.name")}</span>
                    <input
                      value={ruleName}
                      onChange={(event) => setRuleName(event.target.value)}
                      className={FIELD_CLASS}
                    />
                  </label>
                  <div className="text-[11px] text-ink-400">{t("rules.condition")}</div>
                  <div className="grid grid-cols-2 gap-2">
                    <input
                      value={condition.fromContains ?? ""}
                      onChange={(event) =>
                        setCondition({ ...condition, fromContains: event.target.value })
                      }
                      placeholder={t("rules.fromContains")}
                      className={FIELD_CLASS}
                    />
                    <input
                      value={condition.fromDomain ?? ""}
                      onChange={(event) =>
                        setCondition({ ...condition, fromDomain: event.target.value })
                      }
                      placeholder={t("rules.fromDomain")}
                      className={FIELD_CLASS}
                    />
                    <input
                      value={condition.subjectContains ?? ""}
                      onChange={(event) =>
                        setCondition({ ...condition, subjectContains: event.target.value })
                      }
                      placeholder={t("rules.subjectContains")}
                      className={FIELD_CLASS}
                    />
                    <label className="flex items-center gap-2 text-[11.5px] text-ink-700">
                      <input
                        type="checkbox"
                        checked={Boolean(condition.hasAttachment)}
                        onChange={(event) =>
                          setCondition({ ...condition, hasAttachment: event.target.checked })
                        }
                      />
                      {t("rules.hasAttachment")}
                    </label>
                  </div>
                  <div className="text-[11px] text-ink-400">{t("rules.action")}</div>
                  <div className="flex flex-wrap items-center gap-3 text-[11.5px] text-ink-700">
                    <label className="flex items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={Boolean(action.markRead)}
                        onChange={(event) =>
                          setAction({ ...action, markRead: event.target.checked })
                        }
                      />
                      {t("rules.markRead")}
                    </label>
                    <label className="flex items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={Boolean(action.star)}
                        onChange={(event) => setAction({ ...action, star: event.target.checked })}
                      />
                      {t("rules.star")}
                    </label>
                    <label className="flex items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={Boolean(action.delete)}
                        onChange={(event) =>
                          setAction({ ...action, delete: event.target.checked })
                        }
                      />
                      {t("rules.delete")}
                    </label>
                  </div>
                  <select
                    value={action.moveToFolderId ?? ""}
                    onChange={(event) =>
                      setAction({
                        ...action,
                        moveToFolderId: event.target.value ? Number(event.target.value) : null,
                      })
                    }
                    className={FIELD_CLASS}
                    aria-label={t("rules.moveTo")}
                  >
                    <option value="">{t("rules.moveTo")}</option>
                    {folders.map((folder) => (
                      <option key={folder.id} value={folder.id}>
                        {folder.name}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    onClick={() => void createRule()}
                    className="rounded-sm border border-brass-600 bg-brass-600 px-3 py-1 text-[11.5px] text-paper-0 transition-colors hover:bg-brass-700"
                  >
                    {t("rules.save")}
                  </button>
                </div>
              )}

              {ruleError && (
                <p role="alert" className="text-[11.5px] text-danger-600">
                  {ruleError}
                </p>
              )}

              {rules.length === 0 ? (
                <p className="text-[11.5px] text-ink-400">{t("rules.empty")}</p>
              ) : (
                <ul className="space-y-1.5">
                  {rules.map((rule) => (
                    <li
                      key={rule.id}
                      className="flex items-center justify-between gap-3 rounded-sm border border-line bg-paper-1/50 px-3 py-2"
                    >
                      <div className="min-w-0">
                        <div className="truncate text-[12.5px] text-ink-900">{rule.name}</div>
                        <div className="truncate text-[10.5px] text-ink-400">
                          {[
                            rule.condition.fromContains,
                            rule.condition.fromDomain,
                            rule.condition.subjectContains,
                          ]
                            .filter(Boolean)
                            .join(" · ") || t("rules.anyAccount")}
                        </div>
                      </div>
                      <span className="flex shrink-0 items-center gap-2">
                        <Toggle
                          checked={rule.enabled}
                          label={`${t("rules.enabled")} ${rule.name}`}
                          onChange={(enabled) => {
                            void api.setRuleEnabled(rule.id, enabled).then(loadRules);
                          }}
                        />
                        <button
                          type="button"
                          onClick={() => void api.deleteRule(rule.id).then(loadRules)}
                          className="rounded-sm border border-line-strong px-2 py-0.5 text-[10.5px] text-ink-600 transition-colors hover:border-danger-600 hover:text-danger-600"
                        >
                          ×
                        </button>
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}

          {tab === "oauth" && (
            <div className="space-y-4 py-4">
              <div>
                <h3 className="text-[13px] text-ink-900">{t("settings.oauthTitle")}</h3>
                <p className="mt-1 text-[11.5px] leading-relaxed text-ink-400">
                  {t("settings.oauthHint")}
                </p>
              </div>
              <label className="block">
                <span className="mb-1 block text-[11px] tracking-wide text-ink-400">
                  {t("settings.oauthGoogleId")}
                </span>
                <input
                  value={oauthForm.googleClientId}
                  onChange={(event) =>
                    setOauthForm((form) => ({ ...form, googleClientId: event.target.value }))
                  }
                  placeholder={
                    oauthConfig?.builtinGoogle
                      ? t("settings.oauthBuiltinPlaceholder")
                      : "xxxxx.apps.googleusercontent.com"
                  }
                  className={FIELD_CLASS}
                  aria-label={t("settings.oauthGoogleId")}
                />
              </label>
              <label className="block">
                <span className="mb-1 block text-[11px] tracking-wide text-ink-400">
                  {t("settings.oauthGoogleSecret")}
                </span>
                <input
                  type="password"
                  value={oauthForm.googleClientSecret}
                  onChange={(event) =>
                    setOauthForm((form) => ({ ...form, googleClientSecret: event.target.value }))
                  }
                  placeholder={t("settings.oauthGoogleSecretPlaceholder")}
                  className={FIELD_CLASS}
                  aria-label={t("settings.oauthGoogleSecret")}
                />
              </label>
              <label className="block">
                <span className="mb-1 block text-[11px] tracking-wide text-ink-400">
                  {t("settings.oauthMicrosoftId")}
                </span>
                <input
                  value={oauthForm.microsoftClientId}
                  onChange={(event) =>
                    setOauthForm((form) => ({ ...form, microsoftClientId: event.target.value }))
                  }
                  placeholder={
                    oauthConfig?.builtinMicrosoft
                      ? t("settings.oauthBuiltinPlaceholder")
                      : "00000000-0000-0000-0000-000000000000"
                  }
                  className={FIELD_CLASS}
                  aria-label={t("settings.oauthMicrosoftId")}
                />
              </label>
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="text-[11px] leading-relaxed text-ink-400">
                  {oauthConfig
                    ? [
                        oauthConfig.googleReady
                          ? t("settings.oauthGoogleReady")
                          : t("settings.oauthGoogleMissing"),
                        oauthConfig.microsoftReady
                          ? t("settings.oauthMicrosoftReady")
                          : t("settings.oauthMicrosoftMissing"),
                      ].join(" · ")
                    : t("settings.oauthLoading")}
                </p>
                <button
                  type="button"
                  disabled={oauthSaving}
                  onClick={() => void saveOAuth()}
                  className="rounded-sm border border-brass-600 bg-brass-600 px-3 py-1.5 text-xs tracking-wide text-paper-0 transition-colors hover:bg-brass-700 disabled:opacity-60"
                >
                  {oauthSaving ? t("settings.oauthSaving") : t("settings.oauthSave")}
                </button>
              </div>
              {oauthNotice && (
                <p role="status" className="text-[11.5px] text-brass-700">
                  {t("settings.oauthSaved")}
                </p>
              )}
              {oauthError && (
                <p role="alert" className="text-[11.5px] text-danger-600">
                  {oauthError}
                </p>
              )}
              <p className="rounded-sm bg-paper-1/70 px-3 py-2 text-[11px] leading-relaxed text-ink-500">
                {t("settings.oauthFootnote")}
              </p>
            </div>
          )}
        </div>

        <footer className="flex items-center justify-between border-t border-line bg-paper-1/60 px-6 py-4">
          <button
            type="button"
            onClick={onQuit}
            className="rounded-sm border border-line-strong px-3 py-1.5 text-xs tracking-wide text-ink-700 transition-colors hover:border-danger-600 hover:text-danger-600"
          >
            {t("settings.quit")} · Ctrl+Q
          </button>
          <span className="text-[11px] text-ink-300">{t("settings.footer")}</span>
        </footer>
      </div>
    </div>
  );
}
