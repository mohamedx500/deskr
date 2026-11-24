//! Token-level and keyword safety checks on comment/string-stripped Rust code.

use crate::rust_scan::ScannedSource;

/// Forbidden Win32 crate identifiers in Rust source tokens.
const FORBIDDEN_WIN32_IDENTS: &[&str] = &[
    "windows",
    "windows_sys",
    "windows_core",
    "windows_implement",
    "windows_result",
    "windows_strings",
    "winapi",
];

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Ident(String),
    ColonColon,
    LBrace,
    RBrace,
    Semi,
    Comma,
    Other,
}

/// Checks whether stripped code declares `#![forbid(unsafe_code)]`.
pub fn has_forbid_unsafe_attr(code_only: &str) -> bool {
    let compact: String = code_only
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    compact.contains("#![forbid(unsafe_code)]")
}

/// Detects forbidden Win32 imports (`use`, `pub use`, `extern crate`) or paths in `code_only`.
pub fn find_forbidden_win32_use(code_only: &str) -> Option<String> {
    let tokens = tokenize_code(code_only);
    for (idx, tok) in tokens.iter().enumerate() {
        if let Token::Ident(id) = tok
            && FORBIDDEN_WIN32_IDENTS.contains(&id.as_str())
            && tokens.get(idx + 1) == Some(&Token::ColonColon)
        {
            return Some(format!("qualified Win32 path '{id}::'"));
        }
        if matches!(tok, Token::Ident(id) if id == "extern")
            && matches!(tokens.get(idx + 1), Some(Token::Ident(c)) if c == "crate")
            && let Some(Token::Ident(crate_id)) = tokens.get(idx + 2)
            && FORBIDDEN_WIN32_IDENTS.contains(&crate_id.as_str())
        {
            return Some(format!("forbidden 'extern crate {crate_id}'"));
        }
        if matches!(tok, Token::Ident(id) if id == "use")
            && let Some(hit) = check_use_tree(&tokens[idx + 1..])
        {
            return Some(hit);
        }
    }
    None
}

fn check_use_tree(tokens: &[Token]) -> Option<String> {
    let mut brace_roots: Vec<bool> = Vec::new();
    let mut at_path_root = true;

    for tok in tokens {
        match tok {
            Token::Semi => break,
            Token::ColonColon => {}
            Token::LBrace => brace_roots.push(at_path_root),
            Token::RBrace => {
                at_path_root = brace_roots.pop().unwrap_or(false);
            }
            Token::Comma => {
                at_path_root = brace_roots.last().copied().unwrap_or(false);
            }
            Token::Ident(id) => {
                if at_path_root && FORBIDDEN_WIN32_IDENTS.contains(&id.as_str()) {
                    return Some(format!("forbidden Win32 use of '{id}'"));
                }
                at_path_root = false;
            }
            Token::Other => at_path_root = false,
        }
    }
    None
}

fn tokenize_code(code_only: &str) -> Vec<Token> {
    let bytes = code_only.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
        } else if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            tokens.push(Token::Ident(code_only[start..i].to_owned()));
        } else if b == b':' && bytes.get(i + 1) == Some(&b':') {
            tokens.push(Token::ColonColon);
            i += 2;
        } else {
            tokens.push(match b {
                b'{' => Token::LBrace,
                b'}' => Token::RBrace,
                b';' => Token::Semi,
                b',' => Token::Comma,
                _ => Token::Other,
            });
            i += 1;
        }
    }
    tokens
}

/// Checks every `SetWinEventHook(` invocation in `code_only` for `WINEVENT_OUTOFCONTEXT`.
pub fn find_missing_winevent_outofcontext(code_only: &str, hook_fn: &str) -> Option<usize> {
    let bytes = code_only.as_bytes();
    let mut search_from = 0usize;

    while let Some(rel) = code_only[search_from..].find(hook_fn) {
        let start = search_from + rel;
        let end = start + hook_fn.len();
        search_from = end;
        if !is_whole_word(bytes, start, end) {
            continue;
        }
        let mut cursor = end;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if bytes.get(cursor) != Some(&b'(') {
            continue;
        }
        let Some(close_idx) = find_matching_paren(bytes, cursor) else {
            return Some(line_of_offset(code_only, start));
        };
        let args = &code_only[cursor + 1..close_idx];
        if !contains_whole_word(args, "WINEVENT_OUTOFCONTEXT") {
            return Some(line_of_offset(code_only, start));
        }
    }
    None
}

fn find_matching_paren(bytes: &[u8], open_idx: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, &b) in bytes.iter().enumerate().skip(open_idx) {
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(idx);
            }
        }
    }
    None
}

/// Returns the 1-based line of the first `unsafe` keyword in `code_only`.
pub fn find_any_unsafe_keyword(code_only: &str) -> Option<usize> {
    for (idx, line) in code_only.split('\n').enumerate() {
        if contains_unsafe_keyword(line) {
            return Some(idx + 1);
        }
    }
    None
}

/// Returns the 1-based line of the first `unsafe` keyword lacking an adjacent `// SAFETY:` comment.
pub fn find_undocumented_unsafe(scanned: &ScannedSource) -> Option<usize> {
    let code_lines: Vec<&str> = scanned.code_only.split('\n').collect();
    let comment_lines: Vec<&str> = scanned.comments_only.split('\n').collect();

    for (idx, line) in code_lines.iter().enumerate() {
        if contains_unsafe_keyword(line)
            && !has_safety_comment_above(&code_lines, &comment_lines, idx)
        {
            return Some(idx + 1);
        }
    }
    None
}

fn contains_unsafe_keyword(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = line[from..].find("unsafe") {
        let start = from + rel;
        let end = start + "unsafe".len();
        from = end;
        if is_whole_word(bytes, start, end) && (start == 0 || bytes[start - 1] != b'#') {
            return true;
        }
    }
    false
}

fn has_safety_comment_above(code_lines: &[&str], comment_lines: &[&str], idx: usize) -> bool {
    let mut k = idx;
    while k > 0 {
        k -= 1;
        let code_empty = code_lines[k].trim().is_empty();
        let comment = comment_lines[k].trim();
        if !code_empty || comment.is_empty() {
            break;
        }
        if comment.contains("// SAFETY:") {
            return true;
        }
    }
    false
}

fn is_whole_word(bytes: &[u8], start: usize, end: usize) -> bool {
    let left_ok =
        start == 0 || !(bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_');
    let right_ok =
        end >= bytes.len() || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_');
    left_ok && right_ok
}

fn contains_whole_word(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = haystack[from..].find(needle) {
        let start = from + rel;
        let end = start + needle.len();
        from = end;
        if is_whole_word(bytes, start, end) {
            return true;
        }
    }
    false
}

fn line_of_offset(text: &str, offset: usize) -> usize {
    text[..offset].bytes().filter(|&b| b == b'\n').count() + 1
}
