# Calagopus Modpacks

[![Install Minecraft server packs and review CurseForge and Modrinth updates together in Calagopus Panel](docs/banner.png)](https://tinornoah.github.io/calagopus-modpacks/)

[**Install the beta**](#install) · [Interactive tour](https://tinornoah.github.io/calagopus-modpacks/#tour) · [Operator guide](GUIDE.md) · [Discussions](https://github.com/TinorNoah/calagopus-modpacks/discussions)

## Install

For **Calagopus Panel and Wings 1.2.11**. Install on the panel only. Back up the panel and database first and allow time for a rebuild and restart.

**Have an Install extension button in Admin → Extensions?**

1. [Download in_brainafk_modpacks.c7s.zip](https://github.com/TinorNoah/calagopus-modpacks/releases/download/v0.32.1/in_brainafk_modpacks.c7s.zip). **Keep it zipped.**
2. Click **Install extension** and select that file. If it appears under pending extensions, click **Rebuild extensions**.
3. Wait for the build to finish. Choose **Restart the panel** if prompted, then refresh the page.

Open a Minecraft server → **Modpacks** → **Modrinth** to try a search. For CurseForge, add your own key in **Admin → Extensions → CurseForge Modpacks → Configure**.

<details>
<summary>No upload button on Docker?</summary>

Ask a panel administrator to check the `extensions.manage` permission and that `APP_DISABLE_EXTENSION_MANAGEMENT` is off. The standard Docker image lacks the build tools. Follow [Calagopus’s heavy image guide](https://calagopus.com/docs/panel/extensions/switching-to-the-heavy-image), then use the steps above. Package-manager installations do not support extensions.

</details>

<a id="building-on-a-standalone-installation"></a>
<details>
<summary>Running a standalone panel binary? Build a replacement in two commands.</summary>

Use a fresh workspace on the same OS and CPU architecture as your panel. You need Bash, Git, curl, Python 3, Node 24+, Bun, Rust 1.100+ with Cargo, and native build tools. This builds **stock Panel 1.2.11 plus Modpacks**. If you use other extensions or patches, [include them in your own build](CONTRIBUTING.md#build-from-a-checkout).

```bash
git clone --depth 1 https://github.com/TinorNoah/calagopus-modpacks.git
bash calagopus-modpacks/tools/setup-beta.sh --build
```

The [helper](tools/setup-beta.sh) checks the release checksum and Panel revision. It builds in a new `panel-build` directory without connecting to your production database or restarting anything.

1. Wait for the **Built** message. The executable is `panel-build/target/heavy-release/panel-rs`.
2. Wait for active jobs to finish. Stop the panel service and keep a copy of its current executable. Replace that executable with the new one, preserving ownership, permissions and the existing environment, including the encryption key.
3. Start the service and check **Admin → Extensions → CurseForge Modpacks**. If startup fails, switch back to the saved executable and restart.

If compilation fails after setup, fix the reported error and retry with `bash calagopus-modpacks/tools/build-panel.sh` from the original workspace.

</details>

[Installation help and rollback](GUIDE.md#installation-help) · [Release files and checksums](https://github.com/TinorNoah/calagopus-modpacks/releases/tag/v0.32.1)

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

## License and provider access

The extension source is available under the [MIT License](LICENSE). The license covers this code. Mods, modpacks, Minecraft, provider content and service access have their own terms. This project is independent of Calagopus, CurseForge, Modrinth and Mojang.

Review the [CurseForge API terms](https://support.curseforge.com/support/solutions/articles/9000207405-curseforge-3rd-party-api-terms-and-conditions) and [Modrinth terms](https://modrinth.com/legal/terms/) for your use case. The release contains no API keys, mod files or server data.
