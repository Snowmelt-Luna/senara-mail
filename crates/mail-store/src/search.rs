//! Search helpers: query tokenizing, filter parsing (`from:`, `is:`, …),
//! FTS5 query building and LIKE escaping.

/// A structured filter parsed out of a search query such as `from:alice`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filter {
    From(String),
    To(String),
    Subject(String),
    HasAttachments,
    IsRead(bool),
    IsStarred(bool),
    IsAnswered(bool),
    /// Unix seconds (inclusive lower bound on `date_ts`).
    Since(i64),
    /// Unix seconds (exclusive upper bound on `date_ts`).
    Before(i64),
}

/// Result of parsing a raw search box string.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedQuery {
    /// Free-text terms, matched against subject / sender / recipients / body.
    pub terms: Vec<String>,
    /// Structured `key:value` filters.
    pub filters: Vec<Filter>,
}

/// Split a query into whitespace-separated tokens, keeping double-quoted
/// segments together (`subject:"Q4 报告"` → `subject:Q4 报告`).
pub fn tokenize(query: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut started = false;
    for ch in query.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                started = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if started {
                    tokens.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        tokens.push(current);
    }
    tokens
}

/// Split a plain text (no filters) into whitespace-separated terms.
#[cfg(test)]
fn split_terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .map(str::to_string)
        .collect()
}

/// Parse a user query into free terms plus structured filters.
///
/// Unknown prefixes, unknown `is:` / `has:` values and malformed dates are
/// kept as ordinary free-text terms so the query never fails and never
/// silently drops what the user typed.
pub fn parse_query(query: &str) -> ParsedQuery {
    let mut parsed = ParsedQuery::default();
    for token in tokenize(query) {
        match interpret_token(&token) {
            Token::Filter(filter) => parsed.filters.push(filter),
            Token::Term => parsed.terms.push(token),
        }
    }
    parsed
}

enum Token {
    Filter(Filter),
    Term,
}

fn interpret_token(token: &str) -> Token {
    let Some((raw_key, raw_value)) = token.split_once(':') else {
        return Token::Term;
    };
    let key = raw_key.to_ascii_lowercase();
    let value = raw_value.trim();
    if value.is_empty() {
        return Token::Term;
    }
    match key.as_str() {
        "from" => Token::Filter(Filter::From(value.to_string())),
        "to" => Token::Filter(Filter::To(value.to_string())),
        "subject" => Token::Filter(Filter::Subject(value.to_string())),
        "has" => match value.to_ascii_lowercase().as_str() {
            "attachment" | "attachments" | "附件" => Token::Filter(Filter::HasAttachments),
            _ => Token::Term,
        },
        "is" => match value.to_ascii_lowercase().as_str() {
            "unread" => Token::Filter(Filter::IsRead(false)),
            "read" => Token::Filter(Filter::IsRead(true)),
            "starred" | "flagged" => Token::Filter(Filter::IsStarred(true)),
            "answered" => Token::Filter(Filter::IsAnswered(true)),
            _ => Token::Term,
        },
        "since" | "after" => parse_date_to_unix(value)
            .map(Filter::Since)
            .map(Token::Filter)
            .unwrap_or(Token::Term),
        "before" => parse_date_to_unix(value)
            .map(Filter::Before)
            .map(Token::Filter)
            .unwrap_or(Token::Term),
        _ => Token::Term,
    }
}

/// Convert `YYYY-MM-DD` (UTC) into Unix seconds. Returns `None` for malformed
/// or impossible dates (`2026-02-30`, `2026-13-01`, …).
pub fn parse_date_to_unix(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    let mut parts = trimmed.split('-');
    let (Some(year), Some(month), Some(day), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    if year.len() != 4 || month.len() > 2 || day.len() > 2 {
        return None;
    }
    let year: i64 = year.parse().ok()?;
    let month: u32 = month.parse().ok()?;
    let day: u32 = day.parse().ok()?;
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400)
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Days since 1970-01-01 for a Gregorian civil date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Build an FTS5 `MATCH` expression for the trigram index, or `None` when the
/// query must fall back to `LIKE`.
///
/// The trigram tokenizer only indexes runs of 3+ characters, so any term
/// shorter than 3 characters cannot be answered by `MATCH`. Every term is
/// wrapped in double quotes (with internal quotes doubled) so user input can
/// never inject FTS operators like `OR`, `NOT`, `NEAR` or `^`.
pub(crate) fn build_fts_query(terms: &[String]) -> Option<String> {
    if terms.is_empty() {
        return None;
    }
    if terms.iter().any(|term| term.chars().count() < 3) {
        return None;
    }
    let expr = terms
        .iter()
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ");
    Some(expr)
}

/// Escape `%`, `_` and the escape character itself for use inside a `LIKE`
/// pattern with `ESCAPE '\'`.
pub(crate) fn escape_like(term: &str) -> String {
    let mut out = String::with_capacity(term.len() + 4);
    for ch in term.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_terms_force_the_like_fallback() {
        assert!(build_fts_query(&split_terms("季度")).is_none());
        assert!(build_fts_query(&split_terms("季度报告")).is_some());
        assert!(build_fts_query(&split_terms("季度报告 Q4")).is_none());
        assert!(build_fts_query(&[]).is_none());
    }

    #[test]
    fn fts_terms_are_quoted_and_combined_with_and() {
        let expr = build_fts_query(&split_terms("quarterly report")).unwrap();
        assert_eq!(expr, "\"quarterly\" AND \"report\"");
    }

    #[test]
    fn quotes_in_terms_are_doubled() {
        let expr = build_fts_query(&split_terms("say \"hi\"")).unwrap();
        assert_eq!(expr, "\"say\" AND \"\"\"hi\"\"\"");
    }

    #[test]
    fn like_wildcards_are_escaped() {
        assert_eq!(escape_like("100%_a\\b"), "100\\%\\_a\\\\b");
    }

    #[test]
    fn tokenizer_keeps_quoted_segments_together() {
        assert_eq!(
            tokenize("subject:\"Q4 报告\" from:alice  budget"),
            vec!["subject:Q4 报告", "from:alice", "budget"]
        );
        assert_eq!(tokenize("  "), Vec::<String>::new());
    }

    #[test]
    fn parses_structured_filters_into_terms_and_filters() {
        let parsed = parse_query(
            "季度报告 from:alice to:bob subject:\"Q4 经营\" has:attachments is:unread since:2026-12-01 before:2026-12-31",
        );
        assert_eq!(parsed.terms, vec!["季度报告"]);
        assert_eq!(
            parsed.filters,
            vec![
                Filter::From("alice".into()),
                Filter::To("bob".into()),
                Filter::Subject("Q4 经营".into()),
                Filter::HasAttachments,
                Filter::IsRead(false),
                Filter::Since(1_796_083_200),
                Filter::Before(1_798_675_200),
            ]
        );
    }

    #[test]
    fn unknown_or_malformed_filters_stay_as_terms() {
        let parsed = parse_query(
            "http://example.com has:image is:weird since:2026-02-30 since:2026-13-01 from:",
        );
        assert!(parsed.filters.is_empty(), "{:?}", parsed.filters);
        assert_eq!(parsed.terms.len(), 6);
        assert!(parsed.terms.contains(&"is:weird".to_string()));
        assert!(parsed.terms.contains(&"from:".to_string()));
    }

    #[test]
    fn date_parsing_is_strict_and_timezone_free() {
        assert_eq!(parse_date_to_unix("1970-01-01"), Some(0));
        assert_eq!(parse_date_to_unix("2026-12-24"), Some(1_798_070_400));
        assert_eq!(parse_date_to_unix("2024-02-29"), Some(1_709_164_800));
        assert_eq!(parse_date_to_unix("2026-02-29"), None);
        assert_eq!(parse_date_to_unix("2026-12-1x"), None);
        assert_eq!(parse_date_to_unix("26-12-01"), None);
    }
}
