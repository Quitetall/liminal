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

# The held-out corpus is never passed to a checker. THIRD_PARTY_LICENSES.md
# holds other projects' licence texts word for word, so it is not
# spell-checked.
# Formatting, TOML layout and spelling.
fmt-check:
    cargo fmt --all --check
    cargo fmt --manifest-path fuzz/Cargo.toml --check
    git ls-files -z -- '*.toml' | xargs -0 taplo fmt --check
    git ls-files -z -- ':!conformance/corpora/**' ':!THIRD_PARTY_LICENSES.md' | xargs -0 typos --force-exclude

lint:
    cargo clippy --workspace --all-targets --all-features -- -Dwarnings

test *ARGS:
    cargo nextest run --workspace --all-features {{ ARGS }}
    cargo test --workspace --doc

doc:
    RUSTDOCFLAGS="-Dwarnings" cargo doc --workspace --no-deps --all-features

deny:
    cargo deny check bans licenses sources advisories

# THIRD_PARTY_LICENSES.md holds the licence texts of the crates lim is built
# from. Run this after any change to Cargo.lock, a Dependabot pull request's
# included, and commit the result: CI's deny job fails until it is current.
# Write THIRD_PARTY_LICENSES.md from Cargo.lock.
third-party:
    cargo fetch --locked
    python3 -I scripts/third_party_licenses.py

# Fail if THIRD_PARTY_LICENSES.md does not match Cargo.lock.
third-party-check:
    cargo fetch --locked
    python3 -I scripts/third_party_licenses.py --check

# Everything CI runs, in the same order.
ci: fmt-check lint test doc deny third-party-check
