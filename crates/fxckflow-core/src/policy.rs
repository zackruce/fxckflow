//! Bubble visibility policy, banking/password exclusions, focus-identity
//! commit guard, safe undo check, multi-tier text insertion planning, and
//! UTF-16 range-splice composition.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusSnapshot {
    pub package_name: Option<String>,
    pub window_id: Option<i32>,
    pub editor_class: Option<String>,
    pub input_type: i32,
    pub has_editable_focus: bool,
    pub is_password_field: bool,
    pub is_search_field: bool,
    pub is_keyboard_visible: bool,
    pub is_own_app: bool,
    pub has_accessibility_input_connection: bool,
    pub is_input_connection_alive: bool,
    pub has_editable_node: bool,
    pub is_snoozed: bool,
    pub dictation_active: bool,
}

/// Identity of the target field captured when dictation started, used to block
/// cross-field injection if focus moves mid-dictation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusIdentity {
    pub package_name: Option<String>,
    pub window_id: Option<i32>,
    pub editor_class: Option<String>,
    pub input_type: i32,
}

impl FocusIdentity {
    pub fn from_snapshot(s: &FocusSnapshot) -> Self {
        Self {
            package_name: s.package_name.clone(),
            window_id: s.window_id,
            editor_class: s.editor_class.clone(),
            input_type: s.input_type,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommitBlockReason {
    FocusMovedPackage,
    FocusMovedWindow,
    FocusMovedField,
    RestrictedField,
    NoEditableFocus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum CommitGuardDecision {
    Proceed,
    FallbackToCopy { reason: CommitBlockReason },
}

/// Rechecks package/window/field identity before committing dictated text.
/// If focus moved away from the original editor or onto a sensitive field,
/// blocks automatic injection so text is offered via clipboard copy instead.
pub fn evaluate_commit_guard(
    start_focus: &FocusIdentity,
    current: &FocusSnapshot,
) -> CommitGuardDecision {
    if current.is_password_field
        || current
            .package_name
            .as_deref()
            .is_some_and(is_restricted_banking_or_auth_app)
    {
        return CommitGuardDecision::FallbackToCopy {
            reason: CommitBlockReason::RestrictedField,
        };
    }

    if !current.has_editable_focus {
        return CommitGuardDecision::FallbackToCopy {
            reason: CommitBlockReason::NoEditableFocus,
        };
    }

    if let (Some(start_pkg), Some(cur_pkg)) = (&start_focus.package_name, &current.package_name)
        && start_pkg != cur_pkg
    {
        return CommitGuardDecision::FallbackToCopy {
            reason: CommitBlockReason::FocusMovedPackage,
        };
    }

    if let (Some(sw), Some(cw)) = (start_focus.window_id, current.window_id)
        && sw != cw
    {
        return CommitGuardDecision::FallbackToCopy {
            reason: CommitBlockReason::FocusMovedWindow,
        };
    }

    if let (Some(sc), Some(cc)) = (&start_focus.editor_class, &current.editor_class)
        && sc != cc
    {
        return CommitGuardDecision::FallbackToCopy {
            reason: CommitBlockReason::FocusMovedField,
        };
    }

    if start_focus.input_type != 0
        && current.input_type != 0
        && start_focus.input_type != current.input_type
    {
        return CommitGuardDecision::FallbackToCopy {
            reason: CommitBlockReason::FocusMovedField,
        };
    }

    CommitGuardDecision::Proceed
}

/// Ensures Undo only removes FxckFlow's previous edit when the text immediately
/// before the cursor still matches `last_injected`, never deleting subsequent user typing.
pub fn can_safely_undo(text_before_cursor: &str, last_injected: &str) -> bool {
    !last_injected.is_empty() && text_before_cursor.ends_with(last_injected)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BubbleHideReason {
    Snoozed,
    RestrictedBankingApp,
    PasswordField,
    NoEditableFocus,
    OwnAppSuppressed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "visibility", rename_all = "snake_case")]
pub enum BubbleVisibilityDecision {
    Visible {
        is_search_field: bool,
        show_copy_fallback: bool,
    },
    Hidden {
        reason: BubbleHideReason,
    },
}

pub fn decide_bubble_visibility(
    snapshot: &FocusSnapshot,
    allow_in_own_app: bool,
) -> BubbleVisibilityDecision {
    if snapshot.is_snoozed && !snapshot.dictation_active {
        return BubbleVisibilityDecision::Hidden {
            reason: BubbleHideReason::Snoozed,
        };
    }
    if let Some(pkg) = snapshot.package_name.as_deref()
        && is_restricted_banking_or_auth_app(pkg)
    {
        return BubbleVisibilityDecision::Hidden {
            reason: BubbleHideReason::RestrictedBankingApp,
        };
    }
    if snapshot.is_password_field {
        return BubbleVisibilityDecision::Hidden {
            reason: BubbleHideReason::PasswordField,
        };
    }
    if snapshot.is_own_app && !allow_in_own_app && !snapshot.dictation_active {
        return BubbleVisibilityDecision::Hidden {
            reason: BubbleHideReason::OwnAppSuppressed,
        };
    }
    if !snapshot.has_editable_focus && !snapshot.dictation_active {
        return BubbleVisibilityDecision::Hidden {
            reason: BubbleHideReason::NoEditableFocus,
        };
    }

    let can_inject = (snapshot.has_accessibility_input_connection
        && snapshot.is_input_connection_alive)
        || snapshot.has_editable_node;

    BubbleVisibilityDecision::Visible {
        is_search_field: snapshot.is_search_field,
        show_copy_fallback: !can_inject,
    }
}

pub fn is_restricted_banking_or_auth_app(package_name: &str) -> bool {
    let lower = package_name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    const SENSITIVE_KEYWORDS: &[&str] = &[
        "authenticator",
        "bank",
        "chase",
        "wellsfargo",
        "citibank",
        "capitalone",
        "revolut",
        "monzo",
        "venmo",
        "paypal",
        "coinbase",
        "1password",
        "bitwarden",
        "lastpass",
        "keepass",
    ];
    SENSITIVE_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InsertionTier {
    AccessibilityInputConnectionCommit,
    ReacquireAndCommit,
    AccessibilityNodeSetText,
    ClipboardPaste,
    ClipboardCopyOnly,
}

pub fn plan_insertion_tiers(snapshot: &FocusSnapshot) -> Vec<InsertionTier> {
    let mut tiers = Vec::new();
    if snapshot.has_accessibility_input_connection && snapshot.is_input_connection_alive {
        tiers.push(InsertionTier::AccessibilityInputConnectionCommit);
    }
    if snapshot.has_editable_focus {
        tiers.push(InsertionTier::ReacquireAndCommit);
    }
    if snapshot.has_editable_node {
        tiers.push(InsertionTier::AccessibilityNodeSetText);
        tiers.push(InsertionTier::ClipboardPaste);
    }
    tiers.push(InsertionTier::ClipboardCopyOnly);
    tiers
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposedEdit {
    pub composed_text: String,
    pub inserted_text: String,
    pub new_cursor_utf16: usize,
}

pub fn compose_node_text_edit(
    existing: &str,
    sel_start_utf16: Option<usize>,
    sel_end_utf16: Option<usize>,
    dictated: &str,
) -> ComposedEdit {
    let total_utf16: usize = existing.chars().map(char::len_utf16).sum();
    let start_u16 = sel_start_utf16.unwrap_or(total_utf16).min(total_utf16);
    let end_u16 = sel_end_utf16
        .unwrap_or(start_u16)
        .max(start_u16)
        .min(total_utf16);

    let start_byte = utf16_offset_to_byte(existing, start_u16);
    let end_byte = utf16_offset_to_byte(existing, end_u16);

    let prefix = &existing[..start_byte];
    let suffix = &existing[end_byte..];

    let needs_leading_space = prefix
        .chars()
        .next_back()
        .is_some_and(|ch| !ch.is_whitespace() && ch != '(' && ch != '[' && ch != '"')
        && dictated
            .chars()
            .next()
            .is_some_and(|ch| !ch.is_whitespace() && !matches!(ch, '.' | ',' | '!' | '?' | ':' | ';'));

    let needs_trailing_space = suffix
        .chars()
        .next()
        .is_some_and(|ch| !ch.is_whitespace() && !matches!(ch, '.' | ',' | '!' | '?' | ')' | ']'))
        && dictated
            .chars()
            .next_back()
            .is_some_and(|ch| !ch.is_whitespace());

    let mut inserted_text = String::with_capacity(dictated.len() + 2);
    if needs_leading_space {
        inserted_text.push(' ');
    }
    inserted_text.push_str(dictated);
    if needs_trailing_space {
        inserted_text.push(' ');
    }

    let mut composed_text =
        String::with_capacity(prefix.len() + inserted_text.len() + suffix.len());
    composed_text.push_str(prefix);
    composed_text.push_str(&inserted_text);
    composed_text.push_str(suffix);

    let cursor_base_u16: usize = prefix.chars().map(char::len_utf16).sum();
    let inserted_u16: usize = inserted_text.chars().map(char::len_utf16).sum();
    let new_cursor_utf16 = if needs_trailing_space {
        cursor_base_u16 + inserted_u16.saturating_sub(1)
    } else {
        cursor_base_u16 + inserted_u16
    };

    ComposedEdit {
        composed_text,
        inserted_text,
        new_cursor_utf16,
    }
}

fn utf16_offset_to_byte(s: &str, target_utf16: usize) -> usize {
    let mut u16_pos = 0;
    for (byte_idx, ch) in s.char_indices() {
        if u16_pos >= target_utf16 {
            return byte_idx;
        }
        u16_pos += ch.len_utf16();
    }
    s.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_bubble_for_banking_password_or_unfocused_fields() {
        let mut snap = FocusSnapshot {
            package_name: Some("com.whatsapp".into()),
            has_editable_focus: true,
            has_accessibility_input_connection: true,
            is_input_connection_alive: true,
            ..Default::default()
        };
        assert_eq!(
            decide_bubble_visibility(&snap, false),
            BubbleVisibilityDecision::Visible {
                is_search_field: false,
                show_copy_fallback: false
            }
        );

        snap.is_password_field = true;
        assert_eq!(
            decide_bubble_visibility(&snap, false),
            BubbleVisibilityDecision::Hidden {
                reason: BubbleHideReason::PasswordField
            }
        );

        snap.is_password_field = false;
        snap.package_name = Some("com.chase.sig.android".into());
        assert_eq!(
            decide_bubble_visibility(&snap, false),
            BubbleVisibilityDecision::Hidden {
                reason: BubbleHideReason::RestrictedBankingApp
            }
        );
    }

    #[test]
    fn commit_guard_blocks_insertion_when_focus_moves_mid_dictation() {
        let start = FocusIdentity {
            package_name: Some("com.whatsapp".into()),
            window_id: Some(42),
            editor_class: Some("android.widget.EditText".into()),
            input_type: 1,
        };
        let same = FocusSnapshot {
            package_name: Some("com.whatsapp".into()),
            window_id: Some(42),
            editor_class: Some("android.widget.EditText".into()),
            input_type: 1,
            has_editable_focus: true,
            ..Default::default()
        };
        assert_eq!(evaluate_commit_guard(&start, &same), CommitGuardDecision::Proceed);

        let moved_app = FocusSnapshot {
            package_name: Some("com.google.android.gm".into()),
            ..same.clone()
        };
        assert_eq!(
            evaluate_commit_guard(&start, &moved_app),
            CommitGuardDecision::FallbackToCopy {
                reason: CommitBlockReason::FocusMovedPackage
            }
        );

        let moved_win = FocusSnapshot {
            window_id: Some(99),
            ..same
        };
        assert_eq!(
            evaluate_commit_guard(&start, &moved_win),
            CommitGuardDecision::FallbackToCopy {
                reason: CommitBlockReason::FocusMovedWindow
            }
        );
    }

    #[test]
    fn safe_undo_requires_matching_suffix_before_cursor() {
        assert!(can_safely_undo("Hey there Hello world", "Hello world"));
        assert!(!can_safely_undo("Hey there Hello world!", "Hello world"));
        assert!(!can_safely_undo("", "Hello world"));
    }

    #[test]
    fn plans_keep_alive_first_then_node_and_clipboard_tiers() {
        let snap = FocusSnapshot {
            has_editable_focus: true,
            has_accessibility_input_connection: true,
            is_input_connection_alive: true,
            has_editable_node: true,
            ..Default::default()
        };
        let tiers = plan_insertion_tiers(&snap);
        assert_eq!(
            tiers,
            vec![
                InsertionTier::AccessibilityInputConnectionCommit,
                InsertionTier::ReacquireAndCommit,
                InsertionTier::AccessibilityNodeSetText,
                InsertionTier::ClipboardPaste,
                InsertionTier::ClipboardCopyOnly,
            ]
        );
    }

    #[test]
    fn composes_range_splice_with_smart_spacing_and_utf16_cursor() {
        let edit = compose_node_text_edit("Hello world", Some(5), Some(5), "Rust");
        assert_eq!(edit.composed_text, "Hello Rust world");
        assert_eq!(edit.inserted_text, " Rust");
        assert_eq!(edit.new_cursor_utf16, 10);

        let middle = compose_node_text_edit("HelloWorld", Some(5), Some(5), "Rust");
        assert_eq!(middle.composed_text, "Hello Rust World");
        assert_eq!(middle.inserted_text, " Rust ");
        assert_eq!(middle.new_cursor_utf16, 10);

        let emoji_edit = compose_node_text_edit("Hi 😀!", Some(5), Some(5), "there");
        assert_eq!(emoji_edit.composed_text, "Hi 😀 there!");
        assert_eq!(emoji_edit.new_cursor_utf16, 11);
    }
}
