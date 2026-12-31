#!/usr/bin/env bash
set -euo pipefail
case "${1:-}" in 0.23.5|0.25.1) ;; *) exit 2 ;; esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/src"
cp "$(dirname "$0")/native.rs" "$work/src/main.rs"
cat > "$work/Cargo.toml" <<TOML
[package]
name = "parse-csharp"
version = "0.1.0"
edition = "2024"
[dependencies]
tree-sitter = "=0.27.2"
tree-sitter-c-sharp = "=$1"
TOML
cargo run --offline --release --manifest-path "$work/Cargo.toml" -- "${2:?Supply corpus path}"
