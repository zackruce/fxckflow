//! Spoken voice commands, hesitation filler cleanup, and smart sentence capitalization.
//!
//! Runs deterministically inside the pure-Rust core so both online (Gemini) and
//! offline (Whisper) dictation benefit from identical post-processing.

/// Applies spoken formatting, punctuation, and editing commands to a transcript.
///
/// Supported commands (case-insensitive, whole-phrase):
/// - Structure: `new paragraph`, `new line`, `next line`, `bullet point`, `next bullet`
/// - Punctuation: `question mark`, `exclamation mark`, `exclamation point`,
///   `full stop`, `insert period`, `insert comma`, `insert colon`, `semicolon`,
///   `open quote`, `close quote`, `open paren`, `close paren`,
///   `open parenthesis`, `close parenthesis`
/// - Editing: `scratch that`, `delete that`, `never mind` (drops the current sentence/clause),
///   `delete last word`, `undo last word` (drops the preceding word)
///
/// Ordinary words like bare `period` or `comma` are intentionally left intact so
/// natural phrases such as "over a three-day period" are never corrupted.
pub fn apply_voice_commands(input: &str) -> String {
    let raw_tokens: Vec<&str> = input.split_whitespace().collect();
    if raw_tokens.is_empty() {
        return String::new();
    }

    let mut out: Vec<String> = Vec::with_capacity(raw_tokens.len());
    let mut i = 0;

    while i < raw_tokens.len() {
        let remaining = raw_tokens.len() - i;

        // 3-word commands
        if remaining >= 3 {
            let w0 = clean_cmd_word(raw_tokens[i]);
            let w1 = clean_cmd_word(raw_tokens[i + 1]);
            let w2 = clean_cmd_word(raw_tokens[i + 2]);
            if (w0 == "delete" || w0 == "undo") && w1 == "last" && w2 == "word" {
                pop_last_word(&mut out);
                i += 3;
                continue;
            }
        }

        // 2-word commands
        if remaining >= 2 {
            let w0 = clean_cmd_word(raw_tokens[i]);
            let w1 = clean_cmd_word(raw_tokens[i + 1]);
            match (w0.as_str(), w1.as_str()) {
                ("new", "paragraph") => {
                    push_break(&mut out, "\n\n");
                    i += 2;
                    continue;
                }
                ("new", "line") | ("next", "line") => {
                    push_break(&mut out, "\n");
                    i += 2;
                    continue;
                }
                ("bullet", "point") | ("next", "bullet") => {
                    if !out.is_empty() && !ends_with_break(&out) {
                        out.push("\n".to_string());
                    }
                    out.push("-".to_string());
                    i += 2;
                    continue;
                }
                ("question", "mark") => {
                    attach_closing_punct(&mut out, "?");
                    i += 2;
                    continue;
                }
                ("exclamation", "mark") | ("exclamation", "point") => {
                    attach_closing_punct(&mut out, "!");
                    i += 2;
                    continue;
                }
                ("full", "stop") | ("insert", "period") => {
                    attach_closing_punct(&mut out, ".");
                    i += 2;
                    continue;
                }
                ("insert", "comma") => {
                    attach_closing_punct(&mut out, ",");
                    i += 2;
                    continue;
                }
                ("insert", "colon") => {
                    attach_closing_punct(&mut out, ":");
                    i += 2;
                    continue;
                }
                ("open", "quote") => {
                    out.push("\"".to_string());
                    i += 2;
                    continue;
                }
                ("close", "quote") => {
                    attach_closing_punct(&mut out, "\"");
                    i += 2;
                    continue;
                }
                ("open", "paren") | ("open", "parenthesis") => {
                    out.push("(".to_string());
                    i += 2;
                    continue;
                }
                ("close", "paren") | ("close", "parenthesis") => {
                    attach_closing_punct(&mut out, ")");
                    i += 2;
                    continue;
                }
                ("scratch", "that") | ("delete", "that") | ("never", "mind") => {
                    drop_current_clause(&mut out);
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }

        // 1-word commands
        let w0 = clean_cmd_word(raw_tokens[i]);
        if w0 == "semicolon" {
            attach_closing_punct(&mut out, ";");
            i += 1;
            continue;
        }

        out.push(raw_tokens[i].to_string());
        i += 1;
    }

    join_tokens(&out)
}

/// Removes standalone hesitation filler words (`um`, `umm`, `uh`, `uhh`, `erm`, `hmm`, `hm`)
/// while preserving line breaks, punctuation, and ordinary words like `umbrella` or `humor`.
pub fn strip_filler_words(input: &str) -> String {
    let mut lines_out = Vec::new();
    for line in input.split('\n') {
        let mut kept: Vec<String> = Vec::new();
        for tok in line.split_whitespace() {
            let trimmed_start = tok.trim_start_matches(|c: char| !c.is_alphanumeric());
            let trimmed_end = trimmed_start.trim_end_matches(|c: char| !c.is_alphanumeric());
            let lower = trimmed_end.to_ascii_lowercase();
            let is_filler = matches!(
                lower.as_str(),
                "um" | "umm" | "ummm" | "uh" | "uhh" | "uhhh" | "erm" | "hmm" | "hm"
            );
            if is_filler {
                // Preserve any trailing sentence-ending punctuation attached to the filler.
                let trailing: String = tok
                    .chars()
                    .rev()
                    .take_while(|c| !c.is_alphanumeric())
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                if let Some(last) = kept.last_mut() {
                    if trailing.ends_with('.') || trailing.ends_with('?') || trailing.ends_with('!') {
                        if !last.ends_with('.') && !last.ends_with('?') && !last.ends_with('!') {
                            last.push(trailing.chars().last().unwrap());
                        }
                    }
                }
                continue;
            }
            kept.push(tok.to_string());
        }
        lines_out.push(kept.join(" "));
    }
    lines_out.join("\n")
}

/// Capitalizes the start of text, after sentence-ending punctuation (`.`, `!`, `?`),
/// after newlines, and after markdown bullet markers (`- `), while preserving URLs
/// (`http://`, `https://`) and existing mixed-case tokens (e.g. `iPhone`, `FxckFlow`).
pub fn capitalize_sentences(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(input.len());
    let mut capitalize_next = true;
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];

        if ch == '\n' {
            out.push(ch);
            capitalize_next = true;
            i += 1;
            continue;
        }

        if capitalize_next && ch.is_alphabetic() {
            // Check whether this token is a URL or already has internal uppercase (e.g., iPhone, eBay).
            let rest: String = chars[i..].iter().take_while(|c| !c.is_whitespace()).collect();
            let is_url = rest.starts_with("http://") || rest.starts_with("https://");
            let has_internal_upper = rest.chars().skip(1).any(|c| c.is_uppercase());
            if is_url || has_internal_upper {
                out.push(ch);
            } else {
                for up in ch.to_uppercase() {
                    out.push(up);
                }
            }
            capitalize_next = false;
            i += 1;
            continue;
        }

        out.push(ch);
        if matches!(ch, '.' | '!' | '?') {
            // Only trigger capitalization if followed by whitespace or end-of-string (avoids decimal/domain dots).
            let next_is_boundary = i + 1 >= chars.len() || chars[i + 1].is_whitespace();
            if next_is_boundary {
                capitalize_next = true;
            }
        } else if ch == '-' && capitalize_next {
            // Keep capitalize_next true across a leading bullet marker `- `.
        } else if !ch.is_whitespace() && !matches!(ch, '"' | '\'' | '(' | '[') {
            capitalize_next = false;
        }
        i += 1;
    }

    out
}

fn clean_cmd_word(token: &str) -> String {
    token
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_ascii_lowercase()
}

fn ends_with_break(tokens: &[String]) -> bool {
    tokens
        .last()
        .map(|t| t == "\n" || t == "\n\n")
        .unwrap_or(false)
}

fn push_break(out: &mut Vec<String>, brk: &str) {
    while ends_with_break(out) {
        out.pop();
    }
    if !out.is_empty() {
        out.push(brk.to_string());
    }
}

fn attach_closing_punct(out: &mut Vec<String>, punct: &str) {
    if let Some(last) = out.last_mut() {
        if last != "\n" && last != "\n\n" && last != "-" {
            // Avoid doubling identical punctuation like ".." or "??".
            if !last.ends_with(punct) {
                last.push_str(punct);
            }
            return;
        }
    }
    out.push(punct.to_string());
}

fn pop_last_word(out: &mut Vec<String>) {
    while let Some(last) = out.last() {
        if last == "\n" || last == "\n\n" {
            out.pop();
        } else {
            out.pop();
            break;
        }
    }
}

fn drop_current_clause(out: &mut Vec<String>) {
    // Drop tokens back to the previous sentence boundary or line break.
    while let Some(last) = out.last() {
        if last == "\n" || last == "\n\n" {
            break;
        }
        let popped = out.pop().unwrap();
        let prev_ended_sentence = out
            .last()
            .map(|t| t.ends_with('.') || t.ends_with('!') || t.ends_with('?') || t == "\n" || t == "\n\n")
            .unwrap_or(false);
        if prev_ended_sentence && !popped.is_empty() {
            break;
        }
    }
}

fn join_tokens(tokens: &[String]) -> String {
    let mut out = String::new();
    let mut after_open = false;

    for tok in tokens {
        if tok == "\n" || tok == "\n\n" {
            out.push_str(tok);
            after_open = false;
            continue;
        }
        if tok == "(" || tok == "\"" {
            if !out.is_empty() && !out.ends_with('\n') && !after_open {
                out.push(' ');
            }
            out.push_str(tok);
            after_open = true;
            continue;
        }
        if !out.is_empty() && !out.ends_with('\n') && !after_open {
            out.push(' ');
        }
        out.push_str(tok);
        after_open = false;
    }

    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_line_paragraph_and_bullet_commands() {
        let out = apply_voice_commands(
            "grocery list new line bullet point milk next bullet eggs new paragraph thanks",
        );
        assert_eq!(out, "grocery list\n- milk\n- eggs\n\nthanks");
    }

    #[test]
    fn applies_punctuation_and_brackets_without_corrupting_ordinary_words() {
        let out = apply_voice_commands(
            "are you ready question mark yes exclamation point over a three day period open paren draft close paren",
        );
        assert_eq!(out, "are you ready? yes! over a three day period (draft)");
    }

    #[test]
    fn scratch_that_and_delete_last_word_edit_preceding_text() {
        assert_eq!(
            apply_voice_commands("ship it today. wait no scratch that ship it tomorrow"),
            "ship it today. ship it tomorrow"
        );
        assert_eq!(
            apply_voice_commands("send the email to bob delete last word alice"),
            "send the email to alice"
        );
        assert_eq!(
            apply_voice_commands("never mind"),
            ""
        );
    }

    #[test]
    fn strips_hesitation_fillers_preserving_real_words_and_newlines() {
        let out = strip_filler_words("um I think uhh the umbrella has good humor\nuh next line");
        assert_eq!(out, "I think the umbrella has good humor\nnext line");
    }

    #[test]
    fn capitalizes_sentences_bullets_and_preserves_urls_and_brand_casing() {
        let out = capitalize_sentences(
            "hello world. visit https://example.com!\n- check iPhone and FxckFlow\nnew line",
        );
        assert_eq!(
            out,
            "Hello world. Visit https://example.com!\n- Check iPhone and FxckFlow\nNew line"
        );
    }

    #[test]
    fn quote_and_semicolon_commands_format_cleanly() {
        let out = apply_voice_commands(
            "he said open quote hello close quote semicolon then left full stop",
        );
        assert_eq!(out, "he said \"hello\"; then left.");
    }
}
