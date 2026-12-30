#!/usr/bin/env bash
# Prepare a disposable checkout only. Never touch a live panel or its services.
set -euo pipefail

if [[ $# -gt 1 ]]; then
  echo "Usage: bash tools/setup-beta.sh [new-directory]" >&2
  exit 2
fi
dest=${1-panel-build}
if [[ -z "$dest" || -e "$dest" || -L "$dest" ]]; then
  echo "Choose a new directory. Existing paths will not be used." >&2
  exit 1
fi
for tool in git python3 node bun cargo rustc; do
  command -v "$tool" >/dev/null || { echo "Install $tool before preparing the build." >&2; exit 1; }
done
node -e 'if (Number(process.versions.node.split(".")[0]) < 24) process.exit(1)' || {
  echo "Node 24 or newer is required." >&2
  exit 1
}

# Pin both inputs so a moved tag or changed release cannot silently alter the build.
panel=166c4895818abd0a376ff758b2334d721f9a4e3c
sha=5ccd9a81e1910d49d875393b2e9d8c956592e8ce122cf2f4b941e56e6febe697
url=https://github.com/TinorNoah/calagopus-modpacks/releases/download/v0.32.1/calagopus-modpacks-0.32.1.zip
kit=$(mktemp -d)
trap 'rm -rf -- "$kit"' EXIT
python3 - "$kit" "$url" "$sha" <<'PY'
import hashlib, io, sys, urllib.request, zipfile
with urllib.request.urlopen(sys.argv[2], timeout=60) as response:
    data = response.read(2 * 1024 * 1024)
if hashlib.sha256(data).hexdigest() != sys.argv[3]:
    sys.exit("Unexpected beta archive checksum. Stopping before extraction.")
with zipfile.ZipFile(io.BytesIO(data)) as archive:
    for name in ("prepare-standalone.sh", "in_brainafk_modpacks.c7s.zip"):
        archive.extract(name, sys.argv[1])
PY
mkdir -- "$dest"
cd -- "$dest"
git clone --branch release-1.2.11 --depth 1 https://github.com/calagopus/panel.git .
if [[ $(git rev-parse HEAD) != "$panel" ]]; then
  echo "Panel revision changed. Stopping before setup." >&2
  exit 1
fi
bash "$kit/prepare-standalone.sh" "$kit/in_brainafk_modpacks.c7s.zip"
echo "Prepared $PWD. Continue with resync and compilation in the installation guide."
