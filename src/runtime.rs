#[path = "loader.rs"]
pub mod loader;
use super::*;
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::time::{Instant, sleep};

fn version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 32
        && v.split('.')
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}
fn http() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()?)
}
async fn metadata(client: &reqwest::Client, url: &str) -> Result<Value> {
    Ok(client
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}
fn stable(rows: &Value) -> Result<&str> {
    rows.as_array()
        .context("Invalid Fabric metadata")?
        .iter()
        .map(|v| v.get("loader").unwrap_or(v))
        .find(|v| v["stable"] == true)
        .and_then(|v| v["version"].as_str())
        .filter(|v| version(v))
        .context("Stable Fabric version unavailable.")
}
pub async fn plan(receipt: &Value) -> Result<Value> {
    let tags = receipt["tags"]
        .as_array()
        .context("Install a tracked release first.")?;
    let games: Vec<_> = tags
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| version(s))
        .collect();
    ensure!(
        games.len() == 1,
        "Automatic setup requires one unambiguous Minecraft release."
    );
    let game = games[0];
    let client = http()?;
    let manifest = metadata(
        &client,
        "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
    )
    .await?;
    let url = manifest["versions"]
        .as_array()
        .context("Invalid version manifest")?
        .iter()
        .find(|v| v["type"] == "release" && v["id"] == game)
        .and_then(|v| v["url"].as_str())
        .filter(|u| u.starts_with("https://piston-meta.mojang.com/v1/packages/"))
        .context("Unknown Minecraft release.")?;
    let java = metadata(&client, url).await?["javaVersion"]["majorVersion"]
        .as_u64()
        .context("No Java version listed.")?;
    let mut result = json!({"game":game,"java":java,"project":receipt["project"],"file":receipt["file"],"pinned":receipt["required"].is_string()});
    let kinds: Vec<_> = ["Fabric", "Forge", "NeoForge", "Quilt"]
        .into_iter()
        .filter(|k| tags.iter().any(|v| v == *k))
        .collect();
    if let [kind] = kinds.as_slice() {
        result["kind"] = json!(kind);
        if *kind != "Fabric" {
            loader::resolve(&client, &mut result, receipt["required"].as_str()).await?;
            return Ok(result);
        }
        let loaders = metadata(
            &client,
            &format!("https://meta.fabricmc.net/v2/versions/loader/{game}"),
        )
        .await?;
        let installers =
            metadata(&client, "https://meta.fabricmc.net/v2/versions/installer").await?;
        let loader = if let Some(required) = receipt["required"].as_str() {
            ensure!(
                version(required)
                    && loaders.as_array().is_some_and(|list| list
                        .iter()
                        .any(|v| v["loader"]["version"] == required)),
                "Requested Fabric release unavailable."
            );
            required
        } else {
            stable(&loaders)?
        };
        result["loader"] = json!(loader);
        result["installer"] = json!(stable(&installers)?);
    }
    Ok(result)
}

async fn download(p: &Value) -> Result<Vec<u8>> {
    let game = p["game"].as_str().context("Missing game version")?;
    let loader = p["loader"].as_str().context("Expected a Fabric release.")?;
    let installer = p["installer"]
        .as_str()
        .context("Invalid installer version")?;
    ensure!(
        [game, loader, installer].into_iter().all(version),
        "Invalid version."
    );
    let mut response = http()?
        .get(format!(
            "https://meta.fabricmc.net/v2/versions/loader/{game}/{loader}/{installer}/server/jar"
        ))
        .send()
        .await?
        .error_for_status()?;
    let mut jar = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            jar.len() + chunk.len() <= 16 * 1024 * 1024,
            "Launcher exceeds size limit."
        );
        jar.extend_from_slice(&chunk);
    }
    ensure!(jar.starts_with(b"PK\x03\x04"), "Invalid launcher archive.");
    Ok(jar)
}

impl Target {
    pub async fn launcher(
        &self,
        expected: Value,
        state: &crate::GetState,
        server: &crate::GetServer,
    ) -> Result<Value> {
        self.offline().await?;
        ensure!(
            !recovery::pending(self.id)?,
            "Recover the interrupted swap first."
        );
        let p = plan(&self.receipt().await?).await?;
        ensure!(
            p == expected,
            "Runtime selection changed. Refresh before continuing."
        );
        let egg = server.egg.name.to_ascii_lowercase();
        let kind = p["kind"].as_str().context("Expected one mod loader.")?;
        let startup = server.startup.as_str();
        ensure!(
            match kind {
                "Fabric" => egg.contains("fabric") && startup.contains("SERVER_JARFILE"),
                "NeoForge" => egg == "neoforge" && startup.contains("@unix_args.txt"),
                "Forge" =>
                    matches!(egg.as_str(), "forge minecraft" | "forge")
                        && startup.contains("@unix_args.txt"),
                "Quilt" => egg == "quilt" && startup.contains("SERVER_JARFILE"),
                _ => false,
            },
            "This egg or startup command does not match the pack loader."
        );
        if kind != "Fabric" {
            let script = loader::script(&p)?;
            self.offline().await?;
            server
                .install_with_options(
                    state,
                    shared::models::server::ServerInstallOptions {
                        truncate_directory: false,
                        installation_script: Some(script),
                        start_on_completion: false,
                    },
                )
                .await?;
            return Ok(
                json!({"queued":true,"kind":kind,"loader":p["loader"],"game":p["game"],"sha256":p["digest"]}),
            );
        }
        let jar = download(&p).await?;
        let digest = hex::encode(Sha256::digest(&jar));
        let name = format!(
            "fabric-{}-{}.jar",
            p["game"].as_str().unwrap(),
            &digest[..12]
        );
        let root = self.list("/").await?;
        self.offline().await?;
        if let Some(e) = root.iter().find(|e| e.name.as_str() == name) {
            ensure!(
                e.file && !e.symlink && !e.r#virtual,
                "Unsafe launcher path."
            );
        } else {
            self.client
                .post_servers_server_files_write(
                    self.id,
                    w::client::AsyncRequestReader::new(std::io::Cursor::new(jar)),
                    &w::servers_server_files_write::post::Query {
                        file: Some(format!("/{name}").into()),
                        ..Default::default()
                    },
                )
                .await
                .map_err(|_| anyhow::anyhow!("Cannot write Fabric launcher."))?;
        }
        let hashes = self
            .client
            .get_servers_server_files_fingerprints(
                self.id,
                &w::servers_server_files_fingerprints::get::Query {
                    files: Some(vec![format!("/{name}").into()]),
                    algorithm: Some(w::Algorithm::Sha256),
                    ..Default::default()
                },
            )
            .await
            .map_err(|_| anyhow::anyhow!("Cannot verify launcher."))?;
        ensure!(
            hashes
                .fingerprints
                .first()
                .is_some_and(|(_, hash)| hash.eq_ignore_ascii_case(&digest)),
            "Launcher does not match Fabric's download. Startup unchanged."
        );
        self.offline().await?;
        Ok(json!({"filename":name,"sha256":digest}))
    }

    async fn ready_log(&self) -> Result<bool> {
        let logs = self
            .client
            .get_servers_server_logs(
                self.id,
                &w::servers_server_logs::get::Query {
                    lines: Some(500),
                    ..Default::default()
                },
            )
            .await
            .map_err(|_| anyhow::anyhow!("Cannot read console."))?;
        let mut data = Vec::new();
        logs.take(2_097_152).read_to_end(&mut data).await?;
        Ok(done(&String::from_utf8_lossy(&data)))
    }

    pub(super) async fn verify_boot(&self, backup: Option<Uuid>, old: &Value) -> Result<String> {
        self.offline().await?;
        progress(self.id, "Starting Minecraft and watching the live console");
        self.client
            .post_servers_server_power(
                self.id,
                &w::servers_server_power::post::RequestBody {
                    action: w::ServerPowerAction::Start,
                    wait_seconds: None,
                },
            )
            .await
            .map_err(|_| {
                anyhow::anyhow!(
                    "Wings did not confirm the start request. Check Console before restoring."
                )
            })?;
        let start = Instant::now();
        let mut ready = None;
        let mut offline = 0;
        let mut seen = false;
        while start.elapsed() < Duration::from_secs(300) {
            sleep(Duration::from_secs(if !seen && offline < 4 {
                1
            } else {
                4
            }))
            .await;
            let state = self.client.get_servers_server(self.id).await.map_err(|_| {
                anyhow::anyhow!("Lost contact with Wings. Check Console. No automatic restore.")
            })?;
            ensure!(
                !state.is_suspended,
                "Server suspended. No automatic restore."
            );
            if matches!(state.state, w::ServerState::Offline) {
                ready = None;
                offline += 1;
                if seen && offline >= 4 {
                    if let Some(id) = backup {
                        ensure!(
                            self.receipt().await?["backup"] == json!(id)
                                && self.snapshot(id).await?["installed"] == *old,
                            "Backup changed. Inspect Files before restoring."
                        );
                        let failed = Uuid::new_v4();
                        self.swap(&format!(".cf-backup-{id}"), failed).await?;
                        bail!(
                            "Startup stopped early. Previous pack folders restored. World unchanged by rollback. Failed files retained in .cf-backup-{failed}."
                        )
                    }
                    bail!("Server stopped before startup was verified. Check Console.");
                }
                continue;
            }
            seen = true;
            offline = 0;
            if !matches!(state.state, w::ServerState::Running) {
                ready = None;
                continue;
            }
            if ready.is_none() && self.ready_log().await? {
                ready = Some(Instant::now());
                progress(
                    self.id,
                    "Minecraft reported ready. Checking that it stays online",
                );
            }
            if ready.is_some_and(|t| t.elapsed() >= Duration::from_secs(12)) {
                return Ok("Minecraft reported Done and stayed online for 12 seconds.".into());
            }
        }
        bail!("Startup unconfirmed after five minutes. Check Console. No automatic restore.")
    }
}

fn done(log: &str) -> bool {
    log.lines().any(|line| {
        line.contains("Server thread/INFO") && line.contains("Done (") && line.contains("s)!")
    })
}
#[test]
fn validates_runtime() {
    assert!(version("1.21.1") && !version("../bad") && !version("1..2"));
    assert!(done(
        "[20:24:54] [Server thread/INFO]: Done (17.427s)! For help, type help"
    ));
    assert!(!done("[main/INFO] Done (1s)!"));
}
#[tokio::test]
#[ignore]
async fn official_launcher() -> Result<()> {
    let p = plan(&json!({"tags":["Fabric","1.21.1"],"file":1})).await?;
    assert_eq!(p["java"], 21);
    assert!(download(&p).await?.len() > 1024);
    Ok(())
}
