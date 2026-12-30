use super::*;
use anyhow::{Context, Result, ensure};
use shared::extensions::background_tasks::BackgroundTaskBuilder;
use shared::models::{ByUuid, server::Server};

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Rule {
    server: Uuid,
    owner: Uuid,
    project: Project,
    game: String,
    loader: String,
    #[serde(default)]
    preserve: Vec<String>,
}
#[derive(Deserialize, Clone)]
#[serde(untagged)]
enum Project {
    CurseForge(u32),
    Modrinth(String),
}

pub fn restricted() -> bool {
    std::env::var("MODPACKS_ADMIN_ONLY").is_ok_and(|s| !matches!(s.as_str(), "" | "0" | "false"))
}
fn parse(s: &str) -> Result<Vec<Rule>> {
    let rules: Vec<Rule> = serde_json::from_str(s)?;
    let mut used = std::collections::HashSet::new();
    for r in &rules {
        ensure!(
            (match &r.project {
                Project::CurseForge(n) => *n > 0,
                Project::Modrinth(id) => modrinth::valid(id),
            }) && used.insert(r.server)
                && !r.game.is_empty()
                && r.game.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                && matches!(r.loader.as_str(), "Fabric" | "Quilt" | "Forge" | "NeoForge"),
            "Invalid rule or duplicate server."
        );
        install::validate_preserve(&r.preserve)?;
    }
    Ok(rules)
}
fn parse_time(value: &str) -> Result<chrono::NaiveTime> {
    let t = chrono::NaiveTime::parse_from_str(value, "%H:%M")?;
    ensure!(
        t.format("%H:%M").to_string() == value,
        "Expected HH:MM in UTC."
    );
    Ok(t)
}
fn time() -> Result<chrono::NaiveTime> {
    parse_time(&std::env::var("MODPACKS_DAILY_TIME").unwrap_or_else(|_| "04:00".into()))
}
pub fn daily_time() -> Option<String> {
    time().ok().map(|t| t.format("%H:%M").to_string())
}
fn rules() -> Result<Vec<Rule>> {
    time()?;
    parse(&std::env::var("MODPACKS_DAILY").unwrap_or_else(|_| "[]".into()))
}
pub fn scheduled(id: Uuid, controls: Controls) -> bool {
    rules().is_ok_and(|v| v.iter().any(|r| r.server == id && controls.enabled(r)))
}
pub fn status(controls: Controls) -> Value {
    json!({"time":daily_time(),"adminOnly":restricted()||controls.admin_only,"hostLock":restricted(),"controls":controls,"daily":rules().ok().map(|r|r.iter().filter(|rule|controls.enabled(rule)).count())})
}

fn next(rule: &Rule, old: &Value, versions: &Value) -> Option<u32> {
    let matches = |tags: &Value| {
        tags.as_array().is_some_and(|t| {
            t.iter().any(|v| v == &rule.game) && t.iter().any(|v| v == &rule.loader)
        })
    };
    let Project::CurseForge(id) = rule.project else {
        return None;
    };
    if old["project"] != id || !matches(&old["tags"]) {
        return None;
    }
    let current = old["file"].as_u64()?;
    versions
        .as_array()?
        .iter()
        .filter(|v| v["channel"] == 1 && matches(&v["tags"]))
        .filter_map(|v| v["id"].as_u64())
        .filter(|&f| f > current)
        .max()?
        .try_into()
        .ok()
}

fn mr_next<'a>(rule: &Rule, old: &Value, rows: &'a Value) -> Option<&'a str> {
    let Project::Modrinth(id) = &rule.project else {
        return None;
    };
    if old["project"] != "mrpack"
        || old["modrinth"]["project"] != *id
        || old["tags"] != json!([rule.game, rule.loader])
    {
        return None;
    }
    let rows = rows.as_array()?;
    let date = |v: &Value| chrono::DateTime::parse_from_rfc3339(v["published"].as_str()?).ok();
    let current = date(
        rows.iter()
            .find(|v| v["id"] == old["modrinth"]["version"])?,
    )?;
    let loader = rule.loader.to_ascii_lowercase();
    rows.iter()
        .filter(|v| {
            v["channel"] == "release"
                && v["games"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x == &rule.game))
                && v["loaders"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x == &loader))
        })
        .filter_map(|v| Some((date(v)?, v["id"].as_str()?)))
        .filter(|(d, _)| *d > current)
        .max()
        .map(|(_, id)| id)
}

async fn scheduled_action(rule: &Rule, current: &Value) -> Result<Option<Action>> {
    Ok(Some(match &rule.project {
        Project::CurseForge(project) => {
            ensure!(
                current["project"] == *project,
                "Project changed. Review update settings."
            );
            let versions = catalog::releases(*project, 0).await?;
            let Some(file) = next(rule, current, &versions["versions"]) else {
                return Ok(None);
            };
            Action::Install {
                project: *project,
                file,
                verify: false,
                manifest: None,
                preserve: rule.preserve.clone(),
            }
        }
        Project::Modrinth(project) => {
            ensure!(
                current["modrinth"]["project"] == *project
                    && current["tags"] == json!([rule.game, rule.loader]),
                "Modrinth project or target changed."
            );
            let versions = modrinth::versions(project).await?;
            let Some(version) = mr_next(rule, current, &versions["versions"]) else {
                return Ok(None);
            };
            let preview = install::Target::preview_remote(project, version).await?;
            ensure!(
                preview["tags"] == current["tags"]
                    && preview["required"].is_string()
                    && preview["required"] == current["required"],
                "New release requires a different runtime. Review manually."
            );
            Action::Modrinth {
                project: project.clone(),
                version: version.into(),
                hash: preview["file"]
                    .as_str()
                    .context("Missing archive fingerprint.")?
                    .into(),
                preserve: rule.preserve.clone(),
            }
        }
    }))
}

async fn apply(state: &State, rule: &Rule) -> Result<String> {
    let server = Server::by_uuid_optional(&state.database, rule.server)
        .await?
        .context("Server missing")?;
    ensure!(
        server.owner.uuid == rule.owner
            && server.status.is_none()
            && !server.suspended
            && server.destination_node.is_none(),
        "Server changed or unavailable."
    );
    ensure!(
        crate::minecraft(&server.egg.name),
        "Unrecognized Minecraft egg."
    );
    let client = server
        .node
        .fetch_cached(&state.database)
        .await?
        .api_client(&state.database)
        .await?;
    let t = install::Target {
        links: vec![],
        cross_catalog: false,
        client,
        id: rule.server,
    };
    t.offline().await?;
    ensure!(
        !install::recovery::pending(rule.server)?,
        "Recovery pending."
    );
    let current = t.receipt().await?;
    let Some(action) = scheduled_action(rule, &current).await? else {
        return Ok("No newer matching stable release.".into());
    };
    ensure!(t.receipt().await? == current, "Pack changed.");
    t.run(action, None).await
}

pub async fn register(builder: BackgroundTaskBuilder) -> BackgroundTaskBuilder {
    let rules = match rules() {
        Ok(v) => v,
        Err(_) => {
            tracing::error!(
                "Invalid MODPACKS_DAILY or MODPACKS_DAILY_TIME. Scheduled updates disabled."
            );
            return builder;
        }
    };
    if !rules.is_empty() {
        let Ok(time) = time() else { return builder };
        let cron = format!("0 {} * * *", time.format("%-M %-H"));
        builder
            .add_cron_task(
                "brainafk_daily_modpacks",
                cron.parse().expect("Validated daily cron"),
                move |state| {
                    let rules = rules.clone();
                    async move {
                        for rule in rules {
                            if !controls(&state).await.is_ok_and(|c| c.enabled(&rule)) {
                                continue;
                            }
                            let id = rule.server;
                            if reserve(id, "Checking scheduled updates").is_err() {
                                continue;
                            }
                            let state = state.clone();
                            let result =
                                tokio::spawn(async move { apply(&state, &rule).await }).await;
                            let (failed, message) = match result {
                                Ok(Ok(msg)) => (false, msg),
                                Ok(Err(e)) => {
                                    (true, format!("Scheduled update skipped or failed. {e}"))
                                }
                                Err(_) => (true, "Scheduled task interrupted. Check Files.".into()),
                            };
                            tracing::info!(server=%id,failed,"Daily modpack task: {message}");
                            JOBS.lock().unwrap().insert(
                                id,
                                Job {
                                    running: false,
                                    failed,
                                    message,
                                },
                            );
                        }
                        Ok(())
                    }
                },
            )
            .await;
    }
    builder
}

#[test]
fn scheduled_updates_pin_project_and_compatibility() {
    let rule = Rule {
        server: Uuid::new_v4(),
        owner: Uuid::new_v4(),
        game: "1.21.1".into(),
        loader: "Fabric".into(),
        project: Project::CurseForge(5),
        preserve: vec![],
    };
    let old = json!({"project":5,"file":30,"tags":["1.21.1","Fabric"]});
    let versions = json!([{"channel":2,"id":50,"tags":["1.21.1","Fabric"]},{"channel":1,"id":45,"tags":["1.21.1","Forge"]},{"channel":1,"id":40,"tags":["1.21.1","Fabric"]}]);
    assert_eq!(next(&rule, &old, &versions), Some(40));
    assert_eq!(
        next(
            &rule,
            &json!({"project":4,"file":30,"tags":["1.21.1","Fabric"]}),
            &versions
        ),
        None
    );
    assert!(parse("[{}]").is_err());
}

#[test]
fn scheduled_modrinth_matches() {
    let input = json!([{"server":Uuid::new_v4(),"owner":Uuid::new_v4(),"project":"2wkV8mHp","game":"1.21.1","loader":"Fabric"}]);
    let r = parse(&input.to_string()).unwrap().pop().unwrap();
    let mut old = json!({"project":"mrpack","modrinth":{"project":"2wkV8mHp","version":"A"},"tags":["1.21.1","Fabric"]});
    let v = |id: &str, d: u8, c: &str, l: &str| json!({"id":id,"published":format!("2025-01-0{d}T10:00:00Z"),"games":["1.21.1"],"channel":c,"loaders":[l]});
    let rows = json!([
        v("C", 3, "release", "fabric"),
        v("D", 4, "beta", "fabric"),
        v("A", 1, "release", "fabric"),
        v("E", 5, "release", "forge"),
        v("B", 2, "release", "fabric")
    ]);
    assert_eq!(mr_next(&r, &old, &rows), Some("C"));
    old["modrinth"]["version"] = json!("C");
    assert_eq!(mr_next(&r, &old, &rows), None);
    old["modrinth"]["version"] = json!("missing");
    assert_eq!(mr_next(&r, &old, &rows), None);
    assert!(parse(&input.to_string().replace("2wkV8mHp", "../unsafe")).is_err());
}
#[tokio::test]
#[ignore]
async fn live_modrinth_schedule() -> Result<()> {
    let rule = Rule {
        server: Uuid::new_v4(),
        owner: Uuid::new_v4(),
        project: Project::Modrinth("2wkV8mHp".into()),
        game: "1.21.1".into(),
        loader: "Fabric".into(),
        preserve: vec![],
    };
    let mut old = install::Target::preview_remote("2wkV8mHp", "Kp9wE8bh").await?;
    assert!(
        matches!(scheduled_action(&rule,&old).await?,Some(Action::Modrinth{version,..}) if version=="XRr8CLqy")
    );
    old["required"] = json!("0.1.0");
    assert!(scheduled_action(&rule, &old).await.is_err());
    Ok(())
}

#[test]
fn daily_utc_time() {
    for s in ["00:00", "04:00", "23:59"] {
        let t = parse_time(s).unwrap();
        assert_eq!(t.format("%H:%M").to_string(), s);
    }
    for s in ["", "7:00", "24:00", "00:60", "* * * * *", "04:00 UTC"] {
        assert!(parse_time(s).is_err());
    }
}

#[derive(Clone, Copy, Deserialize, serde::Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Controls {
    pub curseforge: bool,
    pub modrinth: bool,
    pub imports: bool,
    pub addons: bool,
    pub admin_only: bool,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            curseforge: true,
            modrinth: true,
            imports: true,
            addons: true,
            admin_only: false,
        }
    }
}
impl Controls {
    pub fn mods(self, files: &crate::ModFiles) -> bool {
        self.addons
            && match files {
                crate::ModFiles::CurseForge(_) => self.curseforge,
                crate::ModFiles::Mixed { .. } => self.curseforge && self.modrinth,
                crate::ModFiles::Modrinth { .. } => self.modrinth,
            }
    }
    pub fn permits(self, action: &Action) -> bool {
        match action {
            Action::Install { .. } => self.curseforge,
            Action::Addon { files, .. } => self.mods(files),
            Action::Modrinth { .. } => self.modrinth,
            Action::Import { .. } => self.modrinth && self.imports,
            Action::Restore { .. }
            | Action::UndoMods { .. }
            | Action::Recover
            | Action::Trash { .. }
            | Action::Verify
            | Action::Toggle { .. } => true,
        }
    }
    fn enabled(self, rule: &Rule) -> bool {
        match rule.project {
            Project::CurseForge(_) => self.curseforge,
            Project::Modrinth(_) => self.modrinth,
        }
    }
}

pub async fn controls(state: &State) -> Result<Controls> {
    Ok(state
        .settings
        .get()
        .await?
        .find_extension_settings::<credentials::Credential>()?
        .controls)
}

pub async fn save(
    p: GetPermissionManager,
    state: GetState,
    Json(controls): Json<Controls>,
) -> ApiResponseResult {
    if !p.is_unrestricted_admin() {
        return ApiResponse::error("Unrestricted administrator access required.")
            .with_status(StatusCode::FORBIDDEN)
            .ok();
    }
    state
        .cache
        .ratelimit("brainafk/policy", 12, 60, "panel")
        .await?;
    let mut settings = state.settings.get_mut().await?;
    settings
        .find_mut_extension_settings::<credentials::Credential>()?
        .controls = controls;
    settings.save().await?;
    ApiResponse::new_serialized(json!({"ok":true})).ok()
}

#[test]
fn controls_keep_recovery_available() {
    let mut c = Controls::default();
    let addon = Action::Addon {
        profile: None,
        files: crate::ModFiles::CurseForge(vec![2]),
        digest: String::new(),
    };
    let import = Action::Import {
        name: "test.mrpack".into(),
        hash: String::new(),
    };
    let pack = Action::Install {
        project: 1,
        file: 2,
        verify: false,
        manifest: None,
        preserve: vec![],
    };
    assert!(c.permits(&addon) && c.permits(&import) && c.permits(&pack));
    let mr = crate::ModFiles::Modrinth {
        versions: vec!["abc".into()],
    };
    let mixed: crate::ModFiles =
        serde_json::from_value(serde_json::json!({"curseforge":[1],"versions":["abc"]})).unwrap();
    assert!(matches!(mixed, crate::ModFiles::Mixed { .. }) && c.mods(&mixed));
    c.modrinth = false;
    assert!(!c.mods(&mixed));
    c.modrinth = true;
    c.curseforge = false;
    assert!(!c.mods(&mixed));
    assert!(c.mods(&mr) && !c.permits(&addon));
    c.curseforge = true;
    c.addons = false;
    assert!(!c.mods(&mr));
    c.imports = false;
    assert!(!c.permits(&addon) && !c.permits(&import) && c.permits(&pack));
    c = Controls {
        curseforge: false,
        modrinth: false,
        ..Default::default()
    };
    assert!(!c.permits(&pack) && !c.permits(&addon) && !c.permits(&import));
    assert!(
        c.permits(&Action::Recover)
            && c.permits(&Action::Restore {
                backup: Uuid::nil(),
                file: None
            })
    );
    assert!(serde_json::from_value::<Controls>(json!({"adminOnly":false})).is_err());
    assert_eq!(serde_json::from_value::<Controls>(json!(c)).unwrap(), c);
}
