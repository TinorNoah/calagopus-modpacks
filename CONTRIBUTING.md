# Contributing

Use Bun for JavaScript dependencies. Run `bun test tools` from the extension checkout for the standalone frontend tests. The Rust crate and frontend share dependencies with Calagopus Panel.

## Build from a checkout

To test local changes instead of the published beta, run these commands from the extension repository root. Use a fresh workspace with the [standalone build prerequisites](README.md#install).

```bash
git clone --depth 1 --branch release-1.2.11 https://github.com/calagopus/panel.git ../panel-dev
(cd ../panel-dev && bash "$OLDPWD/tools/prepare-standalone.sh" "$OLDPWD")
bash tools/build-panel.sh ../panel-dev
```

The helper copies the extension. After edits, sync the changed files to `../panel-dev/backend-extensions/in_brainafk_modpacks` and rerun the build command. If you maintain additional extensions, include them and their frontend links in the prepared checkout before compilation. The build runs Calagopus’s registry generator and preserves only extensions included in that checkout. Use an isolated environment for testing.

Run `SQLX_OFFLINE=true cargo test -p in_brainafk_modpacks --lib` inside the prepared Panel checkout. The default suite skips live tests.

## Submit changes

Explain the user-visible change and how you verified it. Include regression tests for changes to provider matching, permissions or file operations. For UI changes, include a screenshot with private details removed. For changes to install or restore, check startup after both operations and compare the restored files against a baseline.

Keep API keys, hostnames, server IDs, player data, JARs, archives and backups out of public reports and commits. For a vulnerability, use the repository's **Security → Report a vulnerability** form.
