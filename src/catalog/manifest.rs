use super::*;
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};

const MAX_ARCHIVE: usize = 32 * 1024 * 1024;
const MAX_INDEX: u64 = 1024 * 1024;

#[derive(serde::Deserialize)]
struct Entry {
    #[serde(rename = "projectID")]
    project: u32,
    #[serde(rename = "fileID")]
    file: u32,
    required: bool,
}

fn parse(
    bytes: Vec<u8>,
    expected: &str,
) -> Result<(String, Vec<String>, Vec<Entry>, BTreeMap<String, Vec<u8>>)> {
    ensure!(
        hex::encode(Sha1::digest(&bytes)).eq_ignore_ascii_case(expected),
        "Archive checksum mismatch."
    );
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    ensure!(archive.len() <= 5000, "Too many archive entries.");
    let mut raw = Vec::new();
    archive
        .by_name("manifest.json")
        .context("No CurseForge manifest in this ZIP.")?
        .take(MAX_INDEX + 1)
        .read_to_end(&mut raw)?;
    ensure!(raw.len() as u64 <= MAX_INDEX, "Manifest exceeds 1 MiB.");
    let mut data: Value = serde_json::from_slice(&raw)?;
    ensure!(
        data["manifestType"] == "minecraftModpack" && data["manifestVersion"] == 1,
        "Unsupported Minecraft manifest."
    );
    let game = data["minecraft"]["version"]
        .as_str()
        .context("Missing Minecraft version.")?
        .to_string();
    let loaders = data["minecraft"]["modLoaders"]
        .as_array()
        .context("Missing loader information.")?
        .iter()
        .filter_map(|l| l["id"].as_str().map(String::from))
        .collect();
    let entries: Vec<Entry> = serde_json::from_value(data["files"].take())?;
    ensure!(
        entries.len() <= 1000 && entries.iter().all(|e| e.file > 0 && e.project > 0),
        "Expected at most 1,000 valid manifest entries."
    );
    let prefix = format!(
        "{}/",
        data["overrides"]
            .as_str()
            .unwrap_or("overrides")
            .trim_end_matches('/')
    );
    let mut overrides = BTreeMap::new();
    let mut size = 0;
    for i in 0..archive.len() {
        let mut item = archive.by_index(i)?;
        if item.is_dir() {
            continue;
        }
        let Some(path) = item.name()?.strip_prefix(&prefix).map(str::to_owned) else {
            continue;
        };
        if !crate::install::mrpack::permitted(&path)? {
            continue;
        }
        ensure!(
            !item.is_symlink() && !path.starts_with("mods/"),
            "Embedded mods or links require a publisher server pack."
        );
        let mut buf = Vec::new();
        (&mut item)
            .take(64 * MAX_INDEX - size + 1)
            .read_to_end(&mut buf)?;
        size += buf.len() as u64;
        ensure!(
            size <= 64 * MAX_INDEX && overrides.insert(path, buf).is_none(),
            "Oversized or duplicate override."
        );
    }
    Ok((game, loaders, entries, overrides))
}

pub(crate) async fn fetch(client: &reqwest::Client, url: String, limit: usize) -> Result<Vec<u8>> {
    let mut url = reqwest::Url::parse(&url)?;
    for _ in 0..4 {
        check_host(&url)?;
        let mut res = client
            .get(url.clone())
            .send()
            .await
            .context("Archive download failed.")?;
        if res.status().is_redirection() {
            url = url.join(
                res.headers()
                    .get("location")
                    .context("Missing download location.")?
                    .to_str()?,
            )?;
            continue;
        }
        ensure!(res.status().is_success(), "CurseForge archive unavailable.");
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await? {
            ensure!(
                bytes.len() + chunk.len() <= limit,
                "Download exceeds declared size."
            );
            bytes.extend_from_slice(&chunk);
        }
        return Ok(bytes);
    }
    anyhow::bail!("Too many download redirects.")
}

async fn project_labels(ids: &[u32], labels: &mut BTreeMap<u64, Value>) -> Result<()> {
    let details = request("", &[], Some(ids)).await?;
    for project in details
        .as_array()
        .context("Invalid project lookup response.")?
    {
        if let Some(id) = project["id"].as_u64() {
            labels.insert(id,json!({"name":project["name"],"classId":project["classId"],"gameId":project["gameId"],"slug":project["slug"]}));
        }
    }
    Ok(())
}
pub(crate) fn exclusion(row: &Value, project: &Value, required: bool) -> Option<&'static str> {
    if !required {
        return Some("Optional file");
    }
    if project["gameId"] == 432 && project["classId"] == 12 {
        return Some("Client texture pack");
    }
    let tags = row["gameVersions"].as_array()?;
    let has = |label: &str| {
        tags.iter()
            .any(|tag| tag.as_str().is_some_and(|s| s.eq_ignore_ascii_case(label)))
    };
    ((has("Client") || has("Client Only")) && !has("Server") && !has("Server Only"))
        .then_some("Client-only file")
}

fn dependency_issues(
    jars: &[Jar],
    projects: &BTreeSet<u32>,
    skipped: &BTreeSet<u32>,
) -> Vec<Value> {
    let mut issues = Vec::new();
    for jar in jars {
        for id in &jar.needs {
            if !projects.contains(id) {
                let reason = if skipped.contains(id) {
                    "Required dependency excluded"
                } else {
                    "Required dependency missing"
                };
                issues.push(json!({"project":id,"reason":reason,"source":jar.name}));
            }
        }
        for id in &jar.conflicts {
            if *id != jar.project && projects.contains(id) {
                issues
                    .push(json!({"project":id,"reason":"Declared incompatible","source":jar.name}));
            }
        }
    }
    issues
}

fn issue(entry: &Entry, files: &[Value]) -> Option<Value> {
    let file = files
        .iter()
        .find(|v| v["id"] == entry.file && v["modId"] == entry.project);
    let reason = match file {
        Some(f) if f["isAvailable"] == true && f["downloadUrl"].is_string() => {
            if url_hash(f).is_ok() {
                return None;
            }
            "Unsupported host or checksum"
        }
        Some(f) if f["isAvailable"] == true => "No direct download",
        _ => "File unavailable",
    };
    Some(
        json!({"project":entry.project,"file":entry.file,"required":entry.required,"reason":reason}),
    )
}

pub struct Jar {
    pub name: String,
    url: String,
    hash: String,
    size: usize,
    pub project: u32,
    needs: Vec<u32>,
    conflicts: Vec<u32>,
}

pub(crate) fn client_only(bytes: &[u8], loader: &str) -> Result<bool> {
    let mut jar = zip::ZipArchive::new(Cursor::new(bytes)).context("Invalid dependency JAR.")?;
    let paths: &[&str] = match loader {
        "Fabric" => &["fabric.mod.json"],
        "Quilt" => &["quilt.mod.json", "fabric.mod.json"],
        "Forge" => &["META-INF/mods.toml"],
        _ => &[],
    };
    for &path in paths {
        if jar.index_for_name(path).is_none() {
            continue;
        }
        let mut data = Vec::new();
        jar.by_name(path)?
            .take(MAX_INDEX + 1)
            .read_to_end(&mut data)?;
        ensure!(data.len() <= MAX_INDEX as usize, "Oversized mod metadata.");
        if loader == "Forge" {
            let text = std::str::from_utf8(&data)?;
            if !text.contains("clientSideOnly") {
                return Ok(false);
            }
            let meta =
                toml::from_str::<toml::Table>(text).context("Unreadable Forge mod metadata.")?;
            return Ok(meta.get("clientSideOnly").and_then(toml::Value::as_bool) == Some(true));
        }
        let meta: Value = serde_json::from_slice(&data).context("Unreadable mod metadata.")?;
        return Ok(meta["environment"] == "client" || meta["minecraft"]["environment"] == "client");
    }
    Ok(false)
}

impl Jar {
    pub async fn download(
        &self,
        client: &reqwest::Client,
        loader: &str,
    ) -> Result<Option<Vec<u8>>> {
        let data = fetch(client, self.url.clone(), self.size).await?;
        ensure!(
            data.len() == self.size
                && hex::encode(Sha1::digest(&data)).eq_ignore_ascii_case(&self.hash),
            "File size or SHA-1 mismatch."
        );
        let loader = loader.to_owned();
        tokio::task::spawn_blocking(move || {
            Ok(if client_only(&data, &loader)? {
                None
            } else {
                Some(data)
            })
        })
        .await?
    }
}

pub struct Plan {
    pub info: Value,
    pub jars: Vec<Jar>,
    pub overrides: BTreeMap<String, Vec<u8>>,
    pub client: reqwest::Client,
}
impl Plan {
    pub fn check_dependencies(&self, skipped: &BTreeSet<u32>) -> Result<()> {
        ensure!(
            self.jars.iter().any(|j| !skipped.contains(&j.project)),
            "No server mods remain."
        );
        for jar in &self.jars {
            if !skipped.contains(&jar.project) {
                ensure!(
                    !jar.needs.iter().any(|p| skipped.contains(p)),
                    "{} depends on an excluded mod.",
                    jar.name
                );
            }
        }
        Ok(())
    }
}

pub async fn inspect(id: u32, file: u32) -> Result<Value> {
    Ok(resolve(id, file).await?.info)
}

pub async fn resolve(id: u32, file: u32) -> Result<Plan> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _slot = SLOTS
        .try_acquire()
        .context("Other manifests are being inspected. Try again shortly.")?;
    let pack = project(id).await?;
    let f = api(&format!("{id}/files/{file}"), &[]).await?;
    ensure!(
        f["modId"] == id && f["id"] == file && candidate(&f),
        "Select an available pack ZIP without a linked server file."
    );
    ensure!(
        f["fileLength"]
            .as_u64()
            .is_some_and(|n| n <= MAX_ARCHIVE as u64),
        "Manifest inspection supports ZIPs up to 32 MiB."
    );
    let (url, hash) = url_hash(&f)?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(25))
        .build()?;
    let bytes = fetch(&client, url, MAX_ARCHIVE).await?;
    ensure!(
        [&pack["name"], &f["displayName"]]
            .iter()
            .all(|v| v.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 512)),
        "Invalid release name."
    );
    ensure!(f["fileLength"] == bytes.len(), "Archive size mismatch.");
    let archive_hash = hash.clone();
    let (game, loaders, entries, overrides) =
        tokio::task::spawn_blocking(move || parse(bytes, &hash)).await??;
    let mut issues = vec![];
    let mut jars = vec![];
    let mut names = BTreeSet::new();
    let mut projects = BTreeSet::new();
    let mut skipped = BTreeSet::new();
    let mut exclusions = vec![];
    let mut labels = BTreeMap::new();
    let mut total = overrides.values().map(Vec::len).sum::<usize>();
    let mut signature = sha2::Sha256::new();
    signature.update(id.to_be_bytes());
    signature.update(file.to_be_bytes());
    signature.update(archive_hash);
    for batch in entries.chunks(100) {
        let ids: Vec<_> = batch.iter().map(|e| e.file).collect();
        let files = request("files", &[], Some(&ids)).await?;
        let rows = files.as_array().context("Invalid file lookup response.")?;
        let projects_in_batch: Vec<_> = batch.iter().map(|e| e.project).collect();
        project_labels(&projects_in_batch, &mut labels).await?;
        for e in batch {
            let row = rows
                .iter()
                .find(|v| v["id"] == e.file && v["modId"] == e.project)
                .unwrap_or(&Value::Null);
            let name = row["fileName"].as_str().unwrap_or_default();
            if let Some(reason) = exclusion(
                row,
                labels.get(&(e.project as u64)).unwrap_or(&Value::Null),
                e.required,
            ) {
                skipped.insert(e.project);
                exclusions.push(
                    json!({"project":e.project,"file":e.file,"reason":reason,"filename":name}),
                );
                continue;
            }
            if let Some(mut issue) = issue(e, rows) {
                issue["filename"] = json!(name);
                issues.push(issue);
                continue;
            }
            let size = row["fileLength"].as_u64().unwrap_or(0);
            if !name.ends_with(".jar")
                || name.starts_with('.')
                || name.len() > 246
                || name.contains(['/', '\\', ':'])
                || name.chars().any(char::is_control)
                || !(1..=128 * MAX_INDEX).contains(&size)
                || !names.insert(name.to_lowercase())
                || !projects.insert(e.project)
            {
                issues.push(json!({"project":e.project,"file":e.file,"required":true,"reason":"Invalid, oversized or duplicate JAR"}));
                continue;
            }
            let (url, hash) = url_hash(row)?;
            let relations = |kind: u32| -> Vec<u32> {
                row["dependencies"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|d| d["relationType"] == kind)
                    .filter_map(|d| d["modId"].as_u64().and_then(|n| u32::try_from(n).ok()))
                    .collect()
            };
            let needs = relations(3);
            let conflicts = relations(5);
            signature.update(serde_json::to_vec(&(
                e.project, e.file, name, &hash, size, &needs, &conflicts,
            ))?);
            total += size as usize;
            jars.push(Jar {
                name: name.into(),
                url,
                hash,
                size: size as usize,
                project: e.project,
                needs,
                conflicts,
            });
        }
    }
    issues.extend(dependency_issues(&jars, &projects, &skipped));
    let missing: BTreeSet<u32> = issues
        .iter()
        .filter_map(|i| i["project"].as_u64())
        .filter(|id| !labels.contains_key(id))
        .filter_map(|id| u32::try_from(id).ok())
        .take(100)
        .collect();
    if !missing.is_empty() {
        // Names are optional for dependency IDs outside the manifest.
        let _ = project_labels(&missing.into_iter().collect::<Vec<_>>(), &mut labels).await;
    }
    for item in issues.iter_mut().chain(exclusions.iter_mut()) {
        if let Some(meta) = item["project"].as_u64().and_then(|id| labels.get(&id)) {
            item["name"] = meta["name"].clone();
            if meta["gameId"] == 432 && meta["classId"] == 6 {
                item["slug"] = meta["slug"].clone();
            }
        }
    }
    let runtime = loaders
        .first()
        .and_then(|l| l.split_once('-'))
        .and_then(|(name, v)| {
            Some((
                match name {
                    "fabric" => "Fabric",
                    "forge" => "Forge",
                    "neoforge" => "NeoForge",
                    "quilt" => "Quilt",
                    _ => return None,
                },
                v,
            ))
        });
    let (loader, required) = runtime.unwrap_or_default();
    let mut plan = Plan {
        client,
        overrides,
        jars,
        info: Value::Null,
    };
    let blocked = if !issues.is_empty() {
        Some("Installation blocked. Review the affected files or choose another release.")
    } else if loaders.len() != 1
        || required.is_empty()
        || required.len() > 80
        || game.is_empty()
        || game.len() > 40
    {
        Some("A single supported mod loader is required.")
    } else if total > 4096 * 1024 * 1024usize || plan.jars.len() + plan.overrides.len() > 1500 {
        Some("Pack exceeds the 4 GiB or 1,500 file limit.")
    } else if plan.check_dependencies(&skipped).is_err() {
        Some("No eligible mods or a required dependency was excluded.")
    } else {
        None
    };
    plan.info = json!({"game":game,"loaders":loaders,"total":entries.len(),"required":entries.iter().filter(|e|e.required).count(),"issues":issues,"exclusions":exclusions,"blocked":blocked,"digest":hex::encode(signature.finalize()),"bytes":total,"count":plan.jars.len(),"overrides":plan.overrides.len(),"skipped":skipped.len(),
    "receipt":{"project":id,"file":file,"manifest":true,"skipped":exclusions.len(),"name":pack["name"],"version":f["displayName"],"tags":[game,loader],"required":required,"date":f["fileDate"]}});
    Ok(plan)
}

#[test]
fn inspection_requires_valid_archive_and_matching_files() {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        "manifest.json",
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )
    .unwrap();
    zip.write_all(br#"{"manifestType":"minecraftModpack","manifestVersion":1,"minecraft":{"version":"1.21.1","modLoaders":[{"id":"fabric-0.16"}]},"files":[{"projectID":1,"fileID":2,"required":true}]}"#).unwrap();
    for path in [
        "overrides/config/example.cfg",
        "overrides/world/level.dat",
        "overrides/server.properties",
    ] {
        zip.start_file(
            path,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(b"test").unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    let digest = hex::encode(Sha1::digest(&bytes));
    assert!(parse(bytes.clone(), "wrong").is_err());
    let (game, loaders, entries, overrides) = parse(bytes, &digest).unwrap();
    assert_eq!(overrides["config/example.cfg"], b"test");
    assert_eq!(overrides.len(), 1);
    assert_eq!(game, "1.21.1");
    assert_eq!(loaders, ["fabric-0.16"]);
    let entry = &entries[0];
    let mut f = json!({"modId":1,"id":2,"isAvailable":true,"downloadUrl":"https://edge.forgecdn.net/files/test.jar","hashes":[{"algo":1,"value":"a".repeat(40)}]});
    assert!(issue(entry, &[f.clone()]).is_none());
    f["modId"] = json!(9);
    assert!(issue(entry, &[f]).is_some());
    assert!(issue(entry, &[]).unwrap()["required"] == true);
}

#[test]
fn jar_sides_and_required_dependencies() {
    use std::io::Write;
    for (loader, path, meta, expected) in [
        (
            "Fabric",
            "fabric.mod.json",
            r#"{"environment":"client"}"#,
            true,
        ),
        ("Fabric", "fabric.mod.json", r#"{"environment":"*"}"#, false),
        (
            "Quilt",
            "quilt.mod.json",
            r#"{"minecraft":{"environment":"client"}}"#,
            true,
        ),
        ("Forge", "META-INF/mods.toml", "clientSideOnly=true", true),
        (
            "Forge",
            "META-INF/mods.toml",
            "[[dependencies.test]]\nside='CLIENT'\nclientSideOnly=true",
            false,
        ),
        (
            "Forge",
            "META-INF/mods.toml",
            "displayTest='IGNORE_SERVER_VERSION'",
            false,
        ),
        (
            "NeoForge",
            "fabric.mod.json",
            r#"{"environment":"client"}"#,
            false,
        ),
    ] {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(
            path,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(meta.as_bytes()).unwrap();
        assert_eq!(
            client_only(&zip.finish().unwrap().into_inner(), loader).unwrap(),
            expected
        );
    }
    assert!(client_only(b"invalid", "Fabric").is_err());
    let plan = Plan {
        info: Value::Null,
        overrides: BTreeMap::new(),
        client: reqwest::Client::new(),
        jars: vec![Jar {
            name: "test.jar".into(),
            url: String::new(),
            hash: String::new(),
            size: 1,
            project: 7,
            needs: vec![5],
            conflicts: vec![9],
        }],
    };
    assert!(plan.check_dependencies(&BTreeSet::from([5])).is_err());
    assert!(plan.check_dependencies(&BTreeSet::from([7])).is_err());
    assert!(plan.check_dependencies(&BTreeSet::from([3])).is_ok());
    let issues = dependency_issues(&plan.jars, &BTreeSet::from([7, 9]), &BTreeSet::new());
    assert_eq!(issues.len(), 2);
    assert_eq!(issues[0]["project"], 5);
    assert_eq!(issues[1]["project"], 9);
    assert!(dependency_issues(&plan.jars, &BTreeSet::from([5, 7]), &BTreeSet::new()).is_empty());
}

#[test]
fn client_labels_preserve_shared_files() {
    for tag in ["Client", "client only"] {
        assert!(exclusion(&json!({"gameVersions":[tag]}), &Value::Null, true).is_some());
        assert!(exclusion(&json!({"gameVersions":[tag,"Server"]}), &Value::Null, true).is_none());
    }
    assert!(exclusion(&Value::Null, &json!({"gameId":432,"classId":12}), true).is_some());
    assert!(exclusion(&Value::Null, &Value::Null, true).is_none());
}
