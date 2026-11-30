## Summary
-

## Verification Checklist
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo xtask lint-deps` (`<= 400` lines/file, `<= 60` lines/fn, `#![forbid(unsafe_code)]`, `// SAFETY:`)
- [ ] `cargo clippy --locked --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace --locked`
- [ ] `cargo deny check`
- [ ] Updated `locales/en.toml` and `locales/ar.toml` in parity (if UI strings changed)
- [ ] Verified `cargo xtask perf-gate --ci` (or full `cargo xtask perf-gate` for runtime/rendering changes)
