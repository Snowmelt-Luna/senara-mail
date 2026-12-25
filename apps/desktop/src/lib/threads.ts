/**
 * Client-side conversation grouping (threading).
 *
 * Messages are grouped by their RFC 5322 ancestry (`References` → `In-Reply-To`
 * → own `Message-ID`), following links through the currently loaded list; when
 * no ids exist the conversation key falls back to the normalised subject
 * (Re: / Fwd: / 回复: / 转发: stripped and repeated prefixes removed).
 */

import type { Message } from "./types";

export interface ThreadGroup {
  key: string;
  subject: string;
  /** Newest first. */
  messages: Message[];
  latest: Message;
  count: number;
  unreadCount: number;
  hasStarred: boolean;
  hasAttachments: boolean;
  /** Unique sender display names, newest first. */
  participants: string[];
}

export function stripAngles(id: string): string {
  return id.trim().replace(/^<+/, "").replace(/>+$/, "").trim();
}

const SUBJECT_PREFIX = /^\s*(re|fwd?|fw|回复|答复|转发)\s*[:：]\s*/i;

/** Lower-cased subject with any number of Re:/Fwd:/回复:/转发: prefixes removed. */
export function normalizeSubject(subject: string): string {
  let current = subject.trim();
  for (let i = 0; i < 32; i += 1) {
    const next = current.replace(SUBJECT_PREFIX, "");
    if (next === current) break;
    current = next;
  }
  return current.replace(/\s+/g, " ").trim().toLowerCase();
}

function referenceIds(message: Message): string[] {
  return (message.references ?? "")
    .split(/\s+/)
    .map(stripAngles)
    .filter(Boolean);
}

function rootIdFor(message: Message): string {
  if (message.threadId != null) return `thread:${message.threadId}`;
  const refs = referenceIds(message);
  if (refs.length > 0) return refs[0];
  if (message.inReplyTo) {
    const parent = stripAngles(message.inReplyTo);
    if (parent) return parent;
  }
  if (message.messageId) {
    const own = stripAngles(message.messageId);
    if (own) return own;
  }
  const subject = normalizeSubject(message.subject);
  return subject ? `subject:${subject}` : `message:${message.id}`;
}

/** Conversation key for a single message (without following links). */
export function threadKey(message: Message): string {
  return rootIdFor(message);
}

/**
 * Conversation keys for a list of messages. When a parent message is present
 * in the list the chain is walked up to the root message, so a reply whose
 * `References` header was trimmed by the server still lands in the same
 * conversation as its root.
 */
export function threadKeys(messages: Message[]): Map<number, string> {
  const byMessageId = new Map<string, Message>();
  for (const message of messages) {
    if (!message.messageId) continue;
    const id = stripAngles(message.messageId);
    if (id && !byMessageId.has(id)) byMessageId.set(id, message);
  }

  const keyFor = (message: Message): string => {
    if (message.threadId != null) return `thread:${message.threadId}`;
    let current = message;
    const seen = new Set<number>([current.id]);
    for (let step = 0; step < 32; step += 1) {
      const parentId = current.inReplyTo ? stripAngles(current.inReplyTo) : "";
      const refs = referenceIds(current);
      const candidateId = parentId || refs[0] || "";
      const parent = candidateId ? byMessageId.get(candidateId) : undefined;
      if (!parent || seen.has(parent.id)) break;
      seen.add(parent.id);
      current = parent;
    }
    return rootIdFor(current);
  };

  const keys = new Map<number, string>();
  for (const message of messages) keys.set(message.id, keyFor(message));
  return keys;
}

/** Group messages (usually already newest-first) into conversations. */
export function groupThreads(messages: Message[]): ThreadGroup[] {
  const sorted = [...messages].sort(
    (left, right) => right.dateTs - left.dateTs || right.id - left.id,
  );
  const keys = threadKeys(sorted);
  const order: string[] = [];
  const buckets = new Map<string, Message[]>();
  for (const message of sorted) {
    const key = keys.get(message.id) ?? threadKey(message);
    let bucket = buckets.get(key);
    if (!bucket) {
      bucket = [];
      buckets.set(key, bucket);
      order.push(key);
    }
    bucket.push(message);
  }

  return order.map((key) => {
    const list = buckets.get(key) ?? [];
    const latest = list[0];
    const participants: string[] = [];
    for (const item of list) {
      const name = item.fromName.trim() || item.fromAddr.trim();
      if (name && !participants.includes(name)) participants.push(name);
    }
    return {
      key,
      subject: latest.subject || list.find((item) => item.subject)?.subject || "",
      messages: list,
      latest,
      count: list.length,
      unreadCount: list.filter((item) => !item.isRead).length,
      hasStarred: list.some((item) => item.isStarred),
      hasAttachments: list.some((item) => item.hasAttachments),
      participants,
    };
  });
}

/** Thread containing `messageId`, or `null`. */
export function findThread(
  threads: ThreadGroup[],
  messageId: number | null,
): ThreadGroup | null {
  if (messageId == null) return null;
  return (
    threads.find((thread) =>
      thread.messages.some((message) => message.id === messageId),
    ) ?? null
  );
}
