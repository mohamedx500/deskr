//! File and function line-count enforcement for `cargo xtask lint-deps`.

/// Maximum allowed lines per `.rs` source file (`prompt.md` §9).
pub const MAX_FILE_LINES: usize = 400;

/// Maximum allowed lines per Rust function (`prompt.md` §9).
pub const MAX_FN_LINES: usize = 60;

/// Returns `Some(line_count)` if `content` exceeds `max_lines`.
#[must_use]
pub fn find_oversized_file(content: &str, max_lines: usize) -> Option<usize> {
    let lines = content.lines().count();
    (lines > max_lines).then_some(lines)
}

#[derive(Default)]
struct FnScanState {
    brace_depth: usize,
    paren_depth: usize,
    bracket_depth: usize,
    pending_fn: Option<(String, usize)>,
    fn_stack: Vec<(String, usize, usize)>,
}

impl FnScanState {
    fn step_punct(
        &mut self,
        b: u8,
        line: usize,
        max_lines: usize,
    ) -> Option<(String, usize, usize)> {
        match b {
            b'(' => self.paren_depth += 1,
            b')' => self.paren_depth = self.paren_depth.saturating_sub(1),
            b'[' => self.bracket_depth += 1,
            b']' => self.bracket_depth = self.bracket_depth.saturating_sub(1),
            b';' if self.paren_depth == 0 && self.bracket_depth == 0 => {
                self.pending_fn = None;
            }
            b'{' => {
                self.brace_depth += 1;
                if self.paren_depth == 0
                    && self.bracket_depth == 0
                    && let Some((name, start_line)) = self.pending_fn.take()
                {
                    self.fn_stack.push((name, start_line, self.brace_depth));
                }
            }
            b'}' => {
                if let Some((_, _, depth)) = self.fn_stack.last()
                    && *depth == self.brace_depth
                    && let Some((name, start_line, _)) = self.fn_stack.pop()
                {
                    let span = line.saturating_sub(start_line) + 1;
                    if span > max_lines {
                        return Some((name, start_line, span));
                    }
                }
                self.brace_depth = self.brace_depth.saturating_sub(1);
            }
            _ => {}
        }
        None
    }
}

/// Returns `Some((fn_name, start_line, line_span))` for the first function exceeding `max_lines`.
#[must_use]
pub fn find_oversized_function(
    code_only: &str,
    max_lines: usize,
) -> Option<(String, usize, usize)> {
    let bytes = code_only.as_bytes();
    let mut state = FnScanState::default();
    let mut line = 1usize;
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            i += 1;
        } else if is_ident_start(b) {
            let start = i;
            i += 1;
            while i < bytes.len() && is_ident_continue(bytes[i]) {
                i += 1;
            }
            if &code_only[start..i] == "fn"
                && (start == 0 || bytes[start - 1] != b'#')
                && state.paren_depth == 0
                && state.bracket_depth == 0
                && let Some(name) = next_ident_after_ws(code_only, bytes, i)
            {
                state.pending_fn = Some((name, line));
            }
        } else {
            if let Some(hit) = state.step_punct(b, line, max_lines) {
                return Some(hit);
            }
            i += 1;
        }
    }
    None
}

fn next_ident_after_ws(code_only: &str, bytes: &[u8], mut cursor: usize) -> Option<String> {
    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    if cursor >= bytes.len() || !is_ident_start(bytes[cursor]) {
        return None;
    }
    let start = cursor;
    cursor += 1;
    while cursor < bytes.len() && is_ident_continue(bytes[cursor]) {
        cursor += 1;
    }
    Some(code_only[start..cursor].to_owned())
}

const fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

const fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
