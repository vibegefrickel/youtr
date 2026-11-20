# Task runner. `just` lists the recipes. `just check` is the gate of a commit.
# Homebrew's rustup is keg-only, so this file puts the toolchain shims on PATH.

set shell := ["zsh", "-euo", "pipefail", "-c"]
export PATH := "/opt/homebrew/opt/rustup/bin:" + env("PATH")

prefix := env("PREFIX", env("HOME") + "/.local")

# The build profile of the test runs: empty here, `--release` in an app that tests in release.
# youtr tests in release. The recipes `test`, `test-online` and `audit` read it.
test_profile := "--release"

# Everything a commit must pass: formatting, lints, tests, docs, dependency policy.
default: check

# Format in place.
fmt:
    cargo fmt

# Formatting as a check (no changes).
fmt-check:
    cargo fmt --check

# Clippy over all targets. Every warning is an error here through `CARGO_BUILD_WARNINGS=deny`,
# which changes no compiler flag, so rust-analyzer and the gate share their artifacts. The lint
# table is in Cargo.toml.
lint:
    CARGO_BUILD_WARNINGS=deny cargo clippy --release --all-targets

# Apply the lint and formatting fixes that clippy and rustfmt can do on their own.
fix:
    cargo clippy --release --all-targets --fix --allow-dirty --allow-staged
    cargo fmt

# Tests through nextest, one process per test. Without nextest, `cargo test` runs. The test
# builds deny warnings too. youtr is a binary crate, so it has no doc tests to run.
test *ARGS:
    if command -v cargo-nextest >/dev/null; then CARGO_BUILD_WARNINGS=deny cargo nextest run {{ test_profile }} {{ ARGS }}; else CARGO_BUILD_WARNINGS=deny cargo test {{ test_profile }} {{ ARGS }}; fi

# Also the ignored tests that talk to youtube.com (`YOUTR_TEST_ONLINE=1`).
test-online *FILTER:
    YOUTR_TEST_ONLINE=1 cargo test {{ test_profile }} -- --include-ignored --show-output {{ FILTER }}

# Line coverage summary per file (needs cargo-llvm-cov: `brew install cargo-llvm-cov`).
coverage:
    cargo llvm-cov --release --all-targets --summary-only

# Line coverage as an HTML report in target/llvm-cov/html, opened in the browser.
coverage-html:
    cargo llvm-cov --release --all-targets --html --open

# rustdoc over the whole crate, warnings fatal (broken links, bad code blocks).
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --document-private-items

# Licenses, advisories, duplicate versions and sources, see deny.toml.
deny:
    cargo deny check

# The updates that `cargo update` can take.
outdated:
    cargo update --dry-run --verbose 2>&1 | grep -E '^\s*(Updating|Unchanged)' || true

# The full gate.
check: fmt-check lint test doc deny audit

# The checks outside cargo, one text in every repository: the TOML format, the justfile format,
# the spelling, the unused dev-dependencies, the shell scripts when the repository has some, and
# every test with the orphan snapshots when the repository uses insta. The tools come from the
# Brewfile of the dotfiles: taplo, typos-cli, cargo-shear, shellcheck, shfmt, cargo-insta. Part of
# `check`, in place of `test` when the repository uses insta, so the suite runs once.
audit:
    taplo fmt --check
    just --fmt --check --unstable
    typos
    cargo shear
    scripts=$(git ls-files '*.sh' | while read -r f; do if [ -f "$f" ]; then print -r -- "$f"; fi; done); if [ -n "$scripts" ]; then shellcheck -S warning ${=scripts}; shfmt -d -i 2 ${=scripts}; fi
    if grep -q '^insta' Cargo.toml; then CARGO_BUILD_WARNINGS=deny cargo insta test {{ test_profile }} --test-runner nextest --all-targets --unreferenced=reject; fi

# Release build.
build:
    cargo build --release

# Build and start the TUI.
run *ARGS: build
    ./target/release/youtr {{ ARGS }}

# Install into a prefix (default ~/.local): bin/youtr.
install: build
    install -d "{{ prefix }}/bin"
    install -m 755 target/release/youtr "{{ prefix }}/bin/youtr"

# Remove what `just install` put into the prefix.
uninstall:
    rm -f "{{ prefix }}/bin/youtr"

# Remove the build output.
clean:
    cargo clean
