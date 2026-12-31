#!/usr/bin/env bash
# HU-SONDA-004: compare synthetic syntax with the local Roslyn compiler.
set -euo pipefail
umask 077
: "${SONDA_BIN:?Set the absolute path of the installed Sonda engine}"
: "${QUALITY_BIN:?Set the absolute path of the quality executable}"
: "${QUALITY_HOME:?Use an isolated home with the verified engine already installed}"
: "${SDK_DIR:?Set the absolute directory of an installed .NET 10 SDK}"
: "${REF_DIR:?Set the path of the local net10.0 reference assemblies}"
out=$(mktemp -d "${1:?Supply a private evidence directory}/csharp14.XXXXXXXX")
echo "Evidence: $out"
cd "$out"
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_CLI_HOME="$PWD" DOTNET_NOLOGO=1
csc="$SDK_DIR/Roslyn/bincore/csc.dll"
dotnet "$csc" -version > compiler.txt
"$SONDA_BIN" --version > engine.txt
"$QUALITY_BIN" --version > cli.txt

probe() {
    local name=$1 expected=$2 engine_status=0 cli_status=0 old_status=0
    mkdir "$name"
    printf 'namespace Compatibility;\n%s\n' "$3" > "$name/Probe.cs"
    local args=(-nologo -noconfig -nostdlib -nullable:enable -warnaserror -target:library "-reference:$REF_DIR/System.Runtime.dll" "$name/Probe.cs")
    dotnet "$csc" -langversion:14.0 "-out:$name.dll" "${args[@]}" > "$name-14.log"
    dotnet "$csc" -langversion:13.0 "-out:$name-old.dll" "${args[@]}" > "$name-13.log" || old_status=$?
    test "$old_status" -eq "$expected"
    if [ "$expected" -eq 1 ]; then grep -q "error $4:" "$name-13.log"; fi
    "$SONDA_BIN" scan "$name" --sandbox require --new-code none --no-baseline --jobs 1 \
        --format json --output "$name.json" || engine_status=$?
    test "$engine_status" -le 1
    "$QUALITY_BIN" scan "$name" > "$name.md" 2> "$name.log" || cli_status=$?
    local report
    report=$(sed -n 's/^Informe: //p' "$name.log")
    cp "$(dirname "$report")/result.json" "$name-cli.json"
    jq -ec --arg sample "$name" --argjson cli "$cli_status" --argjson engine "$engine_status" \
        --argjson old "$old_status" --slurpfile wrapper "$name-cli.json" '
        select((.files | length) == 1 and .files[0].language == "csharp")
        | select(.files == $wrapper[0].files and .issues == $wrapper[0].issues)
        | select((.warnings - $wrapper[0].warnings) == [])
        | select(if (.warnings | length) > 0 then $cli == 3 else $cli == $engine end)
        | {sample:$sample,csharp13:$old,csharp14:0,engine:$engine,cli:$cli,
           functions:.files[0].functions,issues:(.issues|length),warnings:.warnings}
        ' "$name.json" | tee -a results.jsonl
}

probe control 0 'public static class TextTools
{
    public static bool IsEmpty(this string value) => value.Length == 0;
}'
probe extension 1 'public static class TextTools
{
    extension(string value)
    {
        public bool IsEmpty => value.Length == 0;
    }
}' CS1513
probe field 1 'public class Counter
{
    public int Value { get; set => field = value < 0 ? 0 : value; }
}' CS9260
probe conditional 1 'public class Counter
{
    public int Value { get; set; }
    public static void Reset(Counter? target) => target?.Value = 0;
}' CS9260

jq -es 'length == 4 and all(.[]; .warnings == [] and .issues == 0 and .cli == 0)' results.jsonl
control_scan() {
    local name=$1 expected=$2 status=0 report
    mkdir "$name"
    printf 'namespace Compatibility;\n%s\n' "$3" > "$name/Probe.cs"
    "$QUALITY_BIN" scan "$name" --graph > "$name.md" 2> "$name.log" || status=$?
    test "$status" -eq "$expected"
    report=$(sed -n 's/^Informe: //p' "$name.log")
    cp "$(dirname "$report")/result.json" "$name-cli.json"
}
control_scan invalid 3 'public class Broken { void Run( {'
jq -e 'any(.warnings[]; contains("syntax errors"))' invalid-cli.json
control_scan finding 1 'public static class Words { extension(string value) { public bool Same() => value == value; } }'
jq -e '.warnings == [] and any(.issues[]; .rule == "cs/identical-operands")' finding-cli.json
