use super::*;
use shared::extensions::settings::*;
use std::sync::{Arc, OnceLock};

pub static SETTINGS: OnceLock<Arc<shared::settings::Settings>> = OnceLock::new();

#[derive(Default)]
pub struct Credential {
    key: String,
    pub links: links::Saved,
    pub controls: policy::Controls,
}

#[async_trait::async_trait]
impl SettingsSerializeExt for Credential {
    async fn serialize(
        &self,
        serializer: SettingsSerializer,
    ) -> anyhow::Result<SettingsSerializer> {
        serializer
            .write_serde_setting("project_links", &self.links)?
            .write_serde_setting("controls", &self.controls)?
            .write_raw_encrypted_setting("curseforge_key", self.key.as_str())
            .await
    }
}

#[async_trait::async_trait]
impl SettingsDeserializeExt for Credential {
    async fn deserialize_boxed(
        &self,
        reader: SettingsDeserializer<'_>,
    ) -> anyhow::Result<ExtensionSettings> {
        let key = reader
            .read_raw_encrypted_setting("curseforge_key")
            .await?
            .unwrap_or_default();
        Ok(Box::new(Self {
            key: key.to_string(),
            links: reader
                .read_serde_setting::<Option<links::Saved>>("project_links")?
                .unwrap_or_default(),
            controls: reader
                .read_serde_setting::<Option<policy::Controls>>("controls")?
                .unwrap_or_default(),
        }))
    }
}

fn resolve(saved: String, host: String) -> (String, &'static str) {
    if !saved.is_empty() {
        (saved, "panel")
    } else if !host.trim().is_empty() {
        (host, "environment")
    } else {
        (String::new(), "missing")
    }
}

pub async fn current() -> anyhow::Result<(String, &'static str)> {
    let saved = match SETTINGS.get() {
        Some(settings) => settings
            .get()
            .await?
            .find_extension_settings::<Credential>()?
            .key
            .clone(),
        None => String::new(),
    };
    Ok(resolve(
        saved,
        std::env::var("CURSEFORGE_API_KEY").unwrap_or_default(),
    ))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Change {
    Save { key: String },
    Remove,
}

pub async fn change(
    p: GetPermissionManager,
    state: GetState,
    Json(change): Json<Change>,
) -> ApiResponseResult {
    if !p.is_unrestricted_admin() {
        return ApiResponse::error("Unrestricted administrator access required.")
            .with_status(StatusCode::FORBIDDEN)
            .ok();
    }
    state
        .cache
        .ratelimit("brainafk/key", 6, 60, "panel")
        .await?;
    let key = match change {
        Change::Remove => String::new(),
        Change::Save { key } => {
            let key = key.trim();
            if !valid(key) {
                return ApiResponse::error("Enter a valid CurseForge API key.")
                    .with_status(StatusCode::BAD_REQUEST)
                    .ok();
            }
            if catalog::probe(key).await.is_err() {
                return ApiResponse::error("Could not verify the key with CurseForge. Check the key and connection. No changes saved.").with_status(StatusCode::BAD_REQUEST).ok();
            }
            key.to_owned()
        }
    };
    let mut settings = state.settings.get_mut().await?;
    settings.find_mut_extension_settings::<Credential>()?.key = key;
    settings.save().await?;
    ApiResponse::new_serialized(json!({"ok":true})).ok()
}

fn valid(key: &str) -> bool {
    (1..=512).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic())
}

#[test]
fn precedence_and_validation() {
    assert_eq!(
        resolve("$test".into(), "host".into()),
        ("$test".into(), "panel")
    );
    assert_eq!(
        resolve("".into(), "host".into()),
        ("host".into(), "environment")
    );
    assert_eq!(resolve("".into(), " ".into()).1, "missing");
    assert!(valid("$2a$10$example"));
    for bad in ["", "a b", "a\nb", &"x".repeat(513)] {
        assert!(!valid(bad));
    }
    assert!(serde_json::from_value::<Change>(json!({"action":"save"})).is_err());
}
