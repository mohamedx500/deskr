//! Comment/string-aware Rust source scanner for `cargo xtask lint-deps`.

/// Line-preserving split of Rust source into code-only and comments-only buffers.
#[derive(Debug, Clone)]
pub struct ScannedSource {
    /// Original source with all comments and string/char literals blanked out.
    pub code_only: String,
    /// Original source with all non-comment code and string/char literals blanked out.
    pub comments_only: String,
}

/// Scans `source` into line-aligned `code_only` and `comments_only` views.
pub fn scan_rust(source: &str) -> ScannedSource {
    let chars: Vec<char> = source.chars().collect();
    let mut code_only = String::with_capacity(source.len());
    let mut comments_only = String::with_capacity(source.len());
    let mut i = 0;

    while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
            consume_line_comment(&chars, &mut i, &mut code_only, &mut comments_only);
        } else if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            consume_block_comment(&chars, &mut i, &mut code_only, &mut comments_only);
        } else if let Some((prefix_len, hashes)) = raw_string_prefix(&chars, i) {
            consume_raw_string(
                &chars,
                &mut i,
                prefix_len,
                hashes,
                &mut code_only,
                &mut comments_only,
            );
        } else if let Some(prefix_len) = quoted_string_prefix(&chars, i) {
            consume_quoted_string(
                &chars,
                &mut i,
                prefix_len,
                &mut code_only,
                &mut comments_only,
            );
        } else if let Some(char_len) = char_literal_len(&chars, i) {
            for _ in 0..char_len {
                push_blank(&mut code_only, chars[i]);
                push_blank(&mut comments_only, chars[i]);
                i += 1;
            }
        } else {
            code_only.push(chars[i]);
            push_blank(&mut comments_only, chars[i]);
            i += 1;
        }
    }

    ScannedSource {
        code_only,
        comments_only,
    }
}

fn push_blank(out: &mut String, ch: char) {
    out.push(if ch == '\n' { '\n' } else { ' ' });
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn consume_line_comment(
    chars: &[char],
    i: &mut usize,
    code_only: &mut String,
    comments_only: &mut String,
) {
    while *i < chars.len() && chars[*i] != '\n' {
        push_blank(code_only, chars[*i]);
        comments_only.push(chars[*i]);
        *i += 1;
    }
}

fn consume_block_comment(
    chars: &[char],
    i: &mut usize,
    code_only: &mut String,
    comments_only: &mut String,
) {
    let mut depth = 1usize;
    push_blank(code_only, chars[*i]);
    push_blank(code_only, chars[*i + 1]);
    comments_only.push(chars[*i]);
    comments_only.push(chars[*i + 1]);
    *i += 2;

    while *i < chars.len() && depth > 0 {
        if chars[*i] == '/' && chars.get(*i + 1) == Some(&'*') {
            depth += 1;
            push_blank(code_only, '/');
            push_blank(code_only, '*');
            comments_only.push('/');
            comments_only.push('*');
            *i += 2;
        } else if chars[*i] == '*' && chars.get(*i + 1) == Some(&'/') {
            depth -= 1;
            push_blank(code_only, '*');
            push_blank(code_only, '/');
            comments_only.push('*');
            comments_only.push('/');
            *i += 2;
        } else {
            push_blank(code_only, chars[*i]);
            comments_only.push(chars[*i]);
            *i += 1;
        }
    }
}

fn raw_string_prefix(chars: &[char], i: usize) -> Option<(usize, usize)> {
    if i > 0 && is_ident_continue(chars[i - 1]) {
        return None;
    }
    let prefix_len = if chars[i] == 'r' {
        1
    } else if (chars[i] == 'b' || chars[i] == 'c') && chars.get(i + 1) == Some(&'r') {
        2
    } else {
        return None;
    };
    let mut pos = i + prefix_len;
    let mut hashes = 0usize;
    while chars.get(pos) == Some(&'#') {
        hashes += 1;
        pos += 1;
    }
    if chars.get(pos) == Some(&'"') {
        Some((pos - i + 1, hashes))
    } else {
        None
    }
}

fn consume_raw_string(
    chars: &[char],
    i: &mut usize,
    prefix_len: usize,
    hashes: usize,
    code_only: &mut String,
    comments_only: &mut String,
) {
    for _ in 0..prefix_len {
        push_blank(code_only, chars[*i]);
        push_blank(comments_only, chars[*i]);
        *i += 1;
    }
    while *i < chars.len() {
        if chars[*i] == '"' && (1..=hashes).all(|h| chars.get(*i + h) == Some(&'#')) {
            for _ in 0..=hashes {
                push_blank(code_only, chars[*i]);
                push_blank(comments_only, chars[*i]);
                *i += 1;
            }
            break;
        }
        push_blank(code_only, chars[*i]);
        push_blank(comments_only, chars[*i]);
        *i += 1;
    }
}

fn quoted_string_prefix(chars: &[char], i: usize) -> Option<usize> {
    if chars[i] == '"' {
        return Some(1);
    }
    let is_prefixed = (chars[i] == 'b' || chars[i] == 'c')
        && chars.get(i + 1) == Some(&'"')
        && (i == 0 || !is_ident_continue(chars[i - 1]));
    is_prefixed.then_some(2)
}

fn consume_quoted_string(
    chars: &[char],
    i: &mut usize,
    prefix_len: usize,
    code_only: &mut String,
    comments_only: &mut String,
) {
    for _ in 0..prefix_len {
        push_blank(code_only, chars[*i]);
        push_blank(comments_only, chars[*i]);
        *i += 1;
    }
    while *i < chars.len() {
        if chars[*i] == '\\' && *i + 1 < chars.len() {
            for _ in 0..2 {
                push_blank(code_only, chars[*i]);
                push_blank(comments_only, chars[*i]);
                *i += 1;
            }
        } else if chars[*i] == '"' {
            push_blank(code_only, chars[*i]);
            push_blank(comments_only, chars[*i]);
            *i += 1;
            break;
        } else {
            push_blank(code_only, chars[*i]);
            push_blank(comments_only, chars[*i]);
            *i += 1;
        }
    }
}

fn char_literal_len(chars: &[char], i: usize) -> Option<usize> {
    let prefix_len = if chars[i] == '\'' {
        0
    } else if chars[i] == 'b'
        && chars.get(i + 1) == Some(&'\'')
        && (i == 0 || !is_ident_continue(chars[i - 1]))
    {
        1
    } else {
        return None;
    };
    let q = i + prefix_len;
    if chars.get(q + 1) == Some(&'\\') {
        let mut pos = q + 2;
        if pos < chars.len() && chars[pos] != '\n' {
            pos += 1;
        }
        while pos < chars.len() && chars[pos] != '\n' {
            if chars[pos] == '\'' {
                return Some(pos - i + 1);
            }
            pos += 1;
        }
        return None;
    }
    match (chars.get(q + 1), chars.get(q + 2)) {
        (Some(&ch), Some(&'\'')) if ch != '\'' && ch != '\n' => Some(prefix_len + 3),
        _ => None,
    }
}
