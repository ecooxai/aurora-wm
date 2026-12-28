#!/usr/bin/env bash
# Build Aurora WM and Files for the linuxonweb guest (wasm32-unknown-linux-musl).
# Usage: scripts/build-linuxonweb.sh [output directory]
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
target=wasm32-unknown-linux-musl
distro=${LINUXONWEB_DISTRO:-$repo/../linuxonweb/build/toolchain/tombl-distro}
work=${AURORA_GUEST_BUILD_DIR:-$repo/target/linuxonweb}
output=${1:-$work/out}
cargo=${AURORA_GUEST_CARGO:-}
command -v wasm-validate >/dev/null || { echo "wasm-validate (wabt) is required" >&2; exit 2; }
command -v node >/dev/null || { echo "node is required" >&2; exit 2; }
mkdir -p "$work" "$output"

if [[ -z "$cargo" ]]; then
  [[ -f "$distro/flake.nix" ]] || {
    echo "No guest toolchain: set LINUXONWEB_DISTRO or AURORA_GUEST_CARGO" >&2; exit 2; }
  distro=$(cd "$distro" && pwd)
  nix --extra-experimental-features 'nix-command flakes' build --no-write-lock-file \
    ${AURORA_NIX_ARGS:-} -o "$work/toolchain" \
    "path:$distro#legacyPackages.x86_64-linux.rustPlatform.cargo"
  cargo=$work/toolchain/bin/cargo
fi

# The guest cargo replaces a few crates with ported copies of the same version,
# which edits Cargo.lock. Build a copy so the repository's lock stays as it is.
source=$work/source
rm -rf "$source"
mkdir -p "$source"
cp -a "$repo"/{Cargo.toml,Cargo.lock,src,fonts,wallpaper,assets} "$source/"
export CARGO_TARGET_DIR=$work/cargo
(cd "$source" && "$cargo" build --release --target "$target" --bin aurora-wm --bin aurora-files)

python3 - "$repo/Cargo.lock" "$source/Cargo.lock" <<'PY'
import sys, tomllib
def versions(path):
    with open(path, 'rb') as file:
        return {(p['name'], p['version']) for p in tomllib.load(file)['package']}
changed = versions(sys.argv[2]) - versions(sys.argv[1])
if changed:
    raise SystemExit(f'Guest build used other crate versions than Cargo.lock: {sorted(changed)}')
PY

version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml" | head -1)
name=v$version-linuxonweb-wasm32
stage=$output/$name
rm -rf "$stage"
mkdir -p "$stage"
for binary in aurora-wm aurora-files; do
  artifact=$CARGO_TARGET_DIR/$target/release/$binary
  [[ -f "$artifact" ]] || artifact=$artifact.wasm
  wasm-validate --enable-all "$artifact"
  node - "$artifact" <<'JS'
const module = new WebAssembly.Module(require('fs').readFileSync(process.argv[2]));
const imports = WebAssembly.Module.imports(module);
if (!imports.some(i => i.module === 'linux' && i.name === 'syscall')) throw new Error('No Linux guest syscall import');
if (imports.some(i => i.module.startsWith('wasi'))) throw new Error('Unexpected WASI import');
if (!WebAssembly.Module.exports(module).some(e => e.name === '_start')) throw new Error('No _start entry point');
JS
  install -m755 "$artifact" "$stage/$binary"
done
cp "$repo/PICKER_PROTOCOL.md" "$stage/"
cp "$repo/dist/RELEASE_NOTES_v$version.md" "$stage/RELEASE_NOTES.md"
revision=$(git -C "$repo" rev-parse HEAD)
[[ -z "$(git -C "$repo" status --porcelain --untracked-files=no)" ]] || revision="$revision (with local changes)"
echo "$revision" > "$stage/SOURCE_COMMIT"
(cd "$stage" && sha256sum -- * > ../files.tmp && mv ../files.tmp FILES.sha256)
archive=aurora-wm-$name.tar.gz
epoch=$(git -C "$repo" show -s --format=%ct HEAD)
tar -C "$output" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$epoch" -cf - "$name" | gzip -n > "$output/$archive"
(cd "$output" && sha256sum "$archive" | tee "$archive.sha256")
