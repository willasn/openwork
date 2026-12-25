use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::config::{
    BotsFile, BotRoutineSync, BotSync, McpFile, MemoFile, ModelsFile, RulesFile, SkillsFile,
};
use crate::error::{AppError, AppResult};
use crate::models::{McpServer, MediaProvider, ModelProvider};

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
            "rules.json" => merge_rules(b, l, r, &mut stats)
                .or_else(|| merge_generic(b, l, r, &mut stats)),
            "bots.json" => merge_bots(b, l, r, &mut stats)
                .or_else(|| merge_generic(b, l, r, &mut stats)),
            "memo.json" => merge_memo(b, l, r, &mut stats)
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

fn parse_with_empty_base<T: serde::de::DeserializeOwned + Default>(
    base: Option<&[u8]>,
    local: Option<&[u8]>,
    remote: Option<&[u8]>,
) -> Option<(T, T, T)> {
    let local = serde_json::from_slice(local?).ok()?;
    let remote = serde_json::from_slice(remote?).ok()?;
    let base = base
        .and_then(|bytes| serde_json::from_slice(bytes).ok())
        .unwrap_or_default();
    Some((base, local, remote))
}

fn same<T: Serialize>(a: &T, b: &T) -> bool {
    serde_json::to_value(a).ok() == serde_json::to_value(b).ok()
}

fn encode<T: Serialize>(value: &T) -> AppResult<Vec<u8>> {
    // 与配置落盘保持一致：先转成 Value 再序列化，保证同内容得到相同字节，同步摘要才不会抖动
    let value = serde_json::to_value(value)
        .map_err(|error| AppError::msg(format!("合并配置序列化失败：{error}")))?;
    let mut text = serde_json::to_string_pretty(&value)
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

fn pick_usable_secret<'a>(merged: &'a str, candidates: [Option<&'a str>; 2]) -> &'a str {
    if !crate::secrets::is_foreign_sealed(merged) {
        return merged;
    }
    candidates
        .into_iter()
        .flatten()
        .find(|candidate| {
            !candidate.trim().is_empty() && !crate::secrets::is_foreign_sealed(candidate)
        })
        .unwrap_or(merged)
}

fn reconcile_secret_map(
    merged: &mut BTreeMap<String, String>,
    local: Option<&BTreeMap<String, String>>,
    remote: Option<&BTreeMap<String, String>>,
) {
    for (key, value) in merged.iter_mut() {
        if !crate::secrets::is_foreign_sealed(value) {
            continue;
        }
        let better = [local, remote]
            .into_iter()
            .flatten()
            .filter_map(|map| map.get(key))
            .find(|candidate| {
                !candidate.trim().is_empty() && !crate::secrets::is_foreign_sealed(candidate)
            })
            .cloned();
        if let Some(candidate) = better {
            *value = candidate;
        }
    }
}

fn provider_newer(local: &ModelProvider, remote: &ModelProvider) -> bool {
    local.updated_at >= remote.updated_at
}

fn media_provider_newer(local: &MediaProvider, remote: &MediaProvider) -> bool {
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
    let (base, local, remote) = parse_with_empty_base::<ModelsFile>(base, local, remote)?;
    let mut providers = merge_keyed(
        &base.providers,
        &local.providers,
        &remote.providers,
        |provider| provider.id.clone(),
        provider_newer,
        stats,
    );
    for provider in &mut providers {
        let local_key = local
            .providers
            .iter()
            .find(|item| item.id == provider.id)
            .map(|item| item.api_key.as_str());
        let remote_key = remote
            .providers
            .iter()
            .find(|item| item.id == provider.id)
            .map(|item| item.api_key.as_str());
        let api_key = pick_usable_secret(&provider.api_key, [local_key, remote_key]).to_string();
        provider.api_key = api_key;
    }
    let mut media_providers = merge_keyed(
        &base.media_providers,
        &local.media_providers,
        &remote.media_providers,
        |provider| provider.id.clone(),
        media_provider_newer,
        stats,
    );
    for provider in &mut media_providers {
        let local_key = local
            .media_providers
            .iter()
            .find(|item| item.id == provider.id)
            .map(|item| item.api_key.as_str());
        let remote_key = remote
            .media_providers
            .iter()
            .find(|item| item.id == provider.id)
            .map(|item| item.api_key.as_str());
        let api_key = pick_usable_secret(&provider.api_key, [local_key, remote_key]).to_string();
        provider.api_key = api_key;
    }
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
        active_image_provider_id: merge_pref(
            base.active_image_provider_id.as_deref(),
            local.active_image_provider_id.as_deref(),
            remote.active_image_provider_id.as_deref(),
        ),
        active_image_model_id: merge_pref(
            base.active_image_model_id.as_deref(),
            local.active_image_model_id.as_deref(),
            remote.active_image_model_id.as_deref(),
        ),
        active_video_provider_id: merge_pref(
            base.active_video_provider_id.as_deref(),
            local.active_video_provider_id.as_deref(),
            remote.active_video_provider_id.as_deref(),
        ),
        active_video_model_id: merge_pref(
            base.active_video_model_id.as_deref(),
            local.active_video_model_id.as_deref(),
            remote.active_video_model_id.as_deref(),
        ),
        title_provider_id: merge_pref(
            base.title_provider_id.as_deref(),
            local.title_provider_id.as_deref(),
            remote.title_provider_id.as_deref(),
        ),
        title_model_id: merge_pref(
            base.title_model_id.as_deref(),
            local.title_model_id.as_deref(),
            remote.title_model_id.as_deref(),
        ),
        providers,
        media_providers,
    };
    encode(&merged).ok()
}

fn merge_mcp(
    base: Option<&[u8]>,
    local: Option<&[u8]>,
    remote: Option<&[u8]>,
    stats: &mut MergeStats,
) -> Option<Vec<u8>> {
    let (base, local, remote) = parse_with_empty_base::<McpFile>(base, local, remote)?;
    let mut servers = merge_keyed(
        &base.servers,
        &local.servers,
        &remote.servers,
        |server| server.id.clone(),
        mcp_newer,
        stats,
    );
    for server in &mut servers {
        let local_server = local.servers.iter().find(|item| item.id == server.id);
        let remote_server = remote.servers.iter().find(|item| item.id == server.id);
        reconcile_secret_map(
            &mut server.env,
            local_server.map(|item| &item.env),
            remote_server.map(|item| &item.env),
        );
        reconcile_secret_map(
            &mut server.headers,
            local_server.map(|item| &item.headers),
            remote_server.map(|item| &item.headers),
        );
    }
    let merged = McpFile {
        version: local.version.max(remote.version),
        servers,
    };
    encode(&merged).ok()
}

fn merge_disabled_set(base: &[String], local: &[String], remote: &[String]) -> Vec<String> {
    let base_set: BTreeSet<&str> = base.iter().map(String::as_str).collect();
    let local_set: BTreeSet<&str> = local.iter().map(String::as_str).collect();
    let remote_set: BTreeSet<&str> = remote.iter().map(String::as_str).collect();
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
    for id in local.iter().chain(remote.iter()) {
        if seen.insert(id.as_str()) && disabled(id) {
            out.push(id.clone());
        }
    }
    out
}

fn merge_flag(base: bool, local: bool, remote: bool) -> bool {
    if local == remote {
        local
    } else if local == base {
        remote
    } else {
        local
    }
}

fn merge_skills(
    base: Option<&[u8]>,
    local: Option<&[u8]>,
    remote: Option<&[u8]>,
    _stats: &mut MergeStats,
) -> Option<Vec<u8>> {
    let (base, local, remote) = parse_with_empty_base::<SkillsFile>(base, local, remote)?;
    let merged = SkillsFile {
        version: local.version.max(remote.version),
        disabled_skills: merge_disabled_set(
            &base.disabled_skills,
            &local.disabled_skills,
            &remote.disabled_skills,
        ),
    };
    encode(&merged).ok()
}

fn merge_rules(
    base: Option<&[u8]>,
    local: Option<&[u8]>,
    remote: Option<&[u8]>,
    stats: &mut MergeStats,
) -> Option<Vec<u8>> {
    let (base, local, remote) = parse_with_empty_base::<RulesFile>(base, local, remote)?;
    let custom_providers = merge_keyed(
        &base.custom_providers,
        &local.custom_providers,
        &remote.custom_providers,
        |provider| provider.id.clone(),
        |_, _| true,
        stats,
    );
    let merged = RulesFile {
        version: local.version.max(remote.version),
        disabled_rules: merge_disabled_set(
            &base.disabled_rules,
            &local.disabled_rules,
            &remote.disabled_rules,
        ),
        memory_user_enabled: merge_flag(
            base.memory_user_enabled,
            local.memory_user_enabled,
            remote.memory_user_enabled,
        ),
        memory_project_enabled: merge_flag(
            base.memory_project_enabled,
            local.memory_project_enabled,
            remote.memory_project_enabled,
        ),
        custom_providers,
    };
    encode(&merged).ok()
}

fn bot_newer(local: &BotSync, remote: &BotSync) -> bool {
    local.updated_at >= remote.updated_at
}

fn routine_newer(local: &BotRoutineSync, remote: &BotRoutineSync) -> bool {
    local.updated_at >= remote.updated_at
}

fn merge_memo(
    base: Option<&[u8]>,
    local: Option<&[u8]>,
    remote: Option<&[u8]>,
    stats: &mut MergeStats,
) -> Option<Vec<u8>> {
    let (base, local, remote) = parse_with_empty_base::<MemoFile>(base, local, remote)?;
    let items = merge_keyed(
        &base.items,
        &local.items,
        &remote.items,
        |item| item.id.clone(),
        |_, _| true,
        stats,
    );
    let merged = MemoFile {
        version: local.version.max(remote.version),
        items,
    };
    encode(&merged).ok()
}

fn merge_bots(
    base: Option<&[u8]>,
    local: Option<&[u8]>,
    remote: Option<&[u8]>,
    stats: &mut MergeStats,
) -> Option<Vec<u8>> {
    let (base, local, remote) = parse_with_empty_base::<BotsFile>(base, local, remote)?;
    let mut bots = merge_keyed(
        &base.bots,
        &local.bots,
        &remote.bots,
        |bot| bot.id.clone(),
        bot_newer,
        stats,
    );
    for bot in &mut bots {
        let base_bot = base.bots.iter().find(|item| item.id == bot.id);
        let local_bot = local.bots.iter().find(|item| item.id == bot.id);
        let remote_bot = remote.bots.iter().find(|item| item.id == bot.id);
        let routines = merge_keyed(
            base_bot.map(|item| item.routines.as_slice()).unwrap_or(&[]),
            local_bot.map(|item| item.routines.as_slice()).unwrap_or(&[]),
            remote_bot.map(|item| item.routines.as_slice()).unwrap_or(&[]),
            |routine| routine.id.clone(),
            routine_newer,
            stats,
        );
        bot.routines = routines;
    }
    let merged = BotsFile {
        version: local.version.max(remote.version),
        bots,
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
            active_image_provider_id: None,
            active_image_model_id: None,
            active_video_provider_id: None,
            active_video_model_id: None,
            title_provider_id: None,
            title_model_id: None,
            providers,
            media_providers: Vec::new(),
        })
        .unwrap()
    }

    #[test]
    fn merges_without_baseline_keeps_items_from_both_sides() {
        let memo = |id: &str, text: &str| {
            encode(&MemoFile {
                version: 1,
                items: vec![crate::models::MemoItem {
                    id: id.to_string(),
                    text: text.to_string(),
                    done: false,
                }],
            })
            .unwrap()
        };
        let disabled = |id: &str| {
            encode(&SkillsFile {
                version: 1,
                disabled_skills: vec![id.to_string()],
            })
            .unwrap()
        };
        let local = vec![
            ("models.json".to_string(), models_bytes(vec![provider("l", "Local", "2")], "l")),
            ("skills.json".to_string(), disabled("l")),
            ("memo.json".to_string(), memo("m1", "one")),
        ];
        let remote = vec![
            ("models.json".to_string(), models_bytes(vec![provider("r", "Remote", "2")], "r")),
            ("skills.json".to_string(), disabled("r")),
            ("memo.json".to_string(), memo("m2", "two")),
        ];
        let (files, _) = merge_sync_files(&[], &local, &remote).unwrap();
        let map: BTreeMap<_, _> = files.into_iter().collect();
        let merged_models: ModelsFile = serde_json::from_slice(map.get("models.json").unwrap()).unwrap();
        let provider_ids: Vec<&str> = merged_models.providers.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(provider_ids, vec!["l", "r"]);
        let merged_skills: SkillsFile = serde_json::from_slice(map.get("skills.json").unwrap()).unwrap();
        assert_eq!(merged_skills.disabled_skills, vec!["l", "r"]);
        let merged_memo: MemoFile = serde_json::from_slice(map.get("memo.json").unwrap()).unwrap();
        let memo_ids: Vec<&str> = merged_memo.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(memo_ids, vec!["m1", "m2"]);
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
    fn keeps_decryptable_secret_over_foreign_ciphertext() {
        let foreign = if cfg!(windows) {
            "owsec:v1:keychain:foreign-account"
        } else {
            "owsec:v1:dpapi:AQIDBA=="
        };
        let sync_secret = "owsec:v1:sync:AQIDBA==";
        let mut local_provider = provider("p1", "Demo", "2");
        local_provider.api_key = foreign.to_string();
        let mut remote_provider = provider("p1", "Demo", "1");
        remote_provider.api_key = sync_secret.to_string();
        let local = vec![(
            "models.json".to_string(),
            models_bytes(vec![local_provider], "p1"),
        )];
        let remote = vec![(
            "models.json".to_string(),
            models_bytes(vec![remote_provider], "p1"),
        )];
        let (files, _) = merge_sync_files(&[], &local, &remote).unwrap();
        let merged: ModelsFile = serde_json::from_slice(&files[0].1).unwrap();
        assert_eq!(merged.providers[0].api_key, sync_secret);

        let server = |token: &str, updated_at: &str| crate::models::McpServer {
            id: "s1".to_string(),
            name: "demo".to_string(),
            transport: crate::models::MCP_TRANSPORT_HTTP.to_string(),
            command: String::new(),
            args: Vec::new(),
            env: BTreeMap::from([("TOKEN".to_string(), token.to_string())]),
            url: "https://example.com/mcp".to_string(),
            headers: BTreeMap::new(),
            enabled: true,
            approval_policy: crate::models::MCP_APPROVAL_ASK.to_string(),
            disabled_tools: Vec::new(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: updated_at.to_string(),
        };
        let mcp = |server: crate::models::McpServer| {
            vec![(
                "mcp.json".to_string(),
                encode(&McpFile {
                    version: 1,
                    servers: vec![server],
                })
                .unwrap(),
            )]
        };
        let (files, _) =
            merge_sync_files(&[], &mcp(server(foreign, "2")), &mcp(server(sync_secret, "1")))
                .unwrap();
        let merged: McpFile = serde_json::from_slice(&files[0].1).unwrap();
        assert_eq!(merged.servers[0].env["TOKEN"], sync_secret);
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

    #[test]
    fn merges_rules_and_memo_three_way() {
        let rules = |disabled: &[&str], memory_user: bool, providers: &[&str]| {
            encode(&RulesFile {
                version: 1,
                disabled_rules: disabled.iter().map(|x| x.to_string()).collect(),
                memory_user_enabled: memory_user,
                memory_project_enabled: true,
                custom_providers: providers
                    .iter()
                    .map(|id| crate::config::CustomRuleProvider {
                        id: id.to_string(),
                        name: id.to_string(),
                        path: format!("/{id}"),
                    })
                    .collect(),
            })
            .unwrap()
        };
        let memo = |items: &[(&str, &str, bool)]| {
            encode(&MemoFile {
                version: 1,
                items: items
                    .iter()
                    .map(|(id, text, done)| crate::models::MemoItem {
                        id: id.to_string(),
                        text: text.to_string(),
                        done: *done,
                    })
                    .collect(),
            })
            .unwrap()
        };
        let base = vec![
            ("rules.json".to_string(), rules(&["a"], true, &["p1"])),
            ("memo.json".to_string(), memo(&[("m1", "one", false), ("m2", "two", false)])),
        ];
        let local = vec![
            ("rules.json".to_string(), rules(&["a", "b"], false, &["p1"])),
            ("memo.json".to_string(), memo(&[("m1", "one", true), ("m2", "two", false)])),
        ];
        let remote = vec![
            ("rules.json".to_string(), rules(&["a", "c"], true, &["p1", "p2"])),
            ("memo.json".to_string(), memo(&[("m2", "two", false), ("m3", "three", false)])),
        ];
        let (files, _) = merge_sync_files(&base, &local, &remote).unwrap();
        let map: BTreeMap<_, _> = files.into_iter().collect();
        let merged_rules: RulesFile = serde_json::from_slice(map.get("rules.json").unwrap()).unwrap();
        assert_eq!(merged_rules.disabled_rules, vec!["a", "b", "c"]);
        assert!(!merged_rules.memory_user_enabled);
        assert!(merged_rules.memory_project_enabled);
        let provider_ids: Vec<&str> = merged_rules
            .custom_providers
            .iter()
            .map(|item| item.id.as_str())
            .collect();
        assert_eq!(provider_ids, vec!["p1", "p2"]);
        let merged_memo: MemoFile = serde_json::from_slice(map.get("memo.json").unwrap()).unwrap();
        let memo_ids: Vec<&str> = merged_memo.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(memo_ids, vec!["m1", "m2", "m3"]);
        assert!(merged_memo.items[0].done);
    }

    #[test]
    fn merges_bots_and_routines_by_updated_at() {
        let routine = |id: &str, updated: &str| BotRoutineSync {
            id: id.to_string(),
            name: id.to_string(),
            prompt: "p".to_string(),
            schedule_kind: "daily".to_string(),
            schedule_value: "09:00".to_string(),
            timezone: "Asia/Shanghai".to_string(),
            expires_at: None,
            enabled: true,
            created_at: "1".to_string(),
            updated_at: updated.to_string(),
        };
        let bot = |id: &str, name: &str, updated: &str, routines: Vec<BotRoutineSync>| BotSync {
            id: id.to_string(),
            name: name.to_string(),
            title: String::new(),
            icon: "bot".to_string(),
            color: "#3b82f6".to_string(),
            persona: String::new(),
            workspace_id: None,
            abilities: crate::models::BotAbilities::default(),
            models: Vec::new(),
            default_model: None,
            image_model: None,
            video_model: None,
            enabled: true,
            created_at: "1".to_string(),
            updated_at: updated.to_string(),
            routines,
        };
        let make = |bots: Vec<BotSync>| encode(&BotsFile { version: 1, bots }).unwrap();
        let base = vec![(
            "bots.json".to_string(),
            make(vec![
                bot("b1", "old", "1", vec![routine("r1", "1")]),
                bot("b2", "old", "1", vec![routine("r2", "1")]),
            ]),
        )];
        let local = vec![(
            "bots.json".to_string(),
            make(vec![
                bot("b1", "local", "2", vec![routine("r1", "1")]),
                bot("b2", "old", "1", vec![routine("r2", "1")]),
            ]),
        )];
        let remote = vec![(
            "bots.json".to_string(),
            make(vec![bot(
                "b1",
                "remote",
                "3",
                vec![routine("r1", "1"), routine("r3", "3")],
            )]),
        )];
        let (files, _) = merge_sync_files(&base, &local, &remote).unwrap();
        let merged: BotsFile = serde_json::from_slice(&files[0].1).unwrap();
        assert_eq!(merged.bots.len(), 1);
        assert_eq!(merged.bots[0].name, "remote");
        let routine_ids: Vec<&str> = merged.bots[0]
            .routines
            .iter()
            .map(|item| item.id.as_str())
            .collect();
        assert_eq!(routine_ids, vec!["r1", "r3"]);
    }
}
