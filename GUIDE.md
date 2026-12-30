# Calagopus Modpacks operator guide

[Install Calagopus Modpacks](README.md#install)

## Installation help

- **Wrong archive** · The upload expects `in_brainafk_modpacks.c7s.zip`. If you downloaded the full beta bundle, extract it once and upload the inner .c7s.zip. GitHub’s automatic source archives cannot be uploaded.
- **Build failed** · In **Admin → Extensions**, open **View build logs**. Fix the first reported error before selecting **Retry build**. See [Calagopus troubleshooting](https://calagopus.com/docs/panel/extensions/installing-extensions#troubleshooting).
- **Frontend missing** · Wait for compilation and restart, then reload the panel. For standalone installs, confirm the service runs the newly built executable. Custom egg navigation must include the `/modpacks` route.
- **Catalog unavailable** · Check the hosting policy and provider settings. Test Modrinth first. Only CurseForge needs a key.

Before using a real server, try an install and restore on a disposable server. Only install code you trust. Back up worlds separately. Undo restores managed files and leaves worlds, Java and loader settings in place.

### Remove or roll back

Wait for jobs to finish, clear any `MODPACKS_DAILY` schedule and resolve pending recovery records before removing the extension. Back up the panel, database and server files. On Docker heavy, remove the extension through **Admin → Extensions**, rebuild and restart if prompted. On a standalone installation, restore your previous executable and environment, then restart. Verify the panel starts and other extensions still load. Leave game files, worlds and backups intact.

## Install one mod

1. Open **Modpacks** on your Minecraft server and select **CurseForge** or **Modrinth** under **Download source**, then **+ Install a mod**. The checkmark shows the active source. Switching sources keeps your search and clears your selected version. **Browse modpacks** is for complete packs.
2. For a server with no tracked release, enter the Minecraft version and select its existing loader. Check both in the startup log first. The installer uses your selection for compatibility checks and does not install a loader. A tracked release supplies its own settings.
3. Search for a mod, choose **Choose version**, then **Review install**. Check the filenames and required dependencies. Only install trusted server-compatible mods.
4. Back up the server and stop Minecraft. Confirm the review and choose **Install mod from CurseForge** or **Install mod from Modrinth**. Check startup in Console. Players may also need the mod on their clients.
5. To reverse the change, stop the server and open **Mods → Undo mod changes**. This restores the previous mods and configuration folders. Worlds are excluded.

The first standalone installation saves the selected Minecraft version and loader in the local installation record. Undoing that first change restores the original untracked state. Existing files in a flat mods directory are copied and verified. Nested folders or links inside /mods block installation. You need room for a second copy of /mods and /config. Administrators can disable individual mod installation in Configure.

## Catalog and server management

- **Modpacks → CurseForge** shows pack art and screenshots from CurseForge. Search by name, filter by Minecraft version, loader or category, sort results and switch between cards and rows. Open a pack to see screenshots, linked server releases and release notes. Use **Stable only** to hide beta and alpha builds.
- **Saved** separates CurseForge and Modrinth bookmarks in this browser. Use the bookmark on a catalog card and choose the provider in Saved. The browser retains project IDs and fetches current cards on opening Saved. Existing local card bookmarks migrate when you open the manager.
- **Overview** opens first for a managed pack. See the current version and loader, player instructions, pack updates and individual mod updates. Unmanaged servers also open Overview and can install mods without a pack.
- **Mods** lists installed JARs. Search, sort, add, update, enable or disable mods here.
- **Runtime** handles Java, loader setup and startup checks.
- **Backups** separates pack and mod backups, with a link to world backups. Choose the relevant backup type before restoring or cleaning up.
- **History** lists recent changes and their outcomes. Update suggestions use newer stable file IDs on the latest page matching the tracked Minecraft and loader tags. They cannot check that your actual Java runtime, world or custom mods are compatible.
- **Configure** lets an administrator check the CurseForge connection and managed folders. The default catalog order is a local browser preference.

## CurseForge API key

Open **Admin → Extensions → CurseForge Modpacks → Configure** over HTTPS as an unrestricted administrator. Paste your own key and choose **Verify and save**. Verification makes a small Minecraft search against CurseForge. Failed verification leaves the current key in place. The panel encrypts the saved key using its existing encryption key. The form never loads an existing secret.

The setting applies to every server, including scheduled checks. **Remove panel key** falls back to the host’s CURSEFORGE_API_KEY. Without either key, CurseForge requests are unavailable. Modrinth remains independent. Preserve the panel encryption key with your secure backups.

## Hosting policy

Under **Configure → Hosting policy**, unrestricted administrators can enable each catalog, individual mod installs from enabled catalogs, local .mrpack imports and administrator-only access. Select **Save policy** to apply the settings panel-wide. Existing installations keep their defaults on upgrade. MODPACKS_ADMIN_ONLY on the host takes precedence.

Disabling a provider blocks new searches and installs and pauses its scheduled updates. Existing jobs can finish. Restore and recovery remain available to authorized users. Local imports need Modrinth for dependency checks. Disabling individual installs still allows managing JARs already on disk. These controls apply within this extension only.

## Installing releases without server archives

In **Versions**, select a release under **Releases without a server ZIP** and choose **Inspect manifest**. The panel checks the archive checksum and reads manifest.json in memory. It reports Minecraft and loader versions, required and optional file counts, and download metadata issues. No server files change. This check does not download each dependency, identify client-only mods or guarantee a successful server boot.

Inspection supports directly downloadable Minecraft manifest v1 ZIPs up to 32 MiB, 5,000 archive entries, a 1 MiB manifest and 1,000 listed files. When the report offers **Review manifest install**, check the loader, back up the world, stop the server and confirm **Install from manifest**. To switch releases inspect the desired version again. Scheduled updates only select publisher server ZIPs.

The panel checks the approved manifest and dependency list again, fetches required JARs from approved CurseForge hosts, checks sizes and SHA-1 hashes and stages managed overrides. Inspection excludes optional entries, Minecraft texture packs and client files without a corresponding server tag. **Blocking issues** lists unavailable files, missing or excluded requirements and declared incompatibilities. **Excluded files** explains each omission. **Download report** saves a text summary without the panel key or download URLs.

Dependency checks use CurseForge project IDs. They cannot establish version compatibility or recognize every embedded dependency. An incomplete or inaccurate declaration may block a pack. Choose another release or the publisher’s server archive in that case.

During staging, the panel checks loader-specific metadata for Fabric, Quilt and Forge. Only a top-level clientSideOnly flag in Forge mods.toml triggers Forge exclusion. NeoForge relies on catalog metadata. If a retained JAR depends on a filtered mod the installation stops. The downloaded report covers pre-install checks only. Check startup and test with a client.

Missing required downloads, required non-JAR files, embedded mods, unsafe paths or failed verification block installation. No third-party download restrictions are bypassed. Limits are 128 MiB per JAR, 64 MiB of overrides, 1,500 managed files and 4 GiB total before client filtering. Failed staging may leave a .cf-stage directory named in the error. Inspect it in Files once the job has ended.

## Using the Modpacks tab

1. Use a test Minecraft server with an egg matching the required loader. If you still need to install the loader, leave automatic startup verification off until you finish runtime setup. By default the owner or an unrestricted administrator can install packs. The extension checks file permissions and the egg name. Supported egg names contain Minecraft, Forge, Fabric, Quilt or Modrinth.
2. Search by name and choose **Versions**. Releases show their game and loader tags. Releases with a linked server pack are listed separately from manifest downloads. Check the project page for required runtime versions, extra setup and publisher instructions. The extension rejects unavailable downloads, client-only packs and installer-only archives.
3. Back up the world separately. Stop the server, pause scheduled starts and avoid file edits until completion. Allow room for the ZIP, extracted files and retained folders. Choose **Install** and review the confirmation.
4. For linked server ZIPs, the panel resolves the publisher download, asks Wings to fetch it and compares the CurseForge SHA-1 checksum before extraction. A supported ZIP has a mods folder containing JARs at its root or under one wrapper directory. No installer scripts are run. A matching checksum does not establish that third-party code is safe.
5. After completion, review logs at first start. Use **Check for updates** to refresh the available releases, then **Review update** or **All versions**. The latest listed release can be a beta or alpha. Check tags before switching. Each server tracks one installation in .brainafk-pack.json. Existing Pelican installs are untracked until explicitly replaced.

## Player setup and world safety

Open **Overview → Player setup** to see the tracked release and its published Minecraft and loader requirements. For a catalog installation, use **Copy release link** to share the exact release page. The CurseForge link uses the client file ID. The Modrinth link uses the version ID. Imported local files have no verified provider identity. Compare the running versions in Console against the pack instructions. Some server optimization packs accept vanilla clients, while other packs need matching client mods.

Before changing packs, save the game, stop the server and take a separate world backup. Review any game or loader mismatch warning carefully. The extension restores managed pack folders only. It does not downgrade a world that has already been opened in a newer Minecraft version. If a new pack changes world data incompatibly, restore the corresponding independent world backup before opening that world with older mods.

## Runtime and startup checks

Open **Runtime** with a tracked release installed. For a single Minecraft release, the extension reads Mojang's version manifest and suggests a Java image from the current egg. Check the pack requirements before applying the image. Minecraft's Java major version is a baseline. It does not account for individual mod requirements.

Use **Set up runtime** to review the selected loader and Java image together. The panel keeps the current matching image, otherwise it proposes a matching image from the egg. It infers Java from labels and tags. It does not inspect the JVM inside a container. Conflicting versions or missing image choices may require manual setup. **Apply runtime** checks power and startup settings again before proceeding. It leaves the server offline. If setup fails after changing Java, check the image in Startup before retrying.

On a Fabric egg with an editable SERVER_JARFILE and a startup command that uses it, the installer can download a [Fabric server launcher](https://fabricmc.net/use/server/). It selects the requested Fabric loader or the current stable version and a stable installer, checks the Wings SHA-256 fingerprint against the downloaded bytes and switches the startup variable. The previous JAR remains on disk. Use **Restore previous JAR** before leaving the Runtime tab to switch back. This leaves the selected Java image unchanged. After leaving, select the previous JAR manually in Startup. A folder restore does not switch the Java image or loader. The extension never accepts the Minecraft EULA.

### Forge, NeoForge and Quilt

Stop the server, take a full backup and choose the matching Java image. Runtime supports one unambiguous game version and loader, Java 17 or 21, and numeric loader versions. Use the Forge Minecraft or NeoForge egg with `@unix_args.txt`, or Quilt with `SERVER_JARFILE` set to `server.jar`. NeoForge starts at Minecraft 1.20.2. Check the suggested version against the pack author's instructions. An imported .mrpack can pin the exact loader. Without a pin, the extension tries recommended then latest Forge, or the highest stable numeric NeoForge or Quilt version. Use manual setup if the pack needs a different version or a custom script.

With startup.update and settings.install, confirm the installation and follow the Wings installation logs. The panel resolves the selection again. Wings uses the Pelican Eggs Java installer image and checks the official installer SHA-256 before running it. The installer stages fresh files, leaves the server offline and does not run pack scripts. Wait for completion and refresh the page before starting. The original egg and version variables remain unchanged. A later standard egg reinstall can replace this runtime.

The recovery path in the install log ends in `.loader-XXXXXXXX/previous`. Keep enough space for old and new libraries. To revert, stop the server and move the new runtime files aside, then move the previous files back to the server root. Forge and NeoForge replace libraries and unix_args.txt. Quilt replaces libraries, minecraft.jar, server.jar and quilt-server-launcher.properties. A forced interruption during the file moves can require manual recovery. Use your full backup if uncertain.

**Start and verify** starts the selected server, waits for the running state and a Minecraft Done line in the current container console, and requires another 12 seconds online. It leaves the server running. The standalone check does not restore anything. The optional check during installation also rolls back the managed folders if the process is observed starting and then remains offline for four consecutive checks. An intentional stop during verification can therefore trigger rollback. A timeout, unavailable Wings or an unobserved start requires manual inspection. Do not edit files, issue power commands or restart the panel during this period. Check world compatibility before starting after a rollback.

**Mods** can disable a JAR by adding .disabled to its name and enable it by removing that suffix while the server is offline. A matching destination blocks the operation. Check dependencies before using this. **Pack backups → Inspect** compares the names of installed and saved JARs, including disabled files. It does not compare their contents.

## Modrinth catalog

Use **Modpacks → Modrinth** to search by name and Minecraft version, filter by loader, or sort by relevance, downloads, update date or publication date. Results include projects that declare required or optional server support. Open a project to inspect a release. Only primary .mrpack archives up to 64 MiB are shown. The panel contacts api.modrinth.com and cdn.modrinth.com. Browsers fetch project artwork directly from the provider.

Review the game, loader, server file count, skipped entries, staged size and folders. Stop the server, take a full backup and confirm only if you trust the project. The panel checks the project and release IDs and the official archive SHA-512, then compares the installation fingerprint to the preview before staging. This fingerprint includes the archive SHA-256 and any server-side exclusions. For direct installs, the panel checks the Modrinth projects for remote mod JARs in batches of 50. It skips JARs explicitly marked unsupported on servers and lists conflicts in the preview. This check does not inspect embedded files or local uploads. A project can still have version-specific incompatibilities. Both direct installs and local imports use the same file checks and folder recovery. Configure the runtime before using **Start and verify**.

For direct installs, **Overview → Check for updates** compares publication times and suggests a newer stable release matching both Minecraft and the loader. **All versions** allows manual selection. Every install replaces the managed folders, including local edits. Use **Restore previous** to revert the folder set and tracked release. World data and runtime settings require separate backups. Uploaded archives have no verified project identity and still require manual updates.

## Imports and individual mods

Use **Modpacks → Import .mrpack** to upload an archive or select one already at the server root. Import is a server-side subset of the [Modrinth archive format](https://support.modrinth.com/en/articles/8802351-modrinth-modpack-format-mrpack). It requires one loader, a format 1 Minecraft index and at least one direct server mod JAR. Server overrides take priority over shared overrides. The importer skips client-only and optional downloads, client overrides and files outside managed folders. Unsupported paths or required downloads outside the Modrinth CDN block the import. Downloads are checked against the manifest SHA-512. Inspect the source and licensing of every archive. Uploads stay in Files. Import the new archive to change releases.

Limits include a 64 MiB archive, a 2 MiB index, 64 MiB of expanded overrides, 128 MiB per remote file, 1,500 managed files, 999 direct mod JARs and 4 GiB total staged content. The panel downloads dependencies and forwards them to Wings. Account for bandwidth on both hosts. Server scripts and custom launchers outside the managed folders are not applied. The Runtime tab respects an imported Fabric loader version when available.

**Overview** and **Mods** automatically check both enabled catalogs when individual mods are enabled. This sends numeric fingerprints to CurseForge and SHA-1 file hashes to Modrinth, including disabled JARs. An orange or green badge means that catalog lists the file. Both badges mean the same file matches both catalogs. **Installed from** is the provider recorded by the extension for that file content. New individual downloads, CurseForge manifest downloads and remote Modrinth pack JARs carry this record. Existing files, embedded overrides, manual uploads and publisher ZIPs may have no record. The record is stored in the server’s editable pack metadata.

In **Mods**, filter by provider, **Both** or **Unmatched**. Provider filters include shared matches. Use **Rescan sources** to refresh matches after manual changes. If a lookup fails, the other catalog still shows its matches and the panel flags the incomplete scan.

**Mods → Project links** lets a server owner or unrestricted administrator confirm a project migration that automatic detection cannot verify. When a failed job reports both project IDs, **Link these projects** opens the form with both IDs filled in.

1. Choose the original and replacement providers independently. Select an installed JAR or enter the original project ID. Modrinth project IDs are case-sensitive. Enter the replacement project ID and choose **Preview link**.
2. Open both project pages. Verify the authors and release history before trusting the replacement. The panel checks for a stable downloadable build matching this server’s game and loader.
3. Confirm and choose **Save link**. Future update scans follow the replacement provider and ID, even when both catalogs recognize the installed JAR. Dependencies on the previous ID can use the replacement. Existing compatibility, conflict, checksum and version pin checks still apply.
4. To reverse the mapping, choose **Unlink → Remove link** and scan again. Saving or removing a link leaves the installed files unchanged.

Links are stored in panel settings for the server and its current owner. They apply only to the recorded Minecraft version and loader. Other profiles appear as inactive. Up to 32 links can be stored per server and owner. Each project can participate in one link per profile. A file restore does not remove a saved link.

**Mods → Check mod updates** checks both enabled catalogs concurrently, regardless of the download source selected in the header. Search by installed or recommended JAR name. Each active mod has one recommendation, or appears under the lists for no newer release and unmatched files. Disabled mods are excluded. A failed catalog is flagged and can be retried.

The panel compares the stable builds returned for the tracked Minecraft version and loader by publication date. Version labels and file IDs are provider-specific. Identical SHA-1 matches appear once and prefer the recorded source when available. If neither source is recorded, CurseForge wins ties. Select up to 20 updates across the enabled catalogs. **Review combined updates** shows each download source, replacement and required dependency. Check the changes and choose **Apply combined updates** with Minecraft offline. The panel prepares both catalogs together, verifies the downloaded JARs and checks the staged files for duplicate projects, declared conflicts and required dependencies. Matching dependency downloads are staged once. If either provider fails during preparation, the active folders stay in place. A successful batch has one mods and configuration backup. **Undo mod changes** restores the entire batch, including configuration changes since the backup. World data is outside this backup. The installed pack remains linked to its original provider.

Modrinth works without a CurseForge key. When you check for updates or review and apply individual Modrinth changes, the panel sends SHA-1 hashes of active and disabled JARs to Modrinth for identification. It verifies downloaded JARs against published SHA-512 hashes. A mod distributed on both sites may only be recognized on one. Check unknown files for duplicates before proceeding.

CurseForge mode asks Wings for CurseForge fingerprints and SHA-1 hashes. CurseForge receives the numeric fingerprints of active and disabled JARs. The panel cross-checks exact matches against their SHA-1 values. Unmatched JARs stay in place. Disabled mods are never automatically enabled. Duplicate project matches must be resolved first.

Choose up to 20 newer stable releases indexed for the tracked game and loader, or use **Install a mod** to select a single file. Review the replacements, new dependencies and download sizes. Required projects are resolved recursively using the latest compatible indexed stable releases, with a maximum of six rounds and 32 total changes. Known incompatible project pairs involving a change block approval. Dependency version ranges, unidentified files and unreported incompatibilities still require manual review.

Stop Minecraft and pause other file operations. The installer checks the reviewed plan again, verifies downloads, copies unchanged files and compares the staged directory before activating it. The /mods folder must be a flat directory with up to 1,000 regular files of at most 256 MiB each. A failed job can leave a .cf-mod-config-stage- folder. Inspect it in Files after the job finishes.

**Undo mod changes** restores the previous /mods folder, /config folder and pack record together. This also reverses later JAR edits, toggles and settings changes. If /config did not exist before the update, Undo moves the newly generated folder aside. The displaced files stay in the .cf-mod-config-backup- folder shown on completion. Backups created in 0.20.0 still restore only mods and the pack record from .cf-mod-backup- folders.

Allow space for another copy of both folders. Keep backups private because settings may contain credentials. The extension compares SHA-256 hashes for config files and checks the directory layout, including empty directories. If the saved config differs, Undo stops. Check the backup in Files before retrying. The config limit is 256 MiB across 4,096 files and 256 directories including the root, with at most 1,000 entries per directory. Links and virtual entries are rejected. Avoid simultaneous edits while staging or restoring.

Worlds, /defaultconfigs and files outside /mods and /config are excluded from mod rollback except for the pack record. Keep an independent server backup. Pack installations may still replace custom mods.

## Update controls

On an update within the same CurseForge project, **Keep local config files** accepts up to 16 supported top-level files from the first page of /config. Each must exist as a regular file of at most 1 MiB in both versions. The updater copies the entire file into staging. It does not merge new keys, so review compatibility and make a separate backup. Missing files stop activation.

The panel service reads optional environment settings at startup. **Configure** shows the effective access setting and scheduled rule count.

- Set `MODPACKS_ADMIN_ONLY=true` to restrict the extension to unrestricted administrators. The default allows eligible owners and unrestricted administrators.
- Leave `MODPACKS_DAILY` unset for manual updates. For an explicitly opted-in test server, the format is a JSON array. Replace both UUIDs and verify the project before using this example.

```json
[{"server":"SERVER_UUID","owner":"OWNER_UUID","project":514792,"game":"1.21.1","loader":"Fabric","preserve":[]}]
```

Use a **number** for a CurseForge project or a **quoted ID** for a Modrinth project. For example, a single Modrinth rule looks like this.

```json
[{"server":"SERVER_UUID","owner":"OWNER_UUID","project":"2wkV8mHp","game":"1.21.1","loader":"Fabric","preserve":[]}]
```

Only use schedules for publishers you trust to supply executable server code. Modrinth updates require a direct catalog install and a current release still listed by the provider. The scheduler checks publication dates against the provider's records, ignores beta and alpha versions and checks the new archive's game and exact loader requirement before staging. A change to the requested loader version requires manual review. The scheduler does not establish which loader is actually running. The same config preservation checks apply to both catalogs.

The primary panel checks once per day at 04:00 UTC by default. To choose another maintenance window set `MODPACKS_DAILY_TIME` to a zero-padded 24-hour UTC time such as `22:30` and restart the panel. Invalid times disable scheduling. Verify the effective time in Configure and on the managed server. There is no catch-up run for a missed window. A rule pins the owner, server, project, game and loader. For CurseForge the newest higher stable file ID on the first release page with matching tags is eligible. Running, suspended, transferring, busy and recovery-pending servers are skipped. The task never stops or starts servers, changes the runtime or accepts an EULA. It uses the same staging and rollback mechanism as manual installation. It does not verify a boot. Monitor panel logs and disk space. Updates can remove custom files. A malformed rule disables the entire schedule. Disable a rule before a transfer or manual downgrade.

## Files and recovery

The managed set is mods, config, defaultconfigs, kubejs, scripts, global_packs, openloader, patchouli_books, packmenu and resources. A change moves the entire previous set, including custom edits, to .cf-backup-<uuid>. Missing folders in the new ZIP stay absent. Only these folders and the receipt are activated. Root files such as server.properties, server JARs, startup scripts and EULA are left alone. Standard world directories stay in place. Do not use this on a server with world data inside a managed folder. Additional files outside the managed set in a ZIP are discarded with staging.

**Restore previous** swaps back the last retained set referenced by the installation record. Restoring the first installation can return to an untracked state with no mods. **Backups → Pack backups → Inspect** shows the version and managed folders in a snapshot. Restore a tracked snapshot by selecting **Restore snapshot**. The operation consumes the source folders, preserves the displaced set in a new snapshot and restores the old installation record including its original backup link. Empty directories may remain. Old copies count against disk quota. **Move to Trash** uses Wings Trash only if retention is enabled. The currently linked rollback directory is protected. Trash expires according to server settings.

### Clean up old mod backups

Open **Backups → Mod backups** while Minecraft is stopped. Use **Files** to inspect the folder before choosing **Move to Trash**. Match the folder ID in the confirmation, then confirm only if the copy is no longer needed. A folder can be empty after Undo. The list includes both legacy mods-only copies and newer copies with settings.

The active Undo target is marked **Used by Undo**. At cleanup time the panel also reads saved installation records. If a saved pack or another mod backup points to the chosen mod backup, cleanup stops. Keep that folder while you need the linked installation. Missing or malformed records, unexpected top-level files and unsafe folders can block cleanup. Stop concurrent file operations and inspect the folders in Files. Staging directories are excluded.

Wings Trash must be enabled. Space may remain occupied until Trash expires. Recover a mistaken move from the server’s Files trash before expiry or automatic cleanup. The extension never empties Trash.

### Recovery after interruption

Run one panel process and keep its working directory persistent, writable and private to the panel account. This directory must support hard links. Before the first activation move the extension writes a per-server recovery record named `.brainafk-swap-<server UUID>.json`. On failure the server must be offline for recovery. The panel compares managed path names and types in the root, incoming directory and rollback directory with each possible step of the saved plan. It only reverses a recognized sequence. It cannot detect edits inside those folders.

After a restart an outstanding record blocks further pack changes. Stop schedules, the game and all file edits. Open **Modpacks → Recover previous files**. Check server files and leftover staging directories before starting. If recovery refuses a changed layout, retain the record and all three directories and have an administrator inspect them. Never delete the record just to unlock the server.

Download progress and task locks are in memory. Downloads interrupted before activation can leave staging files and do not resume. Check for running Wings operations before manually cleaning these up. Server power and manual file edits are not locked by this extension. The manager declines incomplete directory listings and listings over 1,000 entries. Keep independent world backups. Restoring pack folders does not undo world changes or roll back Java, loader or Minecraft versions.
