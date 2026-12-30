use super::*;
use crate::{ModFiles, links::Id};
#[path = "migrations.rs"]
mod migrations;
use migrations::Moves;
#[path = "rinth.rs"]
pub(crate) mod rinth;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

fn mod_target(current: &Value, profile: Option<&[String; 2]>) -> Result<Value> {
    if !current.is_null() {
        ensure!(
            profile.is_none(),
            "The installation changed. Refresh before installing."
        );
        return Ok(current.clone());
    }
    let [game, loader] = profile.context("Select a Minecraft version and loader first.")?;
    let parts: Vec<_> = game.split('.').collect();
    ensure!(
        (2..=3).contains(&parts.len())
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()))
            && matches!(loader.as_str(), "Forge" | "NeoForge" | "Fabric" | "Quilt"),
        "Choose a valid Minecraft release and mod loader."
    );
    Ok(
        json!({"project":"standalone","file":format!("{game}-{loader}"),"name":"Individual mods","version":format!("Minecraft {game} · {loader}"),"tags":[game,loader]}),
    )
}

#[test]
fn standalone_selection_cannot_override_a_pack() {
    let profile = ["1.21.1".to_owned(), "Fabric".to_owned()];
    let target = mod_target(&Value::Null, Some(&profile)).unwrap();
    assert_eq!(target["tags"], json!(profile));
    assert!(mod_target(&target, Some(&profile)).is_err());
    assert!(mod_target(&Value::Null, None).is_err());
    for (v, l) in [("1..1", "Forge"), ("1.20", "Vanilla"), ("1.21/x", "Fabric")] {
        assert!(mod_target(&Value::Null, Some(&[v.into(), l.into()])).is_err());
    }
}

fn recorded_source<'a>(receipt: &'a Value, hash: &str) -> Option<&'a str> {
    receipt["modSources"][hash]
        .as_str()
        .filter(|s| matches!(*s, "CurseForge" | "Modrinth"))
}

#[test]
fn source_follows_contents_only() {
    let receipt = json!({"modSources":{"old":"CurseForge","new":"Modrinth","other":"unknown"}});
    assert_eq!(recorded_source(&receipt, "old"), Some("CurseForge"));
    assert_eq!(recorded_source(&receipt, "new"), Some("Modrinth"));
    assert_eq!(recorded_source(&receipt, "other"), None);
    assert_eq!(recorded_source(&receipt, "changed"), None);
    assert_eq!(recorded_source(&Value::Null, "new"), None);
}

type Hashes = BTreeMap<String, String>;
struct Scan {
    manual: Moves,
    routes: BTreeMap<String, Id>,
    linked: Vec<(Id, Id)>,
    mr: Option<BTreeMap<String, (String, Value)>>,
    cross_catalog: bool,
    hashes: Hashes,
    known: BTreeMap<u32, (String, Value)>,
    game: String,
    loader: String,
    kind: u32,
}
impl Change {
    fn source(&self) -> &'static str {
        if self.file["id"].is_string() {
            "Modrinth"
        } else {
            "CurseForge"
        }
    }
}

struct Change {
    old: Option<String>,
    file: Value,
    download: catalog::Download,
}

fn number(v: &Value) -> Result<u32> {
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n > 0)
        .context("Missing CurseForge ID.")
}
pub(crate) fn index(project: &Value, game: &str, kind: u32) -> Option<u32> {
    if project["gameId"] != 432 || project["classId"] != 6 {
        return None;
    }
    project["latestFilesIndexes"]
        .as_array()?
        .iter()
        .filter(|v| v["modLoader"] == kind && v["gameVersion"] == game && v["releaseType"] == 1)
        .filter_map(|v| number(&v["fileId"]).ok())
        .max()
}
fn relations(file: &Value, kind: u32) -> impl Iterator<Item = u32> + '_ {
    file["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |d| d["relationType"] == kind)
        .filter_map(|d| number(&d["modId"]).ok())
}
fn check_conflicts(active: &BTreeMap<u32, &Value>, changed: impl Fn(u32) -> bool) -> Result<()> {
    for (&id, file) in active {
        for conflict in relations(file, 5) {
            if let Some(other) = active.get(&conflict) {
                ensure!(
                    id == conflict || (!changed(id) && !changed(conflict)),
                    "Declared conflict between {} and {}.",
                    file["fileName"],
                    other["fileName"]
                );
            }
        }
    }
    Ok(())
}

#[test]
fn declared_conflicts_block_changes_in_either_direction() {
    let a = json!({"fileName":"a.jar","dependencies":[{"relationType":5,"modId":2}]});
    let b = json!({"fileName":"b.jar"});
    let active = BTreeMap::from([(1, &a), (2, &b)]);
    for updated in [1, 2] {
        let err = check_conflicts(&active, |id| id == updated).unwrap_err();
        assert_eq!(
            err.to_string(),
            r#"Declared conflict between "a.jar" and "b.jar"."#
        );
    }
    assert!(check_conflicts(&active, |id| id == 3).is_ok());
    assert!(check_conflicts(&BTreeMap::from([(1, &a)]), |_| true).is_ok());
}

pub(crate) async fn rows(path: &str, ids: &[u32]) -> Result<Vec<Value>> {
    let mut out = vec![];
    for batch in ids.chunks(50) {
        let mut data = catalog::request(path, &[], Some(batch)).await?;
        if path == "fingerprints" {
            data = data["exactMatches"].take();
        }
        out.append(data.as_array_mut().context("Invalid CurseForge lookup.")?);
    }
    Ok(out)
}
fn matches_file(f: &Value, hash: &str) -> bool {
    f["hashes"].as_array().into_iter().flatten().any(|h| {
        h["algo"] == 1
            && h["value"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(hash))
    })
}
pub(crate) fn profile(current: &Value) -> Result<(&str, &str, u32)> {
    let tags = current["tags"]
        .as_array()
        .context("Install a tracked pack first.")?;
    let games: Vec<_> = tags
        .iter()
        .filter_map(Value::as_str)
        .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))
        .collect();
    let kinds: Vec<_> = [("Forge", 1), ("Fabric", 4), ("Quilt", 5), ("NeoForge", 6)]
        .into_iter()
        .filter(|(l, _)| tags.iter().any(|v| v == l))
        .collect();
    ensure!(
        games.len() == 1 && kinds.len() == 1,
        "A single game version and loader are required."
    );
    Ok((games[0], kinds[0].0, kinds[0].1))
}

impl Target {
    pub(super) async fn receipt_in(&self, dir: &str) -> Result<Value> {
        ensure!(
            self.list("/")
                .await?
                .iter()
                .any(|e| e.name.as_str() == dir && e.directory && !e.symlink && !e.r#virtual),
            "Backup missing."
        );
        let path = format!("/{dir}");
        self.read_at(&path, &self.list(&path).await?).await
    }
    async fn fingerprints(
        &self,
        dir: &str,
        names: &[String],
        algorithm: w::Algorithm,
    ) -> Result<Hashes> {
        let mut out = Hashes::new();
        for batch in names.chunks(12) {
            let r = self
                .client
                .get_servers_server_files_fingerprints(
                    self.id,
                    &w::servers_server_files_fingerprints::get::Query {
                        files: Some(batch.iter().map(|n| format!("/{dir}/{n}").into()).collect()),
                        algorithm: Some(algorithm),
                        ..Default::default()
                    },
                )
                .await
                .map_err(|_| anyhow::anyhow!("Wings could not fingerprint files."))?;
            for name in batch {
                let path = format!("/{dir}/{name}");
                let hash = r
                    .fingerprints
                    .get(path.as_str())
                    .with_context(|| format!("Could not fingerprint {name}."))?;
                out.insert(name.clone(), hash.to_string());
            }
        }
        Ok(out)
    }
    async fn flat(&self, dir: &str) -> Result<Hashes> {
        let entries = self.list(&format!("/{dir}")).await?;
        let mut names = vec![];
        for e in entries {
            ensure!(
                e.file
                    && !e.symlink
                    && !e.r#virtual
                    && !e.name.contains(['/', '\\', ':'])
                    && !e.name.chars().any(char::is_control)
                    && e.size <= 268435456,
                "Expected regular files up to 256 MiB in /mods. Check {}.",
                e.name
            );
            names.push(e.name.to_string());
        }
        self.fingerprints(dir, &names, w::Algorithm::Sha1).await
    }
    async fn live_mods(&self, current: &Value) -> Result<Hashes> {
        let entries = self.list("/").await?;
        check(&entries)?;
        if current["project"] == "standalone" && !has(&entries, "mods") {
            return Ok(Hashes::new());
        }
        self.flat("mods").await
    }

    pub(super) async fn initial_mod_hash(&self, root: &str) -> Result<String> {
        let entries = self.list(&format!("/{root}")).await?;
        check(&entries)?;
        let files = if has(&entries, "mods") {
            let dir = if root.is_empty() {
                "mods".to_owned()
            } else {
                format!("{root}/mods")
            };
            Some(self.flat(&dir).await?)
        } else {
            None
        };
        Ok(hex::encode(Sha256::digest(serde_json::to_vec(&files)?)))
    }

    async fn cf_matches(&self, dir: &str, hashes: &Hashes) -> Result<Vec<(String, u32, Value)>> {
        let names: Vec<_> = hashes
            .keys()
            .filter(|n| n.ends_with(".jar") || n.ends_with(".jar.disabled"))
            .cloned()
            .collect();
        let fingerprints = self
            .fingerprints(dir, &names, w::Algorithm::Curseforge)
            .await?;
        let ids = fingerprints
            .values()
            .map(|n| n.parse::<u32>())
            .collect::<Result<Vec<_>, _>>()?;
        let mut matches = vec![];
        for m in rows("fingerprints", &ids).await? {
            let f = &m["file"];
            let id = number(&f["modId"])?;
            ensure!(m["id"] == id, "Unexpected project match.");
            for (name, fp) in &fingerprints {
                if f["fileFingerprint"].as_u64() != fp.parse().ok()
                    || !matches_file(f, &hashes[name])
                {
                    continue;
                }
                matches.push((name.clone(), id, f.clone()));
            }
        }
        Ok(matches)
    }

    pub async fn mod_sources(&self, controls: crate::policy::Controls) -> Result<Value> {
        let receipt = self.receipt().await?;
        let mut hashes = self.live_mods(&receipt).await?;
        hashes.retain(|n, _| n.ends_with(".jar") || n.ends_with(".jar.disabled"));
        let (cf, mr) = tokio::join!(
            async {
                if controls.curseforge {
                    self.cf_matches("mods", &hashes).await
                } else {
                    Ok(vec![])
                }
            },
            async {
                if controls.modrinth {
                    rinth::matches(&hashes).await
                } else {
                    Ok(vec![])
                }
            }
        );
        let mut failed = vec![];
        if cf.is_err() {
            failed.push("CurseForge");
        }
        if mr.is_err() {
            failed.push("Modrinth");
        }
        let cf: BTreeMap<_, _> = cf
            .unwrap_or_default()
            .into_iter()
            .map(|m| (m.0, m.1))
            .collect();
        let mr: BTreeMap<_, _> = mr
            .unwrap_or_default()
            .into_iter()
            .map(|m| (m.0, m.1))
            .collect();
        let mut files = BTreeMap::new();
        for (name, hash) in &hashes {
            let source = recorded_source(&receipt, hash);
            files.insert(
                name,
                json!({"cf":cf.contains_key(name),"cfId":cf.get(name),"mr":mr.contains_key(name.as_str()),"mrId":mr.get(name.as_str()),"source":source}),
            );
        }
        Ok(json!({"files":files,"failed":failed}))
    }
    async fn scan(&self, current: &Value, files: &ModFiles) -> Result<Scan> {
        let (game, loader, kind) = profile(current)?;
        let mut linked = crate::links::active(&self.links, game, loader);
        let cf = !matches!(files, ModFiles::Modrinth { .. });
        let mr = !matches!(files, ModFiles::CurseForge(_));
        linked.retain(|(a, b)| match (a, b) {
            (Id::Cf(_), Id::Cf(_)) => cf || self.cross_catalog,
            (Id::Mr(_), Id::Mr(_)) => mr || self.cross_catalog,
            _ => self.cross_catalog,
        });
        let hashes = self.live_mods(current).await?;
        let mut scan = Scan {
            cross_catalog: self.cross_catalog,
            hashes,
            known: BTreeMap::new(),
            manual: Moves::new(),
            routes: BTreeMap::new(),
            mr: None,
            linked,
            game: game.into(),
            loader: loader.into(),
            kind,
        };
        if cf
            || scan
                .linked
                .iter()
                .any(|(a, b)| matches!(a, Id::Cf(_)) || matches!(b, Id::Cf(_)))
        {
            for (name, id, f) in self.cf_matches("mods", &scan.hashes).await? {
                ensure!(
                    scan.known.insert(id, (name, f)).is_none(),
                    "Multiple files for project {id}. Move duplicate JARs out of /mods before updating."
                );
            }
        }
        if !scan.linked.is_empty() {
            let mut known = BTreeMap::new();
            if mr
                || scan
                    .linked
                    .iter()
                    .any(|(a, b)| matches!(a, Id::Mr(_)) || matches!(b, Id::Mr(_)))
            {
                for (name, id, v) in rinth::matches(&scan.hashes).await? {
                    ensure!(
                        known.insert(id.clone(), (name.to_owned(), v)).is_none(),
                        "Duplicate Modrinth project {id}. Check /mods."
                    );
                }
            }
            scan.route(known)?;
        }
        Ok(scan)
    }
    pub async fn review_mods(
        &self,
        files: &ModFiles,
        profile: Option<&[String; 2]>,
    ) -> Result<Value> {
        let current = mod_target(&self.receipt().await?, profile)?;
        let scan = self.scan(&current, files).await?;
        match files {
            ModFiles::CurseForge(ids) if ids.is_empty() => {}
            ModFiles::Modrinth { versions } if versions.is_empty() => {
                return rinth::updates(&scan).await;
            }
            _ => return Ok(scan.resolve(files, &current).await?.0),
        }
        let mut updates = vec![];
        let ids: Vec<_> = scan
            .known
            .iter()
            .filter(|(_, (name, _))| name.ends_with(".jar"))
            .map(|(&id, _)| scan.manual.get(&id).copied().unwrap_or(id))
            .collect();
        let unknown: Vec<_> = scan
            .hashes
            .keys()
            .filter(|n| n.ends_with(".jar") && !scan.known.values().any(|(name, _)| name == *n))
            .collect();
        let mut candidates = BTreeMap::new();
        for p in rows("", &ids).await? {
            let id = number(&p["id"])?;
            if let Some((name, old)) = scan.installed(id)
                && name.ends_with(".jar")
                && let Some(file) = index(&p, &scan.game, scan.kind)
                && scan.allowed(&Id::Cf(id), name)
                && (old["id"].is_null() || file > number(&old["id"])?)
            {
                candidates.insert(file, (id, name, old));
            }
        }
        for f in rows("files", &candidates.keys().copied().collect::<Vec<_>>()).await? {
            let file = number(&f["id"])?;
            let Some(&(id, name, old)) = candidates.get(&file) else {
                continue;
            };
            if f["releaseType"] == 1
                && let Ok(download) = catalog::addon(id, file, &current, &f)
                && !download.hash.eq_ignore_ascii_case(&scan.hashes[name])
                && published(&f["fileDate"])
                    .is_some_and(|d| published(&old["fileDate"]).is_none_or(|prev| d > prev))
            {
                updates.push(json!({"name":f["fileName"],"old":name,"file":file,"date":f["fileDate"],"hash":download.hash.to_ascii_lowercase()}));
            }
        }
        Ok(
            json!({"identified":ids.len(),"unknown":unknown,"updates":updates,"active":scan.active()}),
        )
    }
}

fn published(date: &Value) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(date.as_str()?).ok()
}

type ProjectLinks = BTreeMap<String, (u32, String)>;

fn link_replacements<'a>(
    links: &'a ProjectLinks,
    moves: &Moves,
    cf: &mut Vec<(String, u32, Value)>,
    mr: &mut Vec<(&'a str, String, Value)>,
) -> Result<()> {
    for (name, (cf_id, mr_id)) in links {
        let cf_match = cf.iter().find(|(n, _, _)| n == name);
        let mr_match = mr.iter().find(|(n, _, _)| *n == name);
        ensure!(
            cf_match.is_none_or(|(_, id, _)| id == cf_id || (moves.get(cf_id) == Some(id)))
                && mr_match.is_none_or(|(_, id, _)| id == mr_id),
            "Catalogs disagree on the replacement project for {name}."
        );
        // Keep the staged lookup's release metadata. Project-only entries can
        // satisfy unpinned dependencies but must never satisfy a release pin.
        match (cf_match, mr_match) {
            (Some(_), Some(_)) => {}
            (None, Some(_)) => cf.push((name.clone(), *cf_id, json!({"fileName":name}))),
            (Some(_), None) => mr.push((name, mr_id.clone(), json!({}))),
            (None, None) => bail!("Neither catalog verified the staged replacement {name}."),
        }
    }
    Ok(())
}

#[test]
fn link_only_confirmed_replacements_and_keep_pins() {
    let links = ProjectLinks::from([("balm.jar".into(), (12, "balm".into()))]);
    let mut cf = vec![];
    let mut mr = vec![("balm.jar", "balm".into(), json!({"id":"new"}))];
    link_replacements(&links, &Moves::new(), &mut cf, &mut mr).unwrap();
    assert_eq!(cf[0].1, 12);
    assert!(cf[0].2["id"].is_null());
    assert_eq!(mr[0].2["id"], "new");
    link_replacements(&links, &Moves::new(), &mut cf, &mut mr).unwrap();
    assert_eq!((cf.len(), mr.len()), (1, 1));
    mr.clear();
    link_replacements(&links, &Moves::new(), &mut cf, &mut mr).unwrap();
    assert_eq!(mr[0].1, "balm");
    mr.push(("dependent.jar","dep".into(),json!({"dependencies":[{"dependency_type":"required","project_id":"balm","version_id":"old"}]})));
    assert!(rinth::check_combined(&mr, &BTreeSet::from(["balm.jar"]), &[]).is_err());
    mr[1].2["dependencies"][0]["version_id"] = Value::Null;
    rinth::check_combined(&mr, &BTreeSet::from(["balm.jar"]), &[]).unwrap();
    mr[1].2["dependencies"][0]["dependency_type"] = json!("incompatible");
    assert!(rinth::check_combined(&mr, &BTreeSet::from(["balm.jar"]), &[]).is_err());
    cf[0].1 = 13;
    assert!(link_replacements(&links, &Moves::new(), &mut cf, &mut mr).is_err());
    assert!(link_replacements(&links, &Moves::new(), &mut vec![], &mut vec![]).is_err());
}

fn merge_updates(cf: Vec<Change>, mr: Vec<Change>, selected: &[Value]) -> Result<Vec<Change>> {
    let mut changes = Vec::new();
    let mut replaced = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut hashes = BTreeMap::new();
    for c in cf.into_iter().chain(mr) {
        let chosen = selected.contains(&c.file["id"]);
        ensure!(
            !chosen || c.old.is_some(),
            "A selected mod is no longer installed. Scan again."
        );
        if let Some(old) = &c.old {
            ensure!(
                replaced.insert(old.clone()),
                "Two releases would replace {old}. Choose one."
            );
        }
        let hash = c.download.hash.to_ascii_lowercase();
        let extra = !chosen && c.old.is_none();
        if let Some(previous_extra) = hashes.insert(hash, extra) {
            ensure!(
                extra && previous_extra,
                "Two updates would install the same JAR."
            );
            continue;
        }
        let name = c.file["fileName"]
            .as_str()
            .context("Missing mod filename.")?;
        ensure!(
            names.insert(name.to_lowercase()),
            "Conflicting releases for {name}."
        );
        changes.push(c);
    }
    ensure!(
        changes.len() <= 32,
        "More than 32 changes required. Review a smaller batch."
    );
    Ok(changes)
}

#[test]
fn mixed_changes_protect_both_sources() {
    let change = |old: Option<&str>, name: &str, id: Value, hash: &str| Change {
        old: old.map(str::to_owned),
        file: json!({"fileName":name,"id":id}),
        download: catalog::Download {
            url: String::new(),
            hash: hash.into(),
            receipt: Value::Null,
        },
    };
    let cf = || vec![change(Some("a.jar"), "new.jar", json!(1), "a")];
    let selected = [json!(1), json!("x")];
    for (old, name, hash) in [
        (Some("a.jar"), "b.jar", "b"),
        (Some("b.jar"), "NEW.jar", "b"),
        (None, "b.jar", "b"),
        (Some("b.jar"), "b.jar", "a"),
    ] {
        assert!(merge_updates(cf(), vec![change(old, name, json!("x"), hash)], &selected).is_err());
    }
    let mut a = cf();
    a.push(change(None, "dep.jar", json!(3), "d"));
    let b = vec![
        change(Some("b.jar"), "b2.jar", json!("x"), "b"),
        change(None, "mirror.jar", json!("y"), "d"),
    ];
    let merged = merge_updates(a, b, &selected).unwrap();
    assert_eq!(merged.len(), 3);
    assert_eq!(merged[0].source(), "CurseForge");
    assert_eq!(merged[2].source(), "Modrinth");
}

impl Scan {
    fn allowed(&self, id: &Id, name: &str) -> bool {
        !self.linked.iter().any(|(old, _)| old == id)
            && self.routes.get(name).is_none_or(|target| target == id)
    }

    fn route(&mut self, mut mr: BTreeMap<String, (String, Value)>) -> Result<()> {
        for (old, new) in &self.linked {
            let lookup = |id: &Id| match id {
                Id::Cf(n) => self
                    .known
                    .get(n)
                    .map(|(name, f)| (name.clone(), f["fileDate"].clone())),
                Id::Mr(n) => mr
                    .get(n)
                    .map(|(name, f)| (name.clone(), f["date_published"].clone())),
            };
            let from = lookup(old);
            let to = lookup(new);
            ensure!(
                !matches!((&from,&to),(Some((a,_)),Some((b,_))) if a!=b),
                "Both linked projects are installed. Remove the duplicate or unlink them in Mods → Project links."
            );
            if let (Id::Cf(a), Id::Cf(b)) = (old, new) {
                self.manual.insert(*a, *b);
            }
            let Some((name, date)) = to.or(from) else {
                continue;
            };
            ensure!(
                self.routes.insert(name.clone(), new.clone()).is_none(),
                "Overlapping project links for {name}. Unlink one before updating."
            );
            // Carry the verified filename and timestamp across catalogs, never a release pin.
            match new {
                Id::Cf(n) => {
                    if let Some((&actual, _)) = self.known.iter().find(|(_, v)| v.0 == name) {
                        if actual != *n {
                            self.manual.insert(actual, *n);
                        }
                    } else {
                        self.known
                            .insert(*n, (name.clone(), json!({"fileName":name,"fileDate":date})));
                    }
                }
                Id::Mr(id) => {
                    if !mr.contains_key(id) {
                        mr.retain(|_, v| v.0 != name);
                        mr.insert(id.clone(), (name.clone(), json!({"date_published":date})));
                    }
                }
            }
            match old {
                Id::Cf(n)
                    if matches!(new, Id::Mr(_)) && !self.known.values().any(|v| v.0 == name) =>
                {
                    self.known
                        .insert(*n, (name.clone(), json!({"fileName":name,"fileDate":date})));
                }
                Id::Mr(id) if matches!(new, Id::Cf(_)) && !mr.values().any(|v| v.0 == name) => {
                    mr.insert(id.clone(), (name, json!({"date_published":date})));
                }
                _ => {}
            }
        }
        self.mr = Some(mr);
        Ok(())
    }

    fn installed(&self, id: u32) -> Option<&(String, Value)> {
        self.known.get(&id).or_else(|| {
            self.manual
                .iter()
                .find_map(|(old, new)| (*new == id).then(|| self.known.get(old)).flatten())
        })
    }

    fn active(&self) -> Vec<&String> {
        self.hashes.keys().filter(|n| n.ends_with(".jar")).collect()
    }

    async fn resolve(
        &self,
        files: &ModFiles,
        current: &Value,
    ) -> Result<(Value, Vec<Change>, ProjectLinks, Moves)> {
        let selected = match files {
            ModFiles::CurseForge(ids) => ids.iter().map(|id| json!(id)).collect::<Vec<_>>(),
            ModFiles::Mixed {
                curseforge,
                versions,
            } => {
                ensure!(
                    !curseforge.is_empty() && !versions.is_empty(),
                    "Select updates from both catalogs."
                );
                curseforge
                    .iter()
                    .map(|id| json!(id))
                    .chain(versions.iter().map(|id| json!(id)))
                    .collect()
            }
            ModFiles::Modrinth { versions } => versions.iter().map(|id| json!(id)).collect(),
        };
        ensure!(
            !selected.is_empty() && selected.len() <= 20,
            "Choose 1–20 mods."
        );
        let mut links = ProjectLinks::new();
        let mut moves = Moves::new();
        let changes = match files {
            ModFiles::Mixed {
                curseforge,
                versions,
            } => {
                let (cf, (mr, mr_projects)) = tokio::try_join!(
                    self.curseforge(curseforge, current, &mut moves),
                    rinth::resolve(self, versions)
                )?;
                let combined = merge_updates(cf, mr, &selected)?;
                // Both lookups used the same original file hashes. Only carry project
                // identity through a resolver-verified replacement, never a release ID.
                for change in &combined {
                    if let Some(old) = change.old.as_ref().filter(|n| n.ends_with(".jar"))
                        && let Some(mr_id) = mr_projects.get(old)
                        && let Some((&cf_id, _)) =
                            self.known.iter().find(|(_, (name, _))| name == old)
                    {
                        let name = change.file["fileName"]
                            .as_str()
                            .context("Missing replacement filename.")?;
                        links.insert(name.to_owned(), (cf_id, mr_id.clone()));
                    }
                }
                combined
            }
            ModFiles::CurseForge(ids) => self.curseforge(ids, current, &mut moves).await?,
            ModFiles::Modrinth { versions } => rinth::resolve(self, versions).await?.0,
        };
        let list:Vec<_>=changes.iter().map(|c|json!({"source":c.source(),"old":c.old,"name":c.file["fileName"],"file":c.file["id"],"bytes":c.file["fileLength"],"hash":c.download.hash,"sha512":c.file["sha512"],"dependency":!selected.contains(&c.file["id"])})).collect();
        let digest = hex::encode(Sha256::digest(serde_json::to_vec(&(
            current,
            &self.hashes,
            &list,
            &links,
            &moves,
            &self.manual,
            &self.linked,
        ))?));
        Ok((
            json!({"changes":list,"digest":digest}),
            changes,
            links,
            moves,
        ))
    }
    async fn curseforge(
        &self,
        files: &[u32],
        current: &Value,
        moves: &mut Moves,
    ) -> Result<Vec<Change>> {
        ensure!(!files.is_empty() && files.len() <= 20, "Choose 1–20 mods.");
        let mut pending = files.to_vec();
        let mut changes = BTreeMap::new();
        let mut names: BTreeSet<_> = self.hashes.keys().map(|n| n.to_lowercase()).collect();
        for _ in 0..6 {
            let batch = rows("files", &pending).await?;
            let ids = batch
                .iter()
                .map(|f| number(&f["modId"]))
                .collect::<Result<Vec<_>>>()?;
            let projects = rows("", &ids).await?;
            for &file in &pending {
                let f = batch
                    .iter()
                    .find(|f| f["id"] == file)
                    .context("Selected release unavailable.")?;
                let id = number(&f["modId"])?;
                let p = projects
                    .iter()
                    .find(|p| p["id"] == id && p["gameId"] == 432 && p["classId"] == 6)
                    .context("Expected a Minecraft mod.")?;
                if !files.contains(&file) {
                    ensure!(
                        index(p, &self.game, self.kind) == Some(file),
                        "Dependency changed. Review again."
                    );
                }
                let download = catalog::addon(id, file, current, f)
                    .with_context(|| format!("{} is unavailable or incompatible", f["fileName"]))?;
                let name = f["fileName"].as_str().unwrap();
                ensure!(
                    !self.manual.contains_key(&id)
                        && self
                            .allowed(&Id::Cf(id), self.installed(id).map_or("", |v| v.0.as_str())),
                    "This project has a saved replacement. Select the linked project or unlink it first."
                );
                let old = self.installed(id).map(|v| v.0.clone());
                if let Some((previous, old_file)) = self.installed(id) {
                    if old_file["modId"] != id {
                        ensure!(
                            published(&f["fileDate"])
                                .zip(published(&old_file["fileDate"]))
                                .is_some_and(|(n, o)| n > o),
                            "Linked release must be newer than the installed file."
                        );
                    }
                    ensure!(
                        previous.ends_with(".jar"),
                        "{} is disabled. Review it first.",
                        previous
                    );
                    ensure!(
                        old_file["id"].is_null() || number(&old_file["id"])? < file,
                        "{} already has this or a newer release.",
                        previous
                    );
                    names.remove(&previous.to_lowercase());
                }
                ensure!(
                    !name.starts_with('.')
                        && names.insert(name.to_lowercase())
                        && !names.contains(&format!("{name}.disabled").to_lowercase()),
                    "Filename conflict for {name}."
                );
                ensure!(
                    changes
                        .insert(
                            id,
                            Change {
                                old,
                                file: f.clone(),
                                download
                            }
                        )
                        .is_none(),
                    "Duplicate project selection."
                );
            }
            let mut missing = BTreeSet::new();
            for c in changes.values() {
                for dep in relations(&c.file, 3) {
                    let target = self
                        .manual
                        .get(&dep)
                        .or_else(|| moves.get(&dep))
                        .unwrap_or(&dep);
                    if changes.contains_key(target) {
                        continue;
                    }
                    if let Some((name, _)) = self.known.get(target).or_else(|| self.known.get(&dep))
                    {
                        ensure!(
                            name.ends_with(".jar"),
                            "Required dependency {name} is disabled."
                        );
                    } else {
                        missing.insert(*target);
                    }
                }
            }
            ensure!(
                changes.len() + missing.len() <= 32,
                "More than 32 changes required. Review a smaller batch."
            );
            pending.clear();
            if missing.is_empty() {
                break;
            }
            let deps = rows("", &missing.iter().copied().collect::<Vec<_>>()).await?;
            migrations::missing(self, &deps, &changes, moves).await?;
            for id in missing {
                if moves.contains_key(&id) {
                    continue;
                }
                pending.push(
                    deps.iter()
                        .find(|p| p["id"] == id)
                        .and_then(|p| index(p, &self.game, self.kind))
                        .with_context(|| {
                            format!("No stable compatible release for dependency {id}.")
                        })?,
                );
            }
            if pending.is_empty() {
                break;
            }
        }
        ensure!(pending.is_empty(), "Dependency chain too deep.");
        let mut active: BTreeMap<_, _> = self
            .known
            .iter()
            .filter(|(_, v)| v.0.ends_with(".jar"))
            .map(|(&id, v)| (id, &v.1))
            .collect();
        for (&id, c) in &changes {
            active.insert(id, &c.file);
        }
        for (&old, &new) in &self.manual {
            if changes.contains_key(&new) {
                active.remove(&old);
            }
            if active.contains_key(&new) {
                moves.insert(old, new);
            }
        }
        let mut revised = changes.keys().copied().collect();
        migrations::apply(moves, &mut active, &mut revised)?;
        check_conflicts(&active, |id| revised.contains(&id))?;
        Ok(changes.into_values().collect())
    }
}

#[derive(Default, PartialEq, serde::Serialize)]
pub(super) struct ConfigTree {
    dirs: BTreeSet<String>,
    files: Hashes,
}

impl ConfigTree {
    pub(super) fn digest(&self) -> Result<String> {
        Ok(hex::encode(Sha256::digest(serde_json::to_vec(self)?)))
    }
}

#[test]
fn config_digest_tracks_missing_empty_and_modified() {
    let mut tree = ConfigTree::default();
    let absent = tree.digest().unwrap();
    tree.dirs.insert("config".into());
    let empty = tree.digest().unwrap();
    assert_ne!(absent, empty);
    tree.files.insert("options.json".into(), "first".into());
    let original = tree.digest().unwrap();
    assert_ne!(original, empty);
    tree.files.insert("options.json".into(), "second".into());
    assert_ne!(original, tree.digest().unwrap());
}

impl Target {
    pub(super) async fn config_tree(&self, root: &str) -> Result<ConfigTree> {
        let prefix = if root.is_empty() {
            String::new()
        } else {
            format!("{root}/")
        };
        let entries = self.list(&format!("/{root}")).await?;
        check(&entries)?;
        let mut tree = ConfigTree::default();
        if !has(&entries, "config") {
            return Ok(tree);
        }
        let mut todo = vec!["config".to_owned()];
        let mut names = vec![];
        let mut bytes = 0u64;
        while let Some(dir) = todo.pop() {
            for e in self.list(&format!("/{prefix}{dir}")).await? {
                let name = e.name.as_str();
                ensure!(
                    !e.symlink
                        && !e.r#virtual
                        && (e.directory ^ e.file)
                        && !matches!(name, "" | "." | "..")
                        && !name.contains(['/', '\\', ':'])
                        && !name.chars().any(char::is_control),
                    "Unsafe entry in /config."
                );
                let path = format!("{dir}/{name}");
                ensure!(path.len() <= 1024, "Config path too long.");
                if e.directory {
                    todo.push(path);
                    ensure!(
                        todo.len() + tree.dirs.len() < 256,
                        "Too many config directories."
                    );
                } else {
                    bytes = bytes.saturating_add(e.size);
                    ensure!(
                        names.len() < 4096 && bytes <= 256 * 1024 * 1024,
                        "Config exceeds 4096 files or 256 MiB."
                    );
                    names.push(path.strip_prefix("config/").unwrap().to_owned());
                }
            }
            tree.dirs.insert(dir);
        }
        tree.files = self
            .fingerprints(&format!("{prefix}config"), &names, w::Algorithm::Sha256)
            .await?;
        Ok(tree)
    }

    async fn copy_files(&self, from: &str, dir: &str, names: Vec<String>) -> Result<()> {
        use w::servers_server_files_copy_many::post::*;
        for batch in names.chunks(500) {
            let files = batch
                .iter()
                .map(|n| RequestBodyFiles {
                    from: format!("{from}/{n}").into(),
                    to: format!("{dir}/{n}").into(),
                })
                .collect();
            let r = self
                .client
                .post_servers_server_files_copy_many(
                    self.id,
                    &RequestBody {
                        root: "/".into(),
                        files,
                        overwrite: false,
                        foreground: true,
                    },
                )
                .await
                .map_err(|_| anyhow::anyhow!("Could not copy files. Check free space."))?;
            ensure!(
                matches!(r,Response::Ok(v) if v.copied==batch.len() as u64 && v.skipped.is_empty()),
                "Incomplete file copy."
            );
        }
        Ok(())
    }

    pub(super) async fn stage_mods(
        &self,
        files: &ModFiles,
        digest: &str,
        original: &Value,
        profile: Option<&[String; 2]>,
        stage: &str,
        backup: Uuid,
    ) -> Result<()> {
        let current = &mod_target(original, profile)?;
        ensure!(digest.len() == 64, "Review the changes first.");
        let scan = self.scan(current, files).await?;
        let (review, changes, links, mut moves) = scan.resolve(files, current).await?;
        ensure!(
            review["digest"] == digest,
            "Files or dependency choices changed. Review again."
        );
        self.mkdir(stage).await?;
        let dir = format!("{stage}/mods");
        self.mkdir(&dir).await?;
        let mut expected = scan.hashes.clone();
        for c in &changes {
            if let Some(old) = &c.old {
                expected.remove(old);
            }
        }
        ensure!(expected.len() + changes.len() <= 1000, "Too many files.");
        progress(self.id, "Copying unchanged mods");
        self.copy_files("mods", &dir, expected.keys().cloned().collect())
            .await?;
        let client = reqwest::Client::builder()
            .user_agent(crate::modrinth::AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(90))
            .build()?;
        for c in &changes {
            let name = c.file["fileName"].as_str().unwrap();
            progress(self.id, &format!("Verifying {name}"));
            let size = c.file["fileLength"].as_u64().unwrap() as usize;
            let data = if c.file["id"].is_string() {
                mrpack::fetch_file(
                    &client,
                    &c.download.url,
                    c.file["sha512"].as_str().context("Missing checksum.")?,
                    size as u64,
                    name,
                )
                .await?
            } else {
                catalog::manifest::fetch(&client, c.download.url.clone(), size).await?
            };
            ensure!(
                size == data.len()
                    && hex::encode(sha1::Sha1::digest(&data))
                        .eq_ignore_ascii_case(&c.download.hash),
                "Checksum mismatch for {name}."
            );
            ensure!(
                !catalog::manifest::client_only(&data, &scan.loader)?,
                "{name} is client-only."
            );
            self.write_staged(stage, &format!("mods/{name}"), data)
                .await?;
            expected.insert(name.to_string(), c.download.hash.to_ascii_lowercase());
        }
        if matches!(files, ModFiles::Mixed { .. }) {
            progress(self.id, "Checking combined mod dependencies");
            let (mut cf, mut mr) =
                tokio::try_join!(self.cf_matches(&dir, &expected), rinth::matches(&expected))?;
            for (&old, &new) in &scan.manual {
                if cf
                    .iter()
                    .any(|(name, id, _)| *id == new && name.ends_with(".jar"))
                {
                    moves.insert(old, new);
                }
            }
            migrations::staged(&scan, &links, &cf, &mr, &mut moves).await?;
            link_replacements(&links, &moves, &mut cf, &mut mr)?;
            let changed: BTreeSet<_> = changes
                .iter()
                .map(|c| c.file["fileName"].as_str().unwrap())
                .collect();
            let mut active = BTreeMap::new();
            let mut revised = BTreeSet::new();
            let mut seen = BTreeSet::new();
            for (name, id, f) in &cf {
                ensure!(
                    seen.insert(*id),
                    "Duplicate CurseForge project {id} in combined update."
                );
                if name.ends_with(".jar") {
                    active.insert(*id, f);
                    if changed.contains(name.as_str()) {
                        revised.insert(*id);
                    }
                }
            }
            migrations::apply(&moves, &mut active, &mut revised)?;
            check_conflicts(&active, |id| revised.contains(&id))?;
            for c in &changes {
                if c.file["id"].is_number() {
                    ensure!(
                        relations(&c.file, 3).all(|id| active.contains_key(&id)),
                        "A required CurseForge mod is missing in the combined update for {}.",
                        c.file["fileName"]
                    );
                }
            }
            for (old, new) in &scan.linked {
                if let (Id::Mr(a), Id::Mr(b)) = (old, new)
                    && !mr.iter().any(|(_, id, _)| id == a)
                    && let Some((name, _, v)) = mr.iter().find(|(_, id, _)| id == b)
                {
                    mr.push((*name, a.clone(), v.clone()));
                }
            }
            rinth::check_combined(&mr, &changed, &changes)?;
        }
        progress(self.id, "Backing up and verifying /config");
        let config = self.config_tree("").await?;
        for dir in &config.dirs {
            self.mkdir(&format!("{stage}/{dir}")).await?;
        }
        self.copy_files(
            "config",
            &format!("{stage}/config"),
            config.files.keys().cloned().collect(),
        )
        .await?;
        ensure!(
            self.config_tree(stage).await? == config && self.config_tree("").await? == config,
            "Config changed during staging. Try again."
        );
        let mut next = current.clone();
        if original.is_null() {
            next["initialMods"] = json!(self.initial_mod_hash("").await?);
        } else if let Some(obj) = next.as_object_mut() {
            obj.remove("initialMods");
        }
        ensure!(
            self.flat(&dir).await? == expected
                && self.live_mods(current).await? == scan.hashes
                && &self.receipt().await? == original,
            "Mod files changed during staging."
        );
        let mut sources = BTreeMap::new();
        for hash in expected.values() {
            if let Some(source) = recorded_source(current, hash) {
                sources.insert(hash, source);
            }
        }
        for c in &changes {
            let hash = &expected[c.file["fileName"].as_str().unwrap()];
            sources.insert(hash, c.source());
        }
        next["modSources"] = json!(sources);
        next["modConfigHash"] = json!(config.digest()?);
        next["modBackup"] = json!(backup);
        self.write_receipt(stage, &next).await
    }
}

#[test]
fn matches_exact_stable_release() {
    let project = json!({"gameId":432,"classId":6,"latestFilesIndexes":[
    {"gameVersion":"1.21.1","modLoader":4,"releaseType":1,"fileId":10},
    {"gameVersion":"1.21.1","modLoader":4,"releaseType":2,"fileId":11},
    {"gameVersion":"1.21.1","modLoader":6,"releaseType":1,"fileId":12}]});
    assert_eq!(index(&project, "1.21.1", 4), Some(10));
    assert_eq!(index(&project, "1.21", 4), None);
    assert_eq!(index(&project, "1.21.1", 1), None);
    let f = json!({"hashes":[{"algo":1,"value":"ABC"}]});
    assert!(matches_file(&f, "abc"));
    assert!(!matches_file(&f, "abd"));
}

#[test]
fn manual_routes_follow_one_jar_and_reject_duplicates() {
    let cf = Id::Cf(11);
    let mr = Id::Mr("abc".into());
    let jar = "original.jar".to_string();
    let scan = |old: Id, new: Id| Scan {
        manual: Moves::new(),
        routes: BTreeMap::new(),
        linked: vec![(old, new)],
        mr: None,
        cross_catalog: true,
        hashes: Hashes::new(),
        known: BTreeMap::from([(11, (jar.clone(), json!({"fileDate":"before"})))]),
        game: "1.21.1".into(),
        loader: "Fabric".into(),
        kind: 4,
    };
    let mut forward = scan(cf.clone(), mr.clone());
    forward.route(BTreeMap::new()).unwrap();
    assert!(!forward.allowed(&cf, &jar));
    assert_eq!(forward.mr.unwrap()["abc"].1["date_published"], "before");
    let mirrored = BTreeMap::from([(
        "abc".to_owned(),
        (jar.clone(), json!({"date_published":"before"})),
    )]);
    let mut reverse = scan(mr.clone(), Id::Cf(12));
    reverse.route(mirrored.clone()).unwrap();
    assert_eq!(reverse.installed(12).unwrap().0, jar);
    assert!(!reverse.allowed(&mr, &jar));
    let mut moved = scan(mr.clone(), Id::Mr("def".into()));
    moved.route(mirrored).unwrap();
    assert_eq!(moved.mr.unwrap()["def"].0, jar);
    assert!(
        scan(cf, mr)
            .route(BTreeMap::from([(
                "abc".into(),
                ("other.jar".into(), json!({}))
            )]))
            .is_err()
    );
}
