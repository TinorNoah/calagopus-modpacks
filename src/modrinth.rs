use super::*;
use anyhow::{Context, Result, ensure};
pub const AGENT: &str = concat!("TinorNoah/calagopus-modpacks/", env!("CARGO_PKG_VERSION"));

#[derive(Deserialize, Default)]
pub struct Filters {
    #[serde(default)]
    mods: bool,
    q: Option<String>,
    saved: Option<String>,
    game: Option<String>,
    loader: Option<String>,
    sort: Option<String>,
    #[serde(default)]
    page: u32,
    project: Option<String>,
    version: Option<String>,
}
pub fn valid(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric())
}

async fn api(path: &str, params: &[(&str, &str)]) -> Result<Value> {
    request(path, params, None).await
}
pub(crate) async fn request(
    path: &str,
    params: &[(&str, &str)],
    body: Option<Value>,
) -> Result<Value> {
    let client = reqwest::Client::builder()
        .user_agent(AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(25))
        .build()?;
    let url = format!("https://api.modrinth.com/v2/{path}");
    let mut r = match body {
        Some(data) => client.post(url).json(&data),
        None => client.get(url),
    }
    .query(params)
    .send()
    .await?;
    ensure!(
        r.status().is_success(),
        "Modrinth request failed ({}).",
        r.status()
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = r.chunk().await? {
        ensure!(
            bytes.len() + chunk.len() <= 16 * 1024 * 1024,
            "Modrinth response too large."
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&bytes)?)
}

async fn search(f: &Filters) -> Result<Value> {
    let q = f.q.as_deref().unwrap_or("").trim();
    let index = f.sort.as_deref().unwrap_or("relevance");
    ensure!(
        q.len() <= 200
            && f.page < 400
            && matches!(index, "relevance" | "downloads" | "updated" | "newest"),
        "Invalid search."
    );
    let mut facets = vec![
        vec![
            if f.mods {
                "project_type:mod"
            } else {
                "project_type:modpack"
            }
            .to_owned(),
        ],
        vec!["server_side:required".into(), "server_side:optional".into()],
    ];
    if let Some(game) = &f.game {
        ensure!(
            game.len() <= 24 && game.bytes().all(|c| c.is_ascii_digit() || c == b'.'),
            "Invalid Minecraft version."
        );
        facets.push(vec![format!("versions:{game}")]);
    }
    if let Some(loader) = &f.loader {
        ensure!(
            matches!(loader.as_str(), "fabric" | "forge" | "neoforge" | "quilt"),
            "Invalid loader."
        );
        facets.push(vec![format!("categories:{loader}")]);
    }
    let result = api(
        "search",
        &[
            ("query", q),
            ("facets", &serde_json::to_string(&facets)?),
            ("index", index),
            ("offset", &(f.page * 12).to_string()),
            ("limit", "12"),
        ],
    )
    .await?;
    let hits:Vec<_>=result["hits"].as_array().context("Missing results")?.iter().map(|v|json!({
        "id":v["project_id"],"name":v["title"],"author":v["author"],"slug":v["slug"],"description":v["description"],"downloads":v["downloads"],"logo":v["icon_url"],"image":v["gallery"][0],"updated":v["date_modified"]
    })).collect();
    Ok(json!({"hits":hits,"total":result["total_hits"]}))
}

pub async fn projects(ids: &[&str]) -> Result<Value> {
    ensure!(
        !ids.is_empty() && ids.len() <= 50 && ids.iter().all(|id| valid(id)),
        "Invalid Modrinth project IDs."
    );
    api("projects", &[("ids", &serde_json::to_string(ids)?)]).await
}
async fn saved(list: &str) -> Result<Value> {
    let ids: Vec<_> = list.split(',').collect();
    let rows = projects(&ids).await?;
    let projects = rows.as_array().context("Missing projects")?;
    let hits:Vec<_>=ids.iter().map(|id|{
        if let Some(v)=projects.iter().find(|v|v["id"]==*id && v["project_type"]=="modpack"){
            json!({"id":id,"name":v["title"],"logo":v["icon_url"],"image":v["gallery"][0]["url"],"updated":v["updated"],"downloads":v["downloads"],"description":v["description"]})
        }else{
            json!({"id":id,"name":format!("Unavailable project {id}"),"downloads":0,"description":"Remove this bookmark or try again later."})
        }
    }).collect();
    Ok(json!({"hits":hits,"total":hits.len()}))
}

pub fn primary(v: &Value) -> Option<&Value> {
    v["files"].as_array()?.iter().find(|f| {
        f["primary"] == true
            && f["filename"]
                .as_str()
                .is_some_and(|n| n.ends_with(".mrpack"))
            && f["size"].as_u64().is_some_and(|n| n <= 64 * 1024 * 1024)
    })
}
async fn project(id: &str) -> Result<Value> {
    ensure!(valid(id), "Invalid project ID.");
    let p = api(&format!("project/{id}"), &[]).await?;
    ensure!(
        p["id"] == id && p["project_type"] == "modpack" && p["server_side"] != "unsupported",
        "Expected a server-compatible Modrinth pack."
    );
    Ok(p)
}
pub async fn release(id: &str, version: &str) -> Result<Value> {
    ensure!(valid(version), "Invalid release ID.");
    project(id).await?;
    let v = api(&format!("version/{version}"), &[]).await?;
    ensure!(
        v["project_id"] == id && v["id"] == version,
        "Release does not belong to this pack."
    );
    Ok(v)
}
pub async fn versions(id: &str) -> Result<Value> {
    let p = project(id).await?;
    let data = api(&format!("project/{id}/version"), &[]).await?;
    let mut rows: Vec<_> = data
        .as_array()
        .context("Missing versions")?
        .iter()
        .filter(|v| v["project_id"] == id && primary(v).is_some())
        .collect();
    rows.sort_by_key(|v| std::cmp::Reverse(v["date_published"].as_str()));
    let versions:Vec<_>=rows.iter().map(|v|json!({"id":v["id"],"name":v["name"],"channel":v["version_type"],"published":v["date_published"],"games":v["game_versions"],"loaders":v["loaders"]})).collect();
    Ok(json!({"name":p["title"],"summary":p["description"],"versions":versions}))
}

pub async fn browse(
    state: GetState,
    server: GetServer,
    p: GetPermissionManager,
    user: GetUser,
    Query(f): Query<Filters>,
) -> ApiResponseResult {
    let controls = policy::controls(&state).await?;
    if !controls.modrinth || (f.mods && !controls.addons) {
        return ApiResponse::error("This catalog is disabled by the panel administrator.")
            .with_status(StatusCode::FORBIDDEN)
            .ok();
    }
    if (policy::restricted() || controls.admin_only) && !p.is_unrestricted_admin() {
        return ApiResponse::error("Administrator access required.")
            .with_status(StatusCode::FORBIDDEN)
            .ok();
    }
    p.has_server_permission("files.read")?;
    state
        .cache
        .ratelimit("brainafk/modrinth", 30, 60, server.uuid.to_string())
        .await?;
    let result = match (f.project.as_deref(), f.version.as_deref()) {
        (Some(id), _) if f.mods => {
            install::mods::rinth::list(
                id,
                f.game.as_deref().unwrap_or(""),
                f.loader.as_deref().unwrap_or(""),
            )
            .await
        }
        (Some(id), Some(v)) => {
            if user.uuid != server.owner.uuid && !p.is_unrestricted_admin() {
                return ApiResponse::error("Owner access required.")
                    .with_status(StatusCode::FORBIDDEN)
                    .ok();
            }
            state
                .cache
                .ratelimit("brainafk/mrpreview", 6, 60, server.uuid.to_string())
                .await?;
            install::Target::preview_remote(id, v).await
        }
        (Some(id), None) => versions(id).await,
        _ => match &f.saved {
            Some(list) => saved(list).await,
            None => search(&f).await,
        },
    };
    match result {
        Ok(data) => ApiResponse::new_serialized(data).ok(),
        Err(e) => ApiResponse::error(e.to_string())
            .with_status(StatusCode::BAD_GATEWAY)
            .ok(),
    }
}

#[test]
fn only_primary_packs() {
    assert!(!valid("../x") && !valid("q?x") && valid("2wkV8mHp"));
    for (filename, size, main) in [
        ("other.jar", 12, true),
        ("pack.mrpack", 67108865, true),
        ("pack.mrpack", 12, false),
    ] {
        assert!(
            primary(&json!({"files":[{"filename":filename,"size":size,"primary":main}]})).is_none()
        );
    }
}
#[tokio::test]
#[ignore]
async fn live_modrinth() -> Result<()> {
    let hits = search(&Filters {
        q: Some("server".into()),
        game: Some("1.21.1".into()),
        loader: Some("fabric".into()),
        ..Default::default()
    })
    .await?;
    assert!(hits["total"].as_u64().unwrap() > 0);
    let id = "2wkV8mHp";
    let bookmarks = saved("2wkV8mHp,l8jfxGur").await?;
    assert_eq!(bookmarks["hits"][0]["id"], id);
    assert!(bookmarks["hits"][0]["logo"].is_string());
    assert!(saved("../unsafe").await.is_err());
    let rows = versions(id).await?;
    for v in ["XRr8CLqy", "Kp9wE8bh"] {
        assert!(
            rows["versions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == v)
        );
        let preview = install::Target::preview_remote(id, v).await?;
        assert_eq!(preview["modrinth"]["version"], v);
        assert!(preview["count"].as_u64().unwrap() > 0);
    }
    Ok(())
}
