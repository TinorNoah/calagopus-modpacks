# Calagopus Modpacks

[![Install Minecraft server packs and review CurseForge and Modrinth updates together in Calagopus Panel](docs/banner.png)](https://tinornoah.github.io/calagopus-modpacks/)

[**Download 0.32.1 beta**](https://github.com/TinorNoah/calagopus-modpacks/releases/download/v0.32.1/calagopus-modpacks-0.32.1.zip) · [Interactive tour](https://tinornoah.github.io/calagopus-modpacks/#tour) · [Installation](#building-on-a-standalone-installation) · [Operator guide](GUIDE.md) · [Discussions](https://github.com/TinorNoah/calagopus-modpacks/discussions)

## What you can do

- Browse server packs, inspect manifests, import supported `.mrpack` files, or install a single mod on an existing server.
- Check both catalogs together and review up to 20 updates with one backup. Link projects manually when a publisher moves a mod to a new ID or catalog.
- Review dependencies and conflicts before switching files. Restore mods and configuration together from the previous backup.
- Manage loader setup, check server startup, and schedule pack updates for offline servers.

## See it in action

On a Fabric 1.21.1 server with 121 mods, we tested a 20-mod batch across both catalogs and verified startup after updating and restoring. In a separate migration test, the panel replaced Open Your Eye Legacy 1.1.0 with the publisher’s remake, then restored all 344 pre-update file checksums.

| Check both sources | Review replacements |
| --- | --- |
| [![Combined provider list](docs/updates.png)](docs/updates.png) | [![Reviewing a 20-file update with a single backup](docs/review.png)](docs/review.png) |

[See a CurseForge to Modrinth project link](docs/link.png) · [View the roadmap](ROADMAP.md) · [Contribute](CONTRIBUTING.md)

## Before installing

**Beta 0.32.1** targets Panel and Wings 1.2.11. The extension compiles into the panel. Standalone deployments require a rebuild. Wings needs no additional plugin. The panel lists the extension as **CurseForge Modpacks** for compatibility with previous versions.

Back up the world separately. Undo restores managed files, leaving world changes, Java and loader settings in place. Test changes on a disposable server first. Only install mods and server archives you trust to run.

Modrinth works without a CurseForge key. To enable CurseForge, supply your own authorized key under **Admin → Extensions → CurseForge Modpacks → Configure**. Keep credentials out of source control and issue reports. See the [operator guide](GUIDE.md#curseforge-api-key) for settings, file handling and recovery.

## Building on a standalone installation

The standalone helper targets an unmodified checkout of Calagopus Panel release-1.2.11 on Linux or macOS. It prepares source only. Build away from the running installation using Git, Python 3, stable Rust, Node 24+, Bun and the normal Calagopus build prerequisites. Use the same platform and architecture as your deployment. The extension archive contains source and cannot be loaded into an existing standalone executable at runtime.

### Prepare with the helper

Run this from a directory where you can create two new folders. [Review the script](tools/setup-beta.sh) first. It checks prerequisites, verifies the beta ZIP against a pinned SHA-256 digest, checks the Panel commit and prepares dependencies using Bun. It refuses existing directories and stops before resync.

```bash
git clone --depth 1 https://github.com/TinorNoah/calagopus-modpacks.git
bash calagopus-modpacks/tools/setup-beta.sh panel-build
cd panel-build
```

Continue with [Resync and compile](#resync-and-compile). If you already downloaded the release, you can also prepare it manually.

### Manual preparation

1. Download and extract `calagopus-modpacks-0.32.1.zip` from the release assets. Verify its files with `sha256sum -c SHA256SUMS` or `shasum -a 256 -c SHA256SUMS`. Obtain the bundle through a trusted channel. These checks detect file corruption. The GitHub-generated source ZIP uses a different layout. See [Contributing](CONTRIBUTING.md) to build from a checkout.
2. Set `KIT` to the bundle's absolute directory.
3. Start with a fresh directory for every build. The helper uses Bun with workspace and override settings from the panel's own workspace file. It creates the extension links where Calagopus expects them. If your panel has other extensions or patches, include them in the build before resync. Do not replace a customized panel with a stock build.

```bash
set -eu
git clone --branch release-1.2.11 --single-branch https://github.com/calagopus/panel.git panel-build
cd panel-build
bash "$KIT/prepare-standalone.sh" "$KIT/in_brainafk_modpacks.c7s.zip"
```

### Resync and compile

From the prepared Panel checkout, set `PANEL_BIN` to the absolute path of a matching Calagopus executable. Supply a disposable build environment with a fresh APP_ENCRYPTION_KEY, DATABASE_URL and REDIS_URL. Keep production secrets out of this checkout. Include any other extensions or patches before resync.

```bash
set -eu
"$PANEL_BIN" extensions resync
(
  cd frontend
  bun run build:translations
  bun run tsc --noEmit
  bun run vite build
)
export SQLX_OFFLINE=true
cargo test -p in_brainafk_modpacks --lib
cargo build --release -p panel-rs
```

Use Configure after deployment or set CURSEFORGE_API_KEY as a service secret. Preserve literal dollar signs. Keep the existing panel encryption key and database settings when deploying. Retain the current executable, environment and a database backup. Wait for active jobs to finish, then switch to the rebuilt `target/release/panel-rs` and restart the panel. Check Configure, the server's Modpacks tab and the console on a disposable server. If using custom egg navigation, include the /modpacks route.

### Check a fresh installation

1. Open **Admin → Extensions**. Confirm CurseForge Modpacks is enabled with a frontend and that Configure opens. If the frontend is missing, check the frontend link and rebuild the assets before compiling the executable. Confirm the service runs that executable.
2. In Configure, verify provider access with your own key. Open a disposable Minecraft server as its owner. Check that Modpacks loads and that search returns results. A successful build alone does not test credentials.
3. Stop the test server and back up its world. Review a compatible server pack, install it and verify Minecraft reaches Done. Check the release shown in **Overview**, then try an update and restore on that test server. Keep production servers out of this check.

### Disable, remove or roll back

Clear MODPACKS_DAILY and restart the service before decommissioning. Wait for active jobs to finish, resolve pending recovery records and take independent backups of the worlds and server files. To undo a failed deployment, switch back to the matching previous panel executable and its environment, then restart and check panel health.

To remove this extension, rebuild in another fresh directory following the steps above with `bash "$KIT/prepare-standalone.sh" --stock` in place of the archive command. Skip the extension test. Include any other required extensions before resync. Deploy the resulting executable and confirm the Modpacks tab and its registered API routes are gone. Remove any unused extension-specific environment variables. This is a panel change only. Game files, runtime choices, .brainafk-pack.json, retained .cf-backup-* and .loader-* folders and browser bookmarks stay in place. Review them separately before cleanup. Do not delete the server's mods or world to uninstall the panel extension.

## License and provider access

The extension source is available under the [MIT License](LICENSE). The license covers this code. Mods, modpacks, Minecraft, provider content and service access have their own terms. This project is independent of Calagopus, CurseForge, Modrinth and Mojang.

Review the [CurseForge API terms](https://support.curseforge.com/support/solutions/articles/9000207405-curseforge-3rd-party-api-terms-and-conditions) and [Modrinth terms](https://modrinth.com/legal/terms/) for your use case. The release contains no API keys, mod files or server data.
