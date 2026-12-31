#!/usr/bin/env bash
# Build only from a reviewed checkout. Local trust anchor, not a publisher signature.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../../.."
out=${1:?Supply a new absolute directory outside the repository}
[[ "$out" = /* && "$out" != "$PWD"/* ]]
mkdir "$out"
export QUALITY_M3_CATALOG=$out/catalog
mkdir "$QUALITY_M3_CATALOG"
cargo build --locked --release -p sonda
cp "${CARGO_TARGET_DIR:-target}/release/sonda" "$out/sonda"
target=$(rustc -vV | sed -n 's/^host: //p')
case "$target" in
  aarch64-apple-darwin) platform=macos-aarch64 ;;
  *) echo "Unsupported local preview target: $target" >&2; exit 1 ;;
esac
base="$QUALITY_M3_CATALOG/local-v1"
jq --arg platform "$platform" --arg digest "$(shasum -a 256 "$out/sonda"|cut -d' ' -f1)" \
   --argjson bytes "$(wc -c < "$out/sonda")" \
   '.engine="0.4.1-m3" | .policies.web += ["js/use-globalthis"] | .assets={($platform):{suffix:"local",digest:$digest,bytes:$bytes}}' \
   quality/catalog/local-v1.json > "$base.json"
key=$(mktemp)
trap 'rm -f "$key"' EXIT
openssl genpkey -algorithm ED25519 -out "$key"
openssl pkey -in "$key" -pubout -outform DER | tail -c 32 > "$base.pub"
openssl pkeyutl -sign -inkey "$key" -rawin -in "$base.json" -out "$base.sig"
rm -f "$key"
cd quality
unset CARGO_TARGET_DIR
cargo build --locked --release --features local-m3
cp target/release/quality "$out/quality"
