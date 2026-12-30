# Contributing

Use Bun for JavaScript dependencies. Run `bun test tools` from the extension checkout for the standalone frontend tests. The Rust crate and frontend share dependencies with Calagopus Panel.

## Build from a checkout

1. Clone this repository. Set `KIT` to the absolute path of your clone.
2. Follow the [standalone build guide](README.md#building-on-a-standalone-installation), starting with a separate, fresh Panel checkout. Replace the archive preparation command with `bash "$KIT/tools/prepare-standalone.sh" "$KIT"`. The helper copies source files, so edits after that step need to be copied into the build checkout.
3. Run the resync, frontend and Rust checks in the guide. The default Rust suite skips live tests. Use isolated services, disposable credentials and a test server for integration work.

## Submit changes

Explain the user-visible change and how you verified it. Include regression tests for changes to provider matching, permissions or file operations. For UI changes, include a screenshot with private details removed. For changes to install or restore, check startup after both operations and compare the restored files against a baseline.

Keep API keys, hostnames, server IDs, player data, JARs, archives and backups out of public reports and commits. For a vulnerability, use the repository's **Security → Report a vulnerability** form.
