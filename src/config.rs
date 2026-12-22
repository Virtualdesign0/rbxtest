use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CloudConfig {
    #[serde(default)]
    pub universe_id: Option<u64>,
    #[serde(default)]
    pub place_id: Option<u64>,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RbxtestConfig {
    #[serde(default)]
    pub project: Option<PathBuf>,
    #[serde(default)]
    pub server_bootstrap: Option<String>,
    #[serde(default)]
    pub min_coverage: Option<f64>,
    #[serde(default)]
    pub coverage_exclude: Option<Vec<String>>,
    #[serde(default)]
    pub roots: BTreeMap<String, PathBuf>,
    #[serde(default)]
    pub cloud: Option<CloudConfig>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub max_memory_mb: Option<u64>,
    /// `false` turns off the errors for classes, members and enum items that Roblox does not have.
    #[serde(default)]
    pub strict_instances: Option<bool>,
}

impl RbxtestConfig {
    pub fn load(workspace_root: &Path) -> Result<Self> {
        let config_path = workspace_root.join("rbxtest.toml");
        if !config_path.is_file() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(&config_path)
            .with_context(|| format!("Could not read {}", config_path.display()))?;
        let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);
        toml::from_str(clean).with_context(|| format!("Invalid TOML in {}", config_path.display()))
    }

    pub fn effective_coverage_excludes(&self, include_packages: bool) -> Vec<String> {
        if let Some(custom) = &self.coverage_exclude {
            return custom.clone();
        }
        if include_packages {
            return Vec::new();
        }
        vec![
            "Packages/".to_string(),
            "DevPackages/".to_string(),
            "ServerPackages/".to_string(),
            "roblox_packages/".to_string(),
            "roblox_server_packages/".to_string(),
            "luau_packages/".to_string(),
            "lune_packages/".to_string(),
            "node_modules/".to_string(),
        ]
    }
}

/// `.luaurc` and Rojo project files can have comments and commas before a closing bracket.
/// This replaces them with spaces, so that error positions stay right.
pub fn strict_json(raw: &str) -> String {
    let mut out: Vec<char> = raw.trim_start_matches('\u{FEFF}').chars().collect();
    let mut last_comma = None;
    let mut i = 0;
    while i < out.len() {
        match (out[i], out.get(i + 1)) {
            ('"', _) => {
                last_comma = None;
                i += 1;
                while i < out.len() && out[i] != '"' {
                    i += if out[i] == '\\' { 2 } else { 1 };
                }
            }
            ('/', Some('/')) => {
                while i < out.len() && out[i] != '\n' {
                    out[i] = ' ';
                    i += 1;
                }
                continue;
            }
            ('/', Some('*')) => {
                let mut closed = false;
                out[i] = ' ';
                out[i + 1] = ' ';
                i += 2;
                while i < out.len() && !closed {
                    closed = out[i] == '*' && out.get(i + 1) == Some(&'/');
                    if closed {
                        out[i + 1] = ' ';
                    }
                    if out[i] != '\n' {
                        out[i] = ' ';
                    }
                    i += 1;
                }
                continue;
            }
            (',', _) => last_comma = Some(i),
            (']' | '}', _) => {
                if let Some(comma) = last_comma.take() {
                    out[comma] = ' ';
                }
            }
            (c, _) if !c.is_whitespace() => last_comma = None,
            _ => {}
        }
        i += 1;
    }
    out.into_iter().collect()
}

#[derive(Debug, Deserialize)]
struct LuaurcFile {
    #[serde(default)]
    aliases: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct PesdeManifest {
    #[serde(default)]
    dependencies: BTreeMap<String, toml::Value>,
    #[serde(default)]
    dev_dependencies: BTreeMap<String, toml::Value>,
    #[serde(default)]
    peer_dependencies: BTreeMap<String, toml::Value>,
}

pub fn load_luaurc_aliases(workspace_root: &Path) -> BTreeMap<String, String> {
    let mut aliases = load_pesde_aliases(workspace_root);
    let path = workspace_root.join(".luaurc");
    if !path.is_file() {
        return aliases;
    }
    if let Ok(raw) = fs::read_to_string(&path)
        && let Ok(parsed) = serde_json::from_str::<LuaurcFile>(&strict_json(&raw))
    {
        for (k, v) in parsed.aliases {
            let normalized = v.replace('\\', "/").trim_end_matches('/').to_string();
            aliases.insert(k, normalized);
        }
    }
    aliases
}

pub fn load_pesde_aliases(workspace_root: &Path) -> BTreeMap<String, String> {
    let mut aliases = BTreeMap::new();
    let package_dirs = [
        ("roblox_packages", "roblox_packages"),
        ("roblox_server_packages", "roblox_server_packages"),
        ("luau_packages", "luau_packages"),
        ("lune_packages", "lune_packages"),
    ];
    for (alias_name, dir_name) in package_dirs {
        if workspace_root.join(dir_name).is_dir() {
            aliases.insert(alias_name.to_string(), dir_name.to_string());
        }
    }

    let manifest_path = workspace_root.join("pesde.toml");
    let Ok(raw) = fs::read_to_string(&manifest_path) else {
        return aliases;
    };
    let Ok(manifest) = toml::from_str::<PesdeManifest>(&raw) else {
        return aliases;
    };

    let all_deps = manifest
        .dependencies
        .keys()
        .chain(manifest.dev_dependencies.keys())
        .chain(manifest.peer_dependencies.keys());

    let search_dirs = [
        "roblox_packages",
        "roblox_server_packages",
        "luau_packages",
        "lune_packages",
    ];
    for dep_name in all_deps {
        for dir in search_dirs {
            let base = workspace_root.join(dir);
            if base.join(format!("{dep_name}.luau")).is_file()
                || base.join(format!("{dep_name}.lua")).is_file()
                || base.join(dep_name).is_dir()
            {
                aliases
                    .entry(dep_name.clone())
                    .or_insert_with(|| format!("{dir}/{dep_name}"));
                break;
            }
        }
    }

    aliases
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn default_coverage_excludes_vendor_package_folders() {
        let cfg = RbxtestConfig::default();
        let excludes = cfg.effective_coverage_excludes(false);
        assert!(excludes.iter().any(|e| e == "Packages/"));
        assert!(excludes.iter().any(|e| e == "roblox_packages/"));
        assert!(excludes.iter().any(|e| e == "roblox_server_packages/"));
        assert!(excludes.iter().any(|e| e == "luau_packages/"));
        assert!(cfg.effective_coverage_excludes(true).is_empty());
    }

    #[test]
    fn loads_pesde_package_aliases_and_respects_luaurc_override() {
        let temp = std::env::temp_dir().join("rbxtest_unit_pesde_aliases");
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(temp.join("luau_packages")).unwrap();
        fs::write(temp.join("luau_packages/promise.luau"), "return {}").unwrap();
        fs::write(
            temp.join("pesde.toml"),
            "name = \"me/game\"\nversion = \"0.1.0\"\n[dependencies]\npromise = { name = \"evaera/promise\", version = \"^4.0.0\" }\n",
        )
        .unwrap();
        fs::write(
            temp.join(".luaurc"),
            r#"{ "aliases": { "shared": "src/shared" } }"#,
        )
        .unwrap();

        let aliases = load_luaurc_aliases(&temp);
        assert_eq!(
            aliases.get("luau_packages").map(String::as_str),
            Some("luau_packages")
        );
        assert_eq!(
            aliases.get("promise").map(String::as_str),
            Some("luau_packages/promise")
        );
        assert_eq!(
            aliases.get("shared").map(String::as_str),
            Some("src/shared")
        );

        let _ = fs::remove_dir_all(&temp);
    }
}
