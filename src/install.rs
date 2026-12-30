use crate::{catalog, progress};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use uuid::Uuid;
use wings_api::{self as w, DirectoryEntry, client::WingsClient};

#[path = "mods.rs"]
pub(crate) mod mods;
#[path = "mrpack.rs"]
pub(crate) mod mrpack;
#[path = "recovery.rs"]
pub mod recovery;
#[path = "runtime.rs"]
pub mod runtime;

pub const FOLDERS: &[&str] = &[
    "mods",
    "config",
    "defaultconfigs",
    "kubejs",
    "scripts",
    "global_packs",
    "openloader",
    "patchouli_books",
    "packmenu",
    "resources",
];
fn mod_hash(data: &[u8]) -> String {
    use sha1::Digest;
    hex::encode(sha1::Sha1::digest(data))
}
const MAX_RECEIPT: usize = 96 * 1024;
const MARK: &str = ".brainafk-pack.json";

#[derive(Clone, Copy, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupScope {
    #[default]
    Pack,
    Mods,
    ModsConfig,
}

impl BackupScope {
    fn prefix(self) -> &'static str {
        match self {
            Self::Pack => ".cf-backup-",
            Self::Mods => ".cf-mod-backup-",
            Self::ModsConfig => ".cf-mod-config-backup-",
        }
    }
}

fn backup_folder(name: &str) -> bool {
    [
        BackupScope::Pack,
        BackupScope::Mods,
        BackupScope::ModsConfig,
    ]
    .iter()
    .any(|scope| {
        name.strip_prefix(scope.prefix())
            .is_some_and(|s| s.len() == 36 && Uuid::parse_str(s).is_ok())
    })
}

fn check_mod_link(receipt: &Value, id: Uuid) -> Result<()> {
    if let Some(link) = receipt.get("modBackup") {
        let linked: Uuid =
            serde_json::from_value(link.clone()).context("Invalid mod backup reference.")?;
        ensure!(
            linked != id,
            "Keep this backup. An active or saved installation still needs it for Undo."
        );
    }
    Ok(())
}

#[test]
fn trash_targets_are_scoped_and_undo_is_protected() {
    let id = Uuid::new_v4();
    let action: crate::Action =
        serde_json::from_value(json!({"action":"trash","backup":id})).unwrap();
    assert!(matches!(
        action,
        crate::Action::Trash {
            scope: BackupScope::Pack,
            ..
        }
    ));
    assert!(
        serde_json::from_value::<crate::Action>(
            json!({"action":"trash","backup":id,"scope":"../mods"})
        )
        .is_err()
    );
    assert!(backup_folder(&format!(".cf-mod-config-backup-{id}")));
    assert!(!backup_folder(&format!(".cf-mod-config-stage-{id}")));
    assert!(check_mod_link(&json!({"modBackup":id}), id).is_err());
    assert!(check_mod_link(&json!({"modBackup":"bad"}), id).is_err());
    assert!(check_mod_link(&json!({"modBackup":Uuid::new_v4()}), id).is_ok());
}

pub struct Target {
    pub links: Vec<crate::links::Link>,
    pub cross_catalog: bool,
    pub client: WingsClient,
    pub id: Uuid,
}

fn has(entries: &[DirectoryEntry], name: &str) -> bool {
    entries.iter().any(|e| e.name.as_str() == name)
}
fn managed(name: &str) -> bool {
    name == MARK || FOLDERS.contains(&name)
}
fn check(entries: &[DirectoryEntry]) -> Result<()> {
    for e in entries.iter().filter(|e| managed(&e.name)) {
        ensure!(
            !e.symlink && !e.r#virtual && if e.name == MARK { e.file } else { e.directory },
            "Unexpected file type or link in managed paths."
        );
    }
    Ok(())
}

fn toggle_name(name: &str) -> Result<String> {
    ensure!(
        name.len() <= 255
            && !name.contains(['/', '\\', ':'])
            && !name.chars().any(char::is_control),
        "Invalid mod filename."
    );
    if name.ends_with(".jar.disabled") {
        Ok(name.strip_suffix(".disabled").unwrap().to_string())
    } else {
        ensure!(
            name.ends_with(".jar") && name.len() <= 246,
            "Expected a JAR filename."
        );
        Ok(format!("{name}.disabled"))
    }
}
#[test]
fn toggle_is_reversible() {
    assert_eq!(
        toggle_name(&toggle_name("abc.jar").unwrap()).unwrap(),
        "abc.jar"
    );
    for n in ["../bad.jar", "a\\b.jar", "x.zip", "a.jar.disabled.disabled"] {
        assert!(toggle_name(n).is_err());
    }
}

pub fn validate_preserve(names: &[String]) -> Result<()> {
    ensure!(
        names.len() <= 16
            && names.iter().all(|name| !name.starts_with('.')
                && !name.contains(['/', '\\', ':'])
                && !name.chars().any(char::is_control)
                && name.len() <= 200
                && [
                    ".toml",
                    ".cfg",
                    ".properties",
                    ".json",
                    ".json5",
                    ".yaml",
                    ".yml"
                ]
                .iter()
                .any(|s| name.ends_with(s))),
        "Choose up to 16 top-level configuration files."
    );
    Ok(())
}
#[test]
fn preserves_only_named_config_files() {
    assert!(validate_preserve(&["a.toml".into()]).is_ok());
    for s in ["../a.toml", "a.jar", ".config.json", "dir/x.yaml"] {
        assert!(validate_preserve(&[s.into()]).is_err());
    }
}
impl Target {
    pub(crate) async fn offline(&self) -> Result<()> {
        let s = self
            .client
            .get_servers_server(self.id)
            .await
            .map_err(|_| anyhow::anyhow!("Cannot read Wings power state."))?;
        ensure!(
            matches!(s.state, w::ServerState::Offline) && !s.is_suspended,
            "Stop the server before changing packs."
        );
        Ok(())
    }
    async fn list(&self, dir: &str) -> Result<Vec<DirectoryEntry>> {
        let r = self
            .client
            .get_servers_server_files_list(
                self.id,
                &w::servers_server_files_list::get::Query {
                    directory: Some(dir.into()),
                    per_page: Some(1000),
                    page: Some(1),
                    ..Default::default()
                },
            )
            .await
            .map_err(|_| anyhow::anyhow!("Cannot list server files."))?;
        ensure!(
            r.filesystem_primary && r.filesystem_writable && r.total == r.entries.len() as u64,
            "Expected a writable directory with at most 1000 entries."
        );
        Ok(r.entries)
    }
    pub async fn receipt(&self) -> Result<Value> {
        let entries = self.list("/").await?;
        self.read_at("", &entries).await
    }
    async fn check_mod_trash(&self, folder: &str, id: Uuid, configs: bool) -> Result<()> {
        let root = self.list("/").await?;
        check_mod_link(&self.read_at("", &root).await?, id)?;
        ensure!(has(&root, folder), "Backup missing. Refresh the list.");
        for entry in root.iter().filter(|e| backup_folder(&e.name)) {
            ensure!(
                entry.directory && !entry.symlink && !entry.r#virtual,
                "Unsafe backup folder. Check Files."
            );
            let dir = format!("/{}", entry.name);
            let entries = self.list(&dir).await?;
            let receipt = self.read_at(&dir, &entries).await?;
            if entry.name.as_str() == folder {
                ensure!(
                    entries.is_empty()
                        || (!receipt.is_null()
                            && has(&entries, "mods")
                            && entries
                                .iter()
                                .all(|e| matches!(e.name.as_str(), "mods" | MARK)
                                    || (configs && e.name == "config"))),
                    "Incomplete mod backup or unrelated files. Inspect it in Files."
                );
            } else {
                check_mod_link(&receipt, id)?;
            }
        }
        Ok(())
    }

    pub async fn snapshot(&self, id: Uuid) -> Result<Value> {
        let name = format!(".cf-backup-{id}");
        ensure!(
            self.list("/")
                .await?
                .iter()
                .any(|e| e.name.as_str() == name && e.directory && !e.symlink && !e.r#virtual),
            "Backup missing or unsafe."
        );
        let dir = format!("/{name}");
        let entries = self.list(&dir).await?;
        ensure!(
            entries.iter().all(|e| managed(&e.name)),
            "Snapshot contains unrelated files. Inspect it in Files."
        );
        let installed = self.read_at(&dir, &entries).await?;
        let folders: Vec<_> = FOLDERS.iter().filter(|n| has(&entries, n)).collect();
        ensure!(
            installed.is_null() || has(&entries, "mods"),
            "Incomplete pack snapshot."
        );
        Ok(json!({"installed":installed,"folders":folders}))
    }
    pub async fn compare(&self, id: Uuid) -> Result<Value> {
        let mut snapshot = self.snapshot(id).await?;
        let target = self.mod_names(&format!("/.cf-backup-{id}")).await?;
        let active = self.mod_names("").await?;
        snapshot["added"] = json!(target.difference(&active).collect::<Vec<_>>());
        snapshot["removed"] = json!(active.difference(&target).collect::<Vec<_>>());
        Ok(snapshot)
    }
    async fn mod_names(&self, base: &str) -> Result<std::collections::BTreeSet<String>> {
        let root = self.list(if base.is_empty() { "/" } else { base }).await?;
        check(&root)?;
        if !has(&root, "mods") {
            return Ok(Default::default());
        }
        Ok(self
            .list(&format!("{base}/mods"))
            .await?
            .into_iter()
            .filter(|e| {
                e.file
                    && !e.symlink
                    && !e.r#virtual
                    && (e.name.ends_with(".jar") || e.name.ends_with(".jar.disabled"))
            })
            .map(|e| e.name.to_string())
            .collect())
    }
    async fn read_at(&self, dir: &str, root: &[DirectoryEntry]) -> Result<Value> {
        check(root)?;
        if !has(root, MARK) {
            return Ok(Value::Null);
        }
        let stream = self
            .client
            .get_servers_server_files_contents(
                self.id,
                &w::servers_server_files_contents::get::Query {
                    file: Some(format!("{dir}/{MARK}").into()),
                    max_size: Some(MAX_RECEIPT as _),
                    ..Default::default()
                },
            )
            .await
            .map_err(|_| anyhow::anyhow!("Cannot open pack receipt."))?;
        let mut data = Vec::new();
        stream
            .take(MAX_RECEIPT as u64 + 1)
            .read_to_end(&mut data)
            .await?;
        ensure!(
            data.len() <= MAX_RECEIPT,
            "Installation metadata too large."
        );
        let value: Value = serde_json::from_slice(&data).context("Pack receipt is damaged.")?;
        let standalone = value["project"] == "standalone" && value["file"].is_string();
        ensure!(
            (standalone
                || (value["project"].is_u64() && value["file"].is_u64())
                || (value["project"] == "mrpack"
                    && value["file"].as_str().is_some_and(
                        |s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
                    )))
                && value["name"].is_string()
                && value["version"].is_string()
                && value[if standalone { "modBackup" } else { "backup" }]
                    .as_str()
                    .and_then(|x| Uuid::parse_str(x).ok())
                    .is_some(),
            "Invalid pack receipt."
        );
        Ok(value)
    }
    async fn mkdir(&self, name: &str) -> Result<()> {
        self.client
            .post_servers_server_files_create_directory(
                self.id,
                &w::servers_server_files_create_directory::post::RequestBody {
                    root: "/".into(),
                    name: name.into(),
                },
            )
            .await
            .map_err(|_| anyhow::anyhow!("Could not create workspace."))?;
        Ok(())
    }
    async fn move_one(&self, from: &str, to: &str) -> Result<()> {
        use w::servers_server_files_rename::put::*;
        let moved = self
            .client
            .put_servers_server_files_rename(
                self.id,
                &RequestBody {
                    root: "/".into(),
                    files: vec![RequestBodyFiles {
                        from: from.into(),
                        to: to.into(),
                    }],
                },
            )
            .await
            .map_err(|_| anyhow::anyhow!("Wings could not move a pack folder."))?;
        ensure!(moved.renamed == 1, "Incomplete move.");
        Ok(())
    }
    async fn transfer(&self, root: &str, archive: &str, pack: &catalog::Download) -> Result<()> {
        let pulled = self
            .client
            .post_servers_server_files_pull(
                self.id,
                &w::servers_server_files_pull::post::RequestBody {
                    root: root.into(),
                    url: pack.url.clone().into(),
                    file_name: Some(archive.into()),
                    use_header: false,
                    foreground: true,
                },
            )
            .await
            .map_err(|_| {
                anyhow::anyhow!("Download failed. Check Wings network access and disk space.")
            })?;
        ensure!(
            matches!(pulled, w::servers_server_files_pull::post::Response::Ok(_)),
            "Download did not complete."
        );
        progress(self.id, "Verifying the CurseForge checksum");
        let hashes = self
            .client
            .get_servers_server_files_fingerprints(
                self.id,
                &w::servers_server_files_fingerprints::get::Query {
                    files: Some(vec![format!("{root}/{archive}").into()]),
                    algorithm: Some(w::Algorithm::Sha1),
                    ..Default::default()
                },
            )
            .await
            .map_err(|_| anyhow::anyhow!("Could not verify the download."))?;
        ensure!(
            hashes
                .fingerprints
                .first()
                .is_some_and(|(_, v)| v.eq_ignore_ascii_case(&pack.hash)),
            "Checksum mismatch. Installation stopped."
        );
        Ok(())
    }
    async fn stage(
        &self,
        stage: &str,
        mut pack: catalog::Download,
        backup: Uuid,
    ) -> Result<String> {
        self.mkdir(stage).await?;
        progress(self.id, "Downloading the server ZIP");
        let root = format!("/{stage}");
        let archive = "server-pack.zip";
        self.transfer(&root, archive, &pack).await?;
        progress(self.id, "Extracting and inspecting the pack");
        let extracted = self
            .client
            .post_servers_server_files_decompress(
                self.id,
                &w::servers_server_files_decompress::post::RequestBody {
                    root: root.clone().into(),
                    file: archive.into(),
                    foreground: true,
                },
            )
            .await
            .map_err(|_| anyhow::anyhow!("Extraction failed. Check ZIP format and disk space."))?;
        ensure!(
            matches!(
                extracted,
                w::servers_server_files_decompress::post::Response::Ok(_)
            ),
            "Extraction did not finish."
        );
        let mut source = stage.to_string();
        let mut entries = self.list(&root).await?;
        if !has(&entries, "mods") {
            let dirs: Vec<_> = entries
                .iter()
                .filter(|e| e.directory && !e.symlink)
                .collect();
            ensure!(
                dirs.len() == 1,
                "A self-contained server pack with a mods folder is required."
            );
            let name = dirs[0].name.as_str();
            ensure!(
                !matches!(name, "." | ".." | "") && !name.contains(['/', '\\']),
                "Unsafe wrapper folder."
            );
            source = format!("{stage}/{name}");
            entries = self.list(&format!("/{source}")).await?;
        }
        check(&entries)?;
        ensure!(
            has(&entries, "mods") && !has(&entries, MARK),
            "Missing mods directory or reserved receipt name."
        );
        let mods = self.list(&format!("/{source}/mods")).await?;
        ensure!(
            mods.iter()
                .any(|e| !e.symlink && !e.directory && e.name.ends_with(".jar")),
            "No mod JARs found. Installer-only packs are unsupported."
        );
        if let Some(meta) = pack.receipt.as_object_mut() {
            meta.retain(|key, _| {
                matches!(
                    key.as_str(),
                    "project" | "name" | "file" | "version" | "server" | "tags"
                )
            });
        }
        pack.receipt["backup"] = json!(backup);
        self.write_receipt(&source, &pack.receipt).await?;
        Ok(source)
    }
    async fn stage_manifest(
        &self,
        project: u32,
        file: u32,
        digest: &str,
        stage: &str,
        backup: Uuid,
    ) -> Result<()> {
        ensure!(
            digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid manifest approval."
        );
        let mut plan = catalog::manifest::resolve(project, file).await?;
        ensure!(
            plan.info["blocked"].is_null() && plan.info["digest"] == digest,
            "Manifest changed or cannot be installed. Inspect again."
        );
        self.mkdir(stage).await?;
        let mut sources = json!({});
        let mut excluded = std::collections::BTreeSet::new();
        for (i, jar) in plan.jars.iter().enumerate() {
            progress(
                self.id,
                &format!("Checking CurseForge mods · {} / {}", i + 1, plan.jars.len()),
            );
            let Some(data) = jar
                .download(
                    &plan.client,
                    plan.info["receipt"]["tags"][1]
                        .as_str()
                        .context("Missing loader")?,
                )
                .await
                .with_context(|| format!("Could not verify {}", jar.name))?
            else {
                excluded.insert(jar.project);
                continue;
            };
            sources[mod_hash(&data)] = json!("CurseForge");
            self.write_staged(stage, &format!("mods/{}", jar.name), data)
                .await?;
        }
        plan.check_dependencies(&excluded)?;
        for (path, data) in plan.overrides {
            self.write_staged(stage, &path, data).await?;
        }
        let mut receipt = plan.info["receipt"].take();
        receipt["backup"] = json!(backup);
        receipt["modSources"] = sources;
        receipt["count"] = json!(plan.jars.len() - excluded.len());
        receipt["clientExcluded"] = json!(excluded.len());
        self.write_receipt(stage, &receipt).await
    }
    async fn write_receipt(&self, source: &str, receipt: &Value) -> Result<()> {
        let data = serde_json::to_vec(receipt)?;
        ensure!(
            data.len() <= MAX_RECEIPT,
            "Installation metadata too large."
        );
        self.client
            .post_servers_server_files_write(
                self.id,
                w::client::AsyncRequestReader::new(std::io::Cursor::new(data)),
                &w::servers_server_files_write::post::Query {
                    file: Some(format!("/{source}/{MARK}").into()),
                    ..Default::default()
                },
            )
            .await
            .map_err(|_| anyhow::anyhow!("Cannot save installation metadata."))?;
        Ok(())
    }
    async fn preserve(&self, source: &str, names: &[String]) -> Result<()> {
        if names.is_empty() {
            return Ok(());
        }
        let old = self.list("/config").await?;
        let new = self.list(&format!("/{source}/config")).await?;
        for name in names {
            for files in [&old, &new] {
                ensure!(
                    files.iter().any(|e| e.name.as_str() == name
                        && e.file
                        && !e.symlink
                        && !e.r#virtual
                        && e.size <= 1048576),
                    "Cannot carry over {name}. Both versions must contain a regular file up to 1 MiB."
                );
            }
            let input = self
                .client
                .get_servers_server_files_contents(
                    self.id,
                    &w::servers_server_files_contents::get::Query {
                        file: Some(format!("/config/{name}").into()),
                        max_size: Some(1048576),
                        ..Default::default()
                    },
                )
                .await
                .map_err(|_| anyhow::anyhow!("Cannot read {name}."))?;
            let mut bytes = Vec::new();
            input.take(1048577).read_to_end(&mut bytes).await?;
            ensure!(
                bytes.len() <= 1048576,
                "Configuration changed during staging."
            );
            self.client
                .post_servers_server_files_write(
                    self.id,
                    w::client::AsyncRequestReader::new(std::io::Cursor::new(bytes)),
                    &w::servers_server_files_write::post::Query {
                        file: Some(format!("/{source}/config/{name}").into()),
                        ..Default::default()
                    },
                )
                .await
                .map_err(|_| anyhow::anyhow!("Could not carry over {name}."))?;
        }
        Ok(())
    }
    async fn swap(&self, source: &str, backup: Uuid) -> Result<()> {
        let dest = recovery::destination(source, backup);
        self.mkdir(&dest).await?;
        let old = self.list("/").await?;
        let incoming = self.list(&format!("/{source}")).await?;
        check(&old)?;
        check(&incoming)?;
        if source.starts_with(".cf-mod-config-stage-") {
            ensure!(
                has(&old, "config") == has(&incoming, "config"),
                "Config folder changed before activation."
            );
        }
        if source.starts_with(".cf-mod-config-backup-") && !has(&incoming, MARK) {
            let current = self.read_at("", &old).await?;
            ensure!(
                current["project"] == "standalone"
                    && current["modBackup"].as_str()
                        == source.strip_prefix(".cf-mod-config-backup-")
                    && current["initialMods"] == self.initial_mod_hash(source).await?,
                "Original mod folder changed. Undo cancelled."
            );
        } else if source.starts_with(".cf-stage-") || source.starts_with(".cf-mod-") {
            ensure!(
                has(&incoming, "mods") && has(&incoming, MARK),
                "Staged folders changed before activation."
            );
        }
        self.offline().await?;
        progress(
            self.id,
            "Moving pack folders and retaining the previous set",
        );
        let txn = recovery::Swap::record(self.id, source, backup, &old, &incoming)?;
        for (from, to) in txn.moves() {
            if let Err(err) = self.move_one(&from, &to).await {
                self.recover()
                    .await
                    .context("Swap interrupted. Keep the server offline and use Recover.")?;
                return Err(err.context("Original files restored."));
            }
        }
        recovery::finish(self.id)
    }
    pub async fn run(
        &self,
        action: crate::Action,
        archive: Option<reqwest::Url>,
    ) -> Result<String> {
        self.offline().await?;
        if matches!(action, crate::Action::Recover) {
            return self.recover().await;
        }
        ensure!(
            !recovery::pending(self.id)?,
            "Recover the interrupted swap first."
        );
        let current = self.receipt().await?;
        let backup = Uuid::new_v4();
        let stage = if matches!(action, crate::Action::Addon { .. }) {
            format!(".cf-mod-config-stage-{backup}")
        } else {
            format!(".cf-stage-{backup}")
        };
        let source = match action {
            crate::Action::Addon {
                ref files,
                ref profile,
                ref digest,
            } => {
                self.stage_mods(files, digest, &current, profile.as_ref(), &stage, backup)
                    .await
                    .with_context(|| format!("Mod staging failed ({stage})"))?;
                stage.clone()
            }
            crate::Action::UndoMods { backup: id } => {
                ensure!(
                    current["modBackup"] == json!(id),
                    "Mod backup changed. Refresh first."
                );
                let config = current.get("modConfigHash");
                let dir = if config.is_some() {
                    format!(".cf-mod-config-backup-{id}")
                } else {
                    format!(".cf-mod-backup-{id}")
                };
                let saved = self.receipt_in(&dir).await?;
                if let Some(digest) = config {
                    ensure!(
                        digest == &self.config_tree(&dir).await?.digest()?,
                        "Config backup changed. Undo cancelled."
                    );
                }
                ensure!(
                    (current["project"] == "standalone"
                        && current["initialMods"].is_string()
                        && saved.is_null())
                        || (saved["file"] == current["file"]
                            && saved["project"] == current["project"]
                            && !self.mod_names(&dir).await?.is_empty()),
                    "Invalid mod backup."
                );
                dir
            }
            crate::Action::Modrinth {
                ref project,
                ref version,
                ref hash,
                ref preserve,
            } => {
                validate_preserve(preserve)?;
                ensure!(
                    preserve.is_empty() || current["modrinth"]["project"] == *project,
                    "Cannot preserve files across projects."
                );
                let source = self
                    .import_remote(project, version, hash, &stage, backup)
                    .await
                    .with_context(|| format!("Modrinth install failed ({stage})"))?;
                self.preserve(&source, preserve).await?;
                ensure!(
                    self.receipt().await? == current,
                    "Pack changed while staging."
                );
                source
            }
            crate::Action::Import { ref name, ref hash } => self
                .import(
                    name,
                    hash,
                    &stage,
                    backup,
                    archive.context("Missing archive authorization.")?,
                )
                .await
                .with_context(|| format!("Import failed ({stage})"))?,
            crate::Action::Toggle { ref name } => {
                let next = toggle_name(name)?;
                let entries = self.list("/mods").await?;
                ensure!(
                    entries
                        .iter()
                        .any(|e| e.file && !e.symlink && !e.r#virtual && e.name.as_str() == name)
                        && !entries.iter().any(|e| e.name.eq_ignore_ascii_case(&next)),
                    "Mod missing, unsafe or destination already exists."
                );
                self.offline().await?;
                self.move_one(&format!("mods/{name}"), &format!("mods/{next}"))
                    .await?;
                return Ok(format!("Renamed {name} to {next}."));
            }
            crate::Action::Verify => return self.verify_boot(None, &current).await,
            crate::Action::Install {
                project,
                file,
                ref preserve,
                ref manifest,
                ..
            } => {
                validate_preserve(preserve)?;
                ensure!(
                    preserve.is_empty() || current["project"] == project,
                    "Carry over configuration only within the same project."
                );
                let source = if let Some(digest) = manifest {
                    self.stage_manifest(project, file, digest, &stage, backup)
                        .await
                        .with_context(|| format!("Manifest staging failed ({stage})"))?;
                    ensure!(
                        self.receipt().await? == current,
                        "Pack changed while staging."
                    );
                    stage.clone()
                } else {
                    let pack = catalog::download(project, file).await?;
                    self.stage(&stage, pack, backup)
                        .await
                        .with_context(|| format!("Staging failed ({stage})"))?
                };
                self.preserve(&source, preserve)
                    .await
                    .with_context(|| format!("Configuration check failed ({stage})"))?;
                source
            }
            crate::Action::Recover => unreachable!(),
            crate::Action::Trash { backup: id, scope } => {
                let folder = format!("{}{id}", scope.prefix());
                if matches!(scope, BackupScope::Pack) {
                    ensure!(
                        current["backup"] != json!(id),
                        "Keep the current rollback backup."
                    );
                    self.snapshot(id).await?;
                } else {
                    self.check_mod_trash(&folder, id, matches!(scope, BackupScope::ModsConfig))
                        .await?;
                }
                self.offline().await?;
                let data = self
                    .client
                    .post_servers_server_files_trash(
                        self.id,
                        &w::servers_server_files_trash::post::RequestBody {
                            root: "/".into(),
                            files: vec![folder.into()],
                        },
                    )
                    .await
                    .map_err(|_| anyhow::anyhow!("Could not move the snapshot to Trash."))?;
                ensure!(
                    data.entries.len() == 1,
                    "Wings did not move this backup to Trash."
                );
                return Ok("Backup moved to Trash.".into());
            }
            crate::Action::Restore {
                backup: previous,
                ref file,
            } => {
                let snapshot = self.snapshot(previous).await?;
                if let Some(file) = file {
                    ensure!(
                        &snapshot["installed"]["file"] == file,
                        "Snapshot changed. Refresh backups."
                    );
                } else {
                    ensure!(
                        current["backup"] == json!(previous),
                        "The installed release changed. Refresh first."
                    );
                }
                if !snapshot["installed"].is_null() {
                    let mods = self.list(&format!("/.cf-backup-{previous}/mods")).await?;
                    ensure!(
                        mods.iter().any(|e| e.file
                            && !e.symlink
                            && !e.r#virtual
                            && e.name.ends_with(".jar")),
                        "Missing mod files. Restore cancelled."
                    )
                }
                format!(".cf-backup-{previous}")
            }
        };
        self.swap(&source, backup).await?;
        let leftover = source.starts_with(&stage)
            && self
                .client
                .post_servers_server_files_delete(
                    self.id,
                    &w::servers_server_files_delete::post::RequestBody {
                        root: "/".into(),
                        files: vec![stage.clone().into()],
                    },
                )
                .await
                .is_err();
        if matches!(action, crate::Action::Install { verify: true, .. }) {
            let result = self.verify_boot(Some(backup), &current).await?;
            return Ok(if leftover {
                format!("{result} Remove leftover {stage} in Files.")
            } else {
                result
            });
        }
        if leftover {
            return Ok(format!("Installed. Remove leftover {stage} in Files."));
        }
        Ok(format!(
            "Complete. Previous files retained in {}.",
            recovery::destination(&source, backup)
        ))
    }
}

fn plan(
    source: &str,
    dest: &str,
    old: impl Fn(&str) -> bool,
    new: impl Fn(&str) -> bool,
) -> Vec<(String, String)> {
    let names = FOLDERS.iter().copied().chain([MARK]);
    names
        .clone()
        .filter(|n| old(n))
        .map(|n| (n.into(), format!("{dest}/{n}")))
        .chain(
            names
                .filter(|n| new(n))
                .map(|n| (format!("{source}/{n}"), n.into())),
        )
        .collect()
}

#[test]
fn swap_preserves_unmanaged_files_and_replaces_stale_mods() {
    let moves = plan(
        "stage",
        "backup",
        |n| ["world", "server.properties", "mods", "scripts", "ops.json"].contains(&n),
        |n| ["world", "mods", "server.jar", MARK].contains(&n),
    );
    assert_eq!(
        moves,
        vec![
            ("mods".into(), "backup/mods".into()),
            ("scripts".into(), "backup/scripts".into()),
            ("stage/mods".into(), "mods".into()),
            (format!("stage/{MARK}"), MARK.into())
        ]
    );
}

#[cfg(test)]
#[path = "wings_test.rs"]
mod tests;
