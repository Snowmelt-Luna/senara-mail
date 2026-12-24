import { useEffect, useMemo, useRef, useState } from "react";
import type { Translator } from "../i18n";
import { api } from "../lib/api";
import { formatBytes, formatFullDate, formatListDate, formatSender } from "../lib/format";
import { useFeatures } from "../store/features";
import { buildEmailDocument } from "../lib/html";
import type { Attachment, Message, MessageBody } from "../lib/types";
import { Emblem } from "./Emblem";
import { Icon } from "./icons";

interface ReadingPaneProps {
  t: Translator;
  locale: string;
  message: Message | null;
  body: MessageBody | null;
  loading: boolean;
  error: string | null;
  attachments: Attachment[];
  cidMap: Record<string, string>;
  /** Other messages in the same conversation (newest first), when threaded. */
  threadMessages?: Message[];
  onSelectThreadMessage?: (messageId: number) => void;
  onToggleStar: (message: Message) => void;
  onSetRead: (message: Message, read: boolean) => void;
  onReply: (message: Message) => void;
  onReplyAll: (message: Message) => void;
  onForward: (message: Message) => void;
  onOpenExternal: (url: string) => void;
  onRetry: () => void;
}

export function ReadingPane({
  t,
  locale,
  message,
  body,
  loading,
  error,
  attachments,
  cidMap,
  threadMessages = [],
  onSelectThreadMessage,
  onToggleStar,
  onSetRead,
  onReply,
  onReplyAll,
  onForward,
  onOpenExternal,
  onRetry,
}: ReadingPaneProps) {
  const [plainMode, setPlainMode] = useState(false);
  const [allowRemote, setAllowRemote] = useState(false);
  const exportsEnabled = useFeatures((state) => state.flags.exports);
  const iframeRef = useRef<HTMLIFrameElement>(null);

  const handleExport = async (format: "eml" | "html" | "md") => {
    if (!message) return;
    try {
      const result = await api.exportMessage(message.id, format);
      const binary = atob(result.dataBase64);
      const bytes = Uint8Array.from(binary, (ch) => ch.charCodeAt(0));
      const url = URL.createObjectURL(new Blob([bytes], { type: result.mime }));
      const link = document.createElement("a");
      link.href = url;
      link.download = result.filename;
      document.body.appendChild(link);
      link.click();
      link.remove();
      URL.revokeObjectURL(url);
    } catch {
      // Export is best-effort; no banner for a local download failure.
    }
  };

  const handlePrint = () => {
    const frame = iframeRef.current?.contentWindow;
    frame?.focus();
    frame?.print();
  };

  // Reset per-message display choices.
  useEffect(() => {
    setPlainMode(false);
    setAllowRemote(false);
  }, [message?.id]);

  const emailDocument = useMemo(
    () =>
      buildEmailDocument({
        htmlClean: body?.htmlClean ?? null,
        textPlain: body?.textPlain ?? null,
        allowRemoteImages: allowRemote,
        cidMap,
        plainMode,
      }),
    [body, allowRemote, cidMap, plainMode],
  );

  const hasHtml = Boolean(body?.htmlClean && body.htmlClean.trim() !== "");

  const handleFrameLoad = () => {
    const frameDocument = iframeRef.current?.contentDocument;
    if (!frameDocument) return;
    frameDocument.addEventListener("click", (event) => {
      const target = event.target as Element | null;
      const anchor = target?.closest("a[href]");
      if (!anchor) return;
      event.preventDefault();
      const href = anchor.getAttribute("href") ?? "";
      if (/^(https?:|mailto:)/i.test(href)) {
        onOpenExternal(href);
      }
    });
  };

  if (!message) {
    return (
      <section className="paper-grain flex min-h-0 flex-1 flex-col items-center justify-center px-10 text-center">
        <Emblem size={84} className="text-ink-900" />
        <h2 className="mt-6 font-body text-[24px] text-ink-900">{t("reading.emptyTitle")}</h2>
        <p className="mt-2 text-[13px] text-ink-400">{t("reading.emptyBody")}</p>
      </section>
    );
  }

  const dateLabel = formatFullDate(message.dateTs || message.internalDate, locale);

  return (
    <section className="flex min-h-0 min-w-0 flex-1 flex-col bg-paper-0">
      <header className="border-b border-line px-7 pb-4 pt-5">
        <div className="flex items-start justify-between gap-4">
          <h1 className="min-w-0 flex-1 font-body text-[22px] leading-snug text-ink-900">
            {message.subject || t("list.noSubject")}
          </h1>
          <div className="flex shrink-0 items-center gap-1 pt-1">
            {exportsEnabled && (
              <>
                <select
                  defaultValue=""
                  aria-label={t("reading.export")}
                  onChange={(event) => {
                    const value = event.target.value;
                    if (value === "eml" || value === "html" || value === "md") {
                      void handleExport(value);
                    }
                  }}
                  className="rounded-sm border border-line bg-paper-0 px-1.5 py-1 text-[11px] text-ink-600 outline-none focus:border-brass-600"
                >
                  <option value="">{t("reading.export")}</option>
                  <option value="eml">.eml</option>
                  <option value="html">.html</option>
                  <option value="md">.md</option>
                </select>
                <button
                  type="button"
                  onClick={handlePrint}
                  title={t("reading.print")}
                  className="rounded-sm border border-line px-2 py-1 text-[11px] text-ink-600 transition-colors hover:border-brass-600 hover:text-brass-700"
                >
                  {t("reading.print")}
                </button>
              </>
            )}
            {hasHtml && (
              <button
                type="button"
                onClick={() => setPlainMode((value) => !value)}
                className="rounded-sm border border-line px-2 py-1 text-[11px] tracking-wide text-ink-600 transition-colors hover:border-line-strong hover:text-ink-900"
              >
                {plainMode ? t("reading.htmlMode") : t("reading.plainMode")}
              </button>
            )}
            <button
              type="button"
              aria-label={message.isStarred ? t("reading.unstar") : t("reading.star")}
              onClick={() => onToggleStar(message)}
              className={[
                "rounded-sm p-1.5 transition-colors",
                message.isStarred
                  ? "text-brass-600"
                  : "text-ink-400 hover:text-brass-600",
              ].join(" ")}
            >
              <Icon name="star" size={16} filled={message.isStarred} />
            </button>
            <button
              type="button"
              aria-label={message.isRead ? t("reading.markUnread") : t("reading.markRead")}
              onClick={() => onSetRead(message, !message.isRead)}
              className="rounded-sm p-1.5 text-ink-400 transition-colors hover:text-ink-900"
            >
              <Icon name="mail" size={16} />
            </button>
          </div>
        </div>

        <dl className="mt-3 space-y-0.5 text-[12.5px] text-ink-600">
          <div className="flex gap-2">
            <dt className="w-14 shrink-0 text-ink-400">{t("reading.from")}</dt>
            <dd className="min-w-0 flex-1 truncate text-ink-900">
              {formatSender(message.fromName, message.fromAddr) || "—"}
            </dd>
          </div>
          <div className="flex gap-2">
            <dt className="w-14 shrink-0 text-ink-400">{t("reading.to")}</dt>
            <dd className="min-w-0 flex-1 truncate">
              {message.toAddrs.join(", ") || "—"}
            </dd>
          </div>
          {message.ccAddrs.length > 0 && (
            <div className="flex gap-2">
              <dt className="w-14 shrink-0 text-ink-400">{t("reading.cc")}</dt>
              <dd className="min-w-0 flex-1 truncate">{message.ccAddrs.join(", ")}</dd>
            </div>
          )}
        </dl>
        <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
          <span className="text-[11.5px] tracking-wide text-ink-400">
            {dateLabel}
          </span>
          <span className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => onReply(message)}
              title={`${t("reading.reply")} (r)`}
              className="rounded-sm border border-line px-2.5 py-1 text-[11.5px] text-ink-700 transition-colors hover:border-brass-600 hover:bg-brass-100/50 hover:text-brass-700"
            >
              {t("reading.reply")}
            </button>
            <button
              type="button"
              onClick={() => onReplyAll(message)}
              title={`${t("reading.replyAll")} (a)`}
              className="rounded-sm border border-line px-2.5 py-1 text-[11.5px] text-ink-700 transition-colors hover:border-brass-600 hover:bg-brass-100/50 hover:text-brass-700"
            >
              {t("reading.replyAll")}
            </button>
            <button
              type="button"
              onClick={() => onForward(message)}
              title={`${t("reading.forward")} (f)`}
              className="rounded-sm border border-line px-2.5 py-1 text-[11.5px] text-ink-700 transition-colors hover:border-brass-600 hover:bg-brass-100/50 hover:text-brass-700"
            >
              {t("reading.forward")}
            </button>
          </span>
        </div>
      </header>

      {threadMessages.length > 1 && (
        <div
          className="border-b border-line bg-paper-1/60 px-7 py-2.5"
          data-testid="thread-strip"
        >
          <div className="flex items-center justify-between gap-3">
            <span className="text-[10px] tracking-[0.22em] text-ink-400 uppercase">
              {t("reading.threadTitle", { count: threadMessages.length })}
            </span>
            <span className="truncate text-[10.5px] text-ink-300">
              {t("reading.threadJump")}
            </span>
          </div>
          <ol className="mt-1.5 flex flex-wrap gap-1.5">
            {threadMessages.map((item) => {
              const active = item.id === message.id;
              return (
                <li key={item.id}>
                  <button
                    type="button"
                    aria-current={active ? "true" : undefined}
                    title={item.subject || t("list.noSubject")}
                    onClick={() => onSelectThreadMessage?.(item.id)}
                    className={[
                      "flex items-center gap-1.5 rounded-sm border px-2 py-1 text-[11.5px] transition-colors",
                      active
                        ? "border-brass-600 bg-brass-100/70 text-ink-900"
                        : "border-line bg-paper-0 text-ink-600 hover:border-brass-600 hover:text-ink-900",
                    ].join(" ")}
                  >
                    {!item.isRead && (
                      <span className="h-1 w-1 shrink-0 rounded-full bg-brass-600" />
                    )}
                    <span className="max-w-[110px] truncate">
                      {item.fromName || item.fromAddr || "—"}
                    </span>
                    <span className="text-[10px] text-ink-400">
                      {formatListDate(item.dateTs || item.internalDate, locale)}
                    </span>
                  </button>
                </li>
              );
            })}
          </ol>
        </div>
      )}

      {emailDocument.blockedRemote > 0 && !allowRemote && (
        <div className="flex items-center justify-between gap-3 border-b border-line bg-brass-100/60 px-7 py-2 text-[12px] text-ink-700">
          <span>{t("reading.blockedImages", { count: emailDocument.blockedRemote })}</span>
          <button
            type="button"
            onClick={() => setAllowRemote(true)}
            className="shrink-0 rounded-sm border border-brass-300 px-2 py-0.5 text-brass-700 transition-colors hover:bg-brass-100"
          >
            {t("reading.showImages")}
          </button>
        </div>
      )}

      <div className="min-h-0 flex-1">
        {loading ? (
          <div className="flex h-full items-center justify-center text-[13px] text-ink-400">
            {t("reading.loading")}
          </div>
        ) : error ? (
          <div className="flex h-full flex-col items-center justify-center gap-3 px-8 text-center text-[13px] text-danger-600">
            <span>
              {t("reading.error")} · {error}
            </span>
            <button
              type="button"
              onClick={onRetry}
              className="rounded-sm border border-line-strong px-3 py-1 text-ink-700 transition-colors hover:text-ink-900"
            >
              {t("common.retry")}
            </button>
          </div>
        ) : body ? (
          <iframe
            ref={iframeRef}
            title={message.subject || t("list.noSubject")}
            srcDoc={emailDocument.html}
            sandbox="allow-same-origin"
            onLoad={handleFrameLoad}
            className="h-full w-full border-0 bg-paper-0"
            data-testid="reading-iframe"
          />
        ) : (
          <div className="flex h-full items-center justify-center text-[13px] text-ink-400">
            {t("reading.noBody")}
          </div>
        )}
      </div>

      {attachments.length > 0 && (
        <footer className="border-t border-line bg-paper-1/60 px-7 py-3">
          <div className="text-[10px] tracking-[0.22em] text-ink-400 uppercase">
            {t("reading.attachments")}
          </div>
          <ul className="mt-1.5 flex flex-wrap gap-2">
            {attachments.map((attachment) => (
              <li
                key={attachment.id}
                className="flex items-center gap-2 rounded-sm border border-line bg-paper-0 px-2.5 py-1 text-[12px] text-ink-700"
              >
                <Icon name="paperclip" size={13} className="text-ink-400" />
                <span className="max-w-[220px] truncate">{attachment.filename}</span>
                <span className="text-[11px] text-ink-400">
                  {formatBytes(attachment.size)}
                </span>
              </li>
            ))}
          </ul>
        </footer>
      )}

      <footer className="border-t border-line/80 px-7 py-1.5 text-[11px] tracking-wide text-ink-300">
        {t("reading.shortcuts")}
      </footer>
    </section>
  );
}
