#!/usr/bin/env bash
set -euo pipefail

root=$(cd -P "$(dirname "${BASH_SOURCE[0]}")" && pwd)
work=$(mktemp -d "$root/.synthetic-test.XXXXXX")
trap 'rm -rf "$work"' EXIT

case "$(uname -s)" in
    Darwin) os_name=macos ;;
    Linux) os_name=linux ;;
    *) printf 'Synthetic POSIX tests require macOS or Linux.\n' >&2; exit 2 ;;
esac
case "$(uname -m)" in
    x86_64|amd64|AMD64) arch=x86_64 ;;
    arm64|aarch64|ARM64) arch=aarch64 ;;
    *) printf 'Unsupported test architecture: %s\n' "$(uname -m)" >&2; exit 2 ;;
esac
target="$os_name-$arch"

cat >"$work/fake-quality" <<'EOF'
#!/usr/bin/env bash
set -eu
if [[ ${1:-} == --version ]]; then
    printf 'quality 0.1.0\n'
    exit 0
fi
if [[ ${1:-} == packs && ${2:-} == plan ]]; then
    printf '%s\n' "- Motor compartido Sonda 0.4.1 · MIT · 12 bytes · ${SONDA_TEST_TARGET:-linux-x86_64}"
    printf 'Plan: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n'
    printf 'packs plan %s\n' "${*:3}" >>"${SONDA_TEST_LOG:?}"
    exit 0
fi
if [[ ${1:-} == packs && ${2:-} == install ]]; then
    printf 'packs install %s QUALITY_HOME=%s\n' "${*:3}" "${QUALITY_HOME:-}" >>"${SONDA_TEST_LOG:?}"
    exit 0
fi
printf 'unexpected fake CLI command\n' >&2
exit 2
EOF
chmod 700 "$work/fake-quality"
printf 'synthetic-engine-bytes\n' >"$work/fake-engine"
log="$work/cli.log"
package="$work/release"
pin="$work/release.pin"

SONDA_TEST_TARGET="$target" SONDA_TEST_LOG="$log" python3 "$root/package.py" \
    --quality "$work/fake-quality" --engine "$work/fake-engine" \
    --out "$package" --pin "$pin" >/dev/null
[[ -d "$package" && -f "$pin" ]] || { printf 'Package or external pin missing.\n' >&2; exit 1; }
[[ $(wc -l <"$pin" | tr -d ' ') == 5 ]] || { printf 'Unexpected pin line count.\n' >&2; exit 1; }

before_pin=$(cat "$pin")
if SONDA_TEST_TARGET="$target" SONDA_TEST_LOG="$log" python3 "$root/package.py" \
    --quality "$work/fake-quality" --engine "$work/fake-engine" \
    --out "$package" --pin "$pin" >/dev/null 2>&1; then
    printf 'Packager unexpectedly accepted existing outputs.\n' >&2
    exit 1
fi
[[ $(cat "$pin") == "$before_pin" ]] || { printf 'Existing pin changed.\n' >&2; exit 1; }

cp -R "$package" "$work/tampered"
printf 'changed\n' >>"$work/tampered/engine"
if printf 's\n' | SONDA_TEST_TARGET="$target" SONDA_TEST_LOG="$log" \
    "$work/tampered/install.sh" --pin "$pin" --destination "$work/rejected-tamper" >/dev/null 2>&1; then
    printf 'Installer unexpectedly accepted a tampered engine.\n' >&2
    exit 1
fi
[[ ! -e "$work/rejected-tamper" ]] || { printf 'Tamper test created destination.\n' >&2; exit 1; }

cp "$pin" "$package/inside.pin"
if "$package/install.sh" --pin "$package/inside.pin" --destination "$work/rejected-embedded" >/dev/null 2>&1; then
    printf 'Installer unexpectedly accepted an embedded pin.\n' >&2
    exit 1
fi
rm "$package/inside.pin"

mkdir "$work/existing"
printf 'keep\n' >"$work/existing/sentinel"
if printf 's\n' | "$package/install.sh" --pin "$pin" --destination "$work/existing" >/dev/null 2>&1; then
    printf 'Installer unexpectedly accepted an existing destination.\n' >&2
    exit 1
fi
[[ $(cat "$work/existing/sentinel") == keep ]] || { printf 'Existing destination changed.\n' >&2; exit 1; }

: >"$log"
printf 'n\n' | SONDA_TEST_TARGET="$target" SONDA_TEST_LOG="$log" \
    "$package/install.sh" --pin "$pin" --destination "$work/cancelled" --pack react >/dev/null
[[ ! -e "$work/cancelled" ]] || { printf 'Declined consent created destination.\n' >&2; exit 1; }
grep -q '^packs plan react ' "$log" || { printf 'Expected signed pack plan was not requested.\n' >&2; exit 1; }
! grep -q '^packs install ' "$log" || { printf 'Declined consent still installed a pack.\n' >&2; exit 1; }

: >"$log"
printf 's\n' | SONDA_TEST_TARGET="$target" SONDA_TEST_LOG="$log" \
    "$package/install.sh" --pin "$pin" --destination "$work/installed" --pack react >/dev/null
[[ -x "$work/installed/bin/quality" ]] || { printf 'CLI was not installed.\n' >&2; exit 1; }
grep -q '^packs plan react ' "$log" || { printf 'Plan did not include selected pack.\n' >&2; exit 1; }
grep -q '^packs install react .*--confirm' "$log" || { printf 'Confirmed signed pack install was not invoked.\n' >&2; exit 1; }
grep -q "QUALITY_HOME=$work/installed/data" "$log" || { printf 'Install used an unexpected data home.\n' >&2; exit 1; }

printf 'Synthetic offline packaging/installer checks passed for %s.\n' "$target"
