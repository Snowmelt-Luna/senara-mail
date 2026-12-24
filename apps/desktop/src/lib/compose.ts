/**
 * Pure compose helpers shared by the writing dialog, the reading pane and the
 * tests: recipient parsing, subject threading prefixes, reply / reply-all /
 * forward draft construction, HTML ↔ text conversion and outgoing payloads.
 */

import { formatFullDate, formatSender } from "./format";
import type { Account, Message, MessageBody, OutgoingInput } from "./types";

export type ReplyMode = "reply" | "replyAll" | "forward";

/** Hard cap per attachment (matches the backend expectation of JSON payloads). */
export const MAX_ATTACHMENT_BYTES = 25 * 1024 * 1024;

export interface ComposeAttachmentDraft {
  id: string;
  filename: string;
  contentType: string;
  size: number;
  dataBase64: string;
}

export interface ComposeDraftState {
  /** Unique per opened composer, used as React key. */
  key: number;
  accountId: number;
  kind: "new" | ReplyMode;
  to: string;
  cc: string;
  bcc: string;
  showCc: boolean;
  showBcc: boolean;
  subject: string;
  /** Initial editor HTML. */
  html: string;
  inReplyTo: string | null;
  references: string | null;
  attachments: ComposeAttachmentDraft[];
  sourceMessageId: number | null;
}

let draftSequence = 0;

function nextDraftKey(): number {
  draftSequence += 1;
  return draftSequence;
}

const ADDRESS_SPLIT = /[,;，；\n]+/;
const EMAIL_PATTERN = /^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$/;

/** Split a recipient field into trimmed, case-insensitively deduplicated addresses. */
export function parseAddresses(input: string): string[] {
  return dedupeAddresses(
    input
      .split(ADDRESS_SPLIT)
      .map((part) => part.trim())
      .filter(Boolean),
  );
}

export function dedupeAddresses(addresses: string[]): string[] {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const address of addresses) {
    const trimmed = address.trim();
    if (!trimmed) continue;
    const key = trimmed.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    result.push(trimmed);
  }
  return result;
}

export function isValidAddress(address: string): boolean {
  return EMAIL_PATTERN.test(address.trim());
}

export function invalidAddresses(addresses: string[]): string[] {
  return addresses.filter((address) => !isValidAddress(address));
}

/** Prefix once: `Re:` / `Fwd:` (existing 回复/转发/Re/Fwd prefixes are kept). */
export function withSubjectPrefix(prefix: "Re" | "Fwd", subject: string): string {
  const trimmed = subject.trim();
  const pattern =
    prefix === "Re" ? /^(re|回复)\s*[:：]/i : /^(fwd?|转发)\s*[:：]/i;
  if (pattern.test(trimmed)) return trimmed;
  return trimmed ? `${prefix}: ${trimmed}` : `${prefix}:`;
}

export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/** Derive a readable plain-text body from editor HTML. */
export function htmlToText(html: string): string {
  if (!html) return "";
  const withBreaks = html
    .replace(/<\s*br\s*\/?>/gi, "\n")
    .replace(/<li[^>]*>/gi, "- ")
    .replace(/<\/\s*(p|div|li|blockquote|h[1-6]|tr|pre)\s*>/gi, "\n")
    .replace(/<[^>]+>/g, "");
  const decoded = withBreaks
    .replace(/&nbsp;/gi, " ")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, "&");
  return decoded
    .replace(/[ \t]+\n/g, "\n")
    .replace(/[ \t]{2,}/g, " ")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

/** True when the HTML carries no text, image, rule or table. */
export function isEmptyHtml(html: string): boolean {
  if (!html) return true;
  if (htmlToText(html).trim() !== "") return false;
  return !/<(img|hr|table)\b/i.test(html);
}

/**
 * References chain for a reply: the original chain plus the parent Message-ID
 * (RFC 5322 recommends keeping at most the last 20 ids).
 */
export function replyReferences(
  message: Pick<Message, "references" | "messageId">,
): string[] {
  const ids = (message.references ?? "")
    .split(/\s+/)
    .map((id) => id.trim())
    .filter(Boolean);
  const parent = message.messageId?.trim();
  if (parent && !ids.includes(parent)) ids.push(parent);
  return ids.slice(-20);
}

function quoteLine(line: string): string {
  return line.length > 0 ? `> ${line}` : ">";
}

export function createNewDraft(accountId: number): ComposeDraftState {
  return {
    key: nextDraftKey(),
    accountId,
    kind: "new",
    to: "",
    cc: "",
    bcc: "",
    showCc: false,
    showBcc: false,
    subject: "",
    html: "",
    inReplyTo: null,
    references: null,
    attachments: [],
    sourceMessageId: null,
  };
}

export interface ReplyDraftOptions {
  mode: ReplyMode;
  account: Account;
  message: Message;
  body: MessageBody | null;
  /** Already-loaded original attachments to carry over. */
  attachments: ComposeAttachmentDraft[];
  locale: string;
}

const QUOTE_LABELS = {
  zh: {
    from: "发件人",
    date: "发送时间",
    subject: "主题",
    to: "收件人",
    replyLead: (date: string, from: string) => `在 ${date}，${from} 写道：`,
    forwardDivider: "---------- 转发邮件 ----------",
  },
  en: {
    from: "From",
    date: "Sent",
    subject: "Subject",
    to: "To",
    replyLead: (date: string, from: string) => `On ${date}, ${from} wrote:`,
    forwardDivider: "---------- Forwarded message ----------",
  },
};

function originalPlainText(message: Message, body: MessageBody | null): string {
  const plain = body?.textPlain?.trim();
  if (plain) return plain;
  const fromHtml = body?.htmlClean ? htmlToText(body.htmlClean) : "";
  if (fromHtml) return fromHtml;
  return (message.snippet ?? "").trim();
}

/** Build the prefilled draft for reply / reply-all / forward. */
export function createReplyDraft(options: ReplyDraftOptions): ComposeDraftState {
  const { mode, account, message, body, attachments, locale } = options;
  const labels = locale.startsWith("zh") ? QUOTE_LABELS.zh : QUOTE_LABELS.en;
  const originalText = originalPlainText(message, body);
  const date = formatFullDate(
    message.dateTs || message.internalDate,
    locale,
  );
  const from = formatSender(message.fromName, message.fromAddr);
  const subjectBase = message.subject ?? "";

  if (mode === "forward") {
    const headerLines = [
      labels.forwardDivider,
      `${labels.from}: ${from}`,
      `${labels.date}: ${date}`,
      `${labels.subject}: ${subjectBase}`,
      `${labels.to}: ${message.toAddrs.join(", ")}`,
    ];
    const html = [
      "<p></p>",
      ...headerLines.map((line) => `<p>${escapeHtml(line)}</p>`),
      `<blockquote><p>${escapeHtml(originalText).replace(/\n/g, "<br>")}</p></blockquote>`,
    ].join("");
    return {
      key: nextDraftKey(),
      accountId: message.accountId,
      kind: "forward",
      to: "",
      cc: "",
      bcc: "",
      showCc: false,
      showBcc: false,
      subject: withSubjectPrefix("Fwd", subjectBase),
      html,
      inReplyTo: null,
      references: null,
      attachments,
      sourceMessageId: message.id,
    };
  }

  const own = new Set<string>();
  const accountEmail = account.email.trim().toLowerCase();
  if (accountEmail) own.add(accountEmail);
  const accountUser = account.username.trim().toLowerCase();
  if (EMAIL_PATTERN.test(accountUser)) own.add(accountUser);
  const isOwn = (address: string) => own.has(address.trim().toLowerCase());
  const sameAs = (left: string) => (right: string) =>
    left.trim().toLowerCase() === right.trim().toLowerCase();

  let toList: string[];
  let ccList: string[];

  if (mode === "replyAll") {
    const candidates = dedupeAddresses(
      [message.fromAddr, ...message.toAddrs].filter(
        (address) => address.trim() !== "" && !isOwn(address),
      ),
    );
    toList =
      candidates.length > 0 ? candidates : [message.fromAddr].filter(Boolean);
    ccList = dedupeAddresses(
      message.ccAddrs.filter(
        (address) =>
          address.trim() !== "" &&
          !isOwn(address) &&
          !toList.some(sameAs(address)),
      ),
    );
  } else {
    toList = [message.fromAddr].filter(Boolean);
    ccList = [];
  }

  const quotedHtml = escapeHtml(originalText).replace(/\n/g, "<br>");
  const html = [
    "<p></p>",
    `<p>${escapeHtml(labels.replyLead(date, from))}</p>`,
    `<blockquote><p>${quotedHtml}</p></blockquote>`,
  ].join("");

  const references = replyReferences(message);
  const inReplyTo = message.messageId?.trim() || null;

  return {
    key: nextDraftKey(),
    accountId: message.accountId,
    kind: mode,
    to: toList.join(", "),
    cc: ccList.join(", "),
    bcc: "",
    showCc: ccList.length > 0,
    showBcc: false,
    subject: withSubjectPrefix("Re", subjectBase),
    html,
    inReplyTo,
    references: references.length > 0 ? references.join(" ") : null,
    attachments,
    sourceMessageId: message.id,
  };
}

/** Plain-text form of a reply / forward quotation (used by tests & previews). */
export function quotedPlainText(
  message: Message,
  body: MessageBody | null,
  locale: string,
): string {
  const labels = locale.startsWith("zh") ? QUOTE_LABELS.zh : QUOTE_LABELS.en;
  const date = formatFullDate(message.dateTs || message.internalDate, locale);
  const from = formatSender(message.fromName, message.fromAddr);
  return [
    labels.replyLead(date, from),
    ...originalPlainText(message, body).split(/\r?\n/).map(quoteLine),
  ].join("\n");
}

export interface ComposeFields {
  to: string;
  cc: string;
  bcc: string;
  subject: string;
  html: string;
}

export interface DraftInspection {
  /** Valid + invalid addresses in the order entered (deduplicated). */
  recipients: string[];
  invalid: string[];
  isBlank: boolean;
}

export function inspectDraft(fields: ComposeFields): DraftInspection {
  const recipients = dedupeAddresses([
    ...parseAddresses(fields.to),
    ...parseAddresses(fields.cc),
    ...parseAddresses(fields.bcc),
  ]);
  const isBlank =
    recipients.length === 0 &&
    fields.subject.trim() === "" &&
    isEmptyHtml(fields.html);
  return {
    recipients,
    invalid: invalidAddresses(recipients),
    isBlank,
  };
}

export interface OutgoingFields extends ComposeFields {
  accountId: number;
  fromName: string;
  /** Plain-text body tracked by the editor (`getText()`). */
  text: string;
  inReplyTo: string | null;
  references: string | null;
  attachments: ComposeAttachmentDraft[];
}

export function buildOutgoingInput(fields: OutgoingFields): OutgoingInput {
  const htmlEmpty = isEmptyHtml(fields.html);
  const text = fields.text.trim();
  return {
    accountId: fields.accountId,
    fromName: fields.fromName.trim(),
    to: parseAddresses(fields.to),
    cc: parseAddresses(fields.cc),
    bcc: parseAddresses(fields.bcc),
    subject: fields.subject.trim(),
    textBody: text || (htmlEmpty ? "" : htmlToText(fields.html)),
    htmlBody: htmlEmpty ? null : fields.html,
    inReplyTo: fields.inReplyTo,
    references: fields.references,
    attachments: fields.attachments.map((attachment) => ({
      filename: attachment.filename,
      contentType: attachment.contentType || "application/octet-stream",
      dataBase64: attachment.dataBase64,
    })),
  };
}

/** Read a picked file into a bare base64 string (no data-URL prefix). */
export function readBlobAsBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error ?? new Error("read failed"));
    reader.onload = () => {
      const result = typeof reader.result === "string" ? reader.result : "";
      const comma = result.indexOf(",");
      resolve(comma >= 0 ? result.slice(comma + 1) : result);
    };
    reader.readAsDataURL(blob);
  });
}
