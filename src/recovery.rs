// Keep the move plan on the panel, outside game-writable storage.
use super::*;
use std::{collections::BTreeSet, fs, io::Write, path::PathBuf};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Swap {
    source: String,
    backup: Uuid,
    old: Vec<String>,
    incoming: Vec<String>,
}

fn path(id: Uuid) -> PathBuf {
    PathBuf::from(format!(".brainafk-swap-{id}.json"))
}

pub fn pending(id: Uuid) -> Result<bool> {
    Ok(path(id).try_exists()?)
}

fn names(entries: &[DirectoryEntry]) -> Vec<String> {
    entries
        .iter()
        .filter(|e| managed(&e.name))
        .map(|e| e.name.to_string())
        .collect()
}

pub(super) fn destination(source: &str, id: Uuid) -> String {
    if source.starts_with(".cf-mod-config-") {
        format!(".cf-mod-config-backup-{id}")
    } else if source.starts_with(".cf-mod-") {
        format!(".cf-mod-backup-{id}")
    } else {
        format!(".cf-backup-{id}")
    }
}
fn scoped(source: &str, name: &str) -> bool {
    !source.starts_with(".cf-mod-")
        || matches!(name, "mods" | MARK)
        || (source.starts_with(".cf-mod-config-") && name == "config")
}
impl Swap {
    pub(super) fn record(
        id: Uuid,
        source: &str,
        backup: Uuid,
        old: &[DirectoryEntry],
        incoming: &[DirectoryEntry],
    ) -> Result<Self> {
        let txn = Self {
            source: source.into(),
            backup,
            old: names(old)
                .into_iter()
                .filter(|s| scoped(source, s))
                .collect(),
            incoming: names(incoming)
                .into_iter()
                .filter(|s| scoped(source, s))
                .collect(),
        };
        let bytes = serde_json::to_vec(&txn)?;
        let tmp = path(Uuid::new_v4()).with_extension("tmp");
        let file = fs::File::create_new(&tmp)
            .context("Cannot create recovery record. Check panel storage and pending recovery.")?;
        let publish = || -> Result<()> {
            (&file).write_all(&bytes)?;
            file.sync_all()?;
            fs::hard_link(&tmp, path(id)).context(
                "An unfinished swap already exists or panel storage cannot publish the journal.",
            )?;
            #[cfg(unix)]
            fs::File::open(".")?.sync_all()?;
            Ok(())
        };
        let result = publish();
        drop(file);
        let _ = fs::remove_file(tmp);
        result?;
        Ok(txn)
    }

    pub(super) fn moves(&self) -> Vec<(String, String)> {
        plan(
            &self.source,
            &destination(&self.source, self.backup),
            |n| self.old.iter().any(|s| s == n),
            |n| self.incoming.iter().any(|s| s == n),
        )
    }

    // A timed-out rename may already have succeeded on Wings. Only undo a
    // prefix if all three directories still agree with that exact state.
    fn completed(&self, actual: &BTreeSet<String>) -> Result<usize> {
        let mut expected: BTreeSet<_> = self
            .old
            .iter()
            .cloned()
            .chain(self.incoming.iter().map(|s| format!("{}/{s}", self.source)))
            .collect();
        if &expected == actual {
            return Ok(0);
        }
        for (i, (a, b)) in self.moves().into_iter().enumerate() {
            expected.remove(&a);
            expected.insert(b);
            if &expected == actual {
                return Ok(i + 1);
            }
        }
        bail!(
            "Unexpected folder layout. No recovery moves attempted. Keep the server offline and inspect Files."
        )
    }
}

pub(super) fn finish(id: Uuid) -> Result<()> {
    fs::remove_file(path(id))
        .context("Could not clear recovery record. Keep the server offline.")?;
    #[cfg(unix)]
    fs::File::open(".")?.sync_all()?;
    Ok(())
}

impl Target {
    pub(super) async fn recover(&self) -> Result<String> {
        let txn: Swap = serde_json::from_slice(
            &fs::read(path(self.id)).context("No readable recovery record.")?,
        )?;
        let mut actual = BTreeSet::new();
        let root = self.list("/").await?;
        check(&root)?;
        actual.extend(names(&root).into_iter().filter(|s| scoped(&txn.source, s)));
        let dest = destination(&txn.source, txn.backup);
        for dir in [&txn.source, &dest] {
            let mut parent = String::new();
            let mut entries = root.clone();
            for name in dir.split('/') {
                ensure!(
                    !matches!(name, "" | "." | "..")
                        && !name.contains('\\')
                        && entries.iter().any(|e| e.name.as_str() == name
                            && e.directory
                            && !e.symlink
                            && !e.r#virtual),
                    "Recovery folder missing or unsafe."
                );
                parent.push('/');
                parent.push_str(name);
                entries = self.list(&parent).await?;
            }
            check(&entries)?;
            actual.extend(names(&entries).iter().map(|n| format!("{dir}/{n}")));
        }
        let count = txn.completed(&actual)?;
        self.offline().await?;
        for (from, to) in txn.moves()[..count].iter().rev() {
            self.move_one(to, from).await?;
        }
        finish(self.id)?;
        Ok(format!(
            "Recovered the previous pack. Inspect {} and {dest} in Files before cleanup.",
            txn.source
        ))
    }
}

#[test]
fn recognizes_every_interruption_and_rejects_external_changes() {
    let txn = Swap {
        source: "stage".into(),
        backup: Uuid::new_v4(),
        old: vec!["mods".into(), "scripts".into()],
        incoming: vec!["mods".into(), MARK.into()],
    };
    let mut state = BTreeSet::from([
        "mods".into(),
        "scripts".into(),
        "stage/mods".into(),
        format!("stage/{MARK}"),
    ]);
    assert_eq!(txn.completed(&state).unwrap(), 0);
    for (i, (a, b)) in txn.moves().into_iter().enumerate() {
        state.remove(&a);
        state.insert(b);
        assert_eq!(txn.completed(&state).unwrap(), i + 1);
        state.insert("config".into());
        assert!(txn.completed(&state).is_err());
        state.remove("config");
    }
}

#[test]
fn journal_survives_reload_and_cannot_be_replaced() {
    let id = Uuid::new_v4();
    let backup = Uuid::new_v4();
    Swap::record(id, "stage", backup, &[], &[]).unwrap();
    assert!(pending(id).unwrap());
    assert!(Swap::record(id, "other", Uuid::new_v4(), &[], &[]).is_err());
    let loaded: Swap = serde_json::from_slice(&fs::read(path(id)).unwrap()).unwrap();
    assert_eq!(loaded.backup, backup);
    finish(id).unwrap();
    assert!(!pending(id).unwrap());
}

#[test]
fn mod_swaps_preserve_legacy_scope_and_isolate_configs() {
    let stage = ".cf-mod-config-stage-example";
    let backup = destination(stage, Uuid::nil());
    for dir in [stage, &backup] {
        assert!(scoped(dir, "config") && scoped(dir, MARK) && scoped(dir, "mods"));
        assert!(!scoped(dir, "defaultconfigs") && !scoped(dir, "scripts"));
    }
    let source = ".cf-mod-stage-example";
    assert!(scoped(source, MARK) && scoped(source, "mods") && !scoped(source, "config"));
    assert!(scoped(".cf-stage-example", "config"));
    assert!(destination(source, Uuid::nil()).starts_with(".cf-mod-backup-"));
}

#[test]
fn interrupted_mod_update_can_reverse_every_move_including_config() {
    let folders = vec!["mods".to_owned(), "config".to_owned(), MARK.to_owned()];
    let txn = Swap {
        source: ".cf-mod-config-stage-example".into(),
        backup: Uuid::new_v4(),
        old: folders.clone(),
        incoming: folders,
    };
    let moves = txn.moves();
    assert_eq!(moves.len(), 6);
    let initial: BTreeSet<_> = moves.iter().map(|(from, _)| from.clone()).collect();
    for count in 0..=moves.len() {
        let mut state = initial.clone();
        for (from, to) in &moves[..count] {
            assert!(state.remove(from));
            assert!(state.insert(to.clone()));
        }
        let completed = txn.completed(&state).unwrap();
        assert_eq!(completed, count);
        for (from, to) in moves[..completed].iter().rev() {
            assert!(state.remove(to));
            assert!(state.insert(from.clone()));
        }
        assert_eq!(state, initial);
    }
}
