#!/usr/bin/env bash
# Build inside a checkout prepared by setup-beta.sh. Leave deployment to the operator.
set -euo pipefail
cd -- "${1-panel-build}"
if [[ ! -d .sqlx || ! -f backend-extensions/in_brainafk_modpacks/Metadata.toml ||
      ! -L frontend/extensions/in_brainafk_modpacks || -e .env ||
      $(git rev-parse HEAD) != 166c4895818abd0a376ff758b2334d721f9a4e3c ]]; then
  echo "Expected a prepared Panel 1.2.11 build directory without a .env file." >&2
  exit 1
fi
export SQLX_OFFLINE=true
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}
export CARGO_TARGET_DIR="$PWD/target"

echo "1/3  Building the panel interface"
(
  cd frontend
  bun run build:translations
  bun run typecheck
  bun run vite build
)

echo "2/3  Registering the extension"
# Call the same function as 'extensions resync' without starting the panel.
mkdir -p shared/examples
example=shared/examples/modpacks_resync.rs
( set -C; echo 'fn main() -> anyhow::Result<()> { shared::extensions::distr::resync_extension_list() }' > "$example" )
trap 'rm -f "$example"' EXIT
cargo run --profile heavy-release -p shared --example modpacks_resync
grep -q 'in_brainafk_modpacks' backend-extensions/internal-list/Cargo.toml

echo "3/3  Compiling the standalone panel"
cargo build --profile heavy-release -p panel-rs
bin="$CARGO_TARGET_DIR/heavy-release/panel-rs"
# The CLI parses server settings before handling even read-only commands.
# Use disposable values and unreachable local endpoints for this check.
python3 - "$bin" <<'PYCODE'
import json, os, secrets, subprocess, sys
env = dict(PATH=os.environ["PATH"], HOME=os.path.expanduser("~"),
           APP_ENCRYPTION_KEY=secrets.token_hex(32),
           DATABASE_URL="postgres://127.0.0.1:1/panel", REDIS_URL="redis://127.0.0.1:1")
rows = json.loads(subprocess.check_output([sys.argv[1], "extensions", "list", "--json"], env=env))
if not any(r["metadata_toml"]["package_name"] == "in.brainafk.modpacks"
           and r["status"] == "applied" for r in rows):
    sys.exit("The panel did not include the expected Modpacks version. Do not deploy it.")
PYCODE
echo "Built $bin"
echo "Your running panel has not changed. Follow the deployment steps in the README."
