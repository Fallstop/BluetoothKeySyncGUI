#!/usr/bin/env bash
# Build the portable, unprivileged Windows pairing window from Linux.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
[[ $# -eq 0 || ( $# -eq 1 && $1 == --test ) ]] || { echo "Usage: $0 [--test]" >&2; exit 1; }
out=${CARGO_TARGET_DIR:-target}/windows
cache=${BKS_SDK_CACHE:-${CARGO_TARGET_DIR:-target}/win-sdk}
mkdir -p "$out" "$cache"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

get_reference() {
    local name=$1 version=$2 digest=$3 file="$cache/$1.nupkg"
    if [[ ! -f $file ]]; then
        curl --fail --location --retry 3 --silent --show-error \
          "https://api.nuget.org/v3-flatcontainer/$name/$version/$name.$version.nupkg" -o "$work/$name"
        echo "$digest  $work/$name" | sha256sum --check -
        mv -- "$work/$name" "$file"
    fi
    echo "$digest  $file" | sha256sum --check -
    unzip -q "$file" -d "$work/$name"
}

get_reference microsoft.net.compilers.toolset 4.8.0 37333f4f1e2ce55e621355d6da651dc23d4cb5f94a8f76b9478816e87f110ad9
get_reference microsoft.netframework.referenceassemblies.net48 1.0.3 8a7e348538e7eb91351696911689f49e3d4f63f8bab517432bbe159b8b1104a2
get_reference microsoft.windows.sdk.contracts 10.0.19041.1 7dc674587605f02b0b22266071834dd6e23efaeed0d615c2a7f1c2601c18698d
ref="$work/microsoft.netframework.referenceassemblies.net48/build/.NETFramework/v4.8"
sdk="$work/microsoft.windows.sdk.contracts/ref/netstandard2.0"
compiler="$work/microsoft.net.compilers.toolset/tasks/net472/csc.exe"

rsvg-convert -w 256 -h 256 dist/logo.svg -o "$work/logo.png"
convert "$work/logo.png" -strip -define icon:auto-resize=256,64,48,32,24,16 "$work/key-sync.ico"
rsvg-convert -w 96 -h 96 dist/logo.svg -o "$work/brand.png"
rsvg-convert -w 198 assets/keyway/windows.svg -o "$work/windows.png"
compile() {
    mono "$compiler" -noconfig -nologo -warnaserror -nostdlib+ -target:winexe -platform:anycpu \
    -resource:"$work/brand.png",KeySync.logo.png -resource:"$work/windows.png",KeySync.windows.png \
    -deterministic+ -optimize+ -win32manifest:windows/app.manifest -win32icon:"$work/key-sync.ico" \
    -r:"$ref/mscorlib.dll,$ref/System.dll,$ref/System.Core.dll,$ref/System.Drawing.dll,$ref/System.Windows.Forms.dll" \
    -r:"$ref/Facades/System.Runtime.dll,$ref/Facades/System.Runtime.InteropServices.WindowsRuntime.dll" \
    -r:"$ref/Facades/System.Threading.Tasks.dll,$ref/Facades/System.Collections.dll" \
    -r:"$sdk/Windows.WinMD,$sdk/Windows.Foundation.FoundationContract.winmd,$sdk/Windows.Foundation.UniversalApiContract.winmd" \
    "$@" windows/*.cs
}

compile -out:"$out/BluetoothKeySync.exe"
(cd "$out" && sha256sum BluetoothKeySync.exe >SHA256SUMS-Windows)
if [[ ${1:-} == --test ]]; then
    compile -out:"$work/tests.exe" -main:KeySync.PairWindowTests windows/tests/*.cs
    xvfb-run -a -s '-screen 0 1280x960x24' mono "$work/tests.exe"
    if [[ -n ${BKS_TEST_OUT:-} ]]; then
        install -Dm644 "$work/tests.exe" "$BKS_TEST_OUT"
    fi
fi
