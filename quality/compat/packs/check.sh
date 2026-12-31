#!/usr/bin/env bash
# Local smoke test. No remote source or project configuration is used.
set -euo pipefail
umask 077
: "${QUALITY_BIN:?Set the absolute quality executable path}"
: "${SONDA_BIN:?Set the absolute official release file path}"
tmp=$(mktemp -d "${1:?Private evidence directory required}/packs.XXXXXXXX")
export QUALITY_HOME="$tmp/home"
mkdir "$tmp/web" "$tmp/api"
printf '%s\n' 'export const value = 1.50;' > "$tmp/web/demo.ts"
printf '%s\n' 'namespace Demo; public sealed class Check { public static bool Empty(string value) => value == ""; }' > "$tmp/api/Check.cs"
q() { PATH=/nonexistent "$QUALITY_BIN" "$@"; }
plan() { q packs plan "$@" | sed -n 's/^Plan: //p'; }
reject() { local rc=0; q "$@" > "$tmp/rejection.log" 2>&1 || rc=$?; test "$rc" -eq 2; }
first=$(plan react --from "$SONDA_BIN")
reject packs install react --from "$SONDA_BIN" --plan "$first"
reject packs install vue --from "$SONDA_BIN" --plan "$first" --confirm
q packs install react --from "$SONDA_BIN" --plan "$first" --confirm
reject packs install react --from "$SONDA_BIN" --plan "$first" --confirm
q packs install csharp --plan "$(plan csharp)" --confirm
q scan "$tmp/web" --pack react >"$tmp/web.md"
q scan "$tmp/api" --pack csharp >"$tmp/api.md"
grep -Fq 'js/number\-literal\-format' "$tmp/web.md"
grep -Fq 'cs/empty\-string\-comparison' "$tmp/api.md"
q packs remove react --confirm
rc=0
q scan "$tmp/web" --pack react >"$tmp/missing.md" || rc=$?
test "$rc" -eq 3
grep -q 'packs plan react' "$tmp/missing.md"
echo "PASS: $tmp"
