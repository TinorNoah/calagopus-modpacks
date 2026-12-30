pub mod manifest;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{sync::OnceLock, time::Duration};

async fn api(path: &str, params: &[(&str, &str)]) -> Result<Value> {
    request(path, params, None).await
}
pub(crate) async fn request(
    path: &str,
    params: &[(&str, &str)],
    ids: Option<&[u32]>,
) -> Result<Value> {
    let (key, _) = crate::credentials::current().await?;
    send(path, params, ids, &key).await
}

pub async fn probe(key: &str) -> Result<()> {
    let data = send(
        "search",
        &[("gameId", "432"), ("classId", "4471"), ("pageSize", "1")],
        None,
        key,
    )
    .await?;
    ensure!(data.is_array(), "Invalid CurseForge search response.");
    Ok(())
}

async fn send(
    path: &str,
    params: &[(&str, &str)],
    ids: Option<&[u32]>,
    key: &str,
) -> Result<Value> {
    ensure!(
        !key.trim().is_empty(),
        "Ask a panel administrator to set a CurseForge API key in Configure."
    );
    #[cfg(test)]
    let storage = OnceLock::new();
    #[cfg(not(test))]
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    #[cfg(not(test))]
    let storage = &CLIENT;
    let client = storage.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(18))
            .build()
            .unwrap()
    });
    let mut header = reqwest::header::HeaderValue::from_str(key.trim())
        .context("Invalid CurseForge API key format.")?;
    header.set_sensitive(true);
    let request = match ids {
        Some(ids) if path == "fingerprints" => client
            .post("https://api.curseforge.com/v1/fingerprints/432")
            .json(&json!({"fingerprints":ids})),
        Some(ids) if path == "files" => client
            .post("https://api.curseforge.com/v1/mods/files")
            .json(&json!({"fileIds":ids})),
        Some(ids) => client
            .post("https://api.curseforge.com/v1/mods")
            .json(&json!({"modIds":ids})),
        None => client
            .get(format!("https://api.curseforge.com/v1/mods/{path}"))
            .query(params),
    };
    let res = request
        .header("x-api-key", header)
        .send()
        .await
        .context("Could not reach CurseForge.")?;
    ensure!(
        res.status().is_success(),
        "CurseForge returned {}.",
        res.status()
    );
    let mut body = res
        .json::<Value>()
        .await
        .context("Invalid response from CurseForge.")?;
    ensure!(!body["data"].is_null(), "No data returned by CurseForge.");
    Ok(body["data"].take())
}

fn card(m: &Value, full: bool) -> Value {
    let images: Vec<_> = m["screenshots"]
        .as_array()
        .into_iter()
        .flatten()
        .take(if full { 12 } else { 1 })
        .map(|s| json!({"preview":s["thumbnailUrl"],"url":s["url"]}))
        .collect();
    let genres: Vec<_> = m["categories"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["classId"] == 4471)
        .map(|c| &c["name"])
        .collect();
    let latest = m["latestFiles"].as_array().and_then(|fs| {
        fs.iter()
            .filter(|v| v["isServerPack"] != true)
            .max_by_key(|v| v["id"].as_u64())
    });
    json!({"id":m["id"],"name":m["name"],"summary":m["summary"],"downloads":m["downloadCount"],
        "slug":m["slug"],"author":m["authors"][0]["name"],"logo":m["logo"]["thumbnailUrl"].as_str().filter(|s|!s.is_empty()).or_else(||m["logo"]["url"].as_str()),
        "genres":genres,"images":images,"updated":m["dateReleased"],"tags":latest.map(|v|&v["gameVersions"])})
}

pub async fn search(s: &crate::Search) -> Result<Value> {
    let query = s.q.as_deref().unwrap_or("").trim();
    let sort = s.sort.unwrap_or(2);
    ensure!(
        query.chars().count() <= 120 && s.page < 400 && matches!(sort, 1 | 2 | 3 | 4 | 6 | 11),
        "Invalid search."
    );
    let mut params = vec![
        ("gameId", "432"),
        ("classId", if s.mods { "6" } else { "4471" }),
        ("sortOrder", if sort == 4 { "asc" } else { "desc" }),
        ("searchFilter", query),
        ("pageSize", "12"),
    ];
    let offset = (s.page * 12).to_string();
    let sort = sort.to_string();
    params.extend([("index", offset.as_str()), ("sortField", sort.as_str())]);
    if let Some(game) = &s.game {
        ensure!(
            game.len() <= 24
                && game
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)),
            "Invalid Minecraft version."
        );
        params.push(("gameVersion", game));
    }
    let category = s.category.map(|n| n.to_string());
    if let Some(v) = &category {
        params.push(("categoryId", v));
    }
    let loader = s.loader.map(|n| n.to_string());
    if let Some(v) = &loader {
        ensure!(
            matches!(v.as_str(), "1" | "4" | "5" | "6"),
            "Invalid loader."
        );
        params.push(("modLoaderType", v));
    }
    let rows = api("search", &params).await?;
    Ok(Value::Array(
        rows.as_array()
            .context("Invalid search response.")?
            .iter()
            .map(|m| card(m, false))
            .collect(),
    ))
}

pub async fn bookmarks(list: &str) -> Result<Value> {
    ensure!(list.len() <= 550, "Too many saved projects.");
    let ids = list
        .split(',')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()?;
    ensure!(
        ids.len() <= 50 && !ids.contains(&0),
        "Invalid saved projects."
    );
    let rows = request("", &[], Some(&ids)).await?;
    let packs = rows.as_array().context("Invalid bookmark response.")?;
    Ok(Value::Array(
        ids.iter()
            .filter_map(|id| {
                packs
                    .iter()
                    .find(|m| m["id"] == *id && m["gameId"] == 432 && m["classId"] == 4471)
                    .map(|m| card(m, false))
            })
            .collect(),
    ))
}

async fn project(id: u32) -> Result<Value> {
    let m = api(&id.to_string(), &[]).await?;
    ensure!(
        m["gameId"] == 432 && m["classId"] == 4471 && m["id"] == id,
        "Expected a Minecraft modpack."
    );
    Ok(m)
}

fn candidate(f: &Value) -> bool {
    f["isAvailable"] == true
        && f["isServerPack"] != true
        && f["serverPackFileId"].as_u64().unwrap_or(0) == 0
        && f["fileName"]
            .as_str()
            .is_some_and(|name| name.to_ascii_lowercase().ends_with(".zip"))
        && f["downloadUrl"].is_string()
}

pub async fn releases(id: u32, page: u32) -> Result<Value> {
    ensure!(page < 200, "Invalid page.");
    let pack = project(id).await?;
    let rows = api(
        &format!("{id}/files"),
        &[("pageSize", "50"), ("index", &(page * 50).to_string())],
    )
    .await?;
    let files = rows.as_array().context("Invalid file list.")?;
    let versions:Vec<_>=files.iter().filter(|f|f["serverPackFileId"].as_u64().is_some_and(|i|i>0) && f["isAvailable"]==true).map(|f|json!({
        "id":f["id"],"version":f["displayName"],"tags":f["gameVersions"],"date":f["fileDate"],"channel":f["releaseType"],"server":f["serverPackFileId"]
    })).collect();
    let manifests:Vec<_>=files.iter().filter(|f|candidate(f)).map(|f|json!({"id":f["id"],"version":f["displayName"],"tags":f["gameVersions"],"channel":f["releaseType"],"date":f["fileDate"]})).collect();
    Ok(
        json!({"versions":versions,"manifests":manifests,"more":files.len()==50,"pack":card(&pack,true)}),
    )
}

pub struct Download {
    pub url: String,
    pub hash: String,
    pub receipt: Value,
}

fn artifact(f: &Value, id: u32, server: u64) -> Result<(String, String)> {
    ensure!(
        f["isServerPack"] == true
            && f["isAvailable"] == true
            && f["modId"] == id
            && f["id"] == server
            && f["fileName"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase()
                .ends_with(".zip"),
        "No available server ZIP for this release."
    );
    url_hash(f)
}
fn check_host(url: &reqwest::Url) -> Result<()> {
    ensure!(
        url.scheme() == "https"
            && matches!(
                url.host_str(),
                Some("edge.forgecdn.net" | "mediafilez.forgecdn.net" | "media.forgecdn.net")
            )
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none(),
        "Unexpected download host."
    );
    Ok(())
}
fn url_hash(f: &Value) -> Result<(String, String)> {
    let url = reqwest::Url::parse(
        f["downloadUrl"]
            .as_str()
            .context("The publisher does not permit a direct server download.")?,
    )?;
    check_host(&url)?;
    let hash = f["hashes"]
        .as_array()
        .and_then(|a| a.iter().find(|h| h["algo"] == 1))
        .and_then(|h| h["value"].as_str())
        .context("Missing publisher checksum.")?;
    ensure!(
        hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid publisher checksum."
    );
    Ok((url.into(), hash.to_owned()))
}

pub async fn download(id: u32, file: u32) -> Result<Download> {
    let m = project(id).await?;
    let f = api(&format!("{id}/files/{file}"), &[]).await?;
    ensure!(
        f["modId"] == id && f["id"] == file && f["isAvailable"] == true,
        "Release unavailable."
    );
    let server = f["serverPackFileId"]
        .as_u64()
        .context("This release has no linked server pack.")?;
    let s = api(&format!("{id}/files/{server}"), &[]).await?;
    let (url, hash) = artifact(&s, id, server)?;
    Ok(Download {
        url,
        hash,
        receipt: json!({"project":id,"name":m["name"],"file":file,"version":f["displayName"],"server":server,"tags":f["gameVersions"],"date":f["fileDate"],"bytes":s["fileLength"],"filename":s["fileName"]}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn server_only() {
        let mut f = json!({"id":2,"modId":1,"isServerPack":true,"isAvailable":true,"fileName":"file.zip","downloadUrl":"https://edge.forgecdn.net/file.zip","hashes":[{"algo":1,"value":"a".repeat(40)}]});
        assert!(artifact(&f, 1, 2).is_ok());
        assert!(artifact(&f, 2, 2).is_err());
        f["downloadUrl"] = json!("https://edge.forgecdn.net.example.com/file.zip");
        assert!(artifact(&f, 1, 2).is_err());
        f["downloadUrl"] = Value::Null;
        assert!(artifact(&f, 1, 2).is_err());
    }
    #[tokio::test]
    #[ignore]
    async fn live() {
        let saved = bookmarks("925200,514792").await.unwrap();
        assert_eq!(saved[0]["id"], 925200);
        assert_eq!(saved[1]["id"], 514792);
        let found = search(&crate::Search {
            q: Some("ATM10".into()),
            ..Default::default()
        })
        .await
        .unwrap();
        assert!(found.as_array().unwrap().iter().any(|m| m["id"] == 925200));
        let versions = releases(925200, 0).await.unwrap();
        let file = versions["versions"][0]["id"].as_u64().unwrap() as u32;
        let p = download(925200, file).await.unwrap();
        assert!(p.receipt["bytes"].as_u64().unwrap() > 0);
        assert!(versions["pack"]["images"].as_array().unwrap().len() > 0);
        let filtered = search(&crate::Search {
            q: Some("Truly Essentials".into()),
            game: Some("1.21.1".into()),
            loader: Some(4),
            sort: Some(6),
            ..Default::default()
        })
        .await
        .unwrap();
        assert!(
            filtered
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["id"] == 514792)
        );
    }
}

/// Opt-in compatibility screen. No ZIP download or server changes.
#[tokio::test]
#[ignore]
async fn screen_popular_releases() -> Result<()> {
    let mut checked = std::collections::HashSet::new();
    let mut available = 0;
    for page in 0..3 {
        let packs = search(&crate::Search {
            page,
            sort: Some(2),
            ..Default::default()
        })
        .await?;
        for pack in packs.as_array().context("Invalid search response.")? {
            let id = pack["id"].as_u64().context("Missing project ID.")? as u32;
            if checked.len() >= 20 {
                break;
            }
            if !checked.insert(id) {
                continue;
            }
            let releases = releases(id, 0).await?;
            let Some(file) = releases["versions"][0]["id"].as_u64() else {
                println!("Project {id}: no linked ZIP on first page");
                continue;
            };
            match download(id, file as u32).await {
                Ok(artifact) => {
                    assert_eq!(artifact.receipt["project"], id);
                    assert_eq!(artifact.receipt["file"], file);
                    assert!(artifact.receipt["bytes"].as_u64().unwrap_or_default() > 0);
                    available += 1;
                }
                Err(e) if e.to_string().contains("CurseForge returned") => return Err(e),
                Err(e) => println!("Project {id}: {e}"),
            }
            if checked.len() >= 20 {
                break;
            }
        }
        if checked.len() >= 20 {
            break;
        }
    }
    println!(
        "Validated ZIP metadata for {available} of {} projects.",
        checked.len()
    );
    ensure!(
        checked.len() >= 20 && available > 0,
        "Insufficient project coverage."
    );
    Ok(())
}

pub async fn mod_files(id: u32, s: &crate::Search) -> Result<Value> {
    let game = s.game.as_deref().context("Choose a game version.")?;
    let loader = s.loader.context("Choose a loader.")?;
    ensure!(
        matches!(loader, 1 | 4 | 5 | 6)
            && game.len() <= 24
            && game.bytes().all(|c| c.is_ascii_digit() || c == b'.'),
        "Invalid mod filters."
    );
    let files = api(
        &format!("{id}/files"),
        &[
            ("gameVersion", game),
            ("modLoaderType", &loader.to_string()),
            ("pageSize", "40"),
        ],
    )
    .await?;
    Ok(Value::Array(files.as_array().context("Invalid file list.")?.iter().filter(|f|f["fileName"].as_str().is_some_and(|n|n.ends_with(".jar"))&&f["isAvailable"]==true&&url_hash(f).is_ok()).map(|f|json!({"id":f["id"],"name":f["fileName"],"bytes":f["fileLength"],"channel":f["releaseType"],"dependencies":f["dependencies"].as_array().into_iter().flatten().filter(|d|d["relationType"]==3).count()})).collect()))
}

pub fn addon(id: u32, file: u32, receipt: &Value, f: &Value) -> Result<Download> {
    ensure!(
        manifest::exclusion(f, &Value::Null, true).is_none(),
        "Client-only mod."
    );
    ensure!(
        f["modId"] == id
            && f["id"] == file
            && f["isAvailable"] == true
            && f["fileLength"]
                .as_u64()
                .is_some_and(|b| b > 0 && b <= 268435456),
        "Mod is unavailable or exceeds 256 MiB."
    );
    let name = f["fileName"].as_str().context("Missing filename")?;
    ensure!(
        name.ends_with(".jar")
            && name.len() <= 246
            && !name.contains(['/', '\\', ':'])
            && !name.chars().any(char::is_control),
        "Invalid mod filename."
    );
    let tags = receipt["tags"]
        .as_array()
        .context("A tracked release is required.")?;
    let versions = f["gameVersions"]
        .as_array()
        .context("Missing mod compatibility data.")?;
    let common: Vec<_> = tags
        .iter()
        .filter(|t| versions.contains(t))
        .filter_map(Value::as_str)
        .collect();
    ensure!(
        common
            .iter()
            .any(|v| v.starts_with(|c: char| c.is_ascii_digit()))
            && common
                .iter()
                .any(|v| matches!(*v, "Fabric" | "Forge" | "NeoForge" | "Quilt")),
        "Mod must match the installed loader and Minecraft version."
    );
    let (url, hash) = url_hash(&f)?;
    Ok(Download {
        url,
        hash,
        receipt: json!({"name":name}),
    })
}

#[tokio::test]
#[ignore]
async fn live_mod_file() -> Result<()> {
    let s = crate::Search {
        mods: true,
        q: Some("FerriteCore".into()),
        game: Some("1.21.1".into()),
        loader: Some(4),
        ..Default::default()
    };
    let found = search(&s).await?;
    let id = found[0]["id"].as_u64().context("No project")? as u32;
    let files = mod_files(id, &s).await?;
    let file = files[0]["id"].as_u64().context("No compatible versions")? as u32;
    let f = api(&format!("{id}/files/{file}"), &[]).await?;
    let addon = addon(id, file, &json!({"tags":["1.21.1","Fabric"]}), &f)?;
    assert!(addon.receipt["name"].as_str().unwrap().ends_with(".jar"));
    Ok(())
}
