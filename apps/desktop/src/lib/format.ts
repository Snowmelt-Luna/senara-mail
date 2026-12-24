/** Small presentation helpers shared by the message list and reading pane. */

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(bytes < 10 * 1024 ? 1 : 0)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

const LOCALE_TAG: Record<string, string> = {
  "zh-CN": "zh-CN",
  "en-US": "en-US",
};

function tag(locale: string): string {
  return LOCALE_TAG[locale] ?? "en-US";
}

/** List row time: time-of-day for today, month/day this year, full date otherwise. */
export function formatListDate(unixSeconds: number, locale: string, now: Date = new Date()): string {
  if (!unixSeconds) return "";
  const date = new Date(unixSeconds * 1000);
  if (Number.isNaN(date.getTime())) return "";
  const sameDay =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate();
  if (sameDay) {
    return new Intl.DateTimeFormat(tag(locale), { hour: "2-digit", minute: "2-digit" }).format(date);
  }
  if (date.getFullYear() === now.getFullYear()) {
    return new Intl.DateTimeFormat(tag(locale), { month: "2-digit", day: "2-digit" }).format(date);
  }
  return new Intl.DateTimeFormat(tag(locale), {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).format(date);
}

/** Full date-time for the reading pane header. */
export function formatFullDate(unixSeconds: number, locale: string): string {
  if (!unixSeconds) return "";
  const date = new Date(unixSeconds * 1000);
  if (Number.isNaN(date.getTime())) return "";
  return new Intl.DateTimeFormat(tag(locale), {
    year: "numeric",
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(date);
}

/** Display name for a sender: "Name <addr>" or just the address. */
export function formatSender(name: string, address: string): string {
  const cleanName = name.trim();
  const cleanAddr = address.trim();
  if (cleanName && cleanAddr) return `${cleanName} <${cleanAddr}>`;
  return cleanName || cleanAddr;
}
