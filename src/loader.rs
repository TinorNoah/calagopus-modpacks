use super::*;

fn newest<'a>(values: impl Iterator<Item = &'a str>) -> Result<&'a str> {
    values
        .filter(|v| version(v))
        .max_by_key(|v| {
            v.split('.')
                .map(|n| n.parse::<u64>().unwrap_or_default())
                .collect::<Vec<_>>()
        })
        .context("No stable loader found.")
}

pub async fn resolve(
    client: &reqwest::Client,
    p: &mut Value,
    required: Option<&str>,
) -> Result<()> {
    let game = p["game"].as_str().unwrap();
    let kind = p["kind"].as_str().unwrap();
    let mut parts = game.split('.');
    ensure!(parts.next() == Some("1"), "Unsupported Minecraft release.");
    let minor = parts
        .next()
        .context("Missing minor version")?
        .parse::<u32>()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>()?;
    ensure!(
        matches!(p["java"].as_u64(), Some(17 | 21)) && required.is_none_or(version),
        "Requires Java 17 or 21 and a numeric loader release."
    );
    let (loader, url, hash) = match kind {
        "Forge" => {
            let promos = metadata(
                client,
                "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json",
            )
            .await?;
            let v = required
                .or_else(|| {
                    ["recommended", "latest"]
                        .into_iter()
                        .find_map(|s| promos["promos"][format!("{game}-{s}")].as_str())
                })
                .filter(|v| version(v))
                .context("No Forge release.")?;
            (
                v.to_owned(),
                format!(
                    "https://maven.minecraftforge.net/net/minecraftforge/forge/{game}-{v}/forge-{game}-{v}-installer.jar"
                ),
                None,
            )
        }
        "NeoForge" => {
            ensure!(
                (minor, patch) >= (20, 2),
                "Requires NeoForge for Minecraft 1.20.2 or newer."
            );
            let versions = metadata(
                client,
                "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge",
            )
            .await?;
            let prefix = format!("{minor}.{patch}.");
            let v = newest(
                versions["versions"]
                    .as_array()
                    .context("Invalid NeoForge metadata")?
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|v| v.starts_with(&prefix) && required.is_none_or(|r| r == *v)),
            )?;
            (
                v.to_owned(),
                format!(
                    "https://maven.neoforged.net/releases/net/neoforged/neoforge/{v}/neoforge-{v}-installer.jar"
                ),
                None,
            )
        }
        "Quilt" => {
            let installers =
                metadata(client, "https://meta.quiltmc.org/v3/versions/installer").await?;
            let i = installers
                .as_array()
                .context("Invalid Quilt metadata")?
                .iter()
                .find(|i| i["version"].as_str().is_some_and(version))
                .context("Missing Quilt installer")?;
            let iv = i["version"].as_str().unwrap();
            let versions = metadata(
                client,
                &format!("https://meta.quiltmc.org/v3/versions/loader/{game}"),
            )
            .await?;
            let v = newest(
                versions
                    .as_array()
                    .context("Invalid Quilt versions")?
                    .iter()
                    .filter_map(|v| v["loader"]["version"].as_str())
                    .filter(|v| required.is_none_or(|r| r == *v)),
            )?;
            (
                v.to_owned(),
                format!(
                    "https://maven.quiltmc.org/repository/release/org/quiltmc/quilt-installer/{iv}/quilt-installer-{iv}.jar"
                ),
                Some(
                    i["hashes"]["sha256"]
                        .as_str()
                        .context("Missing Quilt checksum")?
                        .to_owned(),
                ),
            )
        }
        _ => bail!("Unsupported loader."),
    };
    let digest = match hash {
        Some(h) => h,
        None => client
            .get(format!("{url}.sha256"))
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?
            .trim()
            .to_owned(),
    };
    ensure!(
        digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
        "Missing official SHA-256."
    );
    p["loader"] = json!(loader);
    p["url"] = json!(url);
    p["digest"] = json!(digest);
    Ok(())
}

// Only use a fresh server-side plan, never request fields.
pub fn script(p: &Value) -> Result<w::InstallationScript> {
    let java = p["java"].as_u64().context("Missing Java")?;
    ensure!(matches!(java, 17 | 21), "Unsupported Java");
    let mut script = String::new();
    for key in ["kind", "game", "loader", "url", "digest"] {
        let value = p[key].as_str().context("Incomplete runtime plan")?;
        ensure!(
            !value.is_empty()
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".:/-".contains(&b)),
            "Invalid installer parameters."
        );
        script.push_str(&format!("{key}='{value}'\n"));
    }
    script.push_str(include_str!("loader.sh"));
    Ok(w::InstallationScript {
        container_image: format!("ghcr.io/pelican-eggs/installers:java_{java}").into(),
        entrypoint: "bash".into(),
        script: script.into(),
        environment: Default::default(),
    })
}

#[test]
fn selection() -> Result<()> {
    assert_eq!(
        newest(["21.1.9", "21.1.11", "21.1.12-beta"].into_iter())?,
        "21.1.11"
    );
    assert!(script(&json!({"java":21,"kind":"Quilt","game":"1.21.1","loader":"x';exit","url":"a","digest":"b"})).is_err());
    Ok(())
}
#[tokio::test]
#[ignore]
async fn live_loaders() -> Result<()> {
    for (kind, game) in [
        ("Forge", "1.20.1"),
        ("NeoForge", "1.21.1"),
        ("Quilt", "1.21.1"),
    ] {
        let p = plan(&json!({"tags":[kind,game],"file":1})).await?;
        let s = script(&p)?;
        if let Ok(dir) = std::env::var("LOADER_QA") {
            std::fs::write(
                std::path::Path::new(&dir).join(format!("{kind}.sh")),
                s.script.as_bytes(),
            )?;
        }
    }
    Ok(())
}
