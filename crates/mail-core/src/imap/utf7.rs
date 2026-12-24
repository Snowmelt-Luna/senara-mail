//! IMAP modified UTF-7 (RFC 3501 §5.1.3) for mailbox names.
//!
//! Mailbox names on the wire use a modified UTF-7: printable US-ASCII except
//! `&` is sent as-is, `&` is sent as `&-`, and runs of other characters are
//! UTF-16BE encoded, then Base64-encoded with `/` replaced by `,` and padding
//! stripped, wrapped in `&...-`.
//!
//! Servers such as QQ Mail / 163 / 126 expose localised folder names
//! (已发送, 草稿箱, 垃圾邮件 …) only in this encoding, so every mailbox name
//! crossing the wire must go through [`encode`] / [`decode`].

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// Errors returned when decoding an invalid modified UTF-7 name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Utf7Error {
    #[error("unterminated modified-base64 shift sequence")]
    UnterminatedShift,
    #[error("invalid modified-base64 payload")]
    InvalidBase64,
    #[error("decoded UTF-16 payload has an odd byte length")]
    OddByteLength,
}

fn is_direct(c: char) -> bool {
    // RFC 3501: printable US-ASCII except "&".
    (' '..='~').contains(&c) && c != '&'
}

fn flush_pending(out: &mut String, pending: &mut Vec<u16>) {
    if pending.is_empty() {
        return;
    }
    let mut bytes = Vec::with_capacity(pending.len() * 2);
    for unit in pending.drain(..) {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    let encoded = STANDARD
        .encode(&bytes)
        .trim_end_matches('=')
        .replace('/', ",");
    out.push('&');
    out.push_str(&encoded);
    out.push('-');
}

/// Encode a human-readable mailbox name into IMAP modified UTF-7.
pub fn encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pending: Vec<u16> = Vec::new();

    for c in input.chars() {
        if is_direct(c) {
            flush_pending(&mut out, &mut pending);
            out.push(c);
        } else if c == '&' {
            flush_pending(&mut out, &mut pending);
            out.push_str("&-");
        } else {
            let mut buf = [0u16; 2];
            pending.extend_from_slice(c.encode_utf16(&mut buf));
        }
    }
    flush_pending(&mut out, &mut pending);
    out
}

/// Decode an IMAP modified UTF-7 mailbox name into UTF-8.
pub fn decode(input: &str) -> Result<String, Utf7Error> {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let Some(end) = after.find('-') else {
            return Err(Utf7Error::UnterminatedShift);
        };
        let payload = &after[..end];
        if payload.is_empty() {
            out.push('&');
        } else {
            let mut padded = payload.replace(',', "/");
            while !padded.len().is_multiple_of(4) {
                padded.push('=');
            }
            let bytes = STANDARD
                .decode(&padded)
                .map_err(|_| Utf7Error::InvalidBase64)?;
            if bytes.len() % 2 != 0 {
                return Err(Utf7Error::OddByteLength);
            }
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair))
                .collect();
            for decoded in char::decode_utf16(units) {
                out.push(decoded.map_err(|_| Utf7Error::InvalidBase64)?);
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};

    #[test]
    fn ascii_names_pass_through_unmodified() {
        assert_eq!(encode("INBOX"), "INBOX");
        assert_eq!(encode("Sent Messages"), "Sent Messages");
        assert_eq!(decode("INBOX").unwrap(), "INBOX");
        assert_eq!(decode("Sent Messages").unwrap(), "Sent Messages");
    }

    #[test]
    fn ampersand_is_escaped() {
        assert_eq!(encode("Tom & Jerry"), "Tom &- Jerry");
        assert_eq!(decode("Tom &- Jerry").unwrap(), "Tom & Jerry");
    }

    #[test]
    fn rfc3501_example_round_trips() {
        // RFC 3501 §5.1.3 example mailbox name.
        let wire = "~peter/mail/&U,BTFw-/&ZeVnLIqe-";
        let human = "~peter/mail/台北/日本語";
        assert_eq!(decode(wire).unwrap(), human);
        assert_eq!(encode(human), wire);
    }

    #[test]
    fn chinese_folder_names_round_trip() {
        for name in [
            "已发送",
            "草稿箱",
            "垃圾邮件",
            "Sent 已发送",
            "收件箱/子文件夹",
        ] {
            let wire = encode(name);
            assert!(wire.is_ascii(), "wire form must be ASCII: {wire}");
            assert_ne!(wire, name, "non-ASCII names must be encoded");
            assert_eq!(decode(&wire).unwrap(), name);
        }
    }

    #[test]
    fn rejects_malformed_wire_names() {
        assert!(decode("&XfJSIJZk").is_err()); // no terminating '-'
        assert!(decode("&!!!-").is_err()); // invalid base64 alphabet
    }
}
