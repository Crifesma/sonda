#!/bin/bash
# Local mixed scanner only. Compare committed sources, never the working tree.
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
# Resolve only the declared web project, never execute package lifecycle scripts.
git archive "$sha" web/tsconfig.json web/tsconfig.app.json web/tsconfig.node.json web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml | tar -x -C "$out/src"
(
  cd "$out/src/web"
  npm exec --offline --yes --ignore-scripts --package=pnpm@12.16.1 -- pnpm install --offline --frozen-lockfile --ignore-scripts
) >"$out/install.log" 2>&1
cov=${QUALITY_COVERAGE_DIR:?Set a private coverage directory for this revision}
test "$(cat "$cov/revision")" = "$sha"
git archive "$sha" web/.oxlintrc.json web/vitest.config.ts web/vite.config.ts web/index.html | tar -x -C "$out/src"
(
  cd "$out/src/web"
  node_modules/.bin/tsc -b
  node_modules/.bin/oxlint --deny-warnings src
  node_modules/.bin/vitest run --coverage
) >"$out/tests.log" 2>&1
# Keep all generated test outputs separate from the unchanged source export.
mkdir "$out/inputs"
mv "$out/src/web/coverage" "$out/inputs/coverage"
mv "$out/src/web/"{vitest.config.ts,vite.config.ts,.oxlintrc.json,index.html} "$out/inputs/"
mkdir "$out/src/reports"
cp "$out/inputs/coverage/lcov.info" "$out/src/reports/web.info"
for report in rust.info types.info py.info python.xml semantic.xml; do
    test -s "$cov/$report"
    cp "$cov/$report" "$out/src/reports/"
done

# Analyze both engines over the same exported directories without Git credentials.
# Main scope includes tests. Real coverage imported; no Rust Clippy during scan.
"$SONDA_BIN" scan "$out/src" --jobs 3 --sandbox require --new-code none --no-baseline --coverage "$out/src/reports/web.info" --coverage "$out/src/reports/types.info" --coverage "$out/src/reports/rust.info" --coverage "$out/src/reports/py.info" --format json --output "$out/sonda.json" >"$out/sonda.log" 2>&1 &
pid=$!
sonar=0
bash quality/compat/csharp14/roslyn/review-dotnet.sh "$out" > "$out/sonar.log" 2>&1 || sonar=$?
sonda=0
wait "$pid" || sonda=$?
printf 'revision=%s\nsonda_exit=%d\nsonar_exit=%d\n' "$sha" "$sonda" "$sonar" | tee "$out/status"
grep -q 'QUALITY GATE STATUS:' "$out/sonar.log"
python3 quality/bench/compare.py "$out/sonda.json" --fetch "$out/sonar-issues.json" | tee "$out/summary.md"
test "$sonar" = 0 && test "$sonda" = 0
