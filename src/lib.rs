mod catalog;
mod credentials;
mod install;
mod links;
mod modrinth;
mod policy;

use axum::{Json, extract::Query, http::StatusCode, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};
use shared::{
    GetState, State,
    extensions::{Extension, ExtensionRouteBuilder},
    models::{
        server::{GetServer, GetServerActivityLogger},
        user::{GetAuthMethod, GetPermissionManager, GetUser},
    },
    response::{ApiResponse, ApiResponseResult},
};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};
use uuid::Uuid;

#[derive(Default)]
pub struct ExtensionStruct;

#[async_trait::async_trait]
impl Extension for ExtensionStruct {
    async fn settings_deserializer(
        &self,
        state: State,
    ) -> shared::extensions::settings::ExtensionSettingsDeserializer {
        credentials::SETTINGS.get_or_init(|| state.settings.clone());
        std::sync::Arc::new(credentials::Credential::default())
    }
    async fn initialize_background_tasks(
        &mut self,
        _: State,
        builder: shared::extensions::background_tasks::BackgroundTaskBuilder,
    ) -> shared::extensions::background_tasks::BackgroundTaskBuilder {
        policy::register(builder).await
    }
    async fn initialize_router(
        &mut self,
        _: State,
        builder: ExtensionRouteBuilder,
    ) -> ExtensionRouteBuilder {
        builder
            .add_admin_api_router(|r| {
                r.route("/extensions/in.brainafk.modpacks/health", get(health))
                    .route(
                        "/extensions/in.brainafk.modpacks/policy",
                        axum::routing::post(policy::save),
                    )
                    .route(
                        "/extensions/in.brainafk.modpacks/key",
                        axum::routing::post(credentials::change),
                    )
            })
            .add_client_server_api_router(|r| {
                r.route("/extensions/in.brainafk.modpacks/catalog", get(browse))
                    .route(
                        "/extensions/in.brainafk.modpacks/modrinth",
                        get(modrinth::browse),
                    )
                    .route(
                        "/extensions/in.brainafk.modpacks/mods",
                        axum::routing::post(mod_review),
                    )
                    .route(
                        "/extensions/in.brainafk.modpacks/links",
                        axum::routing::post(links::change),
                    )
                    .route("/extensions/in.brainafk.modpacks/snapshot", get(snapshot))
                    .route("/extensions/in.brainafk.modpacks/import", get(preview))
                    .route(
                        "/extensions/in.brainafk.modpacks/runtime",
                        get(runtime).post(launcher),
                    )
                    .route("/extensions/in.brainafk.modpacks", get(status).post(start))
            })
    }
}

async fn health(p: GetPermissionManager, state: GetState) -> ApiResponseResult {
    p.has_admin_permission("extensions.read")?;
    state
        .cache
        .ratelimit("brainafk/health", 10, 60, "panel")
        .await?;
    let (key, source) = credentials::current().await?;
    let controls = policy::controls(&state).await?;
    let probe = if controls.curseforge {
        catalog::probe(&key).await
    } else {
        Ok(())
    };
    ApiResponse::new_serialized(json!({"keySource":source,"canManageKey":p.is_unrestricted_admin(),"policy":policy::status(controls),"ok":probe.is_ok(),"error":probe.err().map(|e|e.to_string()),"version":env!("CARGO_PKG_VERSION"),"folders":install::FOLDERS})).ok()
}

#[derive(Deserialize, Default)]
struct Search {
    #[serde(default)]
    mods: bool,
    #[serde(default)]
    manifest: bool,
    q: Option<String>,
    saved: Option<String>,
    game: Option<String>,
    loader: Option<u8>,
    category: Option<u32>,
    sort: Option<u8>,
    file: Option<u32>,
    project: Option<u32>,
    #[serde(default)]
    page: u32,
}

async fn browse(
    state: GetState,
    server: GetServer,
    p: GetPermissionManager,
    Query(s): Query<Search>,
) -> ApiResponseResult {
    let controls = policy::controls(&state).await?;
    if !controls.curseforge || (s.mods && !controls.addons) {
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
        .ratelimit("brainafk/modpacks", 30, 60, server.uuid.to_string())
        .await?;
    let result = match s.project {
        Some(id) if s.manifest && s.file.is_some() => {
            state
                .cache
                .ratelimit("brainafk/manifest", 4, 60, server.uuid.to_string())
                .await?;
            match tokio::time::timeout(
                std::time::Duration::from_secs(50),
                catalog::manifest::inspect(id, s.file.unwrap()),
            )
            .await
            {
                Ok(result) => result,
                Err(_) => Err(anyhow::anyhow!("Manifest inspection timed out.")),
            }
        }
        Some(id) if s.mods => catalog::mod_files(id, &s).await,
        Some(id) if s.file.is_some() => catalog::download(id, s.file.unwrap())
            .await
            .map(|d| d.receipt),
        Some(id) => catalog::releases(id, s.page).await,
        None => match &s.saved {
            Some(ids) => catalog::bookmarks(ids).await,
            None => catalog::search(&s).await,
        },
    };
    match result {
        Ok(data) => ApiResponse::new_serialized(data).ok(),
        Err(e) => ApiResponse::error(e.to_string())
            .with_status(StatusCode::BAD_GATEWAY)
            .ok(),
    }
}

#[derive(Deserialize, serde::Serialize, Clone)]
#[serde(untagged, deny_unknown_fields)]
enum ModFiles {
    CurseForge(Vec<u32>),
    Mixed {
        curseforge: Vec<u32>,
        versions: Vec<String>,
    },
    Modrinth {
        versions: Vec<String>,
    },
}

#[derive(Deserialize, serde::Serialize, Clone)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Action {
    Install {
        project: u32,
        file: u32,
        #[serde(default)]
        verify: bool,
        #[serde(default)]
        manifest: Option<String>,
        #[serde(default)]
        preserve: Vec<String>,
    },
    Toggle {
        name: String,
    },
    Import {
        name: String,
        hash: String,
    },
    Modrinth {
        project: String,
        version: String,
        hash: String,
        #[serde(skip)]
        preserve: Vec<String>,
    },
    Addon {
        profile: Option<[String; 2]>,
        files: ModFiles,
        digest: String,
    },
    UndoMods {
        backup: Uuid,
    },
    Verify,
    Restore {
        backup: Uuid,
        file: Option<Value>,
    },
    Trash {
        backup: Uuid,
        #[serde(default)]
        scope: install::BackupScope,
    },
    Recover,
}

#[derive(Clone, Default, serde::Serialize)]
struct Job {
    running: bool,
    failed: bool,
    message: String,
}
static JOBS: LazyLock<Mutex<HashMap<Uuid, Job>>> = LazyLock::new(Default::default);
fn progress(id: Uuid, text: &str) {
    if let Some(job) = JOBS.lock().unwrap().get_mut(&id) {
        job.message = text.into();
    }
}
fn minecraft(name: &str) -> bool {
    let egg = name.to_ascii_lowercase();
    ["minecraft", "forge", "fabric", "quilt", "modrinth"]
        .iter()
        .any(|s| egg.contains(s))
}
async fn target(
    state: &GetState,
    server: &mut GetServer,
    p: &GetPermissionManager,
    user: &GetUser,
) -> Result<install::Target, ApiResponse> {
    if server.status.is_some() {
        return Err(
            ApiResponse::error("Wait for the current server operation to finish.")
                .with_status(StatusCode::CONFLICT),
        );
    }
    if !minecraft(&server.egg.name) {
        return Err(ApiResponse::error("Select a Minecraft modpack server.")
            .with_status(StatusCode::BAD_REQUEST));
    }
    let controls = policy::controls(state).await?;
    if ((policy::restricted() || controls.admin_only || user.uuid != server.owner.uuid)
        && !p.is_unrestricted_admin())
        || server.subuser_ignored_files.is_some()
    {
        return Err(ApiResponse::error(
            "Only the server owner or an administrator can manage packs.",
        )
        .with_status(StatusCode::FORBIDDEN));
    }
    for permission in [
        "files.read",
        "files.read-content",
        "files.create",
        "files.update",
        "files.delete",
        "files.archive",
    ] {
        p.has_server_permission(permission)?;
    }
    let client = server
        .node
        .fetch_cached(&state.database)
        .await?
        .api_client(&state.database)
        .await?;
    let links = state
        .settings
        .get()
        .await?
        .find_extension_settings::<credentials::Credential>()?
        .links
        .get(&format!("{}/{}", server.uuid, server.owner.uuid))
        .cloned()
        .unwrap_or_default();
    Ok(install::Target {
        links,
        cross_catalog: controls.curseforge && controls.modrinth,
        client,
        id: server.uuid,
    })
}

#[derive(Deserialize)]
struct Snapshot {
    backup: Uuid,
}
async fn snapshot(
    state: GetState,
    mut server: GetServer,
    p: GetPermissionManager,
    user: GetUser,
    Query(q): Query<Snapshot>,
) -> ApiResponseResult {
    let t = target(&state, &mut server, &p, &user).await?;
    match t.compare(q.backup).await {
        Ok(data) => ApiResponse::new_serialized(data).ok(),
        Err(e) => ApiResponse::error(e.to_string())
            .with_status(StatusCode::BAD_REQUEST)
            .ok(),
    }
}
#[derive(Deserialize)]
struct Archive {
    name: String,
}
// Wings' text reader refuses archives. Use Calagopus' short-lived, single-file download flow.
async fn archive_url(
    state: &GetState,
    server: &mut GetServer,
    user: &GetUser,
    auth: &GetAuthMethod,
    name: &str,
) -> Result<reqwest::Url, ApiResponse> {
    if !name.ends_with(".mrpack")
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control)
        || server.is_ignored(std::path::Path::new(name), false)
    {
        return Err(
            ApiResponse::error("Invalid archive name.").with_status(StatusCode::BAD_REQUEST)
        );
    }
    let node = server.node.fetch_cached(&state.database).await?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let token=node.create_jwt(&state.database,&state.jwt,&json!({
        "scope":"file-download","iss":"panel","sub":user.uuid,"aud":[],"exp":now+90,"iat":now,"jti":Uuid::new_v4(),
        "file_path":format!("/{name}"),"ignored_files":[],"server_uuid":server.uuid,
        "unique_id":Uuid::new_v4(),"credential":auth.api_key_uuid()
    })).await?;
    let mut url = node.url("/download/file");
    url.query_pairs_mut().append_pair("token", &token);
    Ok(url)
}
async fn preview(
    auth: GetAuthMethod,
    state: GetState,
    mut server: GetServer,
    p: GetPermissionManager,
    user: GetUser,
    Query(q): Query<Archive>,
) -> ApiResponseResult {
    let t = target(&state, &mut server, &p, &user).await?;
    state
        .cache
        .ratelimit("brainafk/preview", 6, 60, t.id.to_string())
        .await?;
    let controls = policy::controls(&state).await?;
    if !controls.modrinth || !controls.imports {
        return ApiResponse::error("Local imports are disabled.")
            .with_status(StatusCode::FORBIDDEN)
            .ok();
    }
    let url = archive_url(&state, &mut server, &user, &auth, &q.name).await?;
    match t.preview(&q.name, url).await {
        Ok(data) => ApiResponse::new_serialized(data).ok(),
        Err(e) => ApiResponse::error(e.to_string())
            .with_status(StatusCode::BAD_REQUEST)
            .ok(),
    }
}
async fn runtime(
    state: GetState,
    mut server: GetServer,
    p: GetPermissionManager,
    user: GetUser,
) -> ApiResponseResult {
    let t = target(&state, &mut server, &p, &user).await?;
    state
        .cache
        .ratelimit("brainafk/runtime", 15, 60, t.id.to_string())
        .await?;
    let result = async { install::runtime::plan(&t.receipt().await?).await }.await;
    match result {
        Ok(v) => ApiResponse::new_serialized(v).ok(),
        Err(e) => ApiResponse::error(e.to_string())
            .with_status(StatusCode::BAD_REQUEST)
            .ok(),
    }
}

async fn launcher(
    state: GetState,
    mut server: GetServer,
    p: GetPermissionManager,
    user: GetUser,
    logger: GetServerActivityLogger,
    Json(expected): Json<Value>,
) -> ApiResponseResult {
    let t = target(&state, &mut server, &p, &user).await?;
    p.has_server_permission("startup.update")?;
    if expected["kind"] != "Fabric" {
        p.has_server_permission("settings.install")?;
    }
    state
        .cache
        .ratelimit("brainafk/launcher", 4, 60, t.id.to_string())
        .await?;
    reserve(t.id, "Preparing server runtime")?;
    let id = t.id;
    tokio::spawn(async move {
        let result = tokio::spawn(async move { t.launcher(expected, &state, &server).await }).await;
        JOBS.lock().unwrap().remove(&id);
        match result {
            Ok(Ok(data)) => {
                logger.log("server:modpacks.launcher", data.clone()).await;
                ApiResponse::new_serialized(data).ok()
            }
            Ok(Err(e)) => ApiResponse::error(e.to_string())
                .with_status(StatusCode::BAD_REQUEST)
                .ok(),
            Err(_) => ApiResponse::error("Launcher setup interrupted.")
                .with_status(StatusCode::INTERNAL_SERVER_ERROR)
                .ok(),
        }
    })
    .await?
}

fn reserve(id: Uuid, message: &str) -> Result<(), ApiResponse> {
    let mut jobs = JOBS.lock().unwrap();
    if jobs.get(&id).is_some_and(|j| j.running) {
        return Err(ApiResponse::error("A pack change is already running.")
            .with_status(StatusCode::CONFLICT));
    }
    jobs.insert(
        id,
        Job {
            running: true,
            message: message.into(),
            ..Default::default()
        },
    );
    Ok(())
}

async fn status(
    state: GetState,
    mut server: GetServer,
    p: GetPermissionManager,
    user: GetUser,
) -> ApiResponseResult {
    let t = target(&state, &mut server, &p, &user).await?;
    let controls = policy::controls(&state).await?;
    let job = JOBS.lock().unwrap().get(&t.id).cloned().unwrap_or_default();
    let recovery = !job.running && install::recovery::pending(t.id).unwrap_or(true);
    let installed = if job.running || recovery {
        Value::Null
    } else {
        match t.receipt().await {
            Ok(v) => v,
            Err(e) => {
                return ApiResponse::error(e.to_string())
                    .with_status(StatusCode::BAD_GATEWAY)
                    .ok();
            }
        }
    };
    ApiResponse::new_serialized(
        json!({"projectLinks":t.links,"dailyTime":policy::daily_time(),"controls":controls,"daily":policy::scheduled(t.id,controls),"job":job,"recovery":recovery,"installed":installed,"folders":install::FOLDERS}),
    )
    .ok()
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum ModReview {
    Sources {
        sources: bool,
    },
    Tracked(ModFiles),
    Standalone {
        files: ModFiles,
        profile: [String; 2],
    },
}

async fn mod_review(
    state: GetState,
    mut server: GetServer,
    p: GetPermissionManager,
    user: GetUser,
    Json(request): Json<ModReview>,
) -> ApiResponseResult {
    let t = target(&state, &mut server, &p, &user).await?;
    let controls = policy::controls(&state).await?;
    let allowed = match &request {
        ModReview::Sources { sources } => {
            *sources && controls.addons && (controls.curseforge || controls.modrinth)
        }
        ModReview::Tracked(files) | ModReview::Standalone { files, .. } => controls.mods(files),
    };
    if !allowed {
        return ApiResponse::error("Individual mod installs are disabled.")
            .with_status(StatusCode::FORBIDDEN)
            .ok();
    }
    state
        .cache
        .ratelimit("brainafk/modreview", 10, 60, t.id.to_string())
        .await?;
    match tokio::time::timeout(std::time::Duration::from_secs(70), async {
        match request {
            ModReview::Sources { .. } => t.mod_sources(controls).await,
            ModReview::Tracked(files) => t.review_mods(&files, None).await,
            ModReview::Standalone { files, profile } => t.review_mods(&files, Some(&profile)).await,
        }
    })
    .await
    {
        Ok(Ok(v)) => ApiResponse::new_serialized(v).ok(),
        Ok(Err(e)) => ApiResponse::error(e.to_string())
            .with_status(StatusCode::BAD_REQUEST)
            .ok(),
        Err(_) => ApiResponse::error("Mod scan timed out.")
            .with_status(StatusCode::GATEWAY_TIMEOUT)
            .ok(),
    }
}
async fn start(
    auth: GetAuthMethod,
    state: GetState,
    mut server: GetServer,
    p: GetPermissionManager,
    user: GetUser,
    logger: GetServerActivityLogger,
    Json(action): Json<Action>,
) -> ApiResponseResult {
    let t = target(&state, &mut server, &p, &user).await?;
    if !policy::controls(&state).await?.permits(&action) {
        return ApiResponse::error(
            "This installation option is disabled by the panel administrator.",
        )
        .with_status(StatusCode::FORBIDDEN)
        .ok();
    }
    if matches!(action, Action::Trash { .. })
        && server
            .effective_trash(&*state.settings.get().await?)
            .retention
            .is_none()
    {
        return ApiResponse::error("Trash is disabled. Manage backups in Files.")
            .with_status(StatusCode::BAD_REQUEST)
            .ok();
    }
    let id = t.id;
    state
        .cache
        .ratelimit("brainafk/install", 6, 60, id.to_string())
        .await?;
    if matches!(
        action,
        Action::Verify | Action::Install { verify: true, .. }
    ) {
        p.has_server_permission("control.start")?;
        p.has_server_permission("control.read-console")?;
    }
    let archive = if let Action::Import { name, .. } = &action {
        Some(archive_url(&state, &mut server, &user, &auth, name).await?)
    } else {
        None
    };
    reserve(id, "Checking server and release")?;
    tokio::spawn(async move {
        let operation = action.clone();
        let result = tokio::spawn(async move { t.run(operation, archive).await }).await;
        let job = match result {
            Ok(Ok(message)) => Job {
                message,
                ..Default::default()
            },
            Ok(Err(e)) => Job {
                failed: true,
                message: format!("{e:#}"),
                running: false,
            },
            Err(_) => Job {
                failed: true,
                message: "Pack task interrupted. Check Files before restarting.".into(),
                running: false,
            },
        };
        let failed = job.failed;
        JOBS.lock().unwrap().insert(id, job);
        logger
            .log(
                "server:modpacks.change",
                json!({"request":action,"failed":failed}),
            )
            .await;
    });
    ApiResponse::new_serialized(json!({"accepted":true}))
        .with_status(StatusCode::ACCEPTED)
        .ok()
}
