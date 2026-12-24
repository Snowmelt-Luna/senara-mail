import { useEffect, useMemo, useState } from "react";
import type { Locale, Translator } from "../i18n";
import { api } from "../lib/api";
import type { Account, AccountInput, ProviderPreset, TlsSetting } from "../lib/types";

interface AccountWizardProps {
  open: boolean;
  t: Translator;
  locale: Locale;
  onClose: () => void;
  onSubmit: (input: AccountInput) => Promise<Account>;
}

const EMPTY_PRESET: ProviderPreset = {
  id: "generic",
  labelZh: "自定义 IMAP",
  labelEn: "Custom IMAP",
  imapHost: "",
  imapPort: 993,
  imapTls: "implicit",
  smtpHost: "",
  smtpPort: 465,
  smtpTls: "implicit",
  authNoteZh: "",
  authNoteEn: "",
};

/** Domains whose providers no longer accept password / authorisation-code login. */
const OAUTH_ONLY_DOMAINS = ["outlook.com", "hotmail.com", "live.com", "msn.com", "outlook.cn"];

const INPUT_CLASS =
  "w-full rounded-sm border border-line bg-paper-0 px-2.5 py-1.5 text-[13px] text-ink-900 outline-none transition-colors placeholder:text-ink-300 focus:border-brass-600";
const LABEL_CLASS = "mb-1 block text-[11px] tracking-wide text-ink-400";

function TlsSelect({
  value,
  onChange,
  t,
  label,
}: {
  value: TlsSetting;
  onChange: (next: TlsSetting) => void;
  t: Translator;
  label: string;
}) {
  return (
    <label className="block">
      <span className={LABEL_CLASS}>{label}</span>
      <select
        value={value}
        onChange={(event) => onChange(event.target.value as TlsSetting)}
        className={INPUT_CLASS}
        aria-label={label}
      >
        <option value="implicit">{t("wizard.tls.implicit")}</option>
        <option value="starttls">{t("wizard.tls.starttls")}</option>
        <option value="none">{t("wizard.tls.none")}</option>
      </select>
    </label>
  );
}

export function AccountWizard({
  open,
  t,
  locale,
  onClose,
  onSubmit,
}: AccountWizardProps) {
  const [presets, setPresets] = useState<ProviderPreset[]>([]);
  const [presetId, setPresetId] = useState("generic");
  const [email, setEmail] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [password, setPassword] = useState("");
  const [username, setUsername] = useState("");
  const [imapHost, setImapHost] = useState("");
  const [imapPort, setImapPort] = useState("993");
  const [imapTls, setImapTls] = useState<TlsSetting>("implicit");
  const [smtpHost, setSmtpHost] = useState("");
  const [smtpPort, setSmtpPort] = useState("465");
  const [smtpTls, setSmtpTls] = useState<TlsSetting>("implicit");
  const [advanced, setAdvanced] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [oauthHint, setOauthHint] = useState(false);

  useEffect(() => {
    if (!open) return;
    setPresetId("generic");
    setEmail("");
    setDisplayName("");
    setPassword("");
    setUsername("");
    setImapHost("");
    setImapPort("993");
    setImapTls("implicit");
    setSmtpHost("");
    setSmtpPort("465");
    setSmtpTls("implicit");
    setAdvanced(false);
    setSubmitting(false);
    setError(null);
    setOauthHint(false);
    let cancelled = false;
    void api
      .providerPresets()
      .then((list) => {
        if (!cancelled) setPresets(list);
      })
      .catch(() => {
        if (!cancelled) setPresets([]);
      });
    return () => {
      cancelled = true;
    };
  }, [open]);

  const current = useMemo(
    () => presets.find((preset) => preset.id === presetId) ?? EMPTY_PRESET,
    [presets, presetId],
  );

  const applyPreset = (preset: ProviderPreset) => {
    setPresetId(preset.id);
    setImapHost(preset.imapHost);
    setImapPort(String(preset.imapPort));
    setImapTls(preset.imapTls);
    setSmtpHost(preset.smtpHost);
    setSmtpPort(String(preset.smtpPort));
    setSmtpTls(preset.smtpTls);
    setError(null);
    if (preset.id === "generic") setAdvanced(true);
  };

  const handleEmailBlur = async () => {
    const trimmed = email.trim().toLowerCase();
    const domain = trimmed.includes("@") ? trimmed.split("@")[1] ?? "" : "";
    setOauthHint(OAUTH_ONLY_DOMAINS.includes(domain));
    if (!trimmed.includes("@") || presetId !== "generic") return;
    try {
      const guessed = await api.guessProvider(trimmed);
      if (guessed.id !== "generic") {
        applyPreset(guessed);
      }
    } catch {
      // Domain guessing is best-effort.
    }
  };

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    setError(null);
    const trimmedEmail = email.trim().toLowerCase();
    if (!trimmedEmail || !trimmedEmail.includes("@")) {
      setError(t("wizard.errorEmail"));
      return;
    }
    if (!password) {
      setError(t("wizard.errorPassword"));
      return;
    }
    const host = imapHost.trim();
    if (!host) {
      setError(t("wizard.errorImap"));
      return;
    }
    const parsedImapPort = Number.parseInt(imapPort, 10);
    const parsedSmtpPort = Number.parseInt(smtpPort, 10);
    const input: AccountInput = {
      email: trimmedEmail,
      displayName: displayName.trim(),
      provider: presetId,
      imapHost: host,
      imapPort: Number.isFinite(parsedImapPort) ? parsedImapPort : 993,
      imapTls,
      smtpHost: smtpHost.trim(),
      smtpPort: Number.isFinite(parsedSmtpPort) ? parsedSmtpPort : 465,
      smtpTls,
      username: username.trim(),
      password,
    };
    setSubmitting(true);
    try {
      await onSubmit(input);
      onClose();
    } catch (err) {
      setError(typeof err === "string" ? err : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  if (!open) return null;

  const note = locale === "zh-CN" ? current.authNoteZh : current.authNoteEn;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-ink-900/25 p-6"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !submitting) onClose();
      }}
    >
      <form
        role="dialog"
        aria-modal="true"
        aria-label={t("wizard.title")}
        onSubmit={(event) => void handleSubmit(event)}
        className="max-h-[92vh] w-[560px] max-w-full overflow-y-auto rounded-lg border border-line bg-paper-0 shadow-[0_24px_60px_-24px_rgba(30,28,25,0.35)]"
      >
        <header className="flex items-baseline justify-between border-b border-line px-6 py-4">
          <div>
            <h2 className="font-display text-2xl text-ink-900">{t("wizard.title")}</h2>
            <p className="mt-1 text-[12px] text-ink-400">{t("wizard.subtitle")}</p>
          </div>
          <button
            type="button"
            onClick={onClose}
            disabled={submitting}
            className="text-xs tracking-wide text-ink-400 transition-colors hover:text-ink-900 disabled:opacity-40"
          >
            {t("wizard.cancel")} · Esc
          </button>
        </header>

        <div className="space-y-4 px-6 py-5">
          <div>
            <span className={LABEL_CLASS}>{t("wizard.preset")}</span>
            <div className="flex flex-wrap gap-2">
              {presets.map((preset) => {
                const active = preset.id === presetId;
                return (
                  <button
                    key={preset.id}
                    type="button"
                    onClick={() => applyPreset(preset)}
                    className={[
                      "rounded-sm border px-3 py-1.5 text-[12.5px] transition-colors",
                      active
                        ? "border-brass-600 bg-brass-100 text-ink-900"
                        : "border-line text-ink-600 hover:border-line-strong hover:text-ink-900",
                    ].join(" ")}
                  >
                    {locale === "zh-CN" ? preset.labelZh : preset.labelEn}
                  </button>
                );
              })}
            </div>
            {note && (
              <p className="mt-2 rounded-sm bg-brass-100/50 px-2.5 py-1.5 text-[11.5px] leading-relaxed text-ink-600">
                {note}
              </p>
            )}
          </div>

          <div className="grid grid-cols-2 gap-3">
            <label className="col-span-2 block">
              <span className={LABEL_CLASS}>{t("wizard.email")}</span>
              <input
                type="email"
                value={email}
                onChange={(event) => setEmail(event.target.value)}
                onBlur={() => void handleEmailBlur()}
                placeholder={t("wizard.emailPlaceholder")}
                autoComplete="email"
                className={INPUT_CLASS}
                aria-label={t("wizard.email")}
              />
            </label>
            {oauthHint && (
              <p
                role="status"
                className="col-span-2 rounded-sm border border-danger-600/30 bg-danger-600/5 px-2.5 py-1.5 text-[11.5px] leading-relaxed text-danger-600"
              >
                {t("wizard.outlookUnsupported")}
              </p>
            )}
            <label className="block">
              <span className={LABEL_CLASS}>{t("wizard.displayName")}</span>
              <input
                value={displayName}
                onChange={(event) => setDisplayName(event.target.value)}
                placeholder={t("wizard.displayNamePlaceholder")}
                className={INPUT_CLASS}
                aria-label={t("wizard.displayName")}
              />
            </label>
            <label className="block">
              <span className={LABEL_CLASS}>{t("wizard.password")}</span>
              <input
                type="password"
                value={password}
                onChange={(event) => setPassword(event.target.value)}
                placeholder={t("wizard.passwordPlaceholder")}
                autoComplete="current-password"
                className={INPUT_CLASS}
                aria-label={t("wizard.password")}
              />
            </label>
          </div>

          <div>
            <button
              type="button"
              onClick={() => setAdvanced((value) => !value)}
              aria-expanded={advanced}
              className="text-[12px] tracking-wide text-ink-600 underline-offset-2 transition-colors hover:text-ink-900 hover:underline"
            >
              {advanced ? "− " : "+ "}
              {t("wizard.advanced")}
            </button>
          </div>

          {advanced && (
            <div className="grid grid-cols-2 gap-3 rounded-sm border border-line bg-paper-1/50 p-3">
              <label className="col-span-2 block">
                <span className={LABEL_CLASS}>{t("wizard.username")}</span>
                <input
                  value={username}
                  onChange={(event) => setUsername(event.target.value)}
                  placeholder={t("wizard.usernameHint")}
                  className={INPUT_CLASS}
                  aria-label={t("wizard.username")}
                />
              </label>
              <label className="block">
                <span className={LABEL_CLASS}>{t("wizard.imapHost")}</span>
                <input
                  value={imapHost}
                  onChange={(event) => setImapHost(event.target.value)}
                  placeholder="imap.example.com"
                  className={INPUT_CLASS}
                  aria-label={t("wizard.imapHost")}
                />
              </label>
              <div className="grid grid-cols-2 gap-3">
                <label className="block">
                  <span className={LABEL_CLASS}>{t("wizard.imapPort")}</span>
                  <input
                    inputMode="numeric"
                    value={imapPort}
                    onChange={(event) => setImapPort(event.target.value)}
                    className={INPUT_CLASS}
                    aria-label={t("wizard.imapPort")}
                  />
                </label>
                <TlsSelect
                  value={imapTls}
                  onChange={setImapTls}
                  t={t}
                  label={t("wizard.imapTls")}
                />
              </div>
              <label className="block">
                <span className={LABEL_CLASS}>{t("wizard.smtpHost")}</span>
                <input
                  value={smtpHost}
                  onChange={(event) => setSmtpHost(event.target.value)}
                  placeholder="smtp.example.com"
                  className={INPUT_CLASS}
                  aria-label={t("wizard.smtpHost")}
                />
              </label>
              <div className="grid grid-cols-2 gap-3">
                <label className="block">
                  <span className={LABEL_CLASS}>{t("wizard.smtpPort")}</span>
                  <input
                    inputMode="numeric"
                    value={smtpPort}
                    onChange={(event) => setSmtpPort(event.target.value)}
                    className={INPUT_CLASS}
                    aria-label={t("wizard.smtpPort")}
                  />
                </label>
                <TlsSelect
                  value={smtpTls}
                  onChange={setSmtpTls}
                  t={t}
                  label={t("wizard.smtpTls")}
                />
              </div>
            </div>
          )}

          {error && (
            <div
              role="alert"
              className="rounded-sm border border-danger-600/40 bg-danger-600/5 px-3 py-2 text-[12.5px] text-danger-600"
            >
              {error}
            </div>
          )}
        </div>

        <footer className="flex items-center justify-end gap-2 border-t border-line bg-paper-1/60 px-6 py-3.5">
          <button
            type="button"
            onClick={onClose}
            disabled={submitting}
            className="rounded-sm border border-line-strong px-3 py-1.5 text-xs tracking-wide text-ink-700 transition-colors hover:text-ink-900 disabled:opacity-40"
          >
            {t("wizard.cancel")}
          </button>
          <button
            type="submit"
            disabled={submitting}
            className="rounded-sm border border-brass-600 bg-brass-600 px-3.5 py-1.5 text-xs tracking-wide text-paper-0 transition-colors hover:bg-brass-700 disabled:opacity-60"
          >
            {submitting ? t("wizard.submitting") : t("wizard.submit")}
          </button>
        </footer>
      </form>
    </div>
  );
}
