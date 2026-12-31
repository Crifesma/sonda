#!/usr/bin/env bash
# Build only the benchmark, never the input sources.
set -euo pipefail
umask 077
sdk="${SDK_DIR:?Set SDK_DIR to the installed .NET 10 SDK version directory}/Roslyn/bincore"
refs=("${REF_DIR:?Set REF_DIR to the net10.0 reference directory}"/*.dll)
work=$(mktemp -d "${TMPDIR:-/tmp}/roslyn.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_CLI_HOME="$work" DOTNET_NOLOGO=1
for assembly in Microsoft.CodeAnalysis{,.CSharp}.dll; do
    ln -s "$sdk/$assembly" "$work/$assembly"
    refs+=("$sdk/$assembly")
done
dotnet "$sdk/csc.dll" -nologo -noconfig -nostdlib -warnaserror -warnaserror-:1701 -optimize+ -langversion:14.0 \
    "${refs[@]/#/-reference:}" "-out:$work/Parse.dll" "$(dirname "$0")/Parse.cs" >&2
dotnet exec --runtimeconfig "$sdk/csc.runtimeconfig.json" "$work/Parse.dll" "${1:?Supply a corpus directory}"
