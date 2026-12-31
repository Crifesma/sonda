#!/usr/bin/env bash
# Build the offline benchmark worker in a new, caller-owned directory.
set -euo pipefail
umask 077
out="${1:?Supply a new absolute output directory}"
sdk="${SDK_DIR:?Set SDK_DIR to the installed .NET 10 SDK version directory}/Roslyn/bincore"
refs=("${REF_DIR:?Set REF_DIR to the net10.0 reference directory}"/*.dll)
[[ "$out" = /* && "$sdk" = /* ]] || exit 2
mkdir "$out"
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_CLI_HOME="$out" DOTNET_NOLOGO=1
for assembly in Microsoft.CodeAnalysis{,.CSharp}.dll; do
    ln -s "$sdk/$assembly" "$out/$assembly"
    refs+=("$sdk/$assembly")
done
dotnet "$sdk/csc.dll" -nologo -noconfig -nostdlib -warnaserror -warnaserror-:1701 -optimize+ -langversion:14.0 \
    "${refs[@]/#/-reference:}" "-out:$out/Worker.dll" "$(dirname "$0")/Worker.cs" "$(dirname "$0")/SemanticGraph.cs" >&2 "$(dirname "$0")/ResidentInputs.cs" "$(dirname "$0")/Snapshot.cs"
