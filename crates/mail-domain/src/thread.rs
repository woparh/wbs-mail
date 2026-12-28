//! Conversation threading, modelled after JWZ threading (as used by IMAP THREAD=REFERENCES).
//!
//! Rules:
//! - messages are never joined across accounts;
//! - `In-Reply-To` and `References` link messages by normalized Message-ID;
//! - replies whose parent is missing are attached by base subject (prefixes removed);
//! - two unrelated fresh messages with the same subject are not merged;
//! - thread ids are deterministic from the account and the root message identity.

use std::collections::HashMap;

use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadInput {
    pub account_id: String,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub subject: String,
    pub date_epoch: i64,
    /// Stable fallback identity (raw SHA-256) for messages without Message-ID.
    pub fallback_key: String,
}

/// Assigns a stable thread id to every input; output order matches input order.
pub fn assign_threads(inputs: &[ThreadInput]) -> Vec<String> {
    let n = inputs.len();
    let mut uf = UnionFind::new(n);

    // Normalized Message-ID -> indices, scoped by account.
    let mut by_id: HashMap<(String, String), Vec<usize>> = HashMap::new();
    let mut norm_ids: Vec<Option<String>> = Vec::with_capacity(n);
    for (i, msg) in inputs.iter().enumerate() {
        let id = msg.message_id.as_deref().and_then(normalize_message_id);
        if let Some(ref id) = id {
            let bucket = by_id
                .entry((msg.account_id.clone(), id.clone()))
                .or_default();
            if let Some(&first) = bucket.first() {
                uf.union(first, i);
            }
            bucket.push(i);
        }
        norm_ids.push(id);
    }

    // Link each message to the nearest ancestor that exists in the mailbox.
    let mut has_parent = vec![false; n];
    for (i, msg) in inputs.iter().enumerate() {
        let mut candidates: Vec<String> = Vec::new();
        if let Some(ref irt) = msg.in_reply_to {
            candidates.extend(normalize_message_id(irt));
        }
        for r in msg.references.iter().rev() {
            if let Some(r) = normalize_message_id(r) {
                candidates.push(r);
            }
        }
        for candidate in candidates {
            let Some(bucket) = by_id.get(&(msg.account_id.clone(), candidate)) else {
                continue;
            };
            if let Some(&j) = bucket.iter().find(|&&j| j != i) {
                uf.union(i, j);
                has_parent[i] = true;
                break;
            }
        }
    }

    // Subject fallback for replies whose parent is not present locally.
    let bases: Vec<Option<String>> = inputs.iter().map(|m| base_subject(&m.subject)).collect();
    let mut groups: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (i, base) in bases.iter().enumerate() {
        if let Some(base) = base {
            groups
                .entry((inputs[i].account_id.clone(), base.clone()))
                .or_default()
                .push(i);
        }
    }
    for (i, msg) in inputs.iter().enumerate() {
        if has_parent[i] {
            continue;
        }
        let Some(base) = &bases[i] else { continue };
        let reply_like = has_reply_prefix(&msg.subject)
            || msg.in_reply_to.is_some()
            || !msg.references.is_empty();
        if !reply_like {
            continue;
        }
        let key = (msg.account_id.clone(), base.clone());
        let Some(candidates) = groups.get(&key) else {
            continue;
        };
        let best = candidates
            .iter()
            .copied()
            .filter(|&j| j != i)
            .min_by_key(|&j| {
                let other = &inputs[j];
                (
                    i32::from(has_reply_prefix(&other.subject)),
                    other.date_epoch,
                    norm_ids[j]
                        .clone()
                        .unwrap_or_else(|| other.fallback_key.clone()),
                    j,
                )
            });
        if let Some(j) = best {
            uf.union(i, j);
        }
    }

    // Build deterministic thread id per component from its earliest message.
    let mut roots: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        roots.entry(uf.find(i)).or_default().push(i);
    }
    let mut out = vec![String::new(); n];
    for members in roots.values() {
        let root = members
            .iter()
            .copied()
            .min_by_key(|&i| {
                let m = &inputs[i];
                (
                    m.date_epoch,
                    norm_ids[i]
                        .clone()
                        .unwrap_or_else(|| format!("anon:{}", m.fallback_key)),
                    i,
                )
            })
            .expect("component has at least one member");
        let root_msg = &inputs[root];
        let identity = norm_ids[root]
            .clone()
            .unwrap_or_else(|| format!("anon:{}", root_msg.fallback_key));
        let mut hasher = Sha256::new();
        hasher.update(root_msg.account_id.as_bytes());
        hasher.update([0x1f]);
        hasher.update(identity.as_bytes());
        let digest = hasher.finalize();
        let hex: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
        let thread_id = format!("th_{hex}");
        for &member in members {
            out[member] = thread_id.clone();
        }
    }
    out
}

/// Normalizes a Message-ID: trims whitespace and angle brackets; keeps case.
pub fn normalize_message_id(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| c == '<' || c == '>' || c.is_whitespace());
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

const REPLY_PREFIXES: &[&str] = &[
    "re:",
    "fwd:",
    "fw:",
    "ответ:",
    "пересл:",
    "aw:",
    "sv:",
    "vs:",
];

fn strip_prefix_ci<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let mut value_chars = value.char_indices();
    for p in prefix.chars() {
        let (_, c) = value_chars.next()?;
        if !c.to_lowercase().eq(p.to_lowercase()) {
            return None;
        }
    }
    let cut = value_chars
        .next()
        .map(|(idx, _)| idx)
        .unwrap_or(value.len());
    Some(&value[cut..])
}

/// Removes leading reply/forward prefixes (`Re:`, `Fwd:`, `Ответ:` ...) case-insensitively.
pub fn strip_reply_prefixes(subject: &str) -> &str {
    let mut current = subject.trim();
    loop {
        let mut stripped = false;
        for prefix in REPLY_PREFIXES {
            if let Some(rest) = strip_prefix_ci(current, prefix) {
                current = rest.trim_start();
                stripped = true;
                break;
            }
        }
        if !stripped {
            return current;
        }
    }
}

pub fn has_reply_prefix(subject: &str) -> bool {
    strip_reply_prefixes(subject).len() != subject.trim().len()
}

/// Base subject for fallback grouping: prefixes removed, lowercase, whitespace collapsed.
pub fn base_subject(subject: &str) -> Option<String> {
    let base = strip_reply_prefixes(subject)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if base.chars().count() < 3 {
        None
    } else {
        Some(base)
    }
}

struct UnionFind {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let (mut ra, mut rb) = (self.find(a), self.find(b));
        if ra == rb {
            return;
        }
        if self.rank[ra] < self.rank[rb] {
            std::mem::swap(&mut ra, &mut rb);
        }
        self.parent[rb] = ra;
        if self.rank[ra] == self.rank[rb] {
            self.rank[ra] += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(
        account: &str,
        id: Option<&str>,
        in_reply_to: Option<&str>,
        references: &[&str],
        subject: &str,
        date_epoch: i64,
        fallback: &str,
    ) -> ThreadInput {
        ThreadInput {
            account_id: account.into(),
            message_id: id.map(Into::into),
            in_reply_to: in_reply_to.map(Into::into),
            references: references.iter().map(|s| (*s).into()).collect(),
            subject: subject.into(),
            date_epoch,
            fallback_key: fallback.into(),
        }
    }

    #[test]
    fn normalizes_message_ids() {
        assert_eq!(
            normalize_message_id("  <abc@example.org> "),
            Some("abc@example.org".into())
        );
        assert_eq!(normalize_message_id("<>"), None);
        assert_eq!(normalize_message_id("   "), None);
    }

    #[test]
    fn strips_reply_prefixes_in_ru_and_en() {
        assert_eq!(strip_reply_prefixes("Re: Fwd: Ответ: Проект"), "Проект");
        assert_eq!(strip_reply_prefixes("ПЕРЕСЛ: Привет"), "Привет");
        assert_eq!(
            base_subject("Re:  Проект   Альфа "),
            Some("проект альфа".into())
        );
        assert_eq!(base_subject("Re:"), None);
        assert!(has_reply_prefix("Re: x"));
        assert!(!has_reply_prefix("Report"));
    }

    #[test]
    fn reply_links_by_references_and_in_reply_to() {
        let items = vec![
            msg("a", Some("<root@x>"), None, &[], "Проект", 100, "f1"),
            msg(
                "a",
                Some("<r1@x>"),
                Some("<root@x>"),
                &["<root@x>"],
                "Re: Проект",
                200,
                "f2",
            ),
            msg(
                "a",
                Some("<r2@x>"),
                Some("<r1@x>"),
                &["<root@x>", "<r1@x>"],
                "Re: Проект",
                300,
                "f3",
            ),
            msg("a", Some("<other@x>"), None, &[], "Другое", 150, "f4"),
        ];
        let ids = assign_threads(&items);
        assert_eq!(ids[0], ids[1]);
        assert_eq!(ids[1], ids[2]);
        assert_ne!(ids[0], ids[3]);
        assert!(ids[0].starts_with("th_"));
    }

    #[test]
    fn missing_parent_attaches_reply_by_subject() {
        let items = vec![
            msg("a", Some("<orig@x>"), None, &[], "Отчёт за март", 100, "f1"),
            msg(
                "a",
                Some("<late@x>"),
                Some("<lost@x>"),
                &["<lost@x>"],
                "Re: Отчёт за март",
                300,
                "f2",
            ),
        ];
        let ids = assign_threads(&items);
        assert_eq!(ids[0], ids[1]);
    }

    #[test]
    fn unrelated_messages_with_same_subject_stay_separate() {
        let items = vec![
            msg("a", Some("<one@x>"), None, &[], "Привет", 100, "f1"),
            msg("a", Some("<two@x>"), None, &[], "Привет", 200, "f2"),
        ];
        let ids = assign_threads(&items);
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn threads_never_cross_accounts() {
        let items = vec![
            msg("a", Some("<root@x>"), None, &[], "Проект", 100, "f1"),
            msg(
                "b",
                Some("<r@x>"),
                Some("<root@x>"),
                &["<root@x>"],
                "Re: Проект",
                200,
                "f2",
            ),
        ];
        let ids = assign_threads(&items);
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn cycles_and_duplicate_ids_terminate_and_group() {
        let items = vec![
            msg(
                "a",
                Some("<a@x>"),
                Some("<b@x>"),
                &["<b@x>"],
                "Loop",
                100,
                "f1",
            ),
            msg(
                "a",
                Some("<b@x>"),
                Some("<a@x>"),
                &["<a@x>"],
                "Re: Loop",
                200,
                "f2",
            ),
            msg("a", Some("<a@x>"), None, &[], "Copy", 300, "f3"),
        ];
        let ids = assign_threads(&items);
        assert_eq!(ids[0], ids[1]);
        assert_eq!(ids[1], ids[2]);
    }

    #[test]
    fn deterministic_thread_id_even_when_order_changes() {
        let a = msg("a", Some("<root@x>"), None, &[], "Проект", 100, "f1");
        let b = msg(
            "a",
            Some("<r@x>"),
            Some("<root@x>"),
            &["<root@x>"],
            "Re: Проект",
            200,
            "f2",
        );
        let ids1 = assign_threads(&[a.clone(), b.clone()]);
        let ids2 = assign_threads(&[b, a]);
        assert_eq!(ids1[0], ids2[1]);
        assert_eq!(ids1[1], ids2[0]);
    }

    #[test]
    fn works_without_message_ids() {
        let items = vec![
            msg("a", None, None, &[], "Без id", 100, "sha-one"),
            msg("a", None, None, &[], "Другое", 200, "sha-two"),
        ];
        let ids = assign_threads(&items);
        assert_ne!(ids[0], ids[1]);
        assert!(ids[0].starts_with("th_"));
    }
}
