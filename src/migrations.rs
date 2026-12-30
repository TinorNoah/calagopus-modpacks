use super::*;

pub(super) type Moves = BTreeMap<u32, u32>;

fn repository(p: &Value) -> Option<&str> {
    let url = p["links"]["sourceUrl"].as_str()?.trim_end_matches('/');
    let (_, path) = url.strip_prefix("https://")?.split_once('/')?;
    let (owner, repo) = path.split_once('/')?;
    (!owner.is_empty() && !repo.is_empty()).then_some(url)
}

fn same_publisher(a: &Value, b: &Value) -> bool {
    let owner = |p: &Value| number(&p["authors"][0]["id"]).ok();
    [a, b]
        .iter()
        .all(|p| p["gameId"] == 432 && p["classId"] == 6)
        && owner(a).is_some_and(|id| owner(b) == Some(id))
        && repository(a).is_some_and(|url| repository(b) == Some(url))
}

fn compatible(file: &Value, game: &str, loader: &str) -> bool {
    file["gameVersions"]
        .as_array()
        .is_some_and(|tags| tags.contains(&json!(game)) && tags.contains(&json!(loader)))
}

fn confirm(
    moves: &mut Moves,
    old: &Value,
    new: &Value,
    a: &Value,
    b: &Value,
    scan: &Scan,
) -> Result<()> {
    let from = number(&old["modId"])?;
    let to = number(&new["modId"])?;
    ensure!(
        from != to
            && a["id"] == from
            && b["id"] == to
            && same_publisher(a, b)
            && compatible(old, &scan.game, &scan.loader)
            && compatible(new, &scan.game, &scan.loader)
            && published(&new["fileDate"])
                .zip(published(&old["fileDate"]))
                .is_some_and(|(n, o)| n > o),
        "Cannot verify CurseForge project move {from} → {to}. Check publisher, repository and release compatibility."
    );
    ensure!(
        !moves.contains_key(&to)
            && !moves.values().any(|id| *id == from)
            && moves.get(&from).is_none_or(|id| *id == to),
        "Ambiguous CurseForge migration for project {from}."
    );
    moves.insert(from, to);
    Ok(())
}

fn project(meta: &[Value], id: u32) -> Result<&Value> {
    meta.iter()
        .find(|p| p["id"] == id)
        .context("Missing project migration metadata.")
}

// Both JARs have already been matched by hash in both catalogs. A stable
// Modrinth project anchors the move; names and slugs are not evidence.
pub(super) async fn staged(
    scan: &Scan,
    links: &ProjectLinks,
    cf: &[(String, u32, Value)],
    mr: &[(&str, String, Value)],
    moves: &mut Moves,
) -> Result<()> {
    let mut pending = vec![];
    let mut ids = BTreeSet::new();
    for (name, (old_id, project_id)) in links {
        if let Some((_, id, f)) = cf.iter().find(|(n, _, _)| n == name)
            && id != old_id
        {
            if let Some(manual) = scan.manual.get(old_id) {
                ensure!(
                    manual == id,
                    "Staged project {id} conflicts with the saved link {old_id} → {manual}."
                );
                continue;
            }
            ensure!(
                mr.iter().any(|(n, p, _)| *n == name && p == project_id),
                "Cannot verify CurseForge project move {old_id} → {id}. Missing shared Modrinth identity for {name}."
            );
            ids.extend([*old_id, *id]);
            pending.push((*old_id, *id, f));
        }
    }
    let meta = rows("", &ids.into_iter().collect::<Vec<_>>()).await?;
    for (from, to, f) in pending {
        let (_, old) = scan.known.get(&from).context("Missing original project.")?;
        confirm(
            moves,
            old,
            f,
            project(&meta, from)?,
            project(&meta, to)?,
            scan,
        )?;
    }
    Ok(())
}

// On later installations an old project can be required even when its
// original JAR is gone. Rebuild the proof from a published compatible file.
pub(super) async fn missing(
    scan: &Scan,
    deps: &[Value],
    changes: &BTreeMap<u32, Change>,
    moves: &mut Moves,
) -> Result<()> {
    if !scan.cross_catalog || deps.is_empty() {
        return Ok(());
    }
    let mut files: BTreeMap<u32, &Value> = scan.known.iter().map(|(&id, (_, f))| (id, f)).collect();
    files.extend(changes.iter().map(|(&id, c)| (id, &c.file)));
    let meta = rows("", &files.keys().copied().collect::<Vec<_>>()).await?;
    let mut candidates = vec![];
    let mut ids = BTreeSet::new();
    for a in deps {
        for b in &meta {
            if same_publisher(a, b)
                && let Some(file) = index(a, &scan.game, scan.kind)
            {
                ids.insert(file);
                candidates.push((file, a, b));
            }
        }
    }
    if candidates.is_empty() {
        return Ok(());
    }
    ensure!(
        candidates.len() <= 128,
        "Too many possible project moves. Review fewer updates."
    );
    let old = rows("files", &ids.into_iter().collect::<Vec<_>>()).await?;
    let mut hashes = Hashes::new();
    let key = |f: &Value| format!("{}.jar", f["id"]);
    let mut pairs = vec![];
    for (file, a, b) in candidates {
        let prior = old
            .iter()
            .find(|f| f["id"] == file)
            .context("Missing dependency release.")?;
        let new = *files.get(&number(&b["id"])?).context("Unknown project.")?;
        for f in [prior, new] {
            let hash = f["hashes"]
                .as_array()
                .and_then(|hs| hs.iter().find(|h| h["algo"] == 1))
                .and_then(|h| h["value"].as_str())
                .context("Missing project checksum.")?;
            hashes.insert(key(f), hash.to_ascii_lowercase());
        }
        pairs.push((prior, new, a, b));
    }
    let matched: BTreeMap<_, _> = rinth::matches(&hashes)
        .await?
        .into_iter()
        .map(|(n, p, _)| (n, p))
        .collect();
    for (prior, new, a, b) in pairs {
        if let Some(id) = matched.get(key(prior).as_str())
            && matched.get(key(new).as_str()) == Some(id)
        {
            confirm(moves, prior, new, a, b, scan)?;
        }
    }
    Ok(())
}

pub(super) fn apply<'a>(
    moves: &Moves,
    active: &mut BTreeMap<u32, &'a Value>,
    revised: &mut BTreeSet<u32>,
) -> Result<()> {
    for (&old, &id) in moves {
        let file = *active
            .get(&id)
            .with_context(|| format!("Replacement project {id} is missing or disabled."))?;
        ensure!(
            active.insert(old, file).is_none(),
            "Both old and new CurseForge projects {old} and {id} are installed."
        );
        if revised.contains(&id) {
            revised.insert(old);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_consistent_identity_and_compatibility() {
        let a = json!({"id":23,"gameId":432,"classId":6,"authors":[{"id":8}],"links":{"sourceUrl":"https://github.com/example/mod/"}});
        let mut b = a.clone();
        b["id"] = json!(72);
        let old =
            json!({"modId":23,"gameVersions":["1.20","Fabric"],"fileDate":"2024-01-01T00:00:00Z"});
        let new =
            json!({"modId":72,"gameVersions":["1.20","Fabric"],"fileDate":"2025-01-01T00:00:00Z"});
        let scan = Scan {
            known: BTreeMap::new(),
            hashes: Hashes::new(),
            game: "1.20".into(),
            loader: "Fabric".into(),
            kind: 4,
            manual: Default::default(),
            routes: Default::default(),
            linked: vec![],
            mr: None,
            cross_catalog: true,
        };
        let mut moves = Moves::new();
        confirm(&mut moves, &old, &new, &a, &b, &scan).unwrap();
        let other = json!({"dependencies":[{"modId":23,"relationType":5}]});
        let mut active = BTreeMap::from([(72, &new), (42, &other)]);
        let mut revised = BTreeSet::from([72]);
        apply(&moves, &mut active, &mut revised).unwrap();
        assert!(check_conflicts(&active, |id| revised.contains(&id)).is_err());
        assert!(apply(&moves, &mut active, &mut revised).is_err());
        for (path, v) in [
            ("/authors/0/id", json!(9)),
            (
                "/links/sourceUrl",
                json!("https://github.com/example/other"),
            ),
            ("/links/sourceUrl", Value::Null),
        ] {
            let mut bad = b.clone();
            *bad.pointer_mut(path).unwrap() = v;
            assert!(confirm(&mut Moves::new(), &old, &new, &a, &bad, &scan).is_err());
        }
        for (field, v) in [
            ("gameVersions", json!(["Forge", "1.20"])),
            ("gameVersions", json!(["Fabric", "1.21"])),
            ("fileDate", old["fileDate"].clone()),
        ] {
            let mut bad = new.clone();
            bad[field] = v;
            assert!(confirm(&mut Moves::new(), &old, &bad, &a, &b, &scan).is_err());
        }
        assert!(confirm(&mut Moves::from([(23, 99)]), &old, &new, &a, &b, &scan).is_err());
    }
}
