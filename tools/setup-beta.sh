#!/usr/bin/env bash
# Prepare a disposable checkout and optionally compile it. Never touch a live panel or its services.
set -euo pipefail

tools=$(cd "$(dirname "$0")" && pwd)
builder="$tools/build-panel.sh"
test -f "$tools/prepare-standalone.sh" || { echo "Clone the full repository before setup." >&2; exit 1; }
build=false
if [[ ${1:-} == --build ]]; then
  build=true
  shift
  test -f "$builder" || { echo "Clone the full repository before setup." >&2; exit 1; }
fi
if [[ $# -gt 1 ]]; then
  echo "Usage: bash tools/setup-beta.sh [--build] [new-directory]" >&2
  exit 2
fi
dest=${1-panel-build}
if [[ -z "$dest" || -e "$dest" || -L "$dest" ]]; then
  echo "Choose a new directory. Existing paths will not be used." >&2
  exit 1
fi
for tool in git curl python3 node bun cargo rustc; do
  command -v "$tool" >/dev/null || { echo "Install $tool before preparing the build." >&2; exit 1; }
done
node -e 'if (Number(process.versions.node.split(".")[0]) < 24) process.exit(1)' || {
  echo "Node 24 or newer is required." >&2
  exit 1
}

# Pin both inputs so a moved tag or changed release cannot silently alter the build.
panel=166c4895818abd0a376ff758b2334d721f9a4e3c
sha=dc1afeed69c931501374e547237287ed2e668f72d97feb64593083bcdc83ca5f
url=https://github.com/TinorNoah/calagopus-modpacks/releases/download/v0.32.1/in_brainafk_modpacks.c7s.zip
kit=$(mktemp -d)
trap 'rm -rf -- "$kit"' EXIT
echo "Downloading Calagopus Modpacks 0.32.1"
archive="$kit/in_brainafk_modpacks.c7s.zip"
curl -qfsSL --retry 3 --connect-timeout 15 --max-time 90 "$url" -o "$archive"
python3 - "$archive" "$sha" <<'PYCODE'
import hashlib, pathlib, sys
if hashlib.sha256(pathlib.Path(sys.argv[1]).read_bytes()).hexdigest() != sys.argv[2]:
    sys.exit("Unexpected beta archive checksum. Stopping before extraction.")
PYCODE
mkdir -- "$dest"
cd -- "$dest"
git clone --branch release-1.2.11 --depth 1 https://github.com/calagopus/panel.git .
if [[ $(git rev-parse HEAD) != "$panel" ]]; then
  echo "Panel revision changed. Stopping before setup." >&2
  exit 1
fi
bash "$tools/prepare-standalone.sh" "$archive"
echo "Prepared $PWD"
if [[ "$build" == true ]]; then
  bash "$builder" .
else
  printf 'To compile, run bash %q %q\n' "$builder" "$PWD"
fi
