use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use tauri::{AppHandle, Emitter};

use crate::agent;
use crate::commands;
use crate::config::{BotsFile, BotRoutineSync, BotSync};
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::models::{
    Bot, BotDetail, BotRoutine, BotRun, BotView, TASK_CANCELLED, TASK_COMPLETED, TASK_FAILED,
    truncate_chars,
};
use crate::state::AppState;

const TICK_INTERVAL: Duration = Duration::from_secs(30);

pub fn to_iso(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn emit_updated(app: &AppHandle) {
    let _ = app.emit("bot-updated", ());
}

pub fn collect_bots_sync(db: &Db) -> AppResult<BotsFile> {
    let mut file = BotsFile::default();
    for bot in db.list_bots()? {
        let routines = db
            .list_bot_routines(&bot.id)?
            .into_iter()
            .map(|routine| BotRoutineSync {
                id: routine.id,
                name: routine.name,
                prompt: routine.prompt,
                schedule_kind: routine.schedule_kind,
                schedule_value: routine.schedule_value,
                timezone: routine.timezone,
                expires_at: routine.expires_at,
                enabled: routine.enabled,
                created_at: routine.created_at,
                updated_at: routine.updated_at,
            })
            .collect();
        file.bots.push(BotSync {
            id: bot.id,
            name: bot.name,
            title: bot.title,
            icon: bot.icon,
            color: bot.color,
            persona: bot.persona,
            workspace_id: bot.workspace_id,
            abilities: bot.abilities,
            models: bot.models,
            default_model: bot.default_model,
            image_model: bot.image_model,
            video_model: bot.video_model,
            enabled: bot.enabled,
            created_at: bot.created_at,
            updated_at: bot.updated_at,
            routines,
        });
    }
    Ok(file)
}

pub fn apply_bots_sync(db: &Db, file: &BotsFile) -> AppResult<()> {
    let now = to_iso(Utc::now());
    let mut rows: Vec<(Bot, Vec<BotRoutine>)> = Vec::new();
    for synced in &file.bots {
        let id = synced.id.trim();
        if id.is_empty() {
            continue;
        }
        let workspace_id = match synced
            .workspace_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(workspace_id) if db.get_workspace(workspace_id)?.is_some() => {
                Some(workspace_id.to_string())
            }
            _ => None,
        };
        let created_at = if synced.created_at.trim().is_empty() {
            now.clone()
        } else {
            synced.created_at.clone()
        };
        let updated_at = if synced.updated_at.trim().is_empty() {
            created_at.clone()
        } else {
            synced.updated_at.clone()
        };
        let bot = Bot {
            id: id.to_string(),
            name: if synced.name.trim().is_empty() {
                "未命名机器人".to_string()
            } else {
                synced.name.trim().to_string()
            },
            title: synced.title.trim().to_string(),
            icon: synced.icon.clone(),
            color: synced.color.clone(),
            persona: synced.persona.clone(),
            workspace_id,
            abilities: synced.abilities.clone(),
            models: synced.models.clone(),
            default_model: synced.default_model.clone(),
            image_model: synced.image_model.clone(),
            video_model: synced.video_model.clone(),
            enabled: synced.enabled,
            created_at,
            updated_at,
        };
        let mut routines = Vec::new();
        for routine in &synced.routines {
            let routine_id = routine.id.trim();
            if routine_id.is_empty() {
                continue;
            }
            let existing = db.get_bot_routine(routine_id)?;
            let same_schedule = existing.as_ref().is_some_and(|old| {
                old.bot_id == bot.id
                    && old.schedule_kind == routine.schedule_kind
                    && old.schedule_value == routine.schedule_value
                    && old.timezone == routine.timezone
                    && old.enabled == routine.enabled
            });
            let mut enabled = routine.enabled;
            let next_run_at = match (&existing, same_schedule) {
                (Some(old), true) if !old.next_run_at.trim().is_empty() => {
                    old.next_run_at.clone()
                }
                _ => match compute_next_run(
                    &routine.schedule_kind,
                    &routine.schedule_value,
                    &routine.timezone,
                    enabled,
                ) {
                    Ok(next) => next,
                    Err(_) if enabled && routine.schedule_kind == "once" => {
                        enabled = false;
                        compute_next_run(
                            &routine.schedule_kind,
                            &routine.schedule_value,
                            &routine.timezone,
                            false,
                        )?
                    }
                    Err(error) => return Err(error),
                },
            };
            let routine_created = if routine.created_at.trim().is_empty() {
                now.clone()
            } else {
                routine.created_at.clone()
            };
            let routine_updated = if routine.updated_at.trim().is_empty() {
                routine_created.clone()
            } else {
                routine.updated_at.clone()
            };
            routines.push(BotRoutine {
                id: routine_id.to_string(),
                bot_id: bot.id.clone(),
                name: if routine.name.trim().is_empty() {
                    "未命名日程".to_string()
                } else {
                    routine.name.trim().to_string()
                },
                prompt: routine.prompt.clone(),
                schedule_kind: routine.schedule_kind.clone(),
                schedule_value: routine.schedule_value.clone(),
                timezone: routine.timezone.clone(),
                expires_at: routine.expires_at.clone(),
                enabled,
                next_run_at,
                last_run_at: existing.as_ref().and_then(|old| old.last_run_at.clone()),
                last_status: existing.as_ref().and_then(|old| old.last_status.clone()),
                created_at: routine_created,
                updated_at: routine_updated,
            });
        }
        rows.push((bot, routines));
    }
    db.apply_synced_bots(&rows)
}

fn parse_timezone(name: &str) -> AppResult<Tz> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AppError::msg("请选择时区"));
    }
    trimmed
        .parse::<Tz>()
        .map_err(|_| AppError::msg(format!("无效的时区：{trimmed}（示例：Asia/Shanghai）")))
}

fn resolve_local(naive: NaiveDateTime, tz: Tz) -> Option<DateTime<Tz>> {
    tz.from_local_datetime(&naive).earliest()
}

fn parse_naive_datetime(value: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M"))
        .or_else(|_| NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S"))
        .or_else(|_| NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M"))
        .ok()
}

/// Computes the next run time strictly after `from`.
/// For one-time schedules the fixed target time is returned as-is.
pub fn next_run_after(
    kind: &str,
    value: &str,
    timezone: &str,
    from: DateTime<Utc>,
) -> AppResult<DateTime<Utc>> {
    let value = value.trim();
    match kind {
        "once" => {
            if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
                return Ok(parsed.with_timezone(&Utc));
            }
            let tz = parse_timezone(timezone)?;
            let naive = parse_naive_datetime(value)
                .ok_or_else(|| AppError::msg("一次性计划时间格式无效"))?;
            let local = resolve_local(naive, tz)
                .ok_or_else(|| AppError::msg("一次性计划时间在所选时区不存在"))?;
            Ok(local.with_timezone(&Utc))
        }
        "interval" => {
            let seconds = value
                .parse::<i64>()
                .map_err(|_| AppError::msg("间隔秒数无效"))?;
            if seconds < 60 {
                return Err(AppError::msg("执行间隔至少为 60 秒"));
            }
            Ok(from + ChronoDuration::seconds(seconds))
        }
        "daily" | "weekly" => {
            let tz = parse_timezone(timezone)?;
            let time = NaiveTime::parse_from_str(value, "%H:%M")
                .map_err(|_| AppError::msg("执行时间格式应为 HH:MM"))?;
            let local_now = from.with_timezone(&tz);
            let today = local_now.date_naive();
            let base_date = if let Some(today_dt) = resolve_local(today.and_time(time), tz)
                && today_dt.with_timezone(&Utc) > from
            {
                today
            } else if kind == "weekly" {
                today + ChronoDuration::days(7)
            } else {
                today + ChronoDuration::days(1)
            };
            let mut date = base_date;
            for _ in 0..3 {
                if let Some(dt) = resolve_local(date.and_time(time), tz) {
                    return Ok(dt.with_timezone(&Utc));
                }
                // Local time falls into a DST gap: move to the next valid day.
                date += ChronoDuration::days(1);
            }
            Err(AppError::msg("无法计算下次执行时间"))
        }
        _ => Err(AppError::msg("不支持的执行周期")),
    }
}

/// Validates a routine schedule for saving and returns the next run time in ISO form.
pub fn compute_next_run(
    kind: &str,
    value: &str,
    timezone: &str,
    enabled: bool,
) -> AppResult<String> {
    let now = Utc::now();
    let next = next_run_after(kind, value, timezone, now)?;
    if kind == "once" && enabled && next <= now {
        return Err(AppError::msg("一次性日程的时间已过"));
    }
    Ok(to_iso(next))
}

// ---------- views ----------

fn view_for(state: &AppState, bot: Bot, routines: Vec<BotRoutine>) -> BotView {
    let running = routines
        .iter()
        .any(|routine| state.is_routine_running(&routine.id));
    BotView {
        bot,
        routines,
        running,
    }
}

pub fn bot_view(state: &AppState, bot: Bot) -> AppResult<BotView> {
    let routines = state.db.list_bot_routines(&bot.id)?;
    Ok(view_for(state, bot, routines))
}

pub fn list_bot_views(state: &AppState) -> AppResult<Vec<BotView>> {
    let bots = state.db.list_bots()?;
    let routines = state.db.list_all_bot_routines()?;
    Ok(bots
        .into_iter()
        .map(|bot| {
            let bot_routines = routines
                .iter()
                .filter(|routine| routine.bot_id == bot.id)
                .cloned()
                .collect();
            view_for(state, bot, bot_routines)
        })
        .collect())
}

fn task_duration_ms(task: &crate::models::Task) -> Option<i64> {
    let created = DateTime::parse_from_rfc3339(&task.created_at).ok()?;
    let finished = DateTime::parse_from_rfc3339(task.finished_at.as_deref()?).ok()?;
    Some((finished - created).num_milliseconds().max(0))
}

pub fn build_bot_detail(state: &AppState, bot_id: &str) -> AppResult<BotDetail> {
    let bot = state
        .db
        .get_bot(bot_id)?
        .ok_or_else(|| AppError::msg("机器人不存在"))?;
    let routines = state.db.list_bot_routines(bot_id)?;
    let running = routines
        .iter()
        .any(|routine| state.is_routine_running(&routine.id));
    let routine_names: HashMap<String, String> = routines
        .iter()
        .map(|routine| (routine.id.clone(), routine.name.clone()))
        .collect();
    let sessions = state.db.list_bot_sessions(bot_id, 30)?;
    let mut runs = Vec::new();
    for session in sessions {
        let tasks = state.db.list_tasks(&session.id)?;
        let task = tasks.last();
        let status = match task.map(|task| task.status.as_str()) {
            Some(crate::models::TASK_WAITING_APPROVAL) | Some(crate::models::TASK_RUNNING) => {
                "running".to_string()
            }
            Some(other) => other.to_string(),
            None => "pending".to_string(),
        };
        let error = task
            .and_then(|task| task.error.clone())
            .filter(|value| !value.trim().is_empty());
        let duration_ms = task.and_then(task_duration_ms);
        let summary = state
            .db
            .latest_assistant_text(&session.id)?
            .unwrap_or_default();
        let artifacts = state.db.list_artifacts(&session.id)?;
        let (kind, title) = match session.routine_id.as_deref() {
            Some(routine_id) => (
                "routine",
                routine_names
                    .get(routine_id)
                    .cloned()
                    .unwrap_or_else(|| "日程".to_string()),
            ),
            None => ("chat", "对话".to_string()),
        };
        runs.push(BotRun {
            session_id: session.id,
            routine_id: session.routine_id,
            title,
            kind: kind.to_string(),
            status,
            error,
            summary: truncate_chars(summary.trim(), 300),
            created_at: session.created_at,
            duration_ms,
            artifacts,
        });
    }
    let memory = std::fs::read_to_string(crate::rules::bot_memory_path(
        &state.memory_root,
        bot_id,
    ))
    .unwrap_or_default();
    Ok(BotDetail {
        bot,
        routines,
        running,
        runs,
        memory,
    })
}

// ---------- scheduler ----------

pub fn spawn_scheduler(app: AppHandle, state: AppState) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        loop {
            tick_once(&app, &state).await;
            tokio::time::sleep(TICK_INTERVAL).await;
        }
    });
}

async fn tick_once(app: &AppHandle, state: &AppState) {
    let now = Utc::now();
    let now_iso = to_iso(now);
    let due = match state.db.due_bot_routines(&now_iso) {
        Ok(items) => items,
        Err(error) => {
            eprintln!("[openwork] failed to query due routines: {error}");
            return;
        }
    };
    for (bot, routine) in due {
        if !state.try_begin_routine_run(&routine.id) {
            continue;
        }
        let next = match next_run_after(
            &routine.schedule_kind,
            &routine.schedule_value,
            &routine.timezone,
            now,
        ) {
            Ok(next) => to_iso(next),
            Err(error) => {
                let status = format!("失败：{}", truncate_chars(&error.to_string(), 60));
                let _ = state.db.set_bot_routine_status(&routine.id, &status);
                let _ = state
                    .db
                    .set_bot_routine_enabled(&routine.id, false, None);
                state.finish_routine_run(&routine.id);
                emit_updated(app);
                continue;
            }
        };
        // Claim the slot before running so the next tick cannot pick it up again.
        let claimed_next = if routine.schedule_kind == "once" {
            routine.next_run_at.clone()
        } else {
            next
        };
        if let Err(error) = state
            .db
            .mark_bot_routine_run(&routine.id, &claimed_next, "运行中")
        {
            eprintln!("[openwork] failed to claim routine {}: {error}", routine.id);
            state.finish_routine_run(&routine.id);
            continue;
        }
        if routine.schedule_kind == "once" {
            let _ = state
                .db
                .set_bot_routine_enabled(&routine.id, false, None);
        }
        emit_updated(app);
        let app = app.clone();
        let state = state.clone();
        tauri::async_runtime::spawn(async move {
            run_claimed(&app, &state, bot, routine).await;
        });
    }
}

/// Runs a routine that has already been claimed (`try_begin_routine_run`).
pub async fn run_claimed(app: &AppHandle, state: &AppState, bot: Bot, routine: BotRoutine) {
    let status = match execute_routine(app, state, &bot, &routine).await {
        Ok(status) => status,
        Err(error) => format!("失败：{}", truncate_chars(&error.to_string(), 60)),
    };
    if let Err(error) = state.db.set_bot_routine_status(&routine.id, &status) {
        eprintln!("[openwork] failed to update routine status: {error}");
    }
    state.finish_routine_run(&routine.id);
    emit_updated(app);
}

async fn execute_routine(
    app: &AppHandle,
    state: &AppState,
    bot: &Bot,
    routine: &BotRoutine,
) -> AppResult<String> {
    agent::bot_provider_config(&state.config, &state.db, bot)?;
    let title = format!(
        "{} · {}",
        truncate_chars(bot.name.trim(), 20),
        truncate_chars(routine.name.trim(), 30)
    );
    let session = state.db.create_bot_session(
        &title,
        bot.workspace_id.as_deref(),
        &bot.id,
        Some(&routine.id),
    )?;
    let prepared =
        match commands::prepare_session_run(app, state, &session.id, &routine.prompt, &[]) {
            Ok(prepared) => prepared,
            Err(error) => {
                let _ = state.db.delete_session(&session.id);
                return Err(error);
            }
        };
    let task_id = prepared.task.id.clone();
    state.mark_unattended(&task_id);
    let sink = agent::tauri_sink(app.clone());
    let run_state = state.clone();
    let session_id = session.id.clone();
    let run_task_id = task_id.clone();
    let joined = tauri::async_runtime::spawn(async move {
        agent::run_task(sink, run_state, session_id, run_task_id).await;
    })
    .await;
    state.clear_unattended(&task_id);
    joined.map_err(|error| AppError::msg(format!("机器人日程异常结束：{error}")))?;
    let task = state.db.get_task(&task_id)?;
    let status = match task {
        Some(task) => match task.status.as_str() {
            TASK_COMPLETED => "已完成".to_string(),
            TASK_CANCELLED => "已取消".to_string(),
            TASK_FAILED => format!(
                "失败：{}",
                truncate_chars(task.error.as_deref().unwrap_or("未知错误"), 80)
            ),
            other => format!("结束：{other}"),
        },
        None => "失败：任务记录丢失".to_string(),
    };
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn daily_respects_timezone() {
        let now = Utc.with_ymd_and_hms(2026, 12, 23, 10, 0, 0).unwrap();
        let next = next_run_after("daily", "09:00", "Asia/Shanghai", now).unwrap();
        // 09:00 Shanghai = 01:00 UTC; already passed today, so next is tomorrow 01:00 UTC.
        assert_eq!(next, Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap());
    }

    #[test]
    fn weekly_lands_on_next_weekday_slot() {
        // 2026-12-23 is Wednesday.
        let now = Utc.with_ymd_and_hms(2026, 12, 23, 10, 0, 0).unwrap();
        let next = next_run_after("weekly", "09:00", "UTC", now).unwrap();
        assert_eq!(next, Utc.with_ymd_and_hms(2026, 12, 30, 9, 0, 0).unwrap());
        let earlier = Utc.with_ymd_and_hms(2026, 12, 23, 8, 0, 0).unwrap();
        let next = next_run_after("weekly", "09:00", "UTC", earlier).unwrap();
        assert_eq!(next, Utc.with_ymd_and_hms(2026, 12, 23, 9, 0, 0).unwrap());
    }

    #[test]
    fn once_accepts_datetime_local_in_timezone() {
        let now = Utc.with_ymd_and_hms(2026, 12, 23, 10, 0, 0).unwrap();
        let next = next_run_after("once", "2026-12-24T09:00", "Asia/Shanghai", now).unwrap();
        assert_eq!(next, Utc.with_ymd_and_hms(2026, 12, 24, 1, 0, 0).unwrap());
    }

    #[test]
    fn sync_roundtrip_restores_bots_and_routines() {
        let source = Db::open_in_memory().unwrap();
        let target = Db::open_in_memory().unwrap();
        let input = crate::models::BotInput {
            id: None,
            name: "整理助手".to_string(),
            title: "资料整理".to_string(),
            icon: Some("bot".to_string()),
            color: Some("#3b82f6".to_string()),
            persona: "认真整理".to_string(),
            workspace_id: None,
            abilities: crate::models::BotAbilities::default(),
            models: vec![crate::models::ModelRef {
                provider_id: "mp-1".to_string(),
                model_id: "mock-model".to_string(),
            }],
            default_model: Some(crate::models::ModelRef {
                provider_id: "mp-1".to_string(),
                model_id: "mock-model".to_string(),
            }),
            image_model: Some(crate::models::ModelRef {
                provider_id: "media-1".to_string(),
                model_id: "image-a".to_string(),
            }),
            video_model: None,
            enabled: true,
            routines: vec![crate::models::BotRoutineInput {
                id: None,
                name: "每日汇总".to_string(),
                prompt: "汇总今天的事项".to_string(),
                schedule_kind: "daily".to_string(),
                schedule_value: "09:00".to_string(),
                timezone: "Asia/Shanghai".to_string(),
                expires_at: None,
                enabled: true,
            }],
        };
        let next = compute_next_run("daily", "09:00", "Asia/Shanghai", true).unwrap();
        let saved = source.save_bot(&input, &[next]).unwrap();
        let synced = collect_bots_sync(&source).unwrap();
        apply_bots_sync(&target, &synced).unwrap();
        let restored = target.get_bot(&saved.id).unwrap().unwrap();
        assert_eq!(restored.name, "整理助手");
        assert_eq!(restored.persona, "认真整理");
        assert_eq!(
            restored
                .image_model
                .as_ref()
                .map(|model| model.model_id.as_str()),
            Some("image-a")
        );
        let routines = target.list_bot_routines(&saved.id).unwrap();
        assert_eq!(routines.len(), 1);
        assert_eq!(routines[0].name, "每日汇总");
        assert_eq!(routines[0].schedule_value, "09:00");
        assert_eq!(collect_bots_sync(&target).unwrap().bots.len(), 1);
    }
}
