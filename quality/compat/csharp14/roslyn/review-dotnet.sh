#!/usr/bin/env bash
# Run on a trusted checkout only; keep MSBuild and scanner output private.
set -euo pipefail
umask 077
src=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
revision=$(git -C "$src" rev-parse HEAD)
inputs=${1:?Supply the absolute path to an immutable dual-scan export}
test "$(cat "$inputs/revision")" = "$revision"
mkdir "$work/src"
git -C "$src/../../../.." archive "$revision" crates web/src scripts quality | tar -x -C "$work/src"
cp "$work/src/quality/compat/csharp14/roslyn/WorkerReview.csproj" "$work/src/"
cp -R "$inputs/src/reports" "$work/src/"
cp "$inputs/src/web/tsconfig.app.json" "$work/src/web/"
ln -s "$inputs/src/web/node_modules" "$work/src/web/node_modules"
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1
cd "$work/src"
for report in reports/*.xml; do
    sed "s|<source>/usr/src</source>|<source>$PWD</source>|" "$report" > "$report.tmp"
    mv "$report.tmp" "$report"
done
dotnet restore WorkerReview.csproj -p:NuGetAudit=false
settings="$work/analysis.xml"
{
    printf '%s' '<SonarQubeAnalysisProperties xmlns="http://www.sonarsource.com/msbuild/integration/2015/1"><Property Name="sonar.token">'
    tr -d '\r\n' < "${SONAR_TOKEN_FILE:?Set a private local token file}"
    printf '%s' '</Property></SonarQubeAnalysisProperties>'
} > "$settings"
dotnet-sonarscanner begin /s:"$settings" /k:sonda-ai-cli /d:sonar.host.url=http://127.0.0.1:9000 \
    /d:sonar.scm.disabled=true /d:sonar.scm.revision="$revision" /d:sonar.scanner.scanAll=false \
    /d:sonar.typescript.tsconfigPaths=web/tsconfig.app.json /d:sonar.rust.clippy.enabled=false \
    /d:sonar.javascript.lcov.reportPaths=reports/web.info,reports/types.info \
    /d:sonar.rust.lcov.reportPaths=reports/rust.info /d:sonar.python.coverage.reportPaths=reports/python.xml,reports/semantic.xml \
    /d:sonar.qualitygate.wait=true /d:sonar.qualitygate.timeout=240
dotnet build WorkerReview.csproj --no-restore --no-incremental --disable-build-servers
for suffix in cs rs py tsx; do
    grep -q "\.$suffix$" .sonarqube/conf/*/FilesToAnalyze.txt
done
dotnet-sonarscanner end
