import { EditorContent, useEditor } from "@tiptap/react";
import StarterKit from "@tiptap/starter-kit";
import { useCallback, useEffect, useRef, useState } from "react";
import type { MessageKey, Translator } from "../i18n";
import { api } from "../lib/api";
import { escapeHtml } from "../lib/compose";
import {
  buildOutgoingInput,
  inspectDraft,
  isEmptyHtml,
  MAX_ATTACHMENT_BYTES,
  readBlobAsBase64,
  type ComposeAttachmentDraft,
  type ComposeDraftState,
} from "../lib/compose";
import { formatBytes, formatListDate } from "../lib/format";
import type { Account, ComposeSettings, OutgoingInput } from "../lib/types";
import { useFeatures } from "../store/features";
import "../styles/compose.css";
import { Icon } from "./icons";

const AUTOSAVE_KEY = "senara.compose.autosave";

interface AutosaveRecord {
  accountId: number;
  to: string;
  cc: string;
  bcc: string;
  subject: string;
  html: string;
  savedAt: number;
}

interface ComposeDialogProps {
  t: Translator;
  locale: string;
  draft: ComposeDraftState;
  accounts: Account[];
  onClose: () => void;
  onSend: (input: OutgoingInput, undoSeconds: number) => Promise<void>;
  onSaveDraft: (input: OutgoingInput) => Promise<void>;
}

function readableError(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  try {
    return JSON.stringify(err);
  } catch {
    return String(err);
  }
}

function readAutosave(): AutosaveRecord | null {
  try {
    const raw = window.localStorage.getItem(AUTOSAVE_KEY);
    if (!raw) return null;
    const record = JSON.parse(raw) as Partial<AutosaveRecord>;
    if (!record || typeof record.html !== "string") return null;
    return {
      accountId: typeof record.accountId === "number" ? record.accountId : 0,
      to: typeof record.to === "string" ? record.to : "",
      cc: typeof record.cc === "string" ? record.cc : "",
      bcc: typeof record.bcc === "string" ? record.bcc : "",
      subject: typeof record.subject === "string" ? record.subject : "",
      html: record.html,
      savedAt: typeof record.savedAt === "number" ? record.savedAt : Date.now(),
    };
  } catch {
    return null;
  }
}

function dropAutosave(): void {
  try {
    window.localStorage.removeItem(AUTOSAVE_KEY);
  } catch {
    // Storage may be unavailable; autosave is best-effort.
  }
}

const TITLE_KEYS: Record<ComposeDraftState["kind"], MessageKey> = {
  new: "compose.titleNew",
  reply: "compose.titleReply",
  replyAll: "compose.titleReplyAll",
  forward: "compose.titleForward",
};

export function ComposeDialog({
  t,
  locale,
  draft,
  accounts,
  onClose,
  onSend,
  onSaveDraft,
}: ComposeDialogProps) {
  const [accountId, setAccountId] = useState(draft.accountId);
  const [to, setTo] = useState(draft.to);
  const [cc, setCc] = useState(draft.cc);
  const [bcc, setBcc] = useState(draft.bcc);
  const [showCc, setShowCc] = useState(draft.showCc || draft.cc.trim() !== "");
  const [showBcc, setShowBcc] = useState(
    draft.showBcc || draft.bcc.trim() !== "",
  );
  const [subject, setSubject] = useState(draft.subject);
  const [attachments, setAttachments] = useState<ComposeAttachmentDraft[]>(
    draft.attachments,
  );
  const [dirty, setDirty] = useState(false);
  const [docVersion, setDocVersion] = useState(0);
  const [sending, setSending] = useState(false);
  const [savingDraft, setSavingDraft] = useState(false);
  const [savedNotice, setSavedNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirmClose, setConfirmClose] = useState(false);
  const [autosaveAt, setAutosaveAt] = useState<number | null>(null);
  const [restoreCandidate, setRestoreCandidate] =
    useState<AutosaveRecord | null>(null);
  const [composeSettings, setComposeSettings] = useState<ComposeSettings>({
    signatures: [],
    templates: [],
    undoSeconds: 5,
  });
  const [contacts, setContacts] = useState<Array<[string, string]>>([]);
  const [showSchedule, setShowSchedule] = useState(false);
  const [scheduleAt, setScheduleAt] = useState("");
  const features = useFeatures((state) => state.flags);
  const [, bumpToolbar] = useState(0);
  const fileInputRef = useRef<HTMLInputElement>(null);

  const editor = useEditor({
    extensions: [StarterKit],
    content: draft.html,
    immediatelyRender: false,
    editorProps: {
      attributes: {
        class: "compose-editor",
        role: "textbox",
        "aria-multiline": "true",
        "aria-label": t("compose.body"),
      },
    },
    onUpdate: () => {
      setDirty(true);
      setSavedNotice(null);
      setError(null);
      setDocVersion((value) => value + 1);
    },
  });

  // Load compose extras (signatures, templates, undo window, contacts).
  useEffect(() => {
    let cancelled = false;
    void api
      .getComposeSettings()
      .then((settings) => {
        if (cancelled) return;
        setComposeSettings(settings);
        if (
          draft.kind === "new" &&
          !draft.html &&
          features.signatures &&
          settings.defaultSignatureId
        ) {
          const signature = settings.signatures.find(
            (item) => item.id === settings.defaultSignatureId,
          );
          if (signature && signature.text.trim()) {
            editor?.commands.setContent(
              `<p></p><p>${escapeHtml(signature.text).replace(/\n/g, "<br>")}</p>`,
            );
          }
        }
      })
      .catch(() => undefined);
    if (features.contactAutocomplete) {
      void api
        .listContacts()
        .then((list) => {
          if (!cancelled) setContacts(list);
        })
        .catch(() => undefined);
    }
    return () => {
      cancelled = true;
    };
  }, [draft.html, draft.kind, editor, features.contactAutocomplete, features.signatures]);

  // Keep toolbar active states in step with the selection / marks.
  useEffect(() => {
    if (!editor) return undefined;
    const bump = () => bumpToolbar((value) => value + 1);
    editor.on("transaction", bump);
    return () => {
      editor.off("transaction", bump);
    };
  }, [editor]);

  // Offer an autosave left behind by an interrupted session (new message only).
  useEffect(() => {
    const pristine =
      draft.kind === "new" && !draft.to && !draft.subject && isEmptyHtml(draft.html);
    if (!pristine) return;
    const record = readAutosave();
    if (!record || record.accountId !== draft.accountId) return;
    const hasContent =
      record.to.trim() !== "" ||
      record.subject.trim() !== "" ||
      !isEmptyHtml(record.html);
    if (hasContent) setRestoreCandidate(record);
  }, [draft]);

  useEffect(() => {
    if (!editor) return undefined;
    const timer = window.setTimeout(() => {
      const html = editor.getHTML();
      if (
        isEmptyHtml(html) &&
        !to.trim() &&
        !cc.trim() &&
        !bcc.trim() &&
        !subject.trim()
      ) {
        return;
      }
      const record: AutosaveRecord = {
        accountId,
        to,
        cc,
        bcc,
        subject,
        html,
        savedAt: Date.now(),
      };
      try {
        window.localStorage.setItem(AUTOSAVE_KEY, JSON.stringify(record));
        setAutosaveAt(record.savedAt);
      } catch {
        // Autosave is best-effort only.
      }
    }, 900);
    return () => window.clearTimeout(timer);
  }, [docVersion, accountId, to, cc, bcc, subject, editor]);

  const touch = useCallback(() => {
    setDirty(true);
    setSavedNotice(null);
    setError(null);
  }, []);

  const buildInput = useCallback((): OutgoingInput => {
    const fromName =
      accounts.find((account) => account.id === accountId)?.displayName ?? "";
    return buildOutgoingInput({
      accountId,
      fromName,
      to,
      cc,
      bcc,
      subject,
      html: editor?.getHTML() ?? "",
      text: editor?.getText() ?? "",
      inReplyTo: draft.inReplyTo,
      references: draft.references,
      attachments,
    });
  }, [
    accountId,
    accounts,
    attachments,
    bcc,
    cc,
    draft.inReplyTo,
    draft.references,
    editor,
    subject,
    to,
  ]);

  const handleSchedule = async () => {
    if (sending || savingDraft) return;
    const epoch = scheduleAt ? Math.floor(new Date(scheduleAt).getTime() / 1000) : 0;
    if (!epoch || epoch <= Math.floor(Date.now() / 1000)) {
      setError(t("compose.errorSchedule"));
      return;
    }
    const inspection = inspectDraft({ to, cc, bcc, subject, html: editor?.getHTML() ?? "" });
    if (inspection.recipients.length === 0) {
      setError(t("compose.errorNoRecipient"));
      return;
    }
    if (inspection.invalid.length > 0) {
      setError(t("compose.errorBadAddress", { list: inspection.invalid.join(", ") }));
      return;
    }
    setSending(true);
    setError(null);
    try {
      await onSend({ ...buildInput(), scheduleAt: epoch }, 0);
      setSavedNotice(t("compose.scheduled"));
      setShowSchedule(false);
      dropAutosave();
    } catch (err) {
      setError(t("compose.errorSend", { reason: readableError(err) }));
    } finally {
      setSending(false);
    }
  };

  const insertSignature = (id: string) => {
    const signature = composeSettings.signatures.find((item) => item.id === id);
    if (!signature) return;
    editor?.chain().focus("end").insertContent(
      `<p>${escapeHtml(signature.text).replace(/\n/g, "<br>")}</p>`,
    ).run();
    touch();
  };

  const applyTemplate = (id: string) => {
    const template = composeSettings.templates.find((item) => item.id === id);
    if (!template) return;
    if (template.subject) {
      setSubject(template.subject);
    }
    editor?.commands.setContent(
      `<p>${escapeHtml(template.body).replace(/\n/g, "<br>")}</p>`,
    );
    touch();
  };

  const handleSend = useCallback(async () => {
    if (sending || savingDraft) return;
    const inspection = inspectDraft({
      to,
      cc,
      bcc,
      subject,
      html: editor?.getHTML() ?? "",
    });
    if (inspection.recipients.length === 0) {
      setError(t("compose.errorNoRecipient"));
      return;
    }
    if (inspection.invalid.length > 0) {
      setError(t("compose.errorBadAddress", { list: inspection.invalid.join(", ") }));
      return;
    }
    setSending(true);
    setError(null);
    setSavedNotice(null);
    try {
      const undoSeconds = features.undoSend ? composeSettings.undoSeconds : 0;
      await onSend(buildInput(), undoSeconds);
      dropAutosave();
    } catch (err) {
      setError(t("compose.errorSend", { reason: readableError(err) }));
    } finally {
      setSending(false);
    }
  }, [
    bcc,
    buildInput,
    cc,
    composeSettings.undoSeconds,
    editor,
    features.undoSend,
    onSend,
    savingDraft,
    sending,
    subject,
    t,
    to,
  ]);

  const saveDraftInternal = useCallback(async (): Promise<boolean> => {
    if (sending || savingDraft) return false;
    const inspection = inspectDraft({
      to,
      cc,
      bcc,
      subject,
      html: editor?.getHTML() ?? "",
    });
    if (inspection.invalid.length > 0) {
      setError(
        t("compose.errorBadAddress", { list: inspection.invalid.join(", ") }),
      );
      return false;
    }
    if (inspection.isBlank && attachments.length === 0) {
      setError(t("compose.errorEmpty"));
      return false;
    }
    setSavingDraft(true);
    setError(null);
    setSavedNotice(null);
    try {
      await onSaveDraft(buildInput());
      setSavedNotice(t("compose.draftSaved"));
      setDirty(false);
      setConfirmClose(false);
      dropAutosave();
      setAutosaveAt(null);
      return true;
    } catch (err) {
      setError(t("compose.errorDraft", { reason: readableError(err) }));
      return false;
    } finally {
      setSavingDraft(false);
    }
  }, [
    attachments.length,
    bcc,
    buildInput,
    cc,
    editor,
    onSaveDraft,
    savingDraft,
    sending,
    subject,
    t,
    to,
  ]);

  const hasContent = useCallback((): boolean => {
    const inspection = inspectDraft({
      to,
      cc,
      bcc,
      subject,
      html: editor?.getHTML() ?? "",
    });
    return !inspection.isBlank || attachments.length > 0;
  }, [attachments.length, bcc, cc, editor, subject, to]);

  const requestClose = useCallback(() => {
    if (sending) return;
    if (!dirty && !hasContent()) {
      onClose();
      return;
    }
    setConfirmClose(true);
  }, [dirty, hasContent, onClose, sending]);

  const discardAndClose = useCallback(() => {
    dropAutosave();
    onClose();
  }, [onClose]);

  const saveAndClose = useCallback(async () => {
    if (await saveDraftInternal()) onClose();
  }, [onClose, saveDraftInternal]);

  // Window-level keys: Escape asks before discarding, Ctrl/Cmd+Enter sends.
  const actionsRef = useRef({ requestClose, handleSend, confirmClose, setConfirmClose });
  actionsRef.current = { requestClose, handleSend, confirmClose, setConfirmClose };
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        const actions = actionsRef.current;
        if (actions.confirmClose) actions.setConfirmClose(false);
        else actions.requestClose();
      } else if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
        event.preventDefault();
        void actionsRef.current.handleSend();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const restoreAutosave = () => {
    if (!restoreCandidate) return;
    if (
      accounts.some((account) => account.id === restoreCandidate.accountId)
    ) {
      setAccountId(restoreCandidate.accountId);
    }
    setTo(restoreCandidate.to);
    setCc(restoreCandidate.cc);
    setBcc(restoreCandidate.bcc);
    if (restoreCandidate.cc.trim()) setShowCc(true);
    if (restoreCandidate.bcc.trim()) setShowBcc(true);
    setSubject(restoreCandidate.subject);
    editor?.commands.setContent(restoreCandidate.html || "<p></p>");
    setRestoreCandidate(null);
    setDirty(true);
    setDocVersion((value) => value + 1);
  };

  const ignoreAutosave = () => {
    setRestoreCandidate(null);
    dropAutosave();
    setAutosaveAt(null);
  };

  const addFiles = async (files: File[]) => {
    const added: ComposeAttachmentDraft[] = [];
    for (const file of files) {
      if (file.size > MAX_ATTACHMENT_BYTES) {
        setError(t("compose.tooLarge", { name: file.name }));
        continue;
      }
      try {
        const dataBase64 = await readBlobAsBase64(file);
        added.push({
          id: `${Date.now()}-${Math.random().toString(36).slice(2, 9)}`,
          filename: file.name || "attachment",
          contentType: file.type || "application/octet-stream",
          size: file.size,
          dataBase64,
        });
      } catch {
        setError(t("compose.errorAttach", { name: file.name }));
      }
    }
    if (added.length > 0) {
      setAttachments((previous) => [...previous, ...added]);
      touch();
    }
  };

  const removeAttachment = (id: string) => {
    setAttachments((previous) =>
      previous.filter((attachment) => attachment.id !== id),
    );
    touch();
  };

  if (!editor) {
    return (
      <div
        className="fixed inset-0 z-50 flex items-center justify-center bg-ink-900/30 p-6"
        role="dialog"
        aria-modal="true"
        aria-label={t(TITLE_KEYS[draft.kind])}
      >
        <div className="w-full max-w-[760px] rounded-[6px] border border-line-strong bg-paper-0 px-6 py-8 text-center text-[12px] text-ink-400">
          {t("compose.body")}
        </div>
      </div>
    );
  }

  const tools: Array<{
    id: string;
    label: string;
    title: string;
    active: boolean;
    action: () => void;
    className?: string;
  }> = [
    {
      id: "bold",
      label: "B",
      title: t("compose.format.bold"),
      active: editor.isActive("bold"),
      action: () => editor.chain().focus().toggleBold().run(),
      className: "font-semibold",
    },
    {
      id: "italic",
      label: "I",
      title: t("compose.format.italic"),
      active: editor.isActive("italic"),
      action: () => editor.chain().focus().toggleItalic().run(),
      className: "font-body italic",
    },
    {
      id: "underline",
      label: "U",
      title: t("compose.format.underline"),
      active: editor.isActive("underline"),
      action: () => editor.chain().focus().toggleUnderline().run(),
      className: "underline underline-offset-2",
    },
    {
      id: "strike",
      label: "S",
      title: t("compose.format.strike"),
      active: editor.isActive("strike"),
      action: () => editor.chain().focus().toggleStrike().run(),
      className: "line-through",
    },
    {
      id: "bulletList",
      label: "•",
      title: t("compose.format.bulletList"),
      active: editor.isActive("bulletList"),
      action: () => editor.chain().focus().toggleBulletList().run(),
    },
    {
      id: "orderedList",
      label: "1.",
      title: t("compose.format.orderedList"),
      active: editor.isActive("orderedList"),
      action: () => editor.chain().focus().toggleOrderedList().run(),
    },
    {
      id: "blockquote",
      label: "❝",
      title: t("compose.format.blockquote"),
      active: editor.isActive("blockquote"),
      action: () => editor.chain().focus().toggleBlockquote().run(),
    },
    {
      id: "code",
      label: "</>",
      title: t("compose.format.code"),
      active: editor.isActive("code"),
      action: () => editor.chain().focus().toggleCode().run(),
      className: "font-mono text-[10.5px]",
    },
  ];

  const selectedAccount = accounts.find((account) => account.id === accountId);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-ink-900/30 p-6 backdrop-blur-[1px]"
      role="dialog"
      aria-modal="true"
      aria-label={t(TITLE_KEYS[draft.kind])}
      data-testid="compose-dialog"
    >
      {features.contactAutocomplete && contacts.length > 0 && (
        <datalist id="senara-contacts">
          {contacts.map(([name, addr]) => (
            <option key={addr} value={addr}>
              {name}
            </option>
          ))}
        </datalist>
      )}
      <div className="flex max-h-[88vh] w-full max-w-[760px] flex-col overflow-hidden rounded-[6px] border border-line-strong bg-paper-0 shadow-[0_30px_70px_-30px_rgba(30,28,25,0.55)]">
        <header className="flex items-center justify-between border-b border-line px-5 py-3">
          <div className="flex items-baseline gap-3">
            <h2 className="font-body text-[18px] text-ink-900">
              {t(TITLE_KEYS[draft.kind])}
            </h2>
            <span className="text-[10px] tracking-[0.22em] text-ink-300 uppercase">
              Senara Mail
            </span>
          </div>
          <button
            type="button"
            aria-label={t("compose.close")}
            onClick={requestClose}
            className="rounded-sm p-1 text-ink-400 transition-colors hover:bg-paper-2 hover:text-ink-900"
          >
            <Icon name="close" size={14} />
          </button>
        </header>

        {restoreCandidate && (
          <div className="flex items-center justify-between gap-3 border-b border-brass-300 bg-brass-100/70 px-5 py-2 text-[12px] text-ink-700">
            <span className="min-w-0 truncate">
              {t("compose.restoreTitle", {
                time: formatListDate(
                  Math.floor(restoreCandidate.savedAt / 1000),
                  locale,
                ),
              })}
            </span>
            <span className="flex shrink-0 items-center gap-2">
              <button
                type="button"
                onClick={restoreAutosave}
                className="rounded-sm border border-brass-600 px-2 py-0.5 text-brass-700 transition-colors hover:bg-paper-0"
              >
                {t("compose.restore")}
              </button>
              <button
                type="button"
                onClick={ignoreAutosave}
                className="rounded-sm px-2 py-0.5 text-ink-600 transition-colors hover:text-ink-900"
              >
                {t("compose.ignore")}
              </button>
            </span>
          </div>
        )}

        <div className="flex items-center gap-3 border-b border-line px-5 py-2 text-[12.5px]">
          <span className="w-12 shrink-0 text-[11px] tracking-wide text-ink-400">
            {t("compose.from")}
          </span>
          {accounts.length > 1 ? (
            <select
              value={accountId}
              onChange={(event) => {
                setAccountId(Number(event.target.value));
                touch();
              }}
              aria-label={t("compose.from")}
              className="min-w-0 flex-1 cursor-pointer bg-transparent text-ink-900 outline-none"
            >
              {accounts.map((account) => (
                <option key={account.id} value={account.id}>
                  {account.displayName
                    ? `${account.displayName} · ${account.email}`
                    : account.email}
                </option>
              ))}
            </select>
          ) : (
            <span className="min-w-0 flex-1 truncate text-ink-900">
              {selectedAccount
                ? `${selectedAccount.displayName ? `${selectedAccount.displayName} · ` : ""}${selectedAccount.email}`
                : "—"}
            </span>
          )}
        </div>

        <div className="flex items-center gap-3 border-b border-line px-5 py-2 text-[12.5px]">
          <label
            htmlFor="compose-to"
            className="w-12 shrink-0 text-[11px] tracking-wide text-ink-400"
          >
            {t("compose.to")}
          </label>
          <input
            id="compose-to"
            list={features.contactAutocomplete ? "senara-contacts" : undefined}
            value={to}
            onChange={(event) => {
              setTo(event.target.value);
              touch();
            }}
            placeholder={t("compose.recipientsPlaceholder")}
            autoComplete="off"
            spellCheck={false}
            className="min-w-0 flex-1 bg-transparent text-ink-900 outline-none placeholder:text-ink-300"
          />
          <span className="flex shrink-0 items-center gap-2 text-[11px] text-ink-400">
            {!showCc && (
              <button
                type="button"
                onClick={() => setShowCc(true)}
                className="transition-colors hover:text-brass-700"
              >
                {t("compose.addCc")}
              </button>
            )}
            {!showBcc && (
              <button
                type="button"
                onClick={() => setShowBcc(true)}
                className="transition-colors hover:text-brass-700"
              >
                {t("compose.addBcc")}
              </button>
            )}
          </span>
        </div>

        {showCc && (
          <div className="flex items-center gap-3 border-b border-line px-5 py-2 text-[12.5px]">
            <label
              htmlFor="compose-cc"
              className="w-12 shrink-0 text-[11px] tracking-wide text-ink-400"
            >
              {t("compose.cc")}
            </label>
            <input
              id="compose-cc"
              list={features.contactAutocomplete ? "senara-contacts" : undefined}
              value={cc}
              onChange={(event) => {
                setCc(event.target.value);
                touch();
              }}
              placeholder={t("compose.recipientsPlaceholder")}
              autoComplete="off"
              spellCheck={false}
              className="min-w-0 flex-1 bg-transparent text-ink-900 outline-none placeholder:text-ink-300"
            />
          </div>
        )}

        {showBcc && (
          <div className="flex items-center gap-3 border-b border-line px-5 py-2 text-[12.5px]">
            <label
              htmlFor="compose-bcc"
              className="w-12 shrink-0 text-[11px] tracking-wide text-ink-400"
            >
              {t("compose.bcc")}
            </label>
            <input
              id="compose-bcc"
              list={features.contactAutocomplete ? "senara-contacts" : undefined}
              value={bcc}
              onChange={(event) => {
                setBcc(event.target.value);
                touch();
              }}
              placeholder={t("compose.recipientsPlaceholder")}
              autoComplete="off"
              spellCheck={false}
              className="min-w-0 flex-1 bg-transparent text-ink-900 outline-none placeholder:text-ink-300"
            />
          </div>
        )}

        <div className="flex items-center gap-3 border-b border-line px-5 py-2 text-[12.5px]">
          <label
            htmlFor="compose-subject"
            className="w-12 shrink-0 text-[11px] tracking-wide text-ink-400"
          >
            {t("compose.subject")}
          </label>
          <input
            id="compose-subject"
            value={subject}
            onChange={(event) => {
              setSubject(event.target.value);
              touch();
            }}
            placeholder={t("compose.subjectPlaceholder")}
            autoComplete="off"
            className="min-w-0 flex-1 bg-transparent text-ink-900 outline-none placeholder:text-ink-300"
          />
        </div>

        <div className="flex items-center gap-0.5 border-b border-line bg-paper-1/60 px-4 py-1.5">
          {tools.map((tool) => (
            <button
              key={tool.id}
              type="button"
              title={tool.title}
              aria-label={tool.title}
              aria-pressed={tool.active}
              onMouseDown={(event) => event.preventDefault()}
              onClick={tool.action}
              className={[
                "h-7 min-w-7 rounded-sm px-1.5 text-[12px] transition-colors",
                tool.className ?? "",
                tool.active
                  ? "bg-brass-100 text-brass-700"
                  : "text-ink-600 hover:bg-paper-2 hover:text-ink-900",
              ].join(" ")}
            >
              {tool.label}
            </button>
          ))}
          <span className="mx-1.5 h-4 w-px bg-line" />
          <button
            type="button"
            onClick={() => fileInputRef.current?.click()}
            className="inline-flex items-center gap-1.5 rounded-sm px-1.5 py-1 text-[11.5px] text-ink-600 transition-colors hover:bg-paper-2 hover:text-ink-900"
          >
            <Icon name="paperclip" size={13} />
            {t("compose.addAttachment")}
          </button>
          <input
            ref={fileInputRef}
            type="file"
            multiple
            data-testid="compose-file-input"
            className="hidden"
            onChange={(event) => {
              const files = Array.from(event.target.files ?? []);
              event.target.value = "";
              void addFiles(files);
            }}
          />
          {features.signatures && composeSettings.signatures.length > 0 && (
            <select
              defaultValue=""
              aria-label={t("compose.signature")}
              onChange={(event) => insertSignature(event.target.value)}
              className="ml-1 max-w-[130px] rounded-sm border border-line bg-paper-0 px-1.5 py-1 text-[11px] text-ink-600 outline-none"
            >
              <option value="">{t("compose.signature")}</option>
              {composeSettings.signatures.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </select>
          )}
          {features.templates && composeSettings.templates.length > 0 && (
            <select
              defaultValue=""
              aria-label={t("compose.template")}
              onChange={(event) => applyTemplate(event.target.value)}
              className="ml-1 max-w-[130px] rounded-sm border border-line bg-paper-0 px-1.5 py-1 text-[11px] text-ink-600 outline-none"
            >
              <option value="">{t("compose.template")}</option>
              {composeSettings.templates.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </select>
          )}
          {features.scheduledSend && (
            <button
              type="button"
              onClick={() => setShowSchedule((value) => !value)}
              className="ml-1 rounded-sm px-1.5 py-1 text-[11.5px] text-ink-600 transition-colors hover:bg-paper-2 hover:text-ink-900"
            >
              {t("compose.schedule")}
            </button>
          )}
        </div>

        {showSchedule && features.scheduledSend && (
          <div className="flex items-center gap-2 border-b border-line bg-paper-1/70 px-5 py-2 text-[11.5px]">
            <label htmlFor="compose-schedule-at" className="text-ink-600">
              {t("compose.scheduleAt")}
            </label>
            <input
              id="compose-schedule-at"
              type="datetime-local"
              value={scheduleAt}
              onChange={(event) => setScheduleAt(event.target.value)}
              className="rounded-sm border border-line bg-paper-0 px-2 py-1 text-ink-900 outline-none focus:border-brass-600"
            />
            <button
              type="button"
              disabled={sending || savingDraft}
              onClick={() => void handleSchedule()}
              className="rounded-sm border border-brass-600 bg-brass-600 px-2.5 py-1 text-paper-0 transition-colors hover:bg-brass-700 disabled:opacity-50"
            >
              {t("compose.schedule")}
            </button>
          </div>
        )}

        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
          <EditorContent editor={editor} />
        </div>

        {attachments.length > 0 && (
          <div className="border-t border-line bg-paper-1/50 px-5 py-2">
            <div className="text-[10px] tracking-[0.22em] text-ink-400 uppercase">
              {t("compose.attachments")}
            </div>
            <ul className="mt-1.5 flex flex-wrap gap-2">
              {attachments.map((attachment) => (
                <li
                  key={attachment.id}
                  className="flex items-center gap-2 rounded-sm border border-line bg-paper-0 px-2.5 py-1 text-[12px] text-ink-700"
                >
                  <Icon
                    name="paperclip"
                    size={12}
                    className="text-ink-400"
                  />
                  <span className="max-w-[220px] truncate">
                    {attachment.filename}
                  </span>
                  <span className="text-[11px] text-ink-400">
                    {formatBytes(attachment.size)}
                  </span>
                  <button
                    type="button"
                    aria-label={`${t("compose.removeAttachment")} ${attachment.filename}`}
                    onClick={() => removeAttachment(attachment.id)}
                    className="rounded-sm p-0.5 text-ink-400 transition-colors hover:text-danger-600"
                  >
                    <Icon name="close" size={11} />
                  </button>
                </li>
              ))}
            </ul>
          </div>
        )}

        {error && (
          <div
            role="alert"
            className="border-t border-danger-600/30 bg-paper-0 px-5 py-2 text-[12px] break-words text-danger-600"
          >
            {error}
          </div>
        )}

        {confirmClose ? (
          <div className="flex items-center justify-between gap-3 border-t border-brass-300 bg-brass-100/70 px-5 py-2.5 text-[12px] text-ink-700">
            <span className="min-w-0 truncate">{t("compose.discardTitle")}</span>
            <span className="flex shrink-0 items-center gap-2">
              <button
                type="button"
                onClick={() => setConfirmClose(false)}
                className="rounded-sm border border-line-strong bg-paper-0 px-2.5 py-1 transition-colors hover:text-ink-900"
              >
                {t("compose.keepEditing")}
              </button>
              <button
                type="button"
                disabled={savingDraft || sending}
                onClick={() => void saveAndClose()}
                className="rounded-sm border border-brass-600 px-2.5 py-1 text-brass-700 transition-colors hover:bg-paper-0 disabled:opacity-50"
              >
                {savingDraft ? t("compose.savingDraft") : t("compose.saveAndClose")}
              </button>
              <button
                type="button"
                disabled={sending}
                onClick={discardAndClose}
                className="rounded-sm px-2 py-1 text-danger-600 transition-colors hover:bg-paper-0 disabled:opacity-50"
              >
                {t("compose.discard")}
              </button>
            </span>
          </div>
        ) : (
          <footer className="flex items-center gap-3 border-t border-line bg-paper-1/50 px-5 py-3">
            <button
              type="button"
              onClick={() => void handleSend()}
              disabled={sending || savingDraft}
              className="inline-flex items-center gap-2 rounded-sm border border-brass-600 bg-brass-600 px-4 py-1.5 text-[12.5px] tracking-wide text-paper-0 transition-colors hover:bg-brass-700 disabled:opacity-60"
            >
              {sending ? t("compose.sending") : t("compose.send")}
            </button>
            <button
              type="button"
              onClick={() => void saveDraftInternal()}
              disabled={sending || savingDraft}
              className="rounded-sm border border-line-strong px-3 py-1.5 text-[12px] text-ink-700 transition-colors hover:border-brass-600 hover:text-brass-700 disabled:opacity-60"
            >
              {savingDraft ? t("compose.savingDraft") : t("compose.saveDraft")}
            </button>
            <span className="min-w-0 flex-1 text-right text-[11px] text-ink-400">
              <span className="block truncate">
                {savedNotice ??
                  (autosaveAt
                    ? t("compose.autosaved")
                    : t("compose.shortcutHint"))}
              </span>
            </span>
          </footer>
        )}
      </div>
    </div>
  );
}
