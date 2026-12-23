use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use tauri::{AppHandle, Emitter};

use crate::agent;
use crate::commands;
use crate::error::{AppError, AppResult};
use crate::models::{
    Automation, TASK_CANCELLED, TASK_COMPLETED, TASK_FAILED, truncate_chars,
};
use crate::state::AppState;

const TICK_INTERVAL: Duration = Duration::from_secs(30);

pub fn to_iso(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn emit_updated(app: &AppHandle) {
    let _ = app.emit("automation-updated", ());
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
    let due = match state.db.due_automations(&now_iso) {
        Ok(items) => items,
        Err(error) => {
            eprintln!("[openwork] failed to query due automations: {error}");
            return;
        }
    };
    for automation in due {
        if !state.try_begin_automation_run(&automation.id) {
            continue;
        }
        let next = match next_run_after(
            &automation.schedule_kind,
            &automation.schedule_value,
            &automation.timezone,
            now,
        ) {
            Ok(next) => to_iso(next),
            Err(error) => {
                let status = format!("失败：{}", truncate_chars(&error.to_string(), 60));
                let _ = state.db.set_automation_status(&automation.id, &status);
                let _ = state.db.set_automation_enabled(&automation.id, false, None);
                state.finish_automation_run(&automation.id);
                emit_updated(app);
                continue;
            }
        };
        // Claim the slot before running so the next tick cannot pick it up again.
        let claimed_next = if automation.schedule_kind == "once" {
            automation.next_run_at.clone()
        } else {
            next
        };
        if let Err(error) = state
            .db
            .mark_automation_run(&automation.id, &claimed_next, "运行中")
        {
            eprintln!("[openwork] failed to claim automation {}: {error}", automation.id);
            state.finish_automation_run(&automation.id);
            continue;
        }
        if automation.schedule_kind == "once" {
            let _ = state.db.set_automation_enabled(&automation.id, false, None);
        }
        emit_updated(app);
        let app = app.clone();
        let state = state.clone();
        tauri::async_runtime::spawn(async move {
            run_claimed(&app, &state, automation).await;
        });
    }
}

/// Runs an automation that has already been claimed (`try_begin_automation_run`).
pub async fn run_claimed(app: &AppHandle, state: &AppState, automation: Automation) {
    let status = match execute_automation(app, state, &automation).await {
        Ok(status) => status,
        Err(error) => format!("失败：{}", truncate_chars(&error.to_string(), 60)),
    };
    if let Err(error) = state.db.set_automation_status(&automation.id, &status) {
        eprintln!("[openwork] failed to update automation status: {error}");
    }
    state.finish_automation_run(&automation.id);
    emit_updated(app);
}

async fn execute_automation(
    app: &AppHandle,
    state: &AppState,
    automation: &Automation,
) -> AppResult<String> {
    agent::provider_config(&state.config, &state.db)?;
    let title = format!("自动化 · {}", truncate_chars(automation.name.trim(), 40));
    let session = state
        .db
        .create_session(&title, automation.workspace_id.as_deref())?;
    let prepared =
        match commands::prepare_session_run(app, state, &session.id, &automation.prompt, &[]) {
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
    joined.map_err(|error| AppError::msg(format!("自动化任务异常结束：{error}")))?;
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
}
