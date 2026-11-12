# Task runner. `just` lists the recipes. `just check` is the gate of a commit.
# Homebrew's rustup is keg-only, so this file puts the toolchain shims on PATH.

set shell := ["zsh", "-euo", "pipefail", "-c"]
export PATH := "/opt/homebrew/opt/rustup/bin:" + env("PATH")

prefix := env("PREFIX", env("HOME") + "/.local")

# Everything a commit must pass: formatting, lints, tests, docs, dependency policy.
default: check

# Format in place.
fmt:
    cargo fmt

# Formatting as a check (no changes).
fmt-check:
    cargo fmt --check

# Clippy over all targets. Every warning is an error. The lint table is in Cargo.toml.
lint:
    cargo clippy --release --all-targets -- -D warnings

# Apply the lint and formatting fixes that clippy and rustfmt can do on their own.
fix:
    cargo clippy --release --all-targets --fix --allow-dirty --allow-staged
    cargo fmt

# Tests through nextest, one process per test. Without nextest, `cargo test` runs.
test *ARGS:
    if command -v cargo-nextest >/dev/null; then cargo nextest run --release {{ARGS}}; else cargo test --release {{ARGS}}; fi

# Also the ignored tests that talk to youtube.com (`YOUTR_TEST_ONLINE=1`).
test-online *FILTER:
    YOUTR_TEST_ONLINE=1 cargo test --release -- --include-ignored --show-output {{FILTER}}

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

# A copied directory must match its SOURCE: each file must match its sha256 there, and SOURCE
# must name each file.
_copy-check dir message:
    #!/usr/bin/env zsh
    set -euo pipefail
    cd {{quote(dir)}}
    if ! shasum -a 256 -c --quiet SOURCE; then
        print -u2 -- {{quote(message)}}
        exit 1
    fi
    for file in **/*(.N); do
        [[ "$file" == SOURCE || "${file:t}" == .DS_Store ]] && continue
        if ! awk -v file="$file" '$2 == file { found = 1 } END { exit !found }' SOURCE; then
            print -u2 -- "{{dir}}/$file is missing from SOURCE. {{message}}"
            exit 1
        fi
    done

# src/tui/frame is a copy of the master copy of the frame.
frame-check: (_copy-check "src/tui/frame" "src/tui/frame is a copy. Change the master copy of the frame, then run its sync.")

# src/pictures and the fixtures of its tests are copies of the master copy of the picture module.
pictures-check: (_copy-check "src/pictures" "src/pictures is a copy. Change the master copy of the picture module, then run its sync.") (_copy-check "tests/fixtures" "tests/fixtures is a copy. Change the fixtures of the master copy of the picture module, then run its sync.")

# The full gate.
check: fmt-check frame-check pictures-check lint test doc deny

# Release build.
build:
    cargo build --release

# Build and start the TUI.
run *ARGS: build
    ./target/release/youtr {{ARGS}}

# Install into a prefix (default ~/.local): bin/youtr.
install: build
    install -d "{{prefix}}/bin"
    install -m 755 target/release/youtr "{{prefix}}/bin/youtr"

# Remove what `just install` put into the prefix.
uninstall:
    rm -f "{{prefix}}/bin/youtr"

# Remove the build output.
clean:
    cargo clean

# Install the git pre-commit hook (fmt + clippy on every commit).
hooks:
    git config core.hooksPath .githooks
    @echo "pre-commit hook active; 'git config --unset core.hooksPath' turns it off"
