use super::*;
use crate::modrinth::{projects, request, valid};

fn jar<'a>(v: &'a Value, game: &str, loader: &str) -> Option<&'a Value> {
    if !v["game_versions"].as_array()?.contains(&json!(game))
        || !v["loaders"].as_array()?.contains(&json!(loader))
        || !valid(v["id"].as_str()?)
    {
        return None;
    }
    let f = v["files"]
        .as_array()?
        .iter()
        .find(|f| f["primary"] == true)?;
    let n = f["filename"].as_str()?;
    let u = f["url"].as_str()?;
    let path = format!(
        "https://cdn.modrinth.com/data/{}/versions/{}/",
        v["project_id"].as_str()?,
        v["id"].as_str()?
    );
    if !n.ends_with(".jar")
        || n.starts_with('.')
        || n.len() > 246
        || n.contains(['/', '\\', ':'])
        || n.chars().any(char::is_control)
        || !mrpack::allowed_url(u)
        || !u.starts_with(&path)
        || !(1..=268435456).contains(&f["size"].as_u64()?)
    {
        return None;
    }
    for (algo, len) in [("sha1", 40), ("sha512", 128)] {
        let h = f["hashes"][algo].as_str()?;
        if h.len() != len || !h.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
    }
    Some(f)
}

pub(crate) async fn releases(id: &str, game: &str, loader: &str) -> Result<Vec<Value>> {
    ensure!(
        valid(id)
            && game.len() <= 24
            && !game.is_empty()
            && game.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && matches!(loader, "fabric" | "forge" | "neoforge" | "quilt"),
        "Invalid mod filters."
    );
    let mut data = request(
        &format!("project/{id}/version"),
        &[
            ("game_versions", &json!([game]).to_string()),
            ("loaders", &json!([loader]).to_string()),
        ],
        None,
    )
    .await?;
    let mut rows = std::mem::take(data.as_array_mut().context("Missing releases.")?);
    rows.retain(|v| v["project_id"] == id && jar(v, game, loader).is_some());
    rows.sort_by_key(|v| {
        std::cmp::Reverse(v["date_published"].as_str().unwrap_or_default().to_owned())
    });
    Ok(rows)
}

pub(crate) async fn list(id: &str, game: &str, loader: &str) -> Result<Value> {
    let rows = releases(id, game, loader).await?;
    Ok(Value::Array(rows.iter().take(60).map(|v|{
        let f=jar(v,game,loader).unwrap();
        let channel=match v["version_type"].as_str(){Some("release")=>1,Some("beta")=>2,_=>3};
        let deps=deps(v,"required").count();
        json!({"id":v["id"],"name":f["filename"],"channel":channel,"bytes":f["size"],"dependencies":deps})
    }).collect()))
}

fn deps<'a>(v: &'a Value, kind: &'a str) -> impl Iterator<Item = &'a Value> {
    v["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |d| d["dependency_type"] == kind)
}

async fn hashes(files: &Hashes, updates: Option<&Scan>) -> Result<BTreeMap<String, Value>> {
    let mut result = BTreeMap::new();
    let all: Vec<_> = files
        .iter()
        .filter(|(n, _)| n.ends_with(".jar") || (updates.is_none() && n.ends_with(".jar.disabled")))
        .map(|(_, h)| h)
        .collect();
    for chunk in all.chunks(100) {
        let mut body = json!({"algorithm":"sha1","hashes":chunk});
        if let Some(scan) = updates {
            body["game_versions"] = json!([scan.game]);
            body["loaders"] = json!([scan.loader.to_lowercase()]);
            body["version_types"] = json!(["release"]);
        }
        let path = if updates.is_some() {
            "version_files/update"
        } else {
            "version_files"
        };
        let rows = request(path, &[], Some(body)).await?;
        result.extend(serde_json::from_value::<BTreeMap<String, Value>>(rows)?);
    }
    Ok(result)
}

type Known<'a> = BTreeMap<String, (&'a str, Value)>;
pub(super) async fn matches(files: &Hashes) -> Result<Vec<(&str, String, Value)>> {
    let rows = hashes(files, None).await?;
    let mut matches = vec![];
    for (n, h) in files {
        if !n.ends_with(".jar") && !n.ends_with(".jar.disabled") {
            continue;
        }
        if let Some(v) = rows.get(h) {
            let id = v["project_id"]
                .as_str()
                .filter(|s| valid(s))
                .context("Invalid Modrinth project.")?;
            ensure!(
                v["files"]
                    .as_array()
                    .is_some_and(|fs| fs.iter().any(|f| f["hashes"]["sha1"] == *h)),
                "Unexpected Modrinth fingerprint."
            );
            matches.push((n.as_str(), id.to_owned(), v.clone()));
        }
    }
    Ok(matches)
}
async fn identify(scan: &Scan) -> Result<Known<'_>> {
    if let Some(rows) = &scan.mr {
        return Ok(rows
            .iter()
            .map(|(id, (name, v))| (id.clone(), (name.as_str(), v.clone())))
            .collect());
    }
    let mut known = Known::new();
    for (n, id, v) in matches(&scan.hashes).await? {
        ensure!(
            known.insert(id.clone(), (n, v)).is_none(),
            "Duplicate Modrinth project {id}. Check /mods."
        );
    }
    Ok(known)
}

pub(super) async fn updates(scan: &Scan) -> Result<Value> {
    let known = identify(scan).await?;
    let latest = hashes(&scan.hashes, Some(scan)).await?;
    let names: BTreeSet<_> = known
        .values()
        .filter(|(n, _)| n.ends_with(".jar"))
        .map(|(n, _)| *n)
        .collect();
    let unknown: Vec<_> = scan
        .hashes
        .keys()
        .filter(|n| n.ends_with(".jar") && !names.contains(n.as_str()))
        .collect();
    let mut changes = vec![];
    let mut candidates = BTreeMap::new();
    for (id, (name, old)) in &known {
        if !name.ends_with(".jar") {
            continue;
        }
        if !scan.allowed(&Id::Mr(id.clone()), name) {
            continue;
        }
        let linked;
        let candidate = if scan.routes.contains_key(*name) {
            linked = releases(id, &scan.game, &scan.loader.to_lowercase()).await?;
            linked.iter().find(|v| v["version_type"] == "release")
        } else {
            latest.get(&scan.hashes[*name])
        };
        if let Some(v) = candidate
            && v["project_id"] == *id
            && v["version_type"] == "release"
            && newer(v, old)
            && let Some(f) = jar(v, &scan.game, &scan.loader.to_lowercase())
            && f["hashes"]["sha1"] != scan.hashes[*name]
        {
            candidates.insert(id.as_str(),json!({"file":v["id"],"name":f["filename"],"old":name,"date":v["date_published"],"hash":f["hashes"]["sha1"]}));
        }
    }
    for batch in candidates.keys().copied().collect::<Vec<_>>().chunks(50) {
        let meta = projects(batch).await?;
        for project in meta.as_array().context("Missing projects")? {
            if server_mod(project)
                && let Some(row) = project["id"].as_str().and_then(|id| candidates.get(id))
            {
                changes.push(row);
            }
        }
    }
    Ok(json!({"identified":names.len(),"unknown":unknown,"updates":changes,"active":scan.active()}))
}

pub(crate) fn server_mod(p: &Value) -> bool {
    p["project_type"] == "mod" && matches!(p["server_side"].as_str(), Some("required" | "optional"))
}

fn newer(v: &Value, old: &Value) -> bool {
    v["id"] != old["id"]
        && published(&v["date_published"])
            .zip(published(&old["date_published"]))
            .is_some_and(|(a, b)| a > b)
}

#[test]
fn compare_release_times_across_offsets() {
    let a = json!({"id":"a","date_published":"2026-01-01T00:10:00+01:00"});
    let b = json!({"id":"b","date_published":"2025-12-31T23:30:00Z"});
    assert!(newer(&b, &a));
    assert!(!newer(&a, &b));
    assert!(!newer(&Value::Null, &a));
    assert!(!server_mod(
        &json!({"project_type":"mod","server_side":"unsupported"})
    ));
}

fn conflicts(v: &Value, id: &str, other: &Value) -> bool {
    deps(v, "incompatible").any(|d| {
        (d["project_id"] == id || (d["project_id"].is_null() && d["version_id"] == other["id"]))
            && (d["version_id"].is_null() || d["version_id"] == other["id"])
    })
}

pub(super) fn check_combined(
    matches: &[(&str, String, Value)],
    changed: &BTreeSet<&str>,
    changes: &[Change],
) -> Result<()> {
    let mut active = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for (name, id, v) in matches {
        ensure!(
            seen.insert(id),
            "Duplicate Modrinth project {id} in combined update."
        );
        if name.ends_with(".jar") {
            active.insert(id.as_str(), (*name, v));
        }
    }
    for (id, (name, v)) in &active {
        if changed.contains(name) {
            for (other_id, (other_name, other)) in &active {
                ensure!(
                    id == other_id || (!conflicts(v, other_id, other) && !conflicts(other, id, v)),
                    "Declared conflict between {name} and {other_name}."
                );
            }
        }
        for d in deps(v, "required") {
            if let Some((dep_name, dep)) = d["project_id"].as_str().and_then(|p| active.get(p))
                && changed.contains(dep_name)
            {
                ensure!(
                    d["version_id"].is_null() || d["version_id"] == dep["id"],
                    "{name} requires a different version of {dep_name}."
                );
            }
        }
    }
    for c in changes.iter().filter(|c| c.file["id"].is_string()) {
        for d in deps(&c.file, "required") {
            let (_, v) = d["project_id"]
                .as_str()
                .and_then(|p| active.get(p))
                .context("Required Modrinth dependency missing from combined update.")?;
            ensure!(
                d["version_id"].is_null() || d["version_id"] == v["id"],
                "Required Modrinth dependency version changed."
            );
        }
    }
    Ok(())
}

#[test]
fn combined_update_checks_pins_and_conflicts() {
    for kind in ["required", "incompatible"] {
        let pin = if kind == "required" {
            json!("old")
        } else {
            Value::Null
        };
        let rows = [
            (
                "a.jar",
                "a".into(),
                json!({"dependencies":[{"dependency_type":kind,"project_id":"b","version_id":pin}]}),
            ),
            ("b.jar", "b".into(), json!({"id":"new"})),
        ];
        assert!(check_combined(&rows, &BTreeSet::from(["b.jar"]), &[]).is_err());
    }
}

pub(super) async fn resolve(
    scan: &Scan,
    versions: &[String],
) -> Result<(Vec<Change>, BTreeMap<String, String>)> {
    ensure!(
        versions.iter().all(|id| valid(id)),
        "Invalid Modrinth version."
    );
    let known = identify(scan).await?;
    let loader = scan.loader.to_lowercase();
    let rows = request("versions", &[("ids", &json!(versions).to_string())], None).await?;
    let mut selected = BTreeMap::new();
    for id in versions {
        let v = rows
            .as_array()
            .and_then(|r| r.iter().find(|v| v["id"] == *id))
            .context("Release unavailable.")?;
        let project = v["project_id"]
            .as_str()
            .filter(|s| valid(s))
            .context("Invalid project.")?;
        ensure!(
            selected.insert(project.to_owned(), v.clone()).is_none(),
            "Select one version per mod."
        );
    }
    for depth in 0..6 {
        let mut missing = BTreeMap::new();
        for v in selected.values() {
            ensure!(
                jar(v, &scan.game, &loader).is_some(),
                "Release doesn't match this server or has no supported JAR."
            );
            for dep in deps(v, "required") {
                let id = dep["project_id"]
                    .as_str()
                    .filter(|s| valid(s))
                    .context("Required dependency has no project ID. Check the mod page.")?;
                let id = scan
                    .linked
                    .iter()
                    .find_map(|(a, b)| match (a, b) {
                        (Id::Mr(from), Id::Mr(to)) if from == id => Some(to.as_str()),
                        _ => None,
                    })
                    .unwrap_or(id);
                let pin = dep["version_id"].as_str();
                if let Some(chosen) = selected.get(id) {
                    ensure!(
                        pin.is_none_or(|p| chosen["id"] == p),
                        "Conflicting version requirements for {id}."
                    );
                } else if let Some((n, old)) = known.get(id) {
                    ensure!(n.ends_with(".jar"), "Required dependency {n} is disabled.");
                    ensure!(
                        pin.is_none_or(|p| old["id"] == p),
                        "The installed {n} does not match the required version."
                    );
                } else {
                    let prior = missing.entry(id.to_owned()).or_insert(None);
                    if let Some(p) = pin {
                        ensure!(
                            valid(p) && prior.as_deref().is_none_or(|x| x == p),
                            "Conflicting dependency pins."
                        );
                        *prior = Some(p.to_owned());
                    }
                }
            }
        }
        if missing.is_empty() {
            break;
        }
        ensure!(depth < 5, "Dependency chain too deep.");
        ensure!(
            selected.len() + missing.len() <= 32 && missing.len() <= 12,
            "Too many required mods. Review a smaller batch."
        );
        for (id, pin) in missing {
            let v = releases(&id, &scan.game, &loader)
                .await?
                .into_iter()
                .find(|v| match &pin {
                    Some(p) => v["id"] == *p,
                    None => v["version_type"] == "release",
                })
                .with_context(|| format!("Missing compatible dependency {id}."))?;
            selected.insert(id, v);
        }
    }
    let ids = selected.keys().map(String::as_str).collect::<Vec<_>>();
    let meta = projects(&ids).await?;
    let mut names: BTreeSet<_> = scan.hashes.keys().map(|n| n.to_lowercase()).collect();
    let mut changes = vec![];
    for (id, v) in &selected {
        ensure!(
            meta.as_array()
                .is_some_and(|rows| rows.iter().any(|p| p["id"] == *id && server_mod(p))),
            "Modrinth project {id} is not confirmed server compatible."
        );
        let f = jar(v, &scan.game, &loader).context("Incompatible release.")?;
        let name = f["filename"].as_str().unwrap();
        ensure!(
            scan.allowed(&Id::Mr(id.clone()), known.get(id).map_or("", |v| v.0)),
            "This project has a saved replacement. Select the linked project or unlink it first."
        );
        let old = if let Some((n, old)) = known.get(id) {
            ensure!(
                n.ends_with(".jar") && newer(v, old),
                "{n} is disabled or already at this version or newer."
            );
            names.remove(&n.to_lowercase());
            Some(n.to_string())
        } else {
            None
        };
        ensure!(
            names.insert(name.to_lowercase())
                && !names.contains(&format!("{name}.disabled").to_lowercase()),
            "Filename conflict for {name}."
        );
        for (other_id, other) in selected.iter().chain(
            known
                .iter()
                .filter(|(k, (n, _))| !selected.contains_key(*k) && n.ends_with(".jar"))
                .map(|(k, (_, o))| (k, o)),
        ) {
            ensure!(
                id == other_id || (!conflicts(v, other_id, other) && !conflicts(other, id, v)),
                "Declared conflict between {name} and {}.",
                other["name"]
            );
        }
        changes.push(Change{old,file:json!({"dependencies":v["dependencies"],"fileName":name,"fileLength":f["size"],"sha512":f["hashes"]["sha512"],"id":v["id"]}),download:catalog::Download{url:f["url"].as_str().unwrap().into(),hash:f["hashes"]["sha1"].as_str().unwrap().into(),receipt:Value::Null}});
    }
    let projects = known
        .into_iter()
        .map(|(id, (name, _))| (name.to_owned(), id))
        .collect();
    Ok((changes, projects))
}

#[test]
fn version_and_origin_checks() {
    let mut v = json!({"id":"ab","project_id":"cd","game_versions":["1.21.1"],"loaders":["fabric"],"files":[{"filename":"test.jar","size":1,"primary":true,"url":"https://cdn.modrinth.com/data/cd/versions/ab/test.jar","hashes":{"sha1":"a".repeat(40),"sha512":"b".repeat(128)}}]});
    assert!(jar(&v, "1.21.1", "fabric").is_some());
    assert!(jar(&v, "1.21.1", "forge").is_none());
    v["files"][0]["url"] = json!("https://cdn.modrinth.com/data/xx/versions/ab/test.jar");
    assert!(jar(&v, "1.21.1", "fabric").is_none());
    let d = json!({"dependencies":[{"dependency_type":"incompatible","project_id":"cd","version_id":"ab"}]});
    assert!(conflicts(&d, "cd", &v));
    v["id"] = json!("other");
    assert!(!conflicts(&d, "cd", &v));
}

#[tokio::test]
#[ignore]
async fn live_mod_install_plan() -> Result<()> {
    let mut scan = Scan {
        manual: Default::default(),
        routes: Default::default(),
        linked: vec![],
        mr: None,
        cross_catalog: true,
        hashes: Hashes::new(),
        known: BTreeMap::new(),
        game: "1.21.1".into(),
        loader: "Fabric".into(),
        kind: 4,
    };
    let (changes, _) = resolve(&scan, &["q2nboqiM".into()]).await?;
    assert!(changes.len() >= 3);
    for c in changes {
        scan.hashes
            .insert(c.file["fileName"].as_str().unwrap().into(), c.download.hash);
    }
    let result = updates(&scan).await?;
    assert!(
        result["updates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["old"].as_str().unwrap().starts_with("travelersbackpack-"))
    );
    Ok(())
}
