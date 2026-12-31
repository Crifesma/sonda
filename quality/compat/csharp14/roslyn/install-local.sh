#!/usr/bin/env bash
# Build only from a reviewed checkout; no restore, download or project execution.
set -euo pipefail
umask 077
: "${QUALITY_HOME:?Supply the absolute private CLI home}"
: "${ASP_REF_DIR:?Supply the ASP.NET Core reference directory}"
[[ "$QUALITY_HOME" = /* && "$ASP_REF_DIR" = /* && -d "$ASP_REF_DIR" ]]
folder="$QUALITY_HOME/roslyn"
[[ -d "$QUALITY_HOME" && ! -L "$QUALITY_HOME" && ! -e "$folder" ]]
bash "$(dirname "$0")/build-worker.sh" "$folder"
jq -n --arg dotnet "$(command -v dotnet)" --arg sdk "$SDK_DIR" --arg reference "$REF_DIR" \
    --arg aspnet "$ASP_REF_DIR" --arg sha256 "$(shasum -a 256 "$folder/Worker.dll"|cut -d' ' -f1)" \
    '{dotnet:$dotnet,sdk:$sdk,reference:$reference,aspnet:$aspnet,sha256:$sha256}' > "$folder/runtime.json"
