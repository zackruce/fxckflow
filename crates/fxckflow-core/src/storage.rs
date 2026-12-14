//! Embedded SQLite persistence for FxckFlow transcription history,
//! personal dictionary, voice snippets, and per-category writing styles.

use crate::personalization::{
    AppCategorizer, DictionaryEntry, SnippetRule, StyleCategory, TextPersonalizer, WritingStyle,
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptionRecord {
    pub id: i64,
    pub created_at_ms: i64,
    pub raw_text: String,
    pub final_text: String,
    pub package_name: Option<String>,
    pub style_category: StyleCategory,
    pub duration_ms: i64,
    pub word_count: i64,
    pub backend: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewTranscription {
    pub created_at_ms: i64,
    pub raw_text: String,
    pub final_text: String,
    pub package_name: Option<String>,
    pub style_category: StyleCategory,
    pub duration_ms: i64,
    pub backend: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageStats {
    pub total_transcriptions: i64,
    pub total_words: i64,
    pub total_duration_ms: i64,
    #[serde(default)]
    pub average_wpm: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StylePreferenceItem {
    pub category: StyleCategory,
    pub writing_style: WritingStyle,
}

pub struct FlowStore {
    conn: Connection,
}

impl FlowStore {
    pub fn open(path: &str) -> Result<Self, StorageError> {
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<(), StorageError> {
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS transcriptions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                created_at_ms INTEGER NOT NULL,
                raw_text TEXT NOT NULL,
                final_text TEXT NOT NULL,
                package_name TEXT,
                style_category TEXT NOT NULL,
                duration_ms INTEGER NOT NULL,
                word_count INTEGER NOT NULL,
                backend TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS dictionary_words (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                trigger TEXT NOT NULL UNIQUE,
                replacement TEXT NOT NULL,
                case_sensitive INTEGER NOT NULL DEFAULT 0,
                created_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS snippets (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                trigger TEXT NOT NULL UNIQUE,
                expansion TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS style_prefs (
                category TEXT PRIMARY KEY,
                writing_style TEXT NOT NULL
            );
            ",
        )?;
        Ok(())
    }

    pub fn upsert_dictionary_word(
        &self,
        entry: &DictionaryEntry,
        now_ms: i64,
    ) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO dictionary_words (trigger, replacement, case_sensitive, created_at_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(trigger) DO UPDATE SET
               replacement = excluded.replacement,
               case_sensitive = excluded.case_sensitive",
            params![
                entry.trigger,
                entry.replacement,
                if entry.case_sensitive { 1 } else { 0 },
                now_ms
            ],
        )?;
        Ok(())
    }

    pub fn list_dictionary_words(&self) -> Result<Vec<DictionaryEntry>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT trigger, replacement, case_sensitive FROM dictionary_words ORDER BY id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(DictionaryEntry {
                trigger: row.get(0)?,
                replacement: row.get(1)?,
                case_sensitive: row.get::<_, i64>(2)? != 0,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn delete_dictionary_word(&self, trigger: &str) -> Result<usize, StorageError> {
        Ok(self.conn.execute(
            "DELETE FROM dictionary_words WHERE trigger = ?1",
            params![trigger],
        )?)
    }

    pub fn upsert_snippet(&self, rule: &SnippetRule, now_ms: i64) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO snippets (trigger, expansion, created_at_ms)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(trigger) DO UPDATE SET expansion = excluded.expansion",
            params![rule.trigger, rule.expansion, now_ms],
        )?;
        Ok(())
    }

    pub fn list_snippets(&self) -> Result<Vec<SnippetRule>, StorageError> {
        let mut stmt = self
            .conn
            .prepare("SELECT trigger, expansion FROM snippets ORDER BY id DESC")?;
        let rows = stmt.query_map([], |row| {
            Ok(SnippetRule {
                trigger: row.get(0)?,
                expansion: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn delete_snippet(&self, trigger: &str) -> Result<usize, StorageError> {
        Ok(self.conn.execute(
            "DELETE FROM snippets WHERE trigger = ?1",
            params![trigger],
        )?)
    }

    pub fn set_style_preference(
        &self,
        category: StyleCategory,
        style: WritingStyle,
    ) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO style_prefs (category, writing_style)
             VALUES (?1, ?2)
             ON CONFLICT(category) DO UPDATE SET writing_style = excluded.writing_style",
            params![category_key(category), style_key(style)],
        )?;
        Ok(())
    }

    pub fn get_style_preference(&self, category: StyleCategory) -> Result<WritingStyle, StorageError> {
        let mut stmt = self
            .conn
            .prepare("SELECT writing_style FROM style_prefs WHERE category = ?1")?;
        let mut rows = stmt.query(params![category_key(category)])?;
        if let Some(row) = rows.next()? {
            let s: String = row.get(0)?;
            Ok(parse_style_key(&s))
        } else {
            Ok(WritingStyle::default())
        }
    }

    pub fn list_style_preferences(&self) -> Result<Vec<StylePreferenceItem>, StorageError> {
        let cats = [
            StyleCategory::Personal,
            StyleCategory::Email,
            StyleCategory::Work,
            StyleCategory::Other,
        ];
        let mut out = Vec::with_capacity(cats.len());
        for c in cats {
            out.push(StylePreferenceItem {
                category: c,
                writing_style: self.get_style_preference(c)?,
            });
        }
        Ok(out)
    }

    pub fn insert_transcription(&self, item: &NewTranscription) -> Result<i64, StorageError> {
        let word_count = item.final_text.split_whitespace().count() as i64;
        self.conn.execute(
            "INSERT INTO transcriptions (
                created_at_ms, raw_text, final_text, package_name,
                style_category, duration_ms, word_count, backend
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                item.created_at_ms,
                item.raw_text,
                item.final_text,
                item.package_name,
                category_key(item.style_category),
                item.duration_ms,
                word_count,
                item.backend
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list_transcriptions(&self, limit: usize) -> Result<Vec<TranscriptionRecord>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, created_at_ms, raw_text, final_text, package_name,
                    style_category, duration_ms, word_count, backend
             FROM transcriptions
             ORDER BY created_at_ms DESC, id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], row_to_record)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn search_transcriptions(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<TranscriptionRecord>, StorageError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.list_transcriptions(limit);
        }
        let pattern = format!("%{}%", escape_like(trimmed));
        let mut stmt = self.conn.prepare(
            "SELECT id, created_at_ms, raw_text, final_text, package_name,
                    style_category, duration_ms, word_count, backend
             FROM transcriptions
             WHERE LOWER(final_text) LIKE LOWER(?1) ESCAPE '!'
                OR LOWER(raw_text) LIKE LOWER(?1) ESCAPE '!'
             ORDER BY created_at_ms DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![pattern, limit as i64], row_to_record)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn delete_transcription(&self, id: i64) -> Result<usize, StorageError> {
        Ok(self
            .conn
            .execute("DELETE FROM transcriptions WHERE id = ?1", params![id])?)
    }

    pub fn clear_transcriptions(&self) -> Result<usize, StorageError> {
        Ok(self.conn.execute("DELETE FROM transcriptions", [])?)
    }

    pub fn export_transcriptions_markdown(&self, limit: usize) -> Result<String, StorageError> {
        let items = self.list_transcriptions(limit)?;
        if items.is_empty() {
            return Ok(String::new());
        }
        let mut out = String::from("# FxckFlow Dictation History\n\n");
        for rec in items {
            let source = if rec.backend == "whisper_cpp" {
                "On device"
            } else {
                "Cloud"
            };
            out.push_str(&format!(
                "- **{}** ({} words): {}\n",
                source, rec.word_count, rec.final_text
            ));
        }
        Ok(out)
    }

    pub fn stats(&self) -> Result<UsageStats, StorageError> {
        let stats = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(word_count), 0), COALESCE(SUM(duration_ms), 0)
             FROM transcriptions",
            [],
            |row| {
                let total_transcriptions: i64 = row.get(0)?;
                let total_words: i64 = row.get(1)?;
                let total_duration_ms: i64 = row.get(2)?;
                let average_wpm = if total_duration_ms > 0 && total_words > 0 {
                    ((total_words as f64) * 60_000.0 / (total_duration_ms as f64)).round() as i64
                } else {
                    0
                };
                Ok(UsageStats {
                    total_transcriptions,
                    total_words,
                    total_duration_ms,
                    average_wpm,
                })
            },
        )?;
        Ok(stats)
    }

    pub fn process_and_record(
        &self,
        raw_text: &str,
        package_name: Option<&str>,
        browser_host: Option<&str>,
        duration_ms: i64,
        backend: &str,
        now_ms: i64,
    ) -> Result<TranscriptionRecord, StorageError> {
        let category = AppCategorizer::categorize(package_name, browser_host);
        let style = self.get_style_preference(category)?;
        let personalizer =
            TextPersonalizer::new(self.list_dictionary_words()?, self.list_snippets()?);
        let final_text = personalizer.apply(raw_text, style);

        let item = NewTranscription {
            created_at_ms: now_ms,
            raw_text: raw_text.to_string(),
            final_text: final_text.clone(),
            package_name: package_name.map(str::to_string),
            style_category: category,
            duration_ms,
            backend: backend.to_string(),
        };
        let id = self.insert_transcription(&item)?;
        let word_count = item.final_text.split_whitespace().count() as i64;
        Ok(TranscriptionRecord {
            id,
            created_at_ms: item.created_at_ms,
            raw_text: item.raw_text,
            final_text: item.final_text,
            package_name: item.package_name,
            style_category: item.style_category,
            duration_ms: item.duration_ms,
            word_count,
            backend: item.backend,
        })
    }
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<TranscriptionRecord> {
    let cat_str: String = row.get(5)?;
    Ok(TranscriptionRecord {
        id: row.get(0)?,
        created_at_ms: row.get(1)?,
        raw_text: row.get(2)?,
        final_text: row.get(3)?,
        package_name: row.get(4)?,
        style_category: parse_category_key(&cat_str),
        duration_ms: row.get(6)?,
        word_count: row.get(7)?,
        backend: row.get(8)?,
    })
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '!' | '%' | '_' => {
                out.push('!');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn category_key(c: StyleCategory) -> &'static str {
    match c {
        StyleCategory::Personal => "personal",
        StyleCategory::Email => "email",
        StyleCategory::Work => "work",
        StyleCategory::Other => "other",
    }
}

fn parse_category_key(s: &str) -> StyleCategory {
    match s {
        "personal" => StyleCategory::Personal,
        "email" => StyleCategory::Email,
        "work" => StyleCategory::Work,
        _ => StyleCategory::Other,
    }
}

fn style_key(s: WritingStyle) -> &'static str {
    match s {
        WritingStyle::Natural => "natural",
        WritingStyle::Casual => "casual",
        WritingStyle::Formal => "formal",
        WritingStyle::VeryFormal => "very_formal",
        WritingStyle::Raw => "raw",
    }
}

fn parse_style_key(s: &str) -> WritingStyle {
    match s {
        "casual" => WritingStyle::Casual,
        "formal" => WritingStyle::Formal,
        "very_formal" => WritingStyle::VeryFormal,
        "raw" => WritingStyle::Raw,
        _ => WritingStyle::Natural,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_persists_dictionary_snippets_styles_and_history() {
        let store = FlowStore::open_in_memory().unwrap();
        store
            .upsert_dictionary_word(
                &DictionaryEntry {
                    trigger: "fxck flow".into(),
                    replacement: "FxckFlow".into(),
                    case_sensitive: false,
                },
                1000,
            )
            .unwrap();
        store
            .upsert_snippet(
                &SnippetRule {
                    trigger: "sig".into(),
                    expansion: "Best, Zack".into(),
                },
                1000,
            )
            .unwrap();
        store
            .set_style_preference(StyleCategory::Personal, WritingStyle::Casual)
            .unwrap();

        let rec = store
            .process_and_record(
                "Hey team fxck flow works great.",
                Some("com.whatsapp"),
                None,
                1800,
                "streaming-ws",
                2000,
            )
            .unwrap();

        assert_eq!(rec.style_category, StyleCategory::Personal);
        assert_eq!(rec.final_text, "Hey team FxckFlow works great");
        assert_eq!(rec.word_count, 5);

        let history = store.list_transcriptions(10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, rec.id);

        let stats = store.stats().unwrap();
        assert_eq!(stats.total_transcriptions, 1);
        assert_eq!(stats.total_words, 5);
        assert_eq!(stats.total_duration_ms, 1800);
        assert_eq!(stats.average_wpm, 167);
    }

    #[test]
    fn search_transcriptions_matches_case_insensitively_and_escapes_wildcards() {
        let store = FlowStore::open_in_memory().unwrap();
        store
            .process_and_record("Ship 100% of the sprint", None, None, 2000, "gemini-live", 1000)
            .unwrap();
        store
            .process_and_record("Deploy offline whisper model", None, None, 2000, "whisper_cpp", 2000)
            .unwrap();

        assert_eq!(store.search_transcriptions("WHISPER", 10).unwrap().len(), 1);
        assert_eq!(store.search_transcriptions("100%", 10).unwrap().len(), 1);
        assert_eq!(store.search_transcriptions("   ", 10).unwrap().len(), 2);
        assert_eq!(store.search_transcriptions("not_present", 10).unwrap().len(), 0);
    }

    #[test]
    fn delete_clear_and_markdown_export_manage_history_cleanly() {
        let store = FlowStore::open_in_memory().unwrap();
        let a = store
            .process_and_record("First note", None, None, 1000, "gemini-live", 1000)
            .unwrap();
        let b = store
            .process_and_record("Second note", None, None, 1000, "whisper_cpp", 2000)
            .unwrap();

        let md = store.export_transcriptions_markdown(10).unwrap();
        assert!(md.contains("# FxckFlow Dictation History"));
        assert!(md.contains("**On device** (2 words): Second note"));
        assert!(md.contains("**Cloud** (2 words): First note"));

        assert_eq!(store.delete_transcription(a.id).unwrap(), 1);
        let remaining = store.list_transcriptions(10).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, b.id);

        assert_eq!(store.clear_transcriptions().unwrap(), 1);
        assert!(store.list_transcriptions(10).unwrap().is_empty());
        assert_eq!(store.export_transcriptions_markdown(10).unwrap(), "");
    }
}
