/**
 * Pure helpers for rendering untrusted e-mail HTML inside the reading pane.
 *
 * The backend hands us HTML that `ammonia` already sanitized (no scripts, no
 * event handlers, no forms, no frames). On top of that this module:
 *  - never renders `htmlRaw` (only sanitized HTML or plain text);
 *  - blocks remote images by default and replaces them with a transparent
 *    pixel, reporting how many were blocked;
 *  - resolves `cid:` references against inline attachments (data URLs);
 *  - escapes plain text and wraps everything in a paper-styled document that
 *    is loaded into a sandboxed iframe (`sandbox="allow-same-origin"`, no
 *    scripts) so links can be intercepted and opened in the system browser.
 */

export type CidMap = Record<string, string>;

export interface EmailDocumentOptions {
  htmlClean: string | null;
  textPlain: string | null;
  allowRemoteImages: boolean;
  cidMap: CidMap;
  plainMode: boolean;
}

export interface EmailDocument {
  html: string;
  blockedRemote: number;
}

export const TRANSPARENT_PIXEL =
  "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

const DOCUMENT_STYLES = `
  :root { color-scheme: light; }
  html, body { margin: 0; padding: 0; }
  body {
    background: #fbf9f4;
    color: #1e1c19;
    font-family: "Newsreader", "Source Han Serif SC", "Noto Serif SC", serif;
    font-size: 16px;
    line-height: 1.72;
    padding: 22px 30px 30px;
    word-break: break-word;
    overflow-wrap: anywhere;
  }
  a { color: #8a6a3e; text-decoration: underline; text-underline-offset: 2px; }
  img { max-width: 100%; height: auto; }
  blockquote { margin: 0 0 0 0.8em; padding-left: 0.9em; border-left: 2px solid #ddd4c4; color: #5e584f; }
  pre, code { font-family: "SFMono-Regular", Consolas, "Liberation Mono", monospace; font-size: 13px; }
  pre { background: #f5f0e6; padding: 10px 12px; border-radius: 4px; overflow-x: auto; white-space: pre-wrap; }
  table { border-collapse: collapse; max-width: 100%; }
  td, th { border: 1px solid #ddd4c4; padding: 4px 8px; }
  hr { border: none; border-top: 1px solid #ddd4c4; }
  .senara-plain {
    white-space: pre-wrap;
    font-family: "Inter", "Source Han Sans SC", system-ui, sans-serif;
    font-size: 14px;
    line-height: 1.7;
  }
  img[data-senara-blocked] { outline: 1px dashed #c9a876; outline-offset: 1px; }
`;

export function escapeHtml(input: string): string {
  return input
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/** Remote image sources (http, https, protocol-relative). */
export function isRemoteUrl(src: string): boolean {
  const value = src.trim().toLowerCase();
  return (
    value.startsWith("http://") ||
    value.startsWith("https://") ||
    value.startsWith("//")
  );
}

/** Normalise a Content-ID (`<logo@x>` / `cid:logo@x` / `logo@x`) for map lookup. */
export function normalizeCid(value: string): string {
  return value
    .trim()
    .replace(/^cid:/i, "")
    .replace(/^<+/, "")
    .replace(/>+$/, "")
    .trim()
    .toLowerCase();
}

function attributeValue(tag: string, name: string): string | null {
  const pattern = new RegExp(
    `\\b${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`,
    "i",
  );
  const match = tag.match(pattern);
  if (!match) return null;
  return match[1] ?? match[2] ?? "";
}

function replaceSrcAttribute(tag: string, replacement: string): string {
  return tag.replace(
    /\bsrc\s*=\s*(?:"[^"]*"|'[^']*')/i,
    `src="${replacement.replace(/"/g, "&quot;")}"`,
  );
}

function rewriteImages(
  html: string,
  allowRemoteImages: boolean,
  cidMap: CidMap,
): { html: string; blockedRemote: number } {
  let blockedRemote = 0;
  const resolved: CidMap = {};
  for (const [key, value] of Object.entries(cidMap)) {
    resolved[normalizeCid(key)] = value;
  }

  const output = html.replace(/<img\b[^>]*>/gi, (tag) => {
    // `srcset` could smuggle remote URLs past the src check.
    let next = tag.replace(/\s+srcset\s*=\s*(?:"[^"]*"|'[^']*')/gi, "");
    const src = attributeValue(next, "src");
    if (src === null) return next;
    const trimmed = src.trim();
    if (trimmed === "") return next;

    if (isRemoteUrl(trimmed)) {
      if (allowRemoteImages) return next;
      blockedRemote += 1;
      next = replaceSrcAttribute(next, TRANSPARENT_PIXEL);
      return next.replace(/<img\b/i, '<img data-senara-blocked="1"');
    }
    if (/^cid:/i.test(trimmed)) {
      const dataUrl = resolved[normalizeCid(trimmed)];
      return replaceSrcAttribute(next, dataUrl ?? TRANSPARENT_PIXEL);
    }
    // data: URIs and relative paths are kept as-is.
    return next;
  });

  return { html: output, blockedRemote };
}

/** Strip tags for the rare case where only plain text is unavailable. */
export function stripTags(html: string): string {
  return html
    .replace(/<[^>]*>/g, " ")
    .replace(/&nbsp;/gi, " ")
    .replace(/&amp;/gi, "&")
    .replace(/&lt;/gi, "<")
    .replace(/&gt;/gi, ">")
    .replace(/&quot;/gi, '"')
    .replace(/\s+/g, " ")
    .trim();
}

/**
 * Build the full `srcDoc` for the reading pane iframe.
 *
 * `htmlClean` is the only HTML source accepted; when it is missing or the
 * user chose plain-text mode the plain body (or text extracted from the
 * sanitized HTML) is rendered as escaped, pre-wrapped text.
 */
export function buildEmailDocument(options: EmailDocumentOptions): EmailDocument {
  const { htmlClean, textPlain, allowRemoteImages, cidMap, plainMode } = options;
  const hasHtml = typeof htmlClean === "string" && htmlClean.trim() !== "";

  if (plainMode || !hasHtml) {
    const text = textPlain ?? stripTags(htmlClean ?? "");
    return {
      html:
        `<!doctype html><html><head><meta charset="utf-8"><style>${DOCUMENT_STYLES}</style></head>` +
        `<body><div class="senara-plain">${escapeHtml(text)}</div></body></html>`,
      blockedRemote: 0,
    };
  }

  const rewritten = rewriteImages(htmlClean, allowRemoteImages, cidMap);
  return {
    html:
      `<!doctype html><html><head><meta charset="utf-8"><style>${DOCUMENT_STYLES}</style></head>` +
      `<body>${rewritten.html}</body></html>`,
    blockedRemote: rewritten.blockedRemote,
  };
}
