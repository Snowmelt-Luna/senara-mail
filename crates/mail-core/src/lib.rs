//! `mail-core` — pure-Rust mail kernel for Senara Mail.
//!
//! This crate has **no dependency on Tauri** and can be unit-tested standalone.
//!
//! Modules:
//! - [`imap`] : IMAP connection layer, provider presets, modified UTF-7 codec (M1 · B1)
//! - [`mime`] : RFC 5322 / RFC 2047 header parsing for synced messages (M1 · B3)
//! - [`sync`] : folder synchronisation over an IMAP session (M1 · B3)
//! - [`smtp`] : outgoing mail via lettre (M1 · B5)
//! - [`oauth`] : OAuth 2.0 PKCE + loopback sign-in for Gmail / Microsoft (M1 · v1.1)
//! - `html`   : sanitization (in-tree below)
//!
//! Planned (later M1 slices): `smtp`, `thread`, body extraction.

pub mod imap;
pub mod mime;
pub mod oauth;
pub mod smtp;
pub mod sync;

/// Application-level error type for the mail kernel.
#[derive(Debug, thiserror::Error)]
pub enum MailError {
    #[error("not implemented yet: {0}")]
    NotImplemented(&'static str),
}

/// Minimal HTML sanitizer used by the reading pane.
///
/// M0 keeps the policy conservative: strip scripts/styles/forms/iframes and
/// sanitize everything else. Remote images are handled at the UI layer in M1.
pub mod html {
    /// Sanitize untrusted HTML from an email body into a safe fragment.
    pub fn sanitize(input: &str) -> String {
        ammonia::Builder::default()
            .strip_comments(true)
            .clean(input)
            .to_string()
    }

    /// Escape text for inclusion in HTML documents.
    pub fn escape_text(input: &str) -> String {
        input
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#39;")
    }

    /// Convert sanitized HTML into readable plain text for Markdown export.
    /// Newlines are emitted only for block-level tags so inline markup stays
    /// on the same line.
    pub fn html_to_plain(input: &str) -> String {
        fn is_block(tag: &str) -> bool {
            matches!(
                tag,
                "p" | "div"
                    | "br"
                    | "li"
                    | "tr"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
                    | "blockquote"
                    | "pre"
                    | "hr"
                    | "section"
                    | "article"
                    | "table"
                    | "ul"
                    | "ol"
            )
        }
        let mut out = String::with_capacity(input.len());
        let mut chars = input.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '<' {
                let mut tag = String::new();
                let mut closing = false;
                for next in chars.by_ref() {
                    if next == '>' {
                        break;
                    }
                    if next == '/' && tag.is_empty() {
                        closing = true;
                    } else if next.is_ascii_alphanumeric() {
                        tag.push(next.to_ascii_lowercase());
                    }
                }
                if !tag.is_empty() && is_block(&tag) {
                    out.push('\n');
                    if closing && tag != "br" && tag != "hr" {
                        out.push('\n');
                    }
                }
                continue;
            }
            if ch == '&' {
                let mut entity = String::from("&");
                for _ in 0..10 {
                    match chars.next() {
                        Some(';') => {
                            entity.push(';');
                            break;
                        }
                        Some(c) if c.is_ascii_alphanumeric() || c == '#' => entity.push(c),
                        Some(c) => {
                            out.push_str(&entity);
                            out.push(c);
                            entity.clear();
                            break;
                        }
                        None => {
                            out.push_str(&entity);
                            entity.clear();
                            break;
                        }
                    }
                }
                let decoded = match entity.as_str() {
                    "&nbsp;" => " ",
                    "&lt;" => "<",
                    "&gt;" => ">",
                    "&quot;" => "\"",
                    "&#39;" | "&apos;" => "'",
                    "&amp;" => "&",
                    _ => "",
                };
                if decoded.is_empty() {
                    out.push_str(&entity);
                } else {
                    out.push_str(decoded);
                }
                continue;
            }
            out.push(ch);
        }
        out.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Default-deny policy for remote content: returns `true` when a URL is
    /// allowed to load without user consent (M0: only inline/data images are
    /// trusted; everything else is blocked until the user opts in).
    pub fn is_remote_allowed(url: &str) -> bool {
        let lower = url.trim().to_ascii_lowercase();
        lower.starts_with("data:image/")
    }
}

#[cfg(test)]
mod tests {
    use super::html;

    #[test]
    fn html_to_plain_converts_blocks_and_entities() {
        let html =
            "<p>Hello &amp; welcome</p><p>Second &lt;line&gt;&nbsp;here</p><script>bad()</script>";
        let plain = html::html_to_plain(&html::sanitize(html));
        assert!(plain.contains("Hello & welcome"));
        assert!(plain.contains("Second <line> here"));
        assert!(!plain.contains("bad()"));
    }

    #[test]
    fn xss_corpus_is_neutralised() {
        let vectors = [
            r#"<img src=x onerror=alert(1)>"#,
            r#"<svg/onload=alert(1)>"#,
            r#"<script>alert(1)</script>"#,
            r#"<iframe src="javascript:alert(1)"></iframe>"#,
            r#"<a href="javascript:alert(1)">click</a>"#,
            r#"<body onload=alert(1)>"#,
            r#"<object data="javascript:alert(1)"></object>"#,
            r#"<form action="javascript:alert(1)"><input autofocus onfocus=alert(1)></form>"#,
            r#"<math><mtext><table><mglyph><style><!--</style><img title="--&gt;&lt;img src=1 onerror=alert(1)&gt;">"#,
        ];
        for vector in vectors {
            let clean = html::sanitize(vector).to_ascii_lowercase();
            assert!(!clean.contains("<script"), "vector: {vector}");
            assert!(!clean.contains("onerror="), "vector: {vector}");
            assert!(!clean.contains("onload="), "vector: {vector}");
            assert!(!clean.contains("onfocus="), "vector: {vector}");
            assert!(!clean.contains("javascript:"), "vector: {vector}");
            assert!(!clean.contains("<iframe"), "vector: {vector}");
            assert!(!clean.contains("<form"), "vector: {vector}");
        }
    }

    #[test]
    fn sanitize_strips_script_tags() {
        let dirty = r#"<p>hello</p><script>alert(1)</script><img src="x" onerror="evil()">"#;
        let clean = html::sanitize(dirty);
        assert!(clean.contains("<p>hello</p>"));
        assert!(!clean.to_lowercase().contains("<script"));
        assert!(!clean.to_lowercase().contains("onerror"));
    }

    #[test]
    fn remote_urls_are_blocked_by_default() {
        assert!(!html::is_remote_allowed("https://tracker.example/open.gif"));
        assert!(html::is_remote_allowed("data:image/png;base64,AAAA"));
    }
}
