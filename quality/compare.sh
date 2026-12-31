#!/bin/bash
# Local Podman machine only. Compare committed sources, never the working tree.
set -eu
set -o pipefail
umask 077
cd "$(dirname "$0")/.."
sha=$(git rev-parse HEAD)
: "${SONDA_BIN:?Set SONDA_BIN to the absolute path of the Sonda CLI}"
: "${SONAR_TOKEN_FILE:?Set SONAR_TOKEN_FILE to the private project token path}"
test -s "$SONAR_TOKEN_FILE"
out=$(mktemp -d "${TMPDIR:-/tmp}/quality-comparison.XXXXXXXX")
echo "Evidence: $out"
echo "$sha" > "$out/revision"
mkdir "$out/src"
git archive "$sha" crates web/src scripts quality | tar -x -C "$out/src"
# Analyze both engines over the same exported directories without Git credentials.
# Main scope includes tests. No build scripts, coverage or Rust clippy are run.
image=docker.io/sonarsource/sonar-scanner-cli@sha256:a429d20d22c8d97b9a10ea5585f1c56d2a54796f0ae3da06c7a1a49eec78e6c2
"$SONDA_BIN" scan "$out/src" --jobs 3 --sandbox require --new-code none --no-baseline --format json --output "$out/sonda.json" >"$out/sonda.log" 2>&1 &
pid=$!
sonar=0
podman run --rm --pull=never --network host -i -v "$out/src:/usr/src:ro" --entrypoint /bin/sh "$image" -ec '
  IFS= read -r SONAR_TOKEN
  export SONAR_TOKEN
  exec sonar-scanner -Dsonar.host.url=http://127.0.0.1:9000 \
    -Dsonar.projectKey=sonda-ai-cli -Dsonar.sources=crates,web/src,scripts,quality \
    -Dsonar.scm.disabled=true -Dsonar.scm.revision="$1" \
    -Dsonar.working.directory=/tmp/scanner -Dsonar.rust.clippy.enabled=false \
    -Dsonar.qualitygate.wait=true -Dsonar.qualitygate.timeout=240
' sh "$sha" < "$SONAR_TOKEN_FILE" > "$out/sonar.log" 2>&1 || sonar=$?
sonda=0
wait "$pid" || sonda=$?
printf 'revision=%s\nsonda_exit=%d\nsonar_exit=%d\n' "$sha" "$sonda" "$sonar" | tee "$out/status"
test "$sonar" = 0 && test "$sonda" = 0
