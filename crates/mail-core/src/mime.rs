//! RFC 5322 header parsing for synced messages.
//!
//! Wraps `mail-parser` with `full_encoding` so legacy Chinese charsets (GBK /
//! GB2312) in RFC 2047 encoded words and raw header bytes decode correctly.
//! Parsing never fails: unparseable input yields [`ParsedHeader::default`].

use mail_parser::{AddressList, Message, MessageParser, PartKind};

/// Header fields the sync engine stores for each message. Body content is
/// fetched lazily later and is not handled here.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedHeader {
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
    pub to_addrs: Vec<String>,
    pub cc_addrs: Vec<String>,
    /// Unix seconds from the `Date` header (`0` when missing or unparseable).
    pub date_ts: i64,
    /// `Message-ID` without angle brackets.
    pub message_id: Option<String>,
    /// `In-Reply-To` identifier without angle brackets.
    pub in_reply_to: Option<String>,
    /// Space-separated `References` identifiers (for thread grouping).
    pub references: Option<String>,
}

/// Parse raw RFC 5322 header bytes (as returned by
/// `BODY.PEEK[HEADER]`) into a [`ParsedHeader`].
pub fn parse_header(raw: &[u8]) -> ParsedHeader {
    let Some(message) = MessageParser::new().parse_headers(raw) else {
        return ParsedHeader::default();
    };
    header_from_message(&message)
}

fn header_from_message(message: &Message<'_>) -> ParsedHeader {
    let (from_name, from_addr) = message
        .from()
        .and_then(|list| list.first())
        .map(|addr| {
            (
                addr.name().unwrap_or_default().trim().to_string(),
                addr.address().unwrap_or_default().trim().to_string(),
            )
        })
        .unwrap_or_default();

    ParsedHeader {
        subject: message.subject().unwrap_or_default().trim().to_string(),
        from_name,
        from_addr,
        to_addrs: collect_addresses(message.to()),
        cc_addrs: collect_addresses(message.cc()),
        date_ts: message.date().map(|date| date.to_timestamp()).unwrap_or(0),
        message_id: normalize_id(message.message_id()),
        in_reply_to: message
            .in_reply_to()
            .and_then(|list| list.first())
            .and_then(|id| normalize_id(Some(id))),
        references: message.references().and_then(|list| {
            let joined = list.iter().collect::<Vec<_>>().join(" ");
            if joined.is_empty() {
                None
            } else {
                Some(joined)
            }
        }),
    }
}

fn collect_addresses(list: Option<AddressList<'_>>) -> Vec<String> {
    let Some(list) = list else {
        return Vec::new();
    };
    list.mailboxes()
        .filter_map(|mailbox| mailbox.address())
        .map(|address| address.trim().to_string())
        .filter(|address| !address.is_empty())
        .collect()
}

fn normalize_id(id: Option<&str>) -> Option<String> {
    let id = id?
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim();
    if id.is_empty() {
        None
    } else {
        Some(id.to_string())
    }
}

/// An attachment or inline binary part extracted from a complete message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedAttachment {
    /// File name from Content-Disposition / Content-Type `name` (fallback `attachment`).
    pub filename: String,
    pub content_type: String,
    /// `Content-ID` without angle brackets (for `cid:` references).
    pub content_id: Option<String>,
    /// `true` for parts marked inline (rendered within the message body).
    pub is_inline: bool,
    /// Transfer-decoded bytes.
    pub data: Vec<u8>,
}

/// A complete message: header, both body alternatives and attachments.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedMessage {
    pub header: ParsedHeader,
    pub text_plain: Option<String>,
    pub html_raw: Option<String>,
    pub attachments: Vec<ParsedAttachment>,
}

/// Parse a full RFC 5322 message (as returned by `BODY.PEEK[]`).
pub fn parse_message(raw: &[u8]) -> ParsedMessage {
    let Some(message) = MessageParser::new().parse(raw) else {
        return ParsedMessage::default();
    };
    let header = header_from_message(&message);
    // `text_bodies()` / `html_bodies()` synthesise a missing alternative by
    // converting the other one; we want the parts that really are text/plain
    // or text/html so the UI can tell whether an HTML body exists at all.
    let text_plain = message
        .text_body()
        .find(|part| matches!(part.kind(), PartKind::Text))
        .and_then(|part| part.text())
        .map(|text| text.into_owned());
    let html_raw = message
        .html_body()
        .find(|part| matches!(part.kind(), PartKind::Html))
        .and_then(|part| part.text())
        .map(|html| html.into_owned());
    let attachments = message
        .attachments()
        .map(|part| {
            let content_type = part
                .content_type()
                .map(|ct| match ct.subtype() {
                    Some(subtype) => format!("{}/{}", ct.ctype(), subtype),
                    None => ct.ctype().to_string(),
                })
                .unwrap_or_else(|| "application/octet-stream".to_string());
            ParsedAttachment {
                filename: part
                    .attachment_name()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or("attachment")
                    .to_string(),
                content_type,
                content_id: part.content_id().map(str::to_string),
                is_inline: part.is_inline(),
                data: part.decoded().into_owned(),
            }
        })
        .collect();
    ParsedMessage {
        header,
        text_plain,
        html_raw,
        attachments,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_ascii_headers() {
        let raw = b"From: Alice Chen <alice@example.com>\r\n\
                    To: Bob <bob@example.com>, carol@example.com\r\n\
                    Cc: Dave <dave@example.com>\r\n\
                    Subject: Quarterly report Q4\r\n\
                    Date: Wed, 23 Dec 2026 10:00:00 +0800\r\n\
                    Message-ID: <abc123@example.com>\r\n\
                    In-Reply-To: <parent@example.com>\r\n\
                    References: <root@example.com> <parent@example.com>\r\n\r\n";

        let parsed = parse_header(raw);
        assert_eq!(parsed.subject, "Quarterly report Q4");
        assert_eq!(parsed.from_name, "Alice Chen");
        assert_eq!(parsed.from_addr, "alice@example.com");
        assert_eq!(
            parsed.to_addrs,
            vec![
                "bob@example.com".to_string(),
                "carol@example.com".to_string()
            ]
        );
        assert_eq!(parsed.cc_addrs, vec!["dave@example.com".to_string()]);
        // 2026-12-23T10:00:00+08:00 == 2026-12-23T02:00:00Z
        assert_eq!(parsed.date_ts, 1_797_991_200);
        assert_eq!(parsed.message_id.as_deref(), Some("abc123@example.com"));
        assert_eq!(parsed.in_reply_to.as_deref(), Some("parent@example.com"));
        assert_eq!(
            parsed.references.as_deref(),
            Some("root@example.com parent@example.com")
        );
    }

    #[test]
    fn decodes_utf8_and_gbk_encoded_words() {
        // GBK bytes for "测试" are B2 E2 CA D4 -> base64 "suLK1A==".
        // base64("测试" in UTF-8) is "5rWL6K+V".
        let utf8_b64 = "5rWL6K+V";
        assert_eq!(
            base64_decode_utf8(utf8_b64),
            "测试",
            "test vector sanity check"
        );
        let raw = format!(
            "From: =?UTF-8?B?{utf8_b64}?= <a@example.com>\r\n\
             Subject: =?UTF-8?B?{utf8_b64}?= Report\r\n\
             Date: Thu, 24 Dec 2026 08:00:00 +0800\r\n\r\n"
        );
        let parsed = parse_header(raw.as_bytes());
        assert_eq!(parsed.subject, "测试 Report");
        assert_eq!(parsed.from_name, "测试");

        // GBK bytes for "测试" are B2 E2 CA D4 -> base64 "suLK1A==".
        let gbk = b"Subject: =?GBK?B?suLK1A==?=\r\n\r\n";
        let parsed = parse_header(gbk);
        assert_eq!(parsed.subject, "测试");
    }

    fn base64_decode_utf8(input: &str) -> String {
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(input)
            .unwrap();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn missing_or_malformed_headers_degrade_to_defaults() {
        let empty = parse_header(b"");
        assert_eq!(empty, ParsedHeader::default());

        let garbage = parse_header(b"not a header at all");
        assert_eq!(garbage, ParsedHeader::default());

        // A message without From/To/Date still yields the subject.
        let bare = parse_header(b"Subject: Only subject\r\n\r\n");
        assert_eq!(bare.subject, "Only subject");
        assert_eq!(bare.from_addr, "");
        assert_eq!(bare.date_ts, 0);
        assert!(bare.to_addrs.is_empty());
        assert_eq!(bare.message_id, None);
    }

    #[test]
    fn angle_brackets_and_whitespace_are_stripped_from_ids() {
        let raw = b"Message-ID:  < spaced@example.com > \r\n\
                    In-Reply-To: <>\r\n\
                    Subject: ids\r\n\r\n";
        let parsed = parse_header(raw);
        assert_eq!(parsed.message_id.as_deref(), Some("spaced@example.com"));
        assert_eq!(parsed.in_reply_to, None);
    }

    #[test]
    fn parses_multipart_body_and_attachments() {
        let raw = b"From: Alice <alice@example.com>\r\n\
To: Bob <bob@example.com>\r\n\
Subject: Multipart test\r\n\
Date: Wed, 23 Dec 2026 10:00:00 +0800\r\n\
Message-ID: <multi@example.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"outer\"\r\n\
\r\n\
--outer\r\n\
Content-Type: multipart/related; boundary=\"rel\"\r\n\
\r\n\
--rel\r\n\
Content-Type: multipart/alternative; boundary=\"alt\"\r\n\
\r\n\
--alt\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Hello plain body\r\n\
--alt\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<html><body><p>Hello <b>HTML</b></p></body></html>\r\n\
--alt--\r\n\
--rel\r\n\
Content-Type: image/png\r\n\
Content-ID: <logo@x>\r\n\
Content-Disposition: inline\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
iVBORw0KGgo=\r\n\
--rel--\r\n\
--outer\r\n\
Content-Type: application/pdf; name=\"report.pdf\"\r\n\
Content-Disposition: attachment; filename=\"report.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0xLjQ=\r\n\
--outer--\r\n";

        let parsed = parse_message(raw);
        assert_eq!(parsed.header.subject, "Multipart test");
        assert_eq!(
            parsed.header.message_id.as_deref(),
            Some("multi@example.com")
        );
        assert_eq!(
            parsed.text_plain.as_deref().map(str::trim),
            Some("Hello plain body")
        );
        assert!(
            parsed
                .html_raw
                .as_deref()
                .unwrap_or_default()
                .contains("<b>HTML</b>")
        );

        assert_eq!(parsed.attachments.len(), 2, "inline image + pdf attachment");
        let image = &parsed.attachments[0];
        assert_eq!(image.content_type, "image/png");
        assert_eq!(image.content_id.as_deref(), Some("logo@x"));
        assert!(image.is_inline);
        assert_eq!(
            image.data,
            vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
        );

        let pdf = &parsed.attachments[1];
        assert_eq!(pdf.filename, "report.pdf");
        assert_eq!(pdf.content_type, "application/pdf");
        assert_eq!(pdf.content_id, None);
        assert!(!pdf.is_inline);
        assert_eq!(pdf.data, b"%PDF-1.4");
    }

    #[test]
    fn parse_message_never_fails_on_empty_input() {
        assert_eq!(parse_message(b""), ParsedMessage::default());
    }
}
