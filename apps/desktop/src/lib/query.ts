/**
 * Search-syntax parser for the browser mock backend (mirrors the Rust parser
 * in `crates/mail-store/src/search.rs`): `from:`, `to:`, `subject:`,
 * `has:attachments`, `is:unread|read|starred|answered`, `since:`/`before:`.
 */

export interface ParsedSearch {
  terms: string[];
  from: string[];
  to: string[];
  subject: string[];
  hasAttachments: boolean;
  isRead?: boolean;
  isStarred?: boolean;
  isAnswered?: boolean;
  since?: number;
  before?: number;
}

/** Split on whitespace while keeping double-quoted segments together. */
export function tokenizeQuery(query: string): string[] {
  const tokens: string[] = [];
  let current = "";
  let inQuotes = false;
  let started = false;
  for (const ch of query) {
    if (ch === '"') {
      inQuotes = !inQuotes;
      started = true;
    } else if (/\s/.test(ch) && !inQuotes) {
      if (started) {
        tokens.push(current);
        current = "";
        started = false;
      }
    } else {
      current += ch;
      started = true;
    }
  }
  if (started) tokens.push(current);
  return tokens;
}

/** Parse `YYYY-MM-DD` into UTC Unix seconds; rejects impossible dates. */
export function parseDateToUnix(raw: string): number | undefined {
  const match = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(raw.trim());
  if (!match) return undefined;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  if (month < 1 || month > 12 || day < 1 || day > 31) return undefined;
  const date = new Date(Date.UTC(year, month - 1, day));
  if (
    date.getUTCFullYear() !== year ||
    date.getUTCMonth() !== month - 1 ||
    date.getUTCDate() !== day
  ) {
    return undefined;
  }
  return Math.floor(date.getTime() / 1000);
}

export function parseSearchQuery(query: string): ParsedSearch {
  const parsed: ParsedSearch = {
    terms: [],
    from: [],
    to: [],
    subject: [],
    hasAttachments: false,
  };
  for (const token of tokenizeQuery(query)) {
    const colon = token.indexOf(":");
    if (colon <= 0) {
      parsed.terms.push(token);
      continue;
    }
    const key = token.slice(0, colon).toLowerCase();
    const value = token.slice(colon + 1).trim();
    if (!value) {
      parsed.terms.push(token);
      continue;
    }
    switch (key) {
      case "from":
        parsed.from.push(value.toLowerCase());
        break;
      case "to":
        parsed.to.push(value.toLowerCase());
        break;
      case "subject":
        parsed.subject.push(value.toLowerCase());
        break;
      case "has":
        if (["attachment", "attachments", "附件"].includes(value.toLowerCase())) {
          parsed.hasAttachments = true;
        } else {
          parsed.terms.push(token);
        }
        break;
      case "is": {
        const flag = value.toLowerCase();
        if (flag === "unread") parsed.isRead = false;
        else if (flag === "read") parsed.isRead = true;
        else if (flag === "starred" || flag === "flagged") parsed.isStarred = true;
        else if (flag === "answered") parsed.isAnswered = true;
        else parsed.terms.push(token);
        break;
      }
      case "since":
      case "after": {
        const ts = parseDateToUnix(value);
        if (ts === undefined) parsed.terms.push(token);
        else parsed.since = ts;
        break;
      }
      case "before": {
        const ts = parseDateToUnix(value);
        if (ts === undefined) parsed.terms.push(token);
        else parsed.before = ts;
        break;
      }
      default:
        parsed.terms.push(token);
    }
  }
  return parsed;
}
