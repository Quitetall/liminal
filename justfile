# Liminal task runner. `just` with no arguments lists the recipes.

set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

# One-time machine setup.
setup:
    cargo install cargo-binstall --locked
    cargo binstall -y cargo-nextest cargo-deny taplo-cli typos-cli

check:
    cargo check --workspace --all-targets --all-features

fmt:
    cargo fmt --all
    cargo fmt --manifest-path fuzz/Cargo.toml
    git ls-files -z -- '*.toml' | xargs -0 taplo fmt

# Formatting, TOML layout and spelling. The held-out corpus is never passed
# to a checker.
fmt-check:
    cargo fmt --all --check
    cargo fmt --manifest-path fuzz/Cargo.toml --check
    git ls-files -z -- '*.toml' | xargs -0 taplo fmt --check
    git ls-files -z -- ':!conformance/corpora/**' | xargs -0 typos --force-exclude

lint:
    cargo clippy --workspace --all-targets --all-features -- -Dwarnings

test *ARGS:
    cargo nextest run --workspace --all-features {{ ARGS }}
    cargo test --workspace --doc

doc:
    RUSTDOCFLAGS="-Dwarnings" cargo doc --workspace --no-deps --all-features

deny:
    cargo deny check bans licenses sources advisories

# Everything CI runs, in the same order.
ci: fmt-check lint test doc deny
