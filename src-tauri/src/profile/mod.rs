//! Game profiles: sound categories, their colours, classification rules and
//! learned signatures.
//!
//! Built-in profiles are embedded in the binary. The first time one is used it
//! is copied to `<config>/profiles/<id>.json`; from then on the user's copy is
//! the one that is read and edited (colours, rules, signatures). "Reset" puts
//! the built-in rules and colours back while keeping learned signatures.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const BUILTIN: &[(&str, &str)] = &[
    ("pubg", include_str!("pubg.json")),
    ("generic", include_str!("generic.json")),
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Category {
    pub id: String,
    pub label: String,
    /// `#rrggbb`
    pub color: String,
    pub enabled: bool,
    /// 0–1.5 multiplier on the glow.
    pub brightness: f32,
    /// Higher wins when only the top N sounds are shown.
    pub priority: i32,
    /// Multiplier on the global hold time.
    pub hold_scale: f32,
    pub description: String,
}

impl Default for Category {
    fn default() -> Self {
        Category {
            id: String::new(),
            label: String::new(),
            color: "#ffffff".into(),
            enabled: true,
            brightness: 1.0,
            priority: 0,
            hold_scale: 1.0,
            description: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rule {
    pub category: String,
    /// Feature name → `[min, max]`, either side may be null.
    pub when: BTreeMap<String, [Option<f32>; 2]>,
    pub note: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Signature {
    pub id: String,
    pub category: String,
    pub name: String,
    pub shape: Vec<f32>,
    pub decay_db: f32,
    pub attack_db: f32,
    pub centroid_hz: f32,
    pub examples: u32,
    pub created_unix: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub notes: String,
    pub categories: Vec<Category>,
    pub rules: Vec<Rule>,
    pub signatures: Vec<Signature>,
    pub fallback_category: String,
    pub sustained_category: String,
    /// Minimum signature score (cosine similarity minus envelope penalty).
    pub match_threshold: f32,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            id: "generic".into(),
            name: "Generic".into(),
            version: 1,
            notes: String::new(),
            categories: vec![],
            rules: vec![],
            signatures: vec![],
            fallback_category: "other".into(),
            sustained_category: String::new(),
            match_threshold: 0.86,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    pub id: String,
    pub name: String,
    pub builtin: bool,
}

fn builtin(id: &str) -> Option<Profile> {
    BUILTIN
        .iter()
        .find(|(i, _)| *i == id)
        .and_then(|(_, json)| serde_json::from_str(json).ok())
}

fn profiles_dir(config: &Path) -> PathBuf {
    config.join("profiles")
}

fn sanitize(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect()
}

fn read(path: &Path) -> Option<Profile> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

pub fn list(config: &Path) -> Vec<ProfileInfo> {
    let mut out: Vec<ProfileInfo> = BUILTIN
        .iter()
        .filter_map(|(id, _)| builtin(id))
        .map(|p| ProfileInfo {
            id: p.id,
            name: p.name,
            builtin: true,
        })
        .collect();
    if let Ok(entries) = std::fs::read_dir(profiles_dir(config)) {
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            if let Some(p) = read(&path) {
                if !out.iter().any(|o| o.id == p.id) {
                    out.push(ProfileInfo {
                        id: p.id,
                        name: p.name,
                        builtin: false,
                    });
                }
            }
        }
    }
    out
}

/// The user's copy if it exists, else the built-in, else the generic profile.
pub fn load(config: &Path, id: &str) -> Profile {
    let path = profiles_dir(config).join(format!("{}.json", sanitize(id)));
    if let Some(p) = read(&path) {
        return p;
    }
    let p = builtin(id).or_else(|| builtin("generic")).unwrap_or_default();
    let _ = save(config, &p);
    p
}

pub fn save(config: &Path, p: &Profile) -> Result<(), String> {
    let dir = profiles_dir(config);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(p).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{}.json", sanitize(&p.id))), json).map_err(|e| e.to_string())
}

/// Built-in rules, categories and colours, keeping the user's signatures.
pub fn reset(config: &Path, id: &str) -> Result<Profile, String> {
    let current = load(config, id);
    let mut fresh = builtin(id).ok_or("not a built-in profile")?;
    fresh.signatures = current.signatures;
    save(config, &fresh)?;
    Ok(fresh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_parse_and_reference_real_categories() {
        for (id, _) in BUILTIN {
            let p = builtin(id).unwrap_or_else(|| panic!("{id} does not parse"));
            let ids: Vec<&str> = p.categories.iter().map(|c| c.id.as_str()).collect();
            assert!(ids.contains(&p.fallback_category.as_str()), "{id} fallback");
            if !p.sustained_category.is_empty() {
                assert!(ids.contains(&p.sustained_category.as_str()), "{id} sustained");
            }
            for r in &p.rules {
                assert!(ids.contains(&r.category.as_str()), "{id} rule {}", r.category);
                for k in r.when.keys() {
                    assert!(
                        crate::engine::classify::FEATURE_NAMES.contains(&k.as_str()),
                        "{id} unknown feature {k}"
                    );
                }
            }
        }
    }
}
