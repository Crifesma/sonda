#!/usr/bin/env bash
set -euo pipefail

fail() {
    printf 'Error: %s\n' "$*" >&2
    exit 1
}

usage() {
    cat <<'EOF'
Uso: ./install.sh --pin ARCHIVO_EXTERNO --destination RUTA_NUEVA [--pack NOMBRE ...]
Paquetes permitidos: core, csharp, web, react, vue. Por defecto: core.
EOF
}

script_path=${BASH_SOURCE[0]}
[[ ! -L "$script_path" ]] || fail "el instalador no puede ser un enlace simbólico"
package_dir=$(cd -P "$(dirname "$script_path")" && pwd)

pin_input=
destination_input=
packs=()
while (($#)); do
    case "$1" in
        --pin)
            (($# >= 2)) || fail "falta la ruta de --pin"
            pin_input=$2
            shift 2
            ;;
        --destination)
            (($# >= 2)) || fail "falta la ruta de --destination"
            destination_input=$2
            shift 2
            ;;
        --pack)
            (($# >= 2)) || fail "falta el nombre de --pack"
            packs+=("$2")
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *) fail "argumento no reconocido: $1" ;;
    esac
done
[[ -n "$pin_input" && -n "$destination_input" ]] || { usage >&2; exit 2; }
((${#packs[@]})) || packs=(core)
for pack in "${packs[@]}"; do
    case "$pack" in
        core|csharp|web|react|vue) ;;
        *) fail "paquete no permitido: $pack" ;;
    esac
done

case "$(uname -s)" in
    Darwin) os_name=macos ;;
    Linux) os_name=linux ;;
    *) fail "este instalador POSIX solo admite macOS y Linux" ;;
esac
case "$(uname -m)" in
    x86_64|amd64|AMD64) arch=x86_64 ;;
    arm64|aarch64|ARM64) arch=aarch64 ;;
    *) fail "arquitectura no compatible: $(uname -m)" ;;
esac
target="$os_name-$arch"
case "$target" in
    macos-aarch64|linux-aarch64|linux-x86_64) ;;
    *) fail "no hay un motor firmado para $target" ;;
esac

[[ -f "$package_dir/release.ini" && ! -L "$package_dir/release.ini" ]] || fail "falta release.ini válido"
meta_value() {
    awk -F= -v key="$1" '$1 == key { print substr($0, length($1) + 2); count++ } END { if (count != 1) exit 1 }' "$package_dir/release.ini"
}
schema=$(meta_value schema) || fail "metadatos de release inválidos"
package_target=$(meta_value target) || fail "metadatos de target inválidos"
cli_name=$(meta_value cli_name) || fail "metadatos de CLI inválidos"
engine_name=$(meta_value engine_name) || fail "metadatos de motor inválidos"
[[ "$schema" == 1 && "$package_target" == "$target" ]] || fail "el paquete no corresponde a este sistema: esperado $target, recibido $package_target"
[[ "$cli_name" == quality && "$engine_name" == engine ]] || fail "nombres de binario inválidos"

[[ -f "$package_dir/$cli_name" && ! -L "$package_dir/$cli_name" ]] || fail "falta el CLI empaquetado"
[[ -f "$package_dir/$engine_name" && ! -L "$package_dir/$engine_name" ]] || fail "falta el motor empaquetado"
[[ -f "$package_dir/install.sh" && ! -L "$package_dir/install.sh" ]] || fail "instalador POSIX inválido"
[[ -f "$package_dir/install.ps1" && ! -L "$package_dir/install.ps1" ]] || fail "instalador PowerShell inválido"

[[ -f "$pin_input" && ! -L "$pin_input" ]] || fail "el pin externo debe ser un archivo normal"
pin_parent=$(cd -P "$(dirname "$pin_input")" && pwd) || fail "ruta del pin inválida"
pin_path="$pin_parent/$(basename "$pin_input")"
case "$pin_path" in
    "$package_dir"|"$package_dir"/*) fail "el pin debe estar fuera del paquete" ;;
esac
awk '
    NF != 2 || length($1) != 64 || $1 !~ /^[0-9a-f]+$/ || $2 !~ /^[A-Za-z0-9_.-]+$/ { exit 1 }
    seen[$2]++ { exit 1 }
    END { if (NR != 5) exit 1 }
' "$pin_path" || fail "formato de pin externo inválido"

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{ print $1 }'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{ print $1 }'
    else
        fail "se requiere sha256sum o shasum"
    fi
}
verify_pinned_file() {
    local name=$1 path="$package_dir/$1" expected actual
    expected=$(awk -v name="$name" '$2 == name { print $1; count++ } END { if (count != 1) exit 1 }' "$pin_path") || fail "el pin no contiene una entrada única para $name"
    actual=$(sha256_file "$path") || fail "no se pudo calcular SHA-256 de $name"
    [[ "$actual" == "$expected" ]] || fail "SHA-256 no coincide para $name"
}
for file_name in release.ini "$cli_name" "$engine_name" install.sh install.ps1; do
    verify_pinned_file "$file_name"
done

if [[ "$destination_input" != /* ]]; then
    destination_input="$PWD/$destination_input"
fi
destination_parent=${destination_input%/*}
destination_name=${destination_input##*/}
[[ -n "$destination_name" && "$destination_name" != . && "$destination_name" != .. ]] || fail "destino inválido"
[[ -d "$destination_parent" && ! -L "$destination_parent" ]] || fail "el directorio padre debe existir y no ser un enlace simbólico"
destination_parent=$(cd -P "$destination_parent" && pwd)
destination="$destination_parent/$destination_name"
[[ ! -e "$destination" && ! -L "$destination" ]] || fail "el destino ya existe; no se sobrescribe"

quality_home="$destination/data"
quality="$package_dir/$cli_name"
engine="$package_dir/$engine_name"
if plan_output=$(QUALITY_HOME="$quality_home" "$quality" packs plan "${packs[@]}" --from "$engine" 2>&1); then
    :
else
    printf '%s\n' "$plan_output" >&2
    fail "el CLI rechazó el plan firmado/offline"
fi
printf '%s\n' "$plan_output"
plan_id=$(printf '%s\n' "$plan_output" | awk '$1 == "Plan:" && length($2) == 64 && $2 ~ /^[0-9a-f]+$/ { print $2 }')
[[ "$plan_id" =~ ^[0-9a-f]{64}$ ]] || fail "el CLI no devolvió un digest de plan válido"
printf '\nEl pin externo verificó el paquete; el CLI verificó el catálogo y el motor.\n'
printf '¿Autorizas instalar en %s? [s/N] ' "$destination"
IFS= read -r answer || answer=
case "$answer" in
    s|S|si|Si|SI|sí|Sí|SÍ) ;;
    *) printf 'Instalación cancelada; no se creó el destino.\n'; exit 0 ;;
esac

# The destination must still be absent. mkdir is the atomic no-overwrite claim.
mkdir -m 700 "$destination" || fail "el destino apareció o no se pudo crear; no se sobrescribió nada"
mkdir -m 700 "$destination/bin"
cp -p "$quality" "$destination/bin/quality"
chmod 700 "$destination/bin/quality"
[[ "$(sha256_file "$destination/bin/quality")" == "$(awk '$2 == "quality" {print $1}' "$pin_path")" ]] || fail "el CLI copiado no coincide con el pin"
if QUALITY_HOME="$quality_home" "$destination/bin/quality" packs install "${packs[@]}" --from "$engine" --plan "$plan_id" --confirm; then
    printf '\nInstalación local completada en %s\n' "$destination"
else
    fail "la instalación falló después del consentimiento; revisa el destino parcial antes de reintentar"
fi
