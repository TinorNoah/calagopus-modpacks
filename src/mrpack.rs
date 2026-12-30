use super::*;
use sha2::{Digest, Sha256, Sha512};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};

const MIB: u64 = 1024 * 1024;
enum Source {
    Embedded(Vec<u8>),
    Remote {
        url: String,
        hash: String,
        size: u64,
    },
}
struct Pack {
    info: Value,
    files: BTreeMap<String, Source>,
}

pub(crate) fn permitted(path: &str) -> Result<bool> {
    ensure!(
        path.len() <= 512
            && !path.contains(['\\', ':'])
            && !path.chars().any(char::is_control)
            && path
                .split('/')
                .all(|s| !matches!(s, "" | "." | "..") && s.len() <= 255),
        "Invalid archive path."
    );
    Ok(path
        .split_once('/')
        .is_some_and(|(folder, _)| FOLDERS.contains(&folder)))
}
pub(super) async fn fetch_file(
    client: &reqwest::Client,
    url: &str,
    hash: &str,
    size: u64,
    path: &str,
) -> Result<Vec<u8>> {
    ensure!(allowed_url(url), "Invalid Modrinth download address.");
    let mut response = client.get(url).send().await?.error_for_status()?;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            (data.len() + chunk.len()) as u64 <= size,
            "Download exceeded declared size."
        );
        data.extend_from_slice(&chunk);
    }
    ensure!(
        data.len() as u64 == size && hex::encode(Sha512::digest(&data)).eq_ignore_ascii_case(&hash),
        "Size or SHA-512 mismatch for {path}."
    );
    Ok(data)
}
pub(super) fn allowed_url(url: &str) -> bool {
    url.starts_with("https://cdn.modrinth.com/data/")
        && !url.contains(['\\', '?', '#'])
        && reqwest::Url::parse(url).is_ok_and(|u| {
            u.host_str() == Some("cdn.modrinth.com") && u.path().starts_with("/data/")
        })
}
fn unpack(bytes: Vec<u8>) -> Result<Pack> {
    let id = hex::encode(Sha256::digest(&bytes));
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    ensure!(zip.len() <= 5000, "Too many archive entries.");
    let mut data = Vec::new();
    zip.by_name("modrinth.index.json")?
        .take(2 * MIB + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= 2 * MIB, "Oversized pack index.");
    let index: Value = serde_json::from_slice(&data)?;
    ensure!(
        index["game"] == "minecraft" && index["formatVersion"] == 1,
        "Expected a Minecraft .mrpack version 1."
    );
    let deps = &index["dependencies"];
    let game = deps["minecraft"]
        .as_str()
        .context("Missing Minecraft version")?;
    let name = index["name"].as_str().context("Missing pack name")?;
    let release = index["versionId"].as_str().context("Missing release")?;
    ensure!(
        name.len() <= 200 && release.len() <= 200 && game.len() <= 40,
        "Invalid pack metadata."
    );
    let loaders: Vec<_> = [
        ("fabric-loader", "Fabric"),
        ("forge", "Forge"),
        ("neoforge", "NeoForge"),
        ("quilt-loader", "Quilt"),
    ]
    .into_iter()
    .filter(|(key, _)| deps[*key].is_string())
    .collect();
    ensure!(loaders.len() == 1, "Expected one mod loader.");
    let (key, loader) = loaders[0];
    let required = deps[key].as_str().unwrap();
    ensure!(
        !required.is_empty() && required.len() < 80,
        "Invalid loader requirement."
    );
    let rows = index["files"].as_array().context("Missing files")?;
    ensure!(rows.len() <= 1500, "Too many downloads.");
    let mut skipped = 0;
    let mut files = BTreeMap::new();
    for row in rows {
        let path = row["path"].as_str().context("Missing download path")?;
        if !permitted(path)?
            || matches!(
                row["env"]["server"].as_str(),
                Some("unsupported" | "optional")
            )
        {
            skipped += 1;
            continue;
        }
        ensure!(
            row["env"]["server"].is_null() || row["env"]["server"] == "required",
            "Unknown server requirement."
        );
        let url = row["downloads"]
            .as_array()
            .and_then(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .find(|url| allowed_url(url))
            })
            .context("Only Modrinth CDN downloads are supported.")?;
        let hash = row["hashes"]["sha512"]
            .as_str()
            .context("Missing SHA-512")?;
        let size = row["fileSize"].as_u64().context("Missing file size")?;
        ensure!(
            size <= 128 * MIB && hash.len() == 128 && hash.bytes().all(|c| c.is_ascii_hexdigit()),
            "Unsupported file size or checksum."
        );
        ensure!(
            files
                .insert(
                    path.to_owned(),
                    Source::Remote {
                        url: url.into(),
                        hash: hash.into(),
                        size
                    }
                )
                .is_none(),
            "Duplicate file."
        );
    }
    let mut total = 0;
    for layer in ["overrides/", "server-overrides/"] {
        for i in 0..zip.len() {
            let mut file = zip.by_index(i)?;
            if file.is_dir() {
                continue;
            }
            let Some(path) = file.name()?.strip_prefix(layer).map(str::to_string) else {
                continue;
            };
            if !permitted(&path)? {
                skipped += 1;
                continue;
            }
            ensure!(!file.is_symlink(), "Links are not supported.");
            let mut buf = Vec::new();
            (&mut file)
                .take(64 * MIB - total + 1)
                .read_to_end(&mut buf)?;
            total += buf.len() as u64;
            ensure!(total <= 64 * MIB, "Overrides exceed 64 MiB.");
            files.insert(path, Source::Embedded(buf));
        }
    }
    let count = files
        .keys()
        .filter(|p| p.starts_with("mods/") && p.ends_with(".jar") && p.matches('/').count() == 1)
        .count();
    ensure!(
        count > 0 && count < 1000 && files.len() <= 1500,
        "Expected 1–999 server JARs and at most 1500 managed files."
    );
    let bytes: u64 = files
        .values()
        .map(|s| match s {
            Source::Embedded(data) => data.len() as u64,
            Source::Remote { size, .. } => *size,
        })
        .sum();
    ensure!(bytes <= 4096 * MIB, "Server pack exceeds 4 GiB.");
    Ok(Pack {
        info: json!({"project":"mrpack","file":id,"name":name,"version":format!("{name} · {release}"),"tags":[game,loader],"required":required,"bytes":bytes,"count":count,"skipped":skipped}),
        files,
    })
}

// Some indexes mark client-only mods as required on both sides.
async fn screen_mods(pack: &mut Pack) -> Result<()> {
    let mut mods = Vec::new();
    for (path, source) in &pack.files {
        if !path.starts_with("mods/") || !path.ends_with(".jar") || path.matches('/').count() != 1 {
            continue;
        }
        if let Source::Remote { url, size, .. } = source {
            let id = url
                .strip_prefix("https://cdn.modrinth.com/data/")
                .and_then(|p| p.split_once('/'))
                .context("Invalid CDN project path.")?
                .0;
            mods.push((id.to_owned(), path.clone(), *size));
        }
    }
    let mut excluded = Vec::new();
    for group in mods.chunks(50) {
        let ids: Vec<_> = group.iter().map(|(id, _, _)| id.as_str()).collect();
        let rows = crate::modrinth::projects(&ids).await?;
        let rows = rows.as_array().context("Missing Modrinth projects")?;
        for (id, path, size) in group {
            if rows
                .iter()
                .any(|p| p["id"] == *id && p["server_side"] == "unsupported")
            {
                pack.files.remove(path);
                excluded.push(path);
                pack.info["bytes"] = json!(pack.info["bytes"].as_u64().unwrap() - size);
            }
        }
    }
    if !excluded.is_empty() {
        let count = pack.info["count"].as_u64().unwrap() - excluded.len() as u64;
        ensure!(count > 0, "No server-compatible mod JARs remain.");
        pack.info["count"] = json!(count);
        pack.info["skipped"] =
            json!(pack.info["skipped"].as_u64().unwrap() + excluded.len() as u64);
        // Bind the approved file set to the archive even if provider metadata changes.
        pack.info["file"] = json!(hex::encode(Sha256::digest(serde_json::to_vec(&(
            &pack.info["file"],
            &excluded
        ))?)));
        pack.info["excluded"] = json!(excluded);
    }
    Ok(())
}

impl Target {
    async fn archive(&self, name: &str, url: reqwest::Url) -> Result<Pack> {
        ensure!(
            name.ends_with(".mrpack")
                && !name.contains(['/', '\\', ':'])
                && !name.chars().any(char::is_control)
                && self.list("/").await?.iter().any(|e| e.name.as_str() == name
                    && e.file
                    && !e.symlink
                    && !e.r#virtual
                    && e.size <= 64 * MIB),
            "Select a regular .mrpack file up to 64 MiB at the server root."
        );
        Self::fetch_archive(url, None).await
    }
    async fn fetch_archive(url: reqwest::Url, checksum: Option<&str>) -> Result<Pack> {
        let mut response = reqwest::Client::builder()
            .user_agent(crate::modrinth::AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(90))
            .build()?
            .get(url)
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("Archive download unavailable."))?;
        ensure!(
            response.status().is_success(),
            "Provider refused archive download ({}).",
            response.status()
        );
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| anyhow::anyhow!("Archive transfer interrupted."))?
        {
            ensure!(
                (bytes.len() + chunk.len()) as u64 <= 64 * MIB,
                "Archive exceeds 64 MiB."
            );
            bytes.extend_from_slice(&chunk);
        }
        if let Some(digest) = checksum {
            ensure!(
                hex::encode(Sha512::digest(&bytes)).eq_ignore_ascii_case(digest),
                "Modrinth archive SHA-512 mismatch."
            );
        }
        tokio::task::spawn_blocking(move || unpack(bytes)).await?
    }
    async fn remote_pack(project: &str, version: &str) -> Result<Pack> {
        let v = crate::modrinth::release(project, version).await?;
        let file = crate::modrinth::primary(&v).context("Missing primary .mrpack.")?;
        let url = file["url"]
            .as_str()
            .filter(|url| allowed_url(url))
            .context("Invalid Modrinth CDN location.")?;
        let digest = file["hashes"]["sha512"]
            .as_str()
            .context("Missing archive checksum.")?;
        let mut pack = Self::fetch_archive(url.parse()?, Some(digest)).await?;
        screen_mods(&mut pack).await?;
        pack.info["modrinth"] =
            json!({"project":project,"version":version,"published":v["date_published"]});
        Ok(pack)
    }
    pub async fn preview_remote(project: &str, version: &str) -> Result<Value> {
        Ok(Self::remote_pack(project, version).await?.info)
    }
    pub(super) async fn import_remote(
        &self,
        project: &str,
        version: &str,
        hash: &str,
        stage: &str,
        backup: Uuid,
    ) -> Result<String> {
        let pack = Self::remote_pack(project, version).await?;
        self.stage_pack(pack, hash, stage, backup).await
    }
    pub async fn preview(&self, name: &str, url: reqwest::Url) -> Result<Value> {
        Ok(self.archive(name, url).await?.info)
    }
    pub(super) async fn import(
        &self,
        name: &str,
        hash: &str,
        stage: &str,
        backup: Uuid,
        url: reqwest::Url,
    ) -> Result<String> {
        let pack = self.archive(name, url).await?;
        self.stage_pack(pack, hash, stage, backup).await
    }
    pub(super) async fn write_staged(&self, stage: &str, path: &str, data: Vec<u8>) -> Result<()> {
        self.client
            .post_servers_server_files_write(
                self.id,
                w::client::AsyncRequestReader::new(Cursor::new(data)),
                &w::servers_server_files_write::post::Query {
                    file: Some(format!("/{stage}/{path}").into()),
                    ..Default::default()
                },
            )
            .await
            .map_err(|_| anyhow::anyhow!("Could not write {path}."))?;
        Ok(())
    }
    async fn stage_pack(
        &self,
        mut pack: Pack,
        hash: &str,
        stage: &str,
        backup: Uuid,
    ) -> Result<String> {
        ensure!(pack.info["file"] == hash, "Archive changed. Inspect again.");
        self.mkdir(stage).await?;
        let client = reqwest::Client::builder()
            .user_agent(crate::modrinth::AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(90))
            .build()?;
        let total = pack.files.len();
        for (i, (path, source)) in pack.files.into_iter().enumerate() {
            progress(
                self.id,
                &format!("Staging server files · {} / {total}", i + 1),
            );
            let data = match source {
                Source::Embedded(data) => data,
                Source::Remote { url, hash, size } => {
                    let data = fetch_file(&client, &url, &hash, size, &path).await?;
                    if path.starts_with("mods/") && path.ends_with(".jar") {
                        pack.info["modSources"][mod_hash(&data)] = json!("Modrinth");
                    }
                    data
                }
            };
            self.write_staged(stage, &path, data).await?;
        }
        pack.info.as_object_mut().unwrap().remove("excluded");
        pack.info["backup"] = json!(backup);
        self.write_receipt(stage, &pack.info).await?;
        Ok(stage.into())
    }
}

#[test]
fn archive_boundaries() {
    assert!(permitted("mods/example.jar").unwrap());
    assert!(permitted("config/../world/test").is_err());
    assert!(!permitted("world/level.dat").unwrap());
    assert!(!allowed_url(
        "https://cdn.modrinth.com.example.org/data/file.jar"
    ));
    assert!(allowed_url(
        "https://cdn.modrinth.com/data/abc/versions/v/mod.jar"
    ));
}

#[test]
fn server_layer_wins_and_client_files_are_excluded() {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let index = json!({"game":"minecraft","formatVersion":1,"name":"Sample","versionId":"test",
        "dependencies":{"minecraft":"1.21.1","fabric-loader":"0.20.1"},
        "files":[{"path":"mods/client.jar","env":{"server":"unsupported"}}]});
    for (path, content) in [
        ("modrinth.index.json", index.to_string()),
        ("server-overrides/config/a.json", "server".into()),
        ("overrides/config/a.json", "general".into()),
        ("client-overrides/mods/client.jar", "client".into()),
        ("overrides/mods/example.jar", "example".into()),
        ("overrides/world/level.dat", "ignored".into()),
    ] {
        zip.start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    let pack = unpack(zip.finish().unwrap().into_inner()).unwrap();
    assert_eq!(pack.files.len(), 2);
    assert!(matches!(&pack.files["config/a.json"],Source::Embedded(v) if v==b"server"));
    assert_eq!(pack.info["count"], 1);
}

#[tokio::test]
#[ignore]
async fn live_side_conflict() -> Result<()> {
    let p = Target::preview_remote("l8jfxGur", "W1uBp1Is").await?;
    assert!(
        p["excluded"]
            .as_array()
            .unwrap()
            .iter()
            .any(|path| path.as_str().unwrap().contains("CraftPresence"))
    );
    assert_eq!(p["count"], 7);
    Ok(())
}
