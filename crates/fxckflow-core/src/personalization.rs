//! App categorization, custom dictionary replacement, snippet expansion,
//! and style post-processing for FxckFlow.

use crate::commands::{apply_voice_commands, capitalize_sentences, strip_filler_words};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleCategory {
    Personal,
    Email,
    Work,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WritingStyle {
    Natural,
    Casual,
    Formal,
    VeryFormal,
    Raw,
}

impl Default for WritingStyle {
    fn default() -> Self {
        Self::Natural
    }
}

const PERSONAL_PACKAGES: &[&str] = &[
    "com.whatsapp",
    "com.whatsapp.w4b",
    "com.google.android.apps.messaging",
    "com.samsung.android.messaging",
    "org.thoughtcrime.securesms",
    "org.telegram.messenger",
    "com.discord",
    "com.facebook.orca",
    "com.instagram.android",
    "com.snapchat.android",
    "jp.naver.line.android",
];

const EMAIL_PACKAGES: &[&str] = &[
    "com.google.android.gm",
    "com.microsoft.office.outlook",
    "com.readdle.spark",
    "ch.protonmail.android",
    "com.yahoo.mobile.client.android.mail",
    "com.samsung.android.email.provider",
    "com.fsck.k9",
];

const WORK_PACKAGES: &[&str] = &[
    "com.slack",
    "com.microsoft.teams",
    "notion.id",
    "com.linear",
    "com.atlassian.android.jira.core",
    "com.github.android",
    "com.google.android.apps.docs",
    "com.google.android.apps.docs.editors.docs",
    "com.figma.mirror",
    "us.zoom.videomeetings",
];

const PERSONAL_WEB_HOSTS: &[&str] = &[
    "web.whatsapp.com",
    "messages.google.com",
    "discord.com",
    "web.telegram.org",
    "messenger.com",
    "instagram.com",
    "x.com",
    "twitter.com",
    "reddit.com",
];

const EMAIL_WEB_HOSTS: &[&str] = &[
    "mail.google.com",
    "outlook.live.com",
    "outlook.office.com",
    "mail.proton.me",
    "fastmail.com",
];

const WORK_WEB_HOSTS: &[&str] = &[
    "app.slack.com",
    "teams.microsoft.com",
    "notion.so",
    "linear.app",
    "github.com",
    "docs.google.com",
    "figma.com",
    "atlassian.net",
];

pub struct AppCategorizer;

impl AppCategorizer {
    pub fn categorize(package_name: Option<&str>, browser_host: Option<&str>) -> StyleCategory {
        let pkg = package_name.map(str::trim).filter(|s| !s.is_empty());
        let normalized_host = browser_host.and_then(Self::normalize_host);

        if matches_pkg(pkg, PERSONAL_PACKAGES)
            || matches_host(normalized_host.as_deref(), PERSONAL_WEB_HOSTS)
        {
            return StyleCategory::Personal;
        }
        if matches_pkg(pkg, EMAIL_PACKAGES)
            || matches_host(normalized_host.as_deref(), EMAIL_WEB_HOSTS)
        {
            return StyleCategory::Email;
        }
        if matches_pkg(pkg, WORK_PACKAGES)
            || matches_host(normalized_host.as_deref(), WORK_WEB_HOSTS)
        {
            return StyleCategory::Work;
        }
        StyleCategory::Other
    }

    fn normalize_host(host: &str) -> Option<String> {
        let trimmed = host.trim().to_ascii_lowercase();
        let stripped = trimmed.strip_prefix("www.").unwrap_or(&trimmed);
        if stripped.is_empty() {
            None
        } else {
            Some(stripped.to_string())
        }
    }
}

fn matches_pkg(pkg: Option<&str>, list: &[&str]) -> bool {
    let Some(p) = pkg else { return false };
    list.iter().any(|&candidate| candidate == p)
}

fn matches_host(host: Option<&str>, list: &[&str]) -> bool {
    let Some(h) = host else { return false };
    list.iter()
        .any(|&candidate| h == candidate || h.ends_with(&format!(".{candidate}")))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictionaryEntry {
    pub trigger: String,
    pub replacement: String,
    pub case_sensitive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetRule {
    pub trigger: String,
    pub expansion: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TextPersonalizer {
    pub dictionary: Vec<DictionaryEntry>,
    pub snippets: Vec<SnippetRule>,
}

impl TextPersonalizer {
    pub fn new(dictionary: Vec<DictionaryEntry>, snippets: Vec<SnippetRule>) -> Self {
        Self {
            dictionary,
            snippets,
        }
    }

    pub fn vocabulary_hints(&self) -> Vec<String> {
        let mut hints = Vec::new();
        for entry in &self.dictionary {
            let word = entry.replacement.trim();
            if !word.is_empty() && !hints.iter().any(|h| h == word) {
                hints.push(word.to_string());
            }
        }
        hints
    }

    pub fn apply(&self, input: &str, style: WritingStyle) -> String {
        let mut text = normalize_whitespace(input);
        if text.is_empty() {
            return text;
        }

        if style != WritingStyle::Raw {
            text = apply_voice_commands(&text);
            text = strip_filler_words(&text);
            text = normalize_whitespace(&text);
            if text.is_empty() {
                return text;
            }
        }

        let mut sorted_snippets: Vec<&SnippetRule> = self.snippets.iter().collect();
        sorted_snippets.sort_by(|a, b| b.trigger.len().cmp(&a.trigger.len()));
        for rule in sorted_snippets {
            let trig = rule.trigger.trim();
            if trig.is_empty() {
                continue;
            }
            if text.eq_ignore_ascii_case(trig) {
                return rule.expansion.clone();
            }
            text = replace_word_boundary(&text, trig, &rule.expansion, false);
        }

        let mut sorted_dict: Vec<&DictionaryEntry> = self.dictionary.iter().collect();
        sorted_dict.sort_by(|a, b| b.trigger.len().cmp(&a.trigger.len()));
        for entry in sorted_dict {
            let trig = entry.trigger.trim();
            if trig.is_empty() {
                continue;
            }
            text = replace_word_boundary(
                &text,
                trig,
                &entry.replacement,
                entry.case_sensitive,
            );
        }

        if style != WritingStyle::Raw {
            text = capitalize_sentences(&text);
        }

        match style {
            WritingStyle::Casual => strip_trailing_period(&text),
            WritingStyle::Raw
            | WritingStyle::Natural
            | WritingStyle::Formal
            | WritingStyle::VeryFormal => text,
        }
    }
}

fn normalize_whitespace(s: &str) -> String {
    let mut lines = Vec::new();
    for line in s.split('\n') {
        let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
        lines.push(collapsed);
    }
    // Trim leading/trailing empty lines while preserving internal paragraph breaks.
    while lines.first().map(|l| l.is_empty()).unwrap_or(false) {
        lines.remove(0);
    }
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines.join("\n")
}

fn strip_trailing_period(s: &str) -> String {
    if s.ends_with('.') && !s.ends_with("..") {
        s[..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn is_word_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn replace_word_boundary(
    haystack: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
) -> String {
    if needle.is_empty() || haystack.len() < needle.len() {
        return haystack.to_string();
    }

    let h_bytes = haystack.as_bytes();
    let n_len = needle.len();
    let mut out = String::with_capacity(haystack.len());
    let mut i = 0;

    while i < haystack.len() {
        if i + n_len <= haystack.len()
            && haystack.is_char_boundary(i)
            && haystack.is_char_boundary(i + n_len)
        {
            let slice = &haystack[i..i + n_len];
            let matched = if case_sensitive {
                slice == needle
            } else {
                slice.eq_ignore_ascii_case(needle)
            };
            if matched {
                let left_ok = i == 0 || !is_word_char(h_bytes[i - 1]);
                let right_ok = i + n_len == haystack.len() || !is_word_char(h_bytes[i + n_len]);
                if left_ok && right_ok {
                    out.push_str(replacement);
                    i += n_len;
                    continue;
                }
            }
        }
        let ch = haystack[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categorizes_packages_and_www_stripped_hosts() {
        assert_eq!(
            AppCategorizer::categorize(Some("com.whatsapp"), None),
            StyleCategory::Personal
        );
        assert_eq!(
            AppCategorizer::categorize(Some("com.google.android.gm"), None),
            StyleCategory::Email
        );
        assert_eq!(
            AppCategorizer::categorize(Some("com.android.chrome"), Some("www.github.com")),
            StyleCategory::Work
        );
        assert_eq!(
            AppCategorizer::categorize(Some("com.android.chrome"), Some("WWW.MAIL.GOOGLE.COM")),
            StyleCategory::Email
        );
        assert_eq!(
            AppCategorizer::categorize(Some("com.example.unknown"), Some("example.org")),
            StyleCategory::Other
        );
    }

    #[test]
    fn personalizer_expands_snippets_and_applies_dictionary_respecting_word_boundaries() {
        let personalizer = TextPersonalizer::new(
            vec![
                DictionaryEntry {
                    trigger: "fuck flow".into(),
                    replacement: "FxckFlow".into(),
                    case_sensitive: false,
                },
                DictionaryEntry {
                    trigger: "rust".into(),
                    replacement: "Rust".into(),
                    case_sensitive: false,
                },
            ],
            vec![SnippetRule {
                trigger: "my calendar link".into(),
                expansion: "https://cal.example.com/zack".into(),
            }],
        );

        assert_eq!(
            personalizer.vocabulary_hints(),
            vec!["FxckFlow".to_string(), "Rust".to_string()]
        );

        assert_eq!(
            personalizer.apply("  My Calendar Link ", WritingStyle::Natural),
            "https://cal.example.com/zack"
        );

        let out = personalizer.apply(
            "I trust fuck flow written in rust.",
            WritingStyle::Casual,
        );
        assert_eq!(out, "I trust FxckFlow written in Rust");
    }

    #[test]
    fn personalizer_applies_voice_commands_and_fillers_except_in_raw_style() {
        let personalizer = TextPersonalizer::new(
            vec![DictionaryEntry {
                trigger: "fuck flow".into(),
                replacement: "FxckFlow".into(),
                case_sensitive: false,
            }],
            vec![],
        );

        let natural = personalizer.apply(
            "um hey team new line bullet point try fuck flow exclamation point",
            WritingStyle::Natural,
        );
        assert_eq!(natural, "Hey team\n- Try FxckFlow!");

        let raw = personalizer.apply(
            "um hey team new line try fuck flow",
            WritingStyle::Raw,
        );
        assert_eq!(raw, "um hey team new line try FxckFlow");
    }
}
