import { useEffect, useMemo, useRef, useState } from "react";
import type { Translator } from "../i18n";
import { formatListDate } from "../lib/format";
import { groupThreads } from "../lib/threads";
import type { Message } from "../lib/types";
import { computeWindow } from "../lib/virtual";
import { Icon } from "./icons";

/** Fixed row height used by the virtual list (px). */
export const MESSAGE_ROW_HEIGHT = 88;
export const COMPACT_ROW_HEIGHT = 64;

interface MessageListProps {
  t: Translator;
  locale: string;
  messages: Message[];
  /** When false, conversations are not grouped (one row per message). */
  threading?: boolean;
  rowHeight?: number;
  selectedMessageId: number | null;
  loading?: boolean;
  emptyText: string;
  onSelect: (messageId: number) => void;
  onToggleStar: (message: Message) => void;
}

export function MessageList({
  t,
  locale,
  messages,
  threading = true,
  rowHeight = MESSAGE_ROW_HEIGHT,
  selectedMessageId,
  loading = false,
  emptyText,
  onSelect,
  onToggleStar,
}: MessageListProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(640);

  const threads = useMemo(
    () =>
      threading
        ? groupThreads(messages)
        : [...messages]
            .sort((a, b) => b.dateTs - a.dateTs || b.id - a.id)
            .map((message) => ({
              key: `message:${message.id}`,
              subject: message.subject,
              messages: [message],
              latest: message,
              count: 1,
              unreadCount: message.isRead ? 0 : 1,
              hasStarred: message.isStarred,
              hasAttachments: message.hasAttachments,
              participants: [message.fromName || message.fromAddr],
            })),
    [messages, threading],
  );
  const selectedThreadIndex = useMemo(
    () =>
      threads.findIndex((thread) =>
        thread.messages.some((message) => message.id === selectedMessageId),
      ),
    [threads, selectedMessageId],
  );

  useEffect(() => {
    const element = containerRef.current;
    if (!element) return undefined;
    const update = () => setViewportHeight(element.clientHeight || 640);
    update();
    if (typeof ResizeObserver === "undefined") return undefined;
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // Keep the selected row reachable when the list changes underneath it.
  useEffect(() => {
    if (selectedThreadIndex < 0) return;
    const element = containerRef.current;
    if (!element) return;
    const rowTop = selectedThreadIndex * rowHeight;
    const rowBottom = rowTop + rowHeight;
    if (rowTop < element.scrollTop) {
      element.scrollTop = rowTop;
    } else if (rowBottom > element.scrollTop + element.clientHeight) {
      element.scrollTop = rowBottom - element.clientHeight;
    }
  }, [selectedThreadIndex, threads.length]);

  const range = computeWindow(
    scrollTop,
    viewportHeight,
    rowHeight,
    threads.length,
    5,
  );
  const rows = threads.slice(range.start, range.end);
  const separator = locale.startsWith("zh") ? "、" : ", ";

  return (
    <div
      ref={containerRef}
      onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}
      className="min-h-0 flex-1 overflow-y-auto"
      data-testid="message-list"
    >
      {threads.length === 0 ? (
        <div className="flex h-full items-center justify-center px-8 text-center text-[12.5px] text-ink-400">
          {loading ? t("list.searching") : emptyText}
        </div>
      ) : (
        <div style={{ height: threads.length * rowHeight, position: "relative" }}>
          {rows.map((thread, indexInWindow) => {
            const index = range.start + indexInWindow;
            const latest = thread.latest;
            const selected = index === selectedThreadIndex;
            const unread = thread.unreadCount > 0;
            const dateLabel = formatListDate(
              latest.dateTs || latest.internalDate,
              locale,
            );
            const senderNames = thread.participants.slice(0, 3).join(separator);
            const senderLabel =
              thread.count > 1
                ? `${senderNames}${thread.participants.length > 3 ? " …" : ""}`
                : latest.fromName || latest.fromAddr || "—";
            return (
              <div
                key={thread.key}
                style={{
                  position: "absolute",
                  top: index * rowHeight,
                  left: 0,
                  right: 0,
                  height: rowHeight,
                }}
                className="px-2 py-0.5"
              >
                <div
                  role="button"
                  tabIndex={0}
                  aria-current={selected ? "true" : undefined}
                  aria-label={`${senderLabel} · ${thread.subject || t("list.noSubject")}${unread ? " · unread" : ""}`}
                  onClick={() => onSelect(latest.id)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      event.preventDefault();
                      onSelect(latest.id);
                    }
                  }}
                  className={[
                    "flex h-full cursor-default flex-col justify-center gap-1 rounded-sm border px-3 py-2 text-left transition-colors",
                    selected
                      ? "border-line-strong bg-paper-0 shadow-[0_1px_0_rgba(30,28,25,0.05)]"
                      : "border-transparent hover:bg-paper-0/70",
                  ].join(" ")}
                >
                  <div className="flex items-baseline gap-2">
                    <span
                      className={[
                        "min-w-0 flex-1 truncate",
                        unread ? "font-semibold text-ink-900" : "text-ink-600",
                      ].join(" ")}
                    >
                      {senderLabel}
                    </span>
                    {thread.count > 1 && (
                      <span
                        title={t("list.threadCount", { count: thread.count })}
                        className="shrink-0 rounded-full border border-line bg-paper-1 px-1.5 text-[10px] leading-[1.5] text-ink-600"
                      >
                        {thread.count}
                      </span>
                    )}
                    <span className="shrink-0 text-[11px] text-ink-400">{dateLabel}</span>
                  </div>
                  <div className="flex items-center gap-2">
                    {unread && (
                      <span
                        className="h-1.5 w-1.5 shrink-0 rounded-full bg-brass-600"
                        aria-label="unread"
                      />
                    )}
                    <span
                      className={[
                        "min-w-0 flex-1 truncate",
                        unread ? "font-medium text-ink-900" : "text-ink-700",
                      ].join(" ")}
                    >
                      {thread.subject || t("list.noSubject")}
                    </span>
                    {thread.hasAttachments && (
                      <Icon
                        name="paperclip"
                        size={13}
                        className="shrink-0 text-ink-300"
                      />
                    )}
                    <button
                      type="button"
                      aria-label={
                        latest.isStarred
                          ? t("reading.unstar")
                          : t("reading.star")
                      }
                      onClick={(event) => {
                        event.stopPropagation();
                        onToggleStar(latest);
                      }}
                      className={[
                        "shrink-0 rounded-sm p-0.5 transition-colors",
                        latest.isStarred
                          ? "text-brass-600"
                          : "text-ink-300 hover:text-brass-600",
                      ].join(" ")}
                    >
                      <Icon name="star" size={14} filled={latest.isStarred} />
                    </button>
                  </div>
                  <div className="truncate text-[12px] text-ink-400">
                    {latest.snippet}
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
