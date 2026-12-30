#!/usr/bin/env bash
# Prepare a disposable Calagopus 1.2.11 checkout for a Bun build.
set -euo pipefail
if [[ $# != 1 || ! -d .sqlx || ! -f frontend/pnpm-workspace.yaml ]]; then
  echo "From a fresh Calagopus checkout run $0 ARCHIVE.c7s.zip, SOURCE_DIR or $0 --stock" >&2
  exit 2
fi
test "$(git rev-parse HEAD)" = "$(git rev-parse 'release-1.2.11^{commit}')"
if [[ -n $(git status --porcelain) || -e .env || -d frontend/node_modules ]]; then
  echo "Use a fresh, disposable build checkout without an .env file or local changes." >&2
  exit 1
fi
id=in_brainafk_modpacks
dir=backend-extensions/$id
if [[ $1 != --stock ]]; then
  mkdir "$dir"
  if [[ -d "$1" ]]; then
    cp -R "$1"/{Cargo.toml,Metadata.toml,LICENSE,src} "$dir/"
    mkdir "$dir/frontend"
    cp -R "$1"/frontend/{package.json,tsconfig.json,src} "$dir/frontend/"
  else
    test -f "$1"
    python3 - "$1" "$dir" <<'PY'
import pathlib,sys,zipfile
with zipfile.ZipFile(sys.argv[1]) as archive:
    for item in archive.infolist():
        if item.is_dir():
            continue
        path = pathlib.PurePosixPath(item.filename)
        if path.is_absolute() or '..' in path.parts or (path.parts[0] not in ('backend','frontend') and item.filename != 'Metadata.toml'):
            raise ValueError('Unexpected package path')
        if path.parts[0] == 'backend':
            path = path.relative_to('backend')
        out = pathlib.Path(sys.argv[2]) / path
        out.parent.mkdir(parents=True, exist_ok=True)
        with out.open('xb') as target:
            target.write(archive.read(item))
PY
  fi
  grep -Fxq 'package_name = "in.brainafk.modpacks"' "$dir/Metadata.toml"
  # Calagopus omits the extension tsconfig from the archive. Vite needs it for @/ imports.
  if [[ ! -f "$dir/frontend/tsconfig.json" ]]; then
    echo '{"extends":"../../../frontend/tsconfig.json","include":["src"]}' > "$dir/frontend/tsconfig.json"
  fi
  mkdir -p "$dir/migrations" database/extension-migrations
  ln -s "../../$dir/frontend" "frontend/extensions/$id"
  ln -s "../../$dir/migrations" "database/extension-migrations/$id"
fi
ln -s ../frontend/node_modules backend-extensions/node_modules
cd frontend
bun -e '
const file = Bun.file("package.json");
const pkg = await file.json();
const workspace = Bun.YAML.parse(await Bun.file("pnpm-workspace.yaml").text());
// The same extension also appears under backend-extensions through the link.
pkg.workspaces = ["extensions/*"];
pkg.overrides = workspace.overrides;
await Bun.write(file, JSON.stringify(pkg, null, 2) + "\n");'
# Bun also reads the pnpm workspace during lockfile migration. Hide its duplicate glob.
mv pnpm-workspace.yaml pnpm-workspace.yaml.build-backup
trap 'mv pnpm-workspace.yaml.build-backup pnpm-workspace.yaml' EXIT
bun install --ignore-scripts --linker hoisted
