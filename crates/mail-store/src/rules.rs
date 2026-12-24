//! Incoming-mail rules and block/allow lists, applied on insert inside the
//! same SQLite transaction as `Store::insert_messages`.
//!
//! Rules are stored in the `rules` table as JSON (`match_json` /
//! `actions_json`). Block/allow lists live in `settings` as JSON arrays of
//! address or domain patterns (`blocklist`, `allowlist`) and are matched
//! case-insensitively against the sender address and its domain.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::StoreError;
use crate::models::NewMessage;

/// Match predicate for an incoming rule. All present fields must match (AND).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleCondition {
    #[serde(default)]
    pub from_contains: Option<String>,
    #[serde(default)]
    pub from_domain: Option<String>,
    #[serde(default)]
    pub subject_contains: Option<String>,
    #[serde(default)]
    pub has_attachment: Option<bool>,
    #[serde(default)]
    pub is_unread: Option<bool>,
}

impl RuleCondition {
    /// Case-insensitive substring / domain / boolean match against a message.
    pub fn matches(&self, message: &NewMessage) -> bool {
        let from_lower = message.from_addr.to_ascii_lowercase();
        let subject_lower = message.subject.to_ascii_lowercase();
        let domain = from_lower
            .rsplit_once('@')
            .map(|(_, domain)| domain)
            .unwrap_or("");

        if let Some(needle) = &self.from_contains {
            let needle = needle.trim().to_ascii_lowercase();
            if !needle.is_empty() && !from_lower.contains(&needle) {
                return false;
            }
        }
        if let Some(needle) = &self.from_domain {
            let needle = needle.trim().trim_start_matches('@').to_ascii_lowercase();
            if !needle.is_empty() && !domain.eq(&needle) && !domain.ends_with(&format!(".{needle}"))
            {
                return false;
            }
        }
        if let Some(needle) = &self.subject_contains {
            let needle = needle.trim().to_ascii_lowercase();
            if !needle.is_empty() && !subject_lower.contains(&needle) {
                return false;
            }
        }
        if let Some(expected) = self.has_attachment
            && message.has_attachments != expected
        {
            return false;
        }
        if let Some(expected) = self.is_unread
            && !message.is_read != expected
        {
            return false;
        }
        true
    }
}

/// Effects applied when a rule matches. Multiple matching rules accumulate.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleAction {
    #[serde(default)]
    pub mark_read: bool,
    #[serde(default)]
    pub star: bool,
    #[serde(default)]
    pub delete: bool,
    #[serde(default)]
    pub move_to_folder_id: Option<i64>,
}

impl RuleAction {
    pub fn is_noop(&self) -> bool {
        !self.mark_read && !self.star && !self.delete && self.move_to_folder_id.is_none()
    }
}

/// A persisted user rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: i64,
    pub account_id: Option<i64>,
    pub name: String,
    pub enabled: bool,
    pub condition: RuleCondition,
    pub action: RuleAction,
    pub created_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRule {
    pub account_id: Option<i64>,
    pub name: String,
    pub enabled: bool,
    pub condition: RuleCondition,
    pub action: RuleAction,
}

/// Effective state computed for one message before it is written.
#[derive(Debug, Clone)]
pub(crate) struct RuleOutcome {
    pub is_read: bool,
    pub is_starred: bool,
    pub is_deleted: bool,
    pub folder_id: i64,
}

impl RuleOutcome {
    pub fn from(message: &NewMessage) -> Self {
        Self {
            is_read: message.is_read,
            is_starred: message.is_starred,
            is_deleted: false,
            folder_id: message.folder_id,
        }
    }
}

/// Patterns from `settings` are stored as a JSON array of strings.
pub(crate) fn parse_patterns(raw: Option<&str>) -> Vec<String> {
    raw.and_then(|text| serde_json::from_str::<Vec<String>>(text).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|item| item.trim().to_ascii_lowercase())
        .filter(|item| !item.is_empty())
        .collect()
}

/// Match an address / domain pattern against `from_addr` (substring or domain).
pub(crate) fn pattern_matches(pattern: &str, from_addr: &str) -> bool {
    let addr = from_addr.trim().to_ascii_lowercase();
    let raw = pattern.trim().to_ascii_lowercase();
    let needle = raw.strip_prefix('@').unwrap_or(&raw).to_string();
    if needle.is_empty() {
        return false;
    }
    let domain = addr
        .rsplit_once('@')
        .map(|(_, domain)| domain)
        .unwrap_or("");
    if let Some((local, dom)) = needle.split_once('@') {
        let (addr_local, addr_dom) = addr.split_once('@').unwrap_or((addr.as_str(), ""));
        return addr_local == local && (addr_dom == dom || addr_dom.ends_with(&format!(".{dom}")));
    }
    // Domain-shaped patterns match a whole domain (or subdomain), never a
    // substring of an unrelated domain like `notspam.example`.
    if needle.contains('.') {
        domain == needle || domain.ends_with(&format!(".{needle}"))
    } else {
        addr.contains(&needle)
    }
}

pub(crate) struct LoadedRules {
    pub rules: Vec<(Option<i64>, RuleCondition, RuleAction)>,
    pub blocklist: Vec<String>,
    pub allowlist: Vec<String>,
}

impl LoadedRules {
    pub(crate) fn empty() -> Self {
        Self {
            rules: Vec::new(),
            blocklist: Vec::new(),
            allowlist: Vec::new(),
        }
    }
}

/// Load rules and lists inside the caller's transaction.
pub(crate) fn load_rules(conn: &Connection) -> Result<LoadedRules, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT account_id, match_json, actions_json FROM rules \
         WHERE enabled = 1 ORDER BY id",
    )?;
    let rows = stmt.query_map([], |row| {
        let account_id: Option<i64> = row.get(0)?;
        let match_json: String = row.get(1)?;
        let actions_json: String = row.get(2)?;
        Ok((account_id, match_json, actions_json))
    })?;
    let mut rules = Vec::new();
    for row in rows {
        let (account_id, match_json, actions_json) = row?;
        let Ok(condition) = serde_json::from_str::<RuleCondition>(&match_json) else {
            continue;
        };
        let Ok(action) = serde_json::from_str::<RuleAction>(&actions_json) else {
            continue;
        };
        if !action.is_noop() {
            rules.push((account_id, condition, action));
        }
    }
    let setting = |key: &str| -> Result<Option<String>, StoreError> {
        Ok(conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    };
    Ok(LoadedRules {
        rules,
        blocklist: parse_patterns(setting("blocklist")?.as_deref()),
        allowlist: parse_patterns(setting("allowlist")?.as_deref()),
    })
}

use rusqlite::OptionalExtension;

/// Evaluate lists and enabled rules for one message.
pub(crate) fn evaluate(
    loaded: &LoadedRules,
    account_id: i64,
    message: &NewMessage,
    folder_accounts: &std::collections::HashMap<i64, i64>,
) -> RuleOutcome {
    let mut outcome = RuleOutcome::from(message);
    if loaded
        .allowlist
        .iter()
        .any(|pattern| pattern_matches(pattern, &message.from_addr))
    {
        return outcome;
    }
    if loaded
        .blocklist
        .iter()
        .any(|pattern| pattern_matches(pattern, &message.from_addr))
    {
        outcome.is_deleted = true;
        return outcome;
    }
    for (rule_account, condition, action) in &loaded.rules {
        if let Some(id) = rule_account
            && *id != account_id
        {
            continue;
        }
        if !condition.matches(message) {
            continue;
        }
        if action.mark_read {
            outcome.is_read = true;
        }
        if action.star {
            outcome.is_starred = true;
        }
        if action.delete {
            outcome.is_deleted = true;
        }
        if let Some(target) = action.move_to_folder_id
            && folder_accounts.get(&target) == Some(&account_id)
            && target != outcome.folder_id
        {
            outcome.folder_id = target;
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(from: &str, subject: &str, has_attachment: bool) -> NewMessage {
        NewMessage {
            folder_id: 1,
            uid: 1,
            message_id: None,
            in_reply_to: None,
            references: None,
            subject: subject.into(),
            from_name: String::new(),
            from_addr: from.into(),
            to_addrs: Vec::new(),
            cc_addrs: Vec::new(),
            date_ts: 0,
            internal_date: 0,
            size: 0,
            snippet: String::new(),
            has_attachments: has_attachment,
            is_read: false,
            is_starred: false,
            is_answered: false,
            is_draft: false,
            flags: Vec::new(),
        }
    }

    #[test]
    fn condition_matches_all_present_fields() {
        let cond = RuleCondition {
            from_contains: Some("boss".into()),
            from_domain: Some("senara.example".into()),
            subject_contains: Some("季度".into()),
            has_attachment: Some(true),
            is_unread: Some(true),
        };
        assert!(cond.matches(&message("Boss@corp.senara.example", "Q4 季度报告", true)));
        assert!(!cond.matches(&message("Boss@corp.senara.example", "Q4 季度报告", false)));
        assert!(!cond.matches(&message("boss@other.com", "Q4 季度报告", true)));
    }

    #[test]
    fn patterns_match_addresses_and_domains() {
        assert!(pattern_matches("spam.example", "a@sub.spam.example"));
        assert!(pattern_matches("@spam.example", "a@spam.example"));
        assert!(pattern_matches("noreply", "NOREPLY@x.com"));
        assert!(!pattern_matches("spam.example", "a@notspam.example"));
    }
}
