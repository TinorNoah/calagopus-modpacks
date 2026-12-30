use super::*;
use anyhow::{Context, Result, ensure};

// Keep existing numeric CurseForge links readable, including alongside digit-only Modrinth IDs.
#[derive(Clone, serde::Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(untagged)]
pub enum Id {
    Cf(u32),
    Mr(String),
}
impl Id {
    fn valid(&self) -> bool {
        match self {
            Self::Cf(n) => *n > 0,
            Self::Mr(id) => modrinth::valid(id),
        }
    }
}

#[derive(Clone, serde::Serialize, Deserialize, PartialEq, Debug)]
pub struct Project {
    id: Id,
    name: String,
    author: String,
    slug: String,
}

#[derive(Clone, serde::Serialize, Deserialize, PartialEq, Debug)]
pub struct Link {
    game: String,
    loader: String,
    old: Project,
    new: Project,
}

pub type Saved = HashMap<String, Vec<Link>>;

pub fn active(list: &[Link], game: &str, loader: &str) -> Vec<(Id, Id)> {
    list.iter()
        .filter(|l| l.game == game && l.loader == loader)
        .map(|l| (l.old.id.clone(), l.new.id.clone()))
        .collect()
}

fn validate(list: &[Link], link: &Link) -> Result<()> {
    ensure!(
        list.len() < 32,
        "Remove a link before adding another (32 maximum)."
    );
    ensure!(
        link.old.id != link.new.id && link.old.id.valid() && link.new.id.valid(),
        "Choose two different project IDs."
    );
    let ids = [&link.old.id, &link.new.id];
    ensure!(
        list.iter().all(|l| l.game != link.game
            || l.loader != link.loader
            || (!ids.contains(&&l.old.id) && !ids.contains(&&l.new.id))),
        "One project already has a link for this Minecraft version and loader. Remove it first."
    );
    Ok(())
}

async fn project(meta: &[Value], key: &Id, replacement: bool) -> Result<Project> {
    let id = match key {
        Id::Cf(id) => *id,
        Id::Mr(id) => {
            let data = modrinth::projects(&[id.as_str()]).await?;
            let p = &data[0];
            ensure!(
                p["id"] == *id && p["project_type"] == "mod",
                "Enter the exact Modrinth project ID of a mod."
            );
            ensure!(
                !replacement || install::mods::rinth::server_mod(p),
                "Replacement must support servers."
            );
            let members = modrinth::request(&format!("project/{id}/members"), &[], None).await?;
            let author = members
                .as_array()
                .and_then(|rows| {
                    rows.iter()
                        .find(|r| r["role"] == "Owner" || r["is_owner"] == true)
                })
                .and_then(|r| r["user"]["username"].as_str())
                .unwrap_or("Unknown author");
            return Ok(Project {
                id: key.clone(),
                name: p["title"].as_str().context("Missing project name.")?.into(),
                author: author.into(),
                slug: p["slug"].as_str().context("Missing project slug.")?.into(),
            });
        }
    };
    let p = meta
        .iter()
        .find(|p| p["id"] == id && p["gameId"] == 432 && p["classId"] == 6)
        .with_context(|| format!("Project {id} is not an available Minecraft mod."))?;
    Ok(Project {
        id: key.clone(),
        name: p["name"].as_str().context("Missing project name.")?.into(),
        author: p["authors"][0]["name"]
            .as_str()
            .unwrap_or("Unknown author")
            .into(),
        slug: p["slug"].as_str().context("Missing project slug.")?.into(),
    })
}

async fn preview(t: &install::Target, old: Id, new: Id) -> Result<Link> {
    ensure!(
        old.valid() && new.valid() && old != new,
        "Choose two different project IDs."
    );
    let current = t.receipt().await?;
    let (game, loader, kind) = install::mods::profile(&current)?;
    let ids: Vec<_> = [&old, &new]
        .into_iter()
        .filter_map(|i| if let Id::Cf(n) = i { Some(*n) } else { None })
        .collect();
    let meta = install::mods::rows("", &ids).await?;
    let link = Link {
        old: project(&meta, &old, false).await?,
        new: project(&meta, &new, true).await?,
        game: game.into(),
        loader: loader.into(),
    };
    validate(&t.links, &link)?;
    let new = match new {
        Id::Mr(id) => {
            ensure!(
                install::mods::rinth::releases(&id, game, &loader.to_lowercase())
                    .await?
                    .iter()
                    .any(|v| v["version_type"] == "release"),
                "No stable replacement for this Minecraft version and loader."
            );
            return Ok(link);
        }
        Id::Cf(n) => n,
    };
    let file = meta
        .iter()
        .find(|p| p["id"] == new)
        .and_then(|p| install::mods::index(p, game, kind))
        .context("No stable replacement for this Minecraft version and loader.")?;
    let files = install::mods::rows("files", &[file]).await?;
    let release = files
        .iter()
        .find(|f| f["id"] == file && f["releaseType"] == 1)
        .context("Replacement release unavailable.")?;
    catalog::addon(new, file, &current, release)?;
    Ok(link)
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Request {
    Preview { old: Id, new: Id },
    Save { link: Link },
    Remove { link: Link },
}

pub async fn change(
    state: GetState,
    mut server: GetServer,
    p: GetPermissionManager,
    user: GetUser,
    Json(request): Json<Request>,
) -> ApiResponseResult {
    let t = target(&state, &mut server, &p, &user).await?;
    let controls = policy::controls(&state).await?;
    let enabled = |id: &Id| {
        controls.addons
            && match id {
                Id::Cf(_) => controls.curseforge,
                Id::Mr(_) => controls.modrinth,
            }
    };
    if !match &request {
        Request::Preview { old, new } => enabled(old) && enabled(new),
        Request::Save { link } => enabled(&link.old.id) && enabled(&link.new.id),
        Request::Remove { .. } => true,
    } {
        return ApiResponse::error("Mod management is disabled for this provider.")
            .with_status(StatusCode::FORBIDDEN)
            .ok();
    }
    state
        .cache
        .ratelimit("brainafk/links", 20, 60, t.id.to_string())
        .await?;
    let result: Result<Value> = async {
        let (link, remove) = match request {
            Request::Preview { old, new } => return Ok(json!(preview(&t, old, new).await?)),
            Request::Save { link } => {
                let verified = preview(&t, link.old.id.clone(), link.new.id.clone()).await?;
                ensure!(
                    verified == link,
                    "Project or server details changed. Preview again."
                );
                (verified, false)
            }
            Request::Remove { link } => (link, true),
        };
        let mut settings = state.settings.get_mut().await?;
        let saved = &mut settings
            .find_mut_extension_settings::<credentials::Credential>()?
            .links;
        let key = format!("{}/{}", t.id, server.owner.uuid);
        let list = saved.entry(key.clone()).or_default();
        if remove {
            let at = list
                .iter()
                .position(|l| *l == link)
                .context("Link changed. Refresh and retry.")?;
            list.remove(at);
            if list.is_empty() {
                saved.remove(&key);
            }
        } else {
            validate(list, &link)?;
            list.push(link);
        }
        settings.save().await?;
        Ok(json!({"ok":true}))
    }
    .await;
    match result {
        Ok(data) => ApiResponse::new_serialized(data).ok(),
        Err(e) => ApiResponse::error(e.to_string())
            .with_status(StatusCode::BAD_REQUEST)
            .ok(),
    }
}

#[test]
fn links_are_disjoint_and_scoped() {
    let project = |id| Project {
        id,
        name: String::new(),
        author: String::new(),
        slug: String::new(),
    };
    let link = |a, b| Link {
        game: "1.21.1".into(),
        loader: "Fabric".into(),
        old: project(Id::Cf(a)),
        new: project(Id::Cf(b)),
    };
    let saved = [link(1, 2)];
    assert!(validate(&saved, &link(3, 4)).is_ok());
    for (a, b) in [(0, 3), (3, 3), (1, 2), (2, 1), (3, 1), (2, 4), (4, 2)] {
        assert!(validate(&saved, &link(a, b)).is_err());
    }
    assert_eq!(
        active(&saved, "1.21.1", "Fabric"),
        vec![(Id::Cf(1), Id::Cf(2))]
    );
    let mut cross = link(3, 4);
    cross.new.id = Id::Mr("1".into());
    assert!(validate(&saved, &cross).is_ok());
    assert_eq!(serde_json::to_value(&cross).unwrap()["new"]["id"], "1");
    assert_eq!(serde_json::from_value::<Id>(json!(1)).unwrap(), Id::Cf(1));
    cross.old.id = Id::Mr("../a".into());
    assert!(validate(&saved, &cross).is_err());
    assert!(active(&saved, "1.21.1", "Forge").is_empty());
    assert!(active(&saved, "1.20.1", "Fabric").is_empty());
}
