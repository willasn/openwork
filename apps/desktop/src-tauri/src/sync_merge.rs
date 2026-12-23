use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::config::{McpFile, ModelsFile, SkillsFile};
use crate::error::{AppError, AppResult};
use crate::models::{McpServer, ModelProvider};

#[derive(Debug, Default, Clone, Copy)]
pub struct MergeStats {
    pub conflicts: usize,
}

pub fn merge_sync_files(
    base: &[(String, Vec<u8>)],
    local: &[(String, Vec<u8>)],
    remote: &[(String, Vec<u8>)],
) -> AppResult<(Vec<(String, Vec<u8>)>, MergeStats)> {
    let base_map = to_map(base);
    let local_map = to_map(local);
    let remote_map = to_map(remote);
    let keys: BTreeSet<String> = base_map
        .keys()
        .chain(local_map.keys())
        .chain(remote_map.keys())
        .cloned()
        .collect();
    let mut stats = MergeStats::default();
    let mut out = Vec::new();
    for key in keys {
        let b = base_map.get(&key).map(Vec::as_slice);
        let l = local_map.get(&key).map(Vec::as_slice);
        let r = remote_map.get(&key).map(Vec::as_slice);
        let merged = match key.as_str() {
            "models.json" => merge_models(b, l, r, &mut stats)
                .or_else(|| merge_generic(b, l, r, &mut stats)),
            "mcp.json" => merge_mcp(b, l, r, &mut stats)
                .or_else(|| merge_generic(b, l, r, &mut stats)),
            "skills.json" => merge_skills(b, l, r, &mut stats)
                .or_else(|| merge_generic(b, l, r, &mut stats)),
            _ => merge_generic(b, l, r, &mut stats),
        };
        if let Some(bytes) = merged {
            out.push((key, bytes));
        }
    }
    Ok((out, stats))
}

fn to_map(files: &[(String, Vec<u8>)]) -> BTreeMap<String, Vec<u8>> {
    files
        .iter()
        .map(|(path, bytes)| (path.clone(), bytes.clone()))
        .collect()
}

fn merge_generic(
    base: Option<&[u8]>,
    local: Option<&[u8]>,
    remote: Option<&[u8]>,
    stats: &mut MergeStats,
) -> Option<Vec<u8>> {
    if local == remote {
        return local.map(<[u8]>::to_vec);
    }
    if local == base {
        return remote.map(<[u8]>::to_vec);
    }
    if remote == base {
        return local.map(<[u8]>::to_vec);
    }
    stats.conflicts += 1;
    match (local, remote) {
        (Some(l), Some(_)) => Some(l.to_vec()),
        (Some(l), None) => Some(l.to_vec()),
        (None, Some(r)) => Some(r.to_vec()),
        (None, None) => None,
    }
}

fn parse_present<T: serde::de::DeserializeOwned>(
    base: Option<&[u8]>,
    local: Option<&[u8]>,
    remote: Option<&[u8]>,
) -> Option<(T, T, T)> {
    let base = serde_json::from_slice(base?).ok()?;
    let local = serde_json::from_slice(local?).ok()?;
    let remote = serde_json::from_slice(remote?).ok()?;
    Some((base, local, remote))
}

fn same<T: Serialize>(a: &T, b: &T) -> bool {
    serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
}

fn encode<T: Serialize>(value: &T) -> AppResult<Vec<u8>> {
    let mut text = serde_json::to_string_pretty(value)
        .map_err(|error| AppError::msg(format!("合并配置序列化失败：{error}")))?;
    text.push('\n');
    Ok(text.into_bytes())
}

fn merge_pref(
    base: Option<&str>,
    local: Option<&str>,
    remote: Option<&str>,
) -> Option<String> {
    if local == remote {
        return local.map(str::to_string);
    }
    if local == base {
        return remote.map(str::to_string);
    }
    if remote == base {
        return local.map(str::to_string);
    }
    local.or(remote).map(str::to_string)
}

fn merge_keyed<T: Clone + Serialize>(
    base: &[T],
    local: &[T],
    remote: &[T],
    key: impl Fn(&T) -> String,
    newer: impl Fn(&T, &T) -> bool,
    stats: &mut MergeStats,
) -> Vec<T> {
    let base_map: BTreeMap<String, T> = base.iter().cloned().map(|x| (key(&x), x)).collect();
    let remote_map: BTreeMap<String, T> = remote.iter().cloned().map(|x| (key(&x), x)).collect();
    let mut out = Vec::new();
    let mut handled = BTreeSet::new();
    for l in local {
        let id = key(l);
        if !handled.insert(id.clone()) {
            continue;
        }
        let b = base_map.get(&id);
        let r = remote_map.get(&id);
        let chosen = match (b, r) {
            (None, None) => Some(l.clone()),
            (None, Some(rv)) => {
                if same(l, rv) {
                    Some(l.clone())
                } else {
                    stats.conflicts += 1;
                    Some(if newer(l, rv) { l.clone() } else { rv.clone() })
                }
            }
            (Some(bv), None) => {
                if same(l, bv) {
                    None
                } else {
                    stats.conflicts += 1;
                    Some(l.clone())
                }
            }
            (Some(bv), Some(rv)) => {
                if same(l, rv) {
                    Some(l.clone())
                } else if same(l, bv) {
                    Some(rv.clone())
                } else if same(rv, bv) {
                    Some(l.clone())
                } else {
                    stats.conflicts += 1;
                    Some(if newer(l, rv) { l.clone() } else { rv.clone() })
                }
            }
        };
        if let Some(item) = chosen {
            out.push(item);
        }
    }
    for r in remote {
        let id = key(r);
        if handled.contains(&id) {
            continue;
        }
        match base_map.get(&id) {
            None => out.push(r.clone()),
            Some(bv) => {
                if !same(r, bv) {
                    stats.conflicts += 1;
                    out.push(r.clone());
                }
            }
        }
    }
    out
}

fn provider_newer(local: &ModelProvider, remote: &ModelProvider) -> bool {
    local.updated_at >= remote.updated_at
}

fn mcp_newer(local: &McpServer, remote: &McpServer) -> bool {
    local.updated_at >= remote.updated_at
}

fn merge_models(
    base: Option<&[u8]>,
    local: Option<&[u8]>,
    remote: Option<&[u8]>,
    stats: &mut MergeStats,
) -> Option<Vec<u8>> {
    let (base, local, remote) = parse_present::<ModelsFile>(base, local, remote)?;
    let providers = merge_keyed(
        &base.providers,
        &local.providers,
        &remote.providers,
        |provider| provider.id.clone(),
        provider_newer,
        stats,
    );
    let merged = ModelsFile {
        version: local.version.max(remote.version),
        active_provider_id: merge_pref(
            base.active_provider_id.as_deref(),
            local.active_provider_id.as_deref(),
            remote.active_provider_id.as_deref(),
        ),
        active_model_id: merge_pref(
            base.active_model_id.as_deref(),
            local.active_model_id.as_deref(),
            remote.active_model_id.as_deref(),
        ),
        providers,
    };
    encode(&merged).ok()
}

fn merge_mcp(
    base: Option<&[u8]>,
    local: Option<&[u8]>,
    remote: Option<&[u8]>,
    stats: &mut MergeStats,
) -> Option<Vec<u8>> {
    let (base, local, remote) = parse_present::<McpFile>(base, local, remote)?;
    let servers = merge_keyed(
        &base.servers,
        &local.servers,
        &remote.servers,
        |server| server.id.clone(),
        mcp_newer,
        stats,
    );
    let merged = McpFile {
        version: local.version.max(remote.version),
        servers,
    };
    encode(&merged).ok()
}

fn merge_skills(
    base: Option<&[u8]>,
    local: Option<&[u8]>,
    remote: Option<&[u8]>,
    _stats: &mut MergeStats,
) -> Option<Vec<u8>> {
    let (base, local, remote) = parse_present::<SkillsFile>(base, local, remote)?;
    let base_set: BTreeSet<&str> = base.disabled_skills.iter().map(String::as_str).collect();
    let local_set: BTreeSet<&str> = local.disabled_skills.iter().map(String::as_str).collect();
    let remote_set: BTreeSet<&str> = remote.disabled_skills.iter().map(String::as_str).collect();
    let disabled = |id: &str| -> bool {
        let b = base_set.contains(id);
        let l = local_set.contains(id);
        let r = remote_set.contains(id);
        if l == r {
            l
        } else if l == b {
            r
        } else {
            l
        }
    };
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for id in local
        .disabled_skills
        .iter()
        .chain(remote.disabled_skills.iter())
    {
        if seen.insert(id.as_str()) && disabled(id) {
            out.push(id.clone());
        }
    }
    let merged = SkillsFile {
        version: local.version.max(remote.version),
        disabled_skills: out,
    };
    encode(&merged).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ModelConfig, API_TYPE_CHAT};

    fn provider(id: &str, name: &str, updated_at: &str) -> ModelProvider {
        ModelProvider {
            id: id.to_string(),
            name: name.to_string(),
            api_type: API_TYPE_CHAT.to_string(),
            base_url: "https://example.com/v1".to_string(),
            api_key: "key".to_string(),
            model_ids: vec!["m".to_string()],
            model_names: BTreeMap::new(),
            model_configs: BTreeMap::<String, ModelConfig>::new(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: updated_at.to_string(),
        }
    }

    fn models_bytes(providers: Vec<ModelProvider>, active: &str) -> Vec<u8> {
        encode(&ModelsFile {
            version: 1,
            active_provider_id: Some(active.to_string()),
            active_model_id: Some("m".to_string()),
            providers,
        })
        .unwrap()
    }

    #[test]
    fn merges_providers_added_on_both_sides() {
        let base = vec![("models.json".to_string(), models_bytes(vec![provider("base", "Base", "1")], "base"))];
        let local = vec![("models.json".to_string(), models_bytes(vec![provider("base", "Base", "1"), provider("l", "Local", "2")], "base"))];
        let remote = vec![("models.json".to_string(), models_bytes(vec![provider("base", "Base", "1"), provider("r", "Remote", "2")], "base"))];
        let (files, stats) = merge_sync_files(&base, &local, &remote).unwrap();
        let merged: ModelsFile = serde_json::from_slice(&files[0].1).unwrap();
        let ids: Vec<&str> = merged.providers.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["base", "l", "r"]);
        assert_eq!(stats.conflicts, 0);
    }

    #[test]
    fn resolves_same_item_conflict_by_updated_at() {
        let base = vec![("models.json".to_string(), models_bytes(vec![provider("p", "Old", "1")], "p"))];
        let local = vec![("models.json".to_string(), models_bytes(vec![provider("p", "Local", "2")], "p"))];
        let remote = vec![("models.json".to_string(), models_bytes(vec![provider("p", "Remote", "3")], "p"))];
        let (files, stats) = merge_sync_files(&base, &local, &remote).unwrap();
        let merged: ModelsFile = serde_json::from_slice(&files[0].1).unwrap();
        assert_eq!(merged.providers[0].name, "Remote");
        assert_eq!(stats.conflicts, 1);
    }

    #[test]
    fn merges_skill_files_and_keeps_local_on_content_conflict() {
        let base = vec![("skills/a/SKILL.md".to_string(), b"base".to_vec())];
        let local = vec![
            ("skills/a/SKILL.md".to_string(), b"local".to_vec()),
            ("skills/b/SKILL.md".to_string(), b"local-b".to_vec()),
        ];
        let remote = vec![
            ("skills/a/SKILL.md".to_string(), b"remote".to_vec()),
            ("skills/c/SKILL.md".to_string(), b"remote-c".to_vec()),
        ];
        let (files, stats) = merge_sync_files(&base, &local, &remote).unwrap();
        let map: BTreeMap<_, _> = files.into_iter().collect();
        assert_eq!(map.get("skills/a/SKILL.md").unwrap(), b"local");
        assert_eq!(map.get("skills/b/SKILL.md").unwrap(), b"local-b");
        assert_eq!(map.get("skills/c/SKILL.md").unwrap(), b"remote-c");
        assert_eq!(stats.conflicts, 1);
    }

    #[test]
    fn merges_disabled_skills_three_way() {
        let make = |disabled: &[&str]| {
            encode(&SkillsFile {
                version: 1,
                disabled_skills: disabled.iter().map(|x| x.to_string()).collect(),
            })
            .unwrap()
        };
        let base = vec![("skills.json".to_string(), make(&["a", "b"]))];
        let local = vec![("skills.json".to_string(), make(&["b"]))];
        let remote = vec![("skills.json".to_string(), make(&["a", "b", "c"]))];
        let (files, _) = merge_sync_files(&base, &local, &remote).unwrap();
        let merged: SkillsFile = serde_json::from_slice(&files[0].1).unwrap();
        assert_eq!(merged.disabled_skills, vec!["b", "c"]);
    }
}
