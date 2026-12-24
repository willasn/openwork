use std::time::Duration;

use futures_util::future::join_all;
use serde::Serialize;
use serde_json::Value;

use crate::models::{now_iso, truncate_chars, ModelProvider};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

pub const STATUS_OK: &str = "ok";
pub const STATUS_UNSUPPORTED: &str = "unsupported";
pub const STATUS_MISSING_KEY: &str = "missing_key";
pub const STATUS_ERROR: &str = "error";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderBalance {
    pub provider_id: String,
    pub provider_name: String,
    pub vendor: String,
    pub label: String,
    pub status: String,
    pub currency: Option<String>,
    pub balance: Option<f64>,
    pub unlimited: bool,
    pub detail: Option<String>,
    pub error: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Vendor {
    DeepSeek,
    Moonshot,
    SiliconFlow,
    StepFun,
    OpenRouter,
    OpenCodeGo,
    Generic,
    Unsupported,
}

impl Vendor {
    fn id(self) -> &'static str {
        match self {
            Self::DeepSeek => "deepseek",
            Self::Moonshot => "moonshot",
            Self::SiliconFlow => "siliconflow",
            Self::StepFun => "stepfun",
            Self::OpenRouter => "openrouter",
            Self::OpenCodeGo => "opencode-go",
            Self::Generic => "generic",
            Self::Unsupported => "unsupported",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::DeepSeek => "DeepSeek",
            Self::Moonshot => "Kimi",
            Self::SiliconFlow => "硅基流动",
            Self::StepFun => "阶跃星辰",
            Self::OpenRouter => "OpenRouter",
            Self::OpenCodeGo => "OpenCode Go",
            Self::Generic => "模型服务",
            Self::Unsupported => "模型服务",
        }
    }

    fn supported(self) -> bool {
        !matches!(self, Self::Unsupported)
    }
}

const KNOWN_UNSUPPORTED_DOMAINS: &[&str] = &[
    "openai.com",
    "anthropic.com",
    "googleapis.com",
    "bigmodel.cn",
    "volces.com",
    "aliyuncs.com",
    "minimax.cn",
    "minimax.io",
    "x.ai",
    "groq.com",
    "mistral.ai",
    "deepinfra.com",
    "together.xyz",
    "cerebras.ai",
    "aihubmix.com",
    "z.ai",
];

fn matches_host(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

#[derive(Debug, Clone)]
struct BalanceOutcome {
    currency: String,
    balance: f64,
    unlimited: bool,
    detail: Option<String>,
}

fn detect_vendor(base_url: &str) -> Vendor {
    let Ok(url) = reqwest::Url::parse(base_url.trim()) else {
        return Vendor::Unsupported;
    };
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    if matches_host(&host, "deepseek.com") {
        Vendor::DeepSeek
    } else if matches_host(&host, "moonshot.cn") || matches_host(&host, "moonshot.ai") {
        Vendor::Moonshot
    } else if matches_host(&host, "siliconflow.cn") || matches_host(&host, "siliconflow.com") {
        Vendor::SiliconFlow
    } else if matches_host(&host, "stepfun.com") || matches_host(&host, "stepfun.ai") {
        Vendor::StepFun
    } else if matches_host(&host, "openrouter.ai") {
        Vendor::OpenRouter
    } else if matches_host(&host, "opencode.ai") && path.contains("/inference/go") {
        Vendor::OpenCodeGo
    } else if KNOWN_UNSUPPORTED_DOMAINS
        .iter()
        .any(|domain| matches_host(&host, domain))
    {
        Vendor::Unsupported
    } else {
        Vendor::Generic
    }
}

fn site_root_of(base_url: &str) -> Option<String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    let root = if trimmed.to_ascii_lowercase().ends_with("/v1") {
        &trimmed[..trimmed.len() - 3]
    } else {
        trimmed
    };
    let root = root.trim_end_matches('/');
    (!root.is_empty()).then(|| root.to_string())
}

fn origin_of(base_url: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(base_url.trim()).ok()?;
    let host = parsed.host_str()?;
    let mut origin = format!("{}://{}", parsed.scheme(), host);
    if let Some(port) = parsed.port() {
        origin.push_str(&format!(":{port}"));
    }
    Some(origin)
}

fn is_global_host(base_url: &str, global_domain: &str) -> bool {
    reqwest::Url::parse(base_url.trim())
        .ok()
        .and_then(|url| url.host_str().map(|host| host.to_ascii_lowercase()))
        .is_some_and(|host| host == global_domain || host.ends_with(&format!(".{global_domain}")))
}

fn fallback_label(provider: &ModelProvider) -> String {
    let name = provider.name.trim();
    if !name.is_empty() && name != "自定义模型" {
        return name.to_string();
    }
    reqwest::Url::parse(provider.base_url.trim())
        .ok()
        .and_then(|url| url.host_str().map(|host| host.to_string()))
        .unwrap_or_else(|| "模型服务".to_string())
}

fn currency_symbol(currency: &str) -> &'static str {
    match currency.trim().to_ascii_uppercase().as_str() {
        "USD" => "$",
        "CNY" => "¥",
        _ => "",
    }
}

fn format_amount(value: f64) -> String {
    format!("{value:.2}")
}

fn parse_number(value: Option<&Value>) -> Option<f64> {
    let parsed = match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }?;
    parsed.is_finite().then_some(parsed)
}

fn extract_detail(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        let candidate = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| value.get("message").and_then(Value::as_str))
            .or_else(|| value.get("msg").and_then(Value::as_str))
            .or_else(|| value.get("error").and_then(Value::as_str));
        if let Some(text) = candidate {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return truncate_chars(trimmed, 60);
            }
        }
    }
    let trimmed = body.trim();
    if trimmed.is_empty() || trimmed.starts_with('<') {
        return String::new();
    }
    truncate_chars(trimmed, 60)
}

fn status_error(code: u16, body: &str) -> String {
    match code {
        401 => "API Key 无效或已过期".to_string(),
        403 => "无权查询余额".to_string(),
        404 => "服务商未提供余额接口".to_string(),
        429 => "请求过于频繁，请稍后重试".to_string(),
        _ => {
            let detail = extract_detail(body);
            if detail.is_empty() {
                format!("查询失败（HTTP {code}）")
            } else {
                format!("查询失败（HTTP {code}）：{detail}")
            }
        }
    }
}

fn network_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "请求超时，请稍后重试".to_string()
    } else if error.is_connect() {
        "无法连接服务".to_string()
    } else {
        "网络请求失败".to_string()
    }
}

async fn request_json(client: &reqwest::Client, url: &str, api_key: &str) -> Result<Value, String> {
    let response = client
        .get(url)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(network_error)?;
    let status = response.status();
    let text = response.text().await.map_err(|_| "读取响应失败".to_string())?;
    if !status.is_success() {
        return Err(status_error(status.as_u16(), &text));
    }
    serde_json::from_str(&text).map_err(|_| "服务返回了无法解析的数据".to_string())
}

fn parse_deepseek(value: &Value) -> Result<BalanceOutcome, String> {
    let infos = value
        .get("balance_infos")
        .and_then(Value::as_array)
        .ok_or_else(|| "响应缺少余额信息".to_string())?;
    let info = infos
        .iter()
        .find(|item| item.get("currency").and_then(Value::as_str) == Some("CNY"))
        .or_else(|| infos.first())
        .ok_or_else(|| "响应缺少余额信息".to_string())?;
    let currency = info
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or("CNY")
        .to_ascii_uppercase();
    let balance = parse_number(info.get("total_balance"))
        .ok_or_else(|| "响应缺少可用余额".to_string())?;
    let symbol = currency_symbol(&currency);
    let detail = match (
        parse_number(info.get("topped_up_balance")),
        parse_number(info.get("granted_balance")),
    ) {
        (Some(topped), Some(granted)) => Some(format!(
            "充值 {symbol}{} · 赠送 {symbol}{}",
            format_amount(topped),
            format_amount(granted)
        )),
        _ => None,
    };
    Ok(BalanceOutcome {
        currency,
        balance,
        unlimited: false,
        detail,
    })
}

fn parse_moonshot(value: &Value, currency: &str) -> Result<BalanceOutcome, String> {
    let data = value
        .get("data")
        .filter(|data| data.is_object())
        .ok_or_else(|| "响应缺少余额信息".to_string())?;
    let balance = parse_number(data.get("available_balance"))
        .ok_or_else(|| "响应缺少可用余额".to_string())?;
    let symbol = currency_symbol(currency);
    let detail = match (
        parse_number(data.get("cash_balance")),
        parse_number(data.get("voucher_balance")),
    ) {
        (Some(cash), Some(voucher)) => Some(format!(
            "现金 {symbol}{} · 代金券 {symbol}{}",
            format_amount(cash),
            format_amount(voucher)
        )),
        _ => None,
    };
    Ok(BalanceOutcome {
        currency: currency.to_string(),
        balance,
        unlimited: false,
        detail,
    })
}

fn parse_siliconflow(value: &Value, currency: &str) -> Result<BalanceOutcome, String> {
    let data = value
        .get("data")
        .filter(|data| data.is_object())
        .ok_or_else(|| "响应缺少余额信息".to_string())?;
    let charge = parse_number(data.get("chargeBalance"));
    let gift = parse_number(data.get("balance"));
    let balance = parse_number(data.get("totalBalance"))
        .or_else(|| match (charge, gift) {
            (Some(charge), Some(gift)) => Some(charge + gift),
            (Some(charge), None) => Some(charge),
            (None, Some(gift)) => Some(gift),
            _ => None,
        })
        .ok_or_else(|| "响应缺少可用余额".to_string())?;
    let symbol = currency_symbol(currency);
    let detail = match (charge, gift) {
        (Some(charge), Some(gift)) => Some(format!(
            "充值 {symbol}{} · 赠送 {symbol}{}",
            format_amount(charge),
            format_amount(gift)
        )),
        _ => None,
    };
    Ok(BalanceOutcome {
        currency: currency.to_string(),
        balance,
        unlimited: false,
        detail,
    })
}

fn parse_stepfun(value: &Value, currency: &str) -> Result<BalanceOutcome, String> {
    let balance =
        parse_number(value.get("balance")).ok_or_else(|| "响应缺少可用余额".to_string())?;
    let symbol = currency_symbol(currency);
    let mut parts: Vec<String> = Vec::new();
    if value.get("type").and_then(Value::as_str) == Some("postpaid") {
        parts.push("后付费".to_string());
    }
    if let (Some(cash), Some(voucher)) = (
        parse_number(value.get("total_cash_balance")),
        parse_number(value.get("total_voucher_balance")),
    ) {
        parts.push(format!(
            "充值 {symbol}{} · 赠送 {symbol}{}",
            format_amount(cash),
            format_amount(voucher)
        ));
    }
    Ok(BalanceOutcome {
        currency: currency.to_string(),
        balance,
        unlimited: false,
        detail: (!parts.is_empty()).then(|| parts.join(" · ")),
    })
}

fn parse_openrouter_credits(value: &Value) -> Result<BalanceOutcome, String> {
    let data = value
        .get("data")
        .filter(|data| data.is_object())
        .ok_or_else(|| "响应缺少余额信息".to_string())?;
    let total = parse_number(data.get("total_credits"))
        .ok_or_else(|| "响应缺少总额度".to_string())?;
    let used = parse_number(data.get("total_usage")).unwrap_or(0.0);
    let balance = (total - used).max(0.0);
    Ok(BalanceOutcome {
        currency: "USD".to_string(),
        balance,
        unlimited: false,
        detail: Some(format!(
            "已用 ${} · 总额 ${}",
            format_amount(used),
            format_amount(total)
        )),
    })
}

fn parse_openrouter_key(value: &Value) -> Result<BalanceOutcome, String> {
    let data = value
        .get("data")
        .filter(|data| data.is_object())
        .ok_or_else(|| "响应缺少余额信息".to_string())?;
    let limit = parse_number(data.get("limit"));
    let usage = parse_number(data.get("usage"));
    let remaining = parse_number(data.get("limit_remaining"))
        .or_else(|| Some((limit? - usage.unwrap_or(0.0)).max(0.0)))
        .ok_or_else(|| "该 Key 无法查询账户余额（需管理密钥）".to_string())?;
    let detail = limit.map(|limit| format!("Key 限额 ${}", format_amount(limit)));
    Ok(BalanceOutcome {
        currency: "USD".to_string(),
        balance: remaining.max(0.0),
        unlimited: false,
        detail,
    })
}

fn json_error_message(value: &Value) -> Option<String> {
    let candidate = value
        .pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| value.get("message").and_then(Value::as_str))
        .or_else(|| value.get("msg").and_then(Value::as_str))
        .or_else(|| value.get("error").and_then(Value::as_str))
        .map(str::trim)
        .filter(|text| !text.is_empty())?;
    Some(truncate_chars(candidate, 60))
}

fn parse_opencode_go(value: &Value) -> Result<BalanceOutcome, String> {
    let usage = value
        .get("usage")
        .filter(|usage| usage.is_object())
        .ok_or_else(|| "响应缺少额度信息".to_string())?;
    let mut max_used: Option<f64> = None;
    let mut parts: Vec<String> = Vec::new();
    for (key, label) in [("rolling", "5 小时"), ("weekly", "本周"), ("monthly", "本月")] {
        let Some(meter) = usage.get(key).filter(|meter| meter.is_object()) else {
            continue;
        };
        let Some(percent) = parse_number(meter.get("percent")) else {
            continue;
        };
        let limited = meter.get("status").and_then(Value::as_str) == Some("rate-limited");
        let used = if limited {
            100.0
        } else {
            percent.clamp(0.0, 100.0)
        };
        max_used = Some(max_used.map_or(used, |current| current.max(used)));
        parts.push(format!("{label}已用 {}%", used.round()));
    }
    let balance = max_used.ok_or_else(|| "响应缺少额度信息".to_string())?;
    Ok(BalanceOutcome {
        currency: "%".to_string(),
        balance,
        unlimited: false,
        detail: (!parts.is_empty()).then(|| parts.join(" · ")),
    })
}

fn is_new_api_usage(value: &Value) -> bool {
    value
        .get("data")
        .filter(|data| data.is_object())
        .is_some_and(|data| {
            data.get("total_available").is_some() || data.get("unlimited_quota").is_some()
        })
}

fn parse_new_api_usage(value: &Value, status: Option<&Value>) -> Result<BalanceOutcome, String> {
    let data = value
        .get("data")
        .filter(|data| data.is_object())
        .ok_or_else(|| "响应缺少余额信息".to_string())?;
    let unlimited = data
        .get("unlimited_quota")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let available = parse_number(data.get("total_available")).unwrap_or(0.0);
    let used = parse_number(data.get("total_used")).unwrap_or(0.0);
    let system = status
        .and_then(|value| value.get("data"))
        .filter(|data| data.is_object())
        .unwrap_or(&Value::Null);
    let quota_per_unit = parse_number(system.get("quota_per_unit"))
        .filter(|value| *value > 0.0)
        .unwrap_or(500_000.0);
    let display = system
        .get("display_in_currency")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let display_type = system
        .get("quota_display_type")
        .and_then(Value::as_str)
        .unwrap_or("USD")
        .trim()
        .to_ascii_uppercase();
    let mut currency = "USD".to_string();
    let mut rate = 1.0;
    if display {
        match display_type.as_str() {
            "CNY" => {
                currency = "CNY".to_string();
                rate = parse_number(system.get("usd_exchange_rate"))
                    .filter(|value| *value > 0.0)
                    .unwrap_or(1.0);
            }
            "CUSTOM" => {
                currency = system
                    .get("custom_currency_symbol")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .unwrap_or("¤")
                    .to_string();
                rate = parse_number(system.get("custom_currency_exchange_rate"))
                    .filter(|value| *value > 0.0)
                    .unwrap_or(1.0);
            }
            _ => {}
        }
    }
    let balance = available / quota_per_unit * rate;
    let used_amount = used / quota_per_unit * rate;
    let symbol = currency_symbol(&currency);
    let detail = Some(if unlimited {
        format!("不限额度 · 已用 {symbol}{}", format_amount(used_amount))
    } else {
        format!("已用 {symbol}{}", format_amount(used_amount))
    });
    Ok(BalanceOutcome {
        currency,
        balance,
        unlimited,
        detail,
    })
}

fn is_sub2api_usage(value: &Value) -> bool {
    if value.get("error").is_some()
        && value.get("remaining").is_none()
        && value.get("quota").is_none()
    {
        return false;
    }
    value.get("remaining").is_some()
        || value.get("quota").is_some()
        || value.get("planName").is_some()
        || value.get("isValid").is_some()
}

fn parse_sub2api_usage(value: &Value) -> Result<BalanceOutcome, String> {
    let valid = value.get("isValid").and_then(Value::as_bool).unwrap_or(true);
    if !valid {
        return Err(value
            .get("status")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| json_error_message(value))
            .unwrap_or_else(|| "余额查询失败".to_string()));
    }
    let unit = value
        .get("unit")
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/quota/unit").and_then(Value::as_str))
        .unwrap_or("USD")
        .trim()
        .to_ascii_uppercase();
    let currency = if unit.is_empty() {
        "USD".to_string()
    } else {
        unit
    };
    let remaining = parse_number(value.get("remaining")).filter(|value| *value >= 0.0);
    let limit = parse_number(value.pointer("/quota/limit"));
    let used = parse_number(value.pointer("/quota/used")).or_else(|| parse_number(value.get("used")));
    let plan = value
        .get("planName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let symbol = currency_symbol(&currency);
    let mut parts: Vec<String> = Vec::new();
    if let Some(plan) = plan {
        parts.push(plan.to_string());
    }
    if let (Some(used), Some(limit)) = (used, limit) {
        if limit > 0.0 {
            parts.push(format!(
                "已用 {symbol}{} / 总额 {symbol}{}",
                format_amount(used),
                format_amount(limit)
            ));
        }
    }
    let detail = (!parts.is_empty()).then(|| parts.join(" · "));
    if let Some(remaining) = remaining {
        return Ok(BalanceOutcome {
            currency,
            balance: remaining,
            unlimited: false,
            detail,
        });
    }
    if plan.is_some() {
        return Ok(BalanceOutcome {
            currency,
            balance: 0.0,
            unlimited: true,
            detail: Some(plan.unwrap_or_default().to_string()),
        });
    }
    Err("响应缺少余额信息".to_string())
}

fn parse_billing(subscription: &Value, usage: &Value) -> Option<BalanceOutcome> {
    let limit = parse_number(subscription.get("hard_limit_usd"))
        .or_else(|| parse_number(subscription.get("soft_limit_usd")))
        .or_else(|| parse_number(subscription.get("system_hard_limit_usd")))?;
    let total_usage = parse_number(usage.get("total_usage"))?;
    let used = total_usage / 100.0;
    let unlimited = limit >= 99_999_999.0;
    let balance = if unlimited { 0.0 } else { limit - used };
    Some(BalanceOutcome {
        currency: "USD".to_string(),
        balance,
        unlimited,
        detail: Some(format!("已用 ${}", format_amount(used))),
    })
}

async fn http_get(
    client: &reqwest::Client,
    url: &str,
    api_key: Option<&str>,
) -> Result<(u16, String), String> {
    let mut request = client.get(url).header("Accept", "application/json");
    if let Some(api_key) = api_key {
        request = request.header("Authorization", format!("Bearer {api_key}"));
    }
    let response = request.send().await.map_err(network_error)?;
    let status = response.status().as_u16();
    let text = response
        .text()
        .await
        .map_err(|_| "读取响应失败".to_string())?;
    Ok((status, text))
}

async fn fetch_generic(
    client: &reqwest::Client,
    api_key: &str,
    base_url: &str,
) -> Result<Option<BalanceOutcome>, String> {
    let site_root = site_root_of(base_url).ok_or_else(|| "接口地址无效".to_string())?;
    let mut auth_error: Option<String> = None;

    // New API / One API token usage
    let token_url = format!("{site_root}/api/usage/token/");
    let (status, text) = http_get(client, &token_url, Some(api_key)).await?;
    if (200..300).contains(&status) {
        if let Ok(value) = serde_json::from_str::<Value>(&text) {
            if is_new_api_usage(&value) {
                let status_json = match http_get(client, &format!("{site_root}/api/status"), None).await {
                    Ok((code, body)) if (200..300).contains(&code) => {
                        serde_json::from_str::<Value>(&body).ok()
                    }
                    _ => None,
                };
                return parse_new_api_usage(&value, status_json.as_ref()).map(Some);
            }
            if let Some(message) = json_error_message(&value) {
                return Err(message);
            }
        }
    } else if matches!(status, 401 | 403) {
        auth_error = Some(
            json_error_message(&serde_json::from_str::<Value>(&text).unwrap_or(Value::Null))
                .unwrap_or_else(|| status_error(status, &text)),
        );
    }

    // Sub2API usage
    let sub_url = format!("{site_root}/v1/usage");
    let (status, text) = http_get(client, &sub_url, Some(api_key)).await?;
    if (200..300).contains(&status) {
        if let Ok(value) = serde_json::from_str::<Value>(&text) {
            if is_sub2api_usage(&value) {
                return parse_sub2api_usage(&value).map(Some);
            }
        }
    } else if matches!(status, 401 | 403) {
        if let Some(message) =
            json_error_message(&serde_json::from_str::<Value>(&text).unwrap_or(Value::Null))
        {
            auth_error.get_or_insert(message);
        }
    }

    // One API / OpenAI-compatible billing endpoints
    let base = base_url.trim().trim_end_matches('/');
    let subscription_url = format!("{base}/dashboard/billing/subscription");
    let (status, text) = http_get(client, &subscription_url, Some(api_key)).await?;
    if (200..300).contains(&status) {
        if let Ok(subscription) = serde_json::from_str::<Value>(&text) {
            let usage_url = format!("{base}/dashboard/billing/usage");
            if let Ok((usage_status, usage_text)) =
                http_get(client, &usage_url, Some(api_key)).await
            {
                if (200..300).contains(&usage_status) {
                    if let Ok(usage) = serde_json::from_str::<Value>(&usage_text) {
                        if let Some(outcome) = parse_billing(&subscription, &usage) {
                            return Ok(Some(outcome));
                        }
                    }
                }
            }
        }
    } else if matches!(status, 401 | 403) {
        auth_error.get_or_insert_with(|| status_error(status, &text));
    }

    if let Some(message) = auth_error {
        Err(message)
    } else {
        Ok(None)
    }
}

async fn fetch_openrouter(
    client: &reqwest::Client,
    api_key: &str,
    origin: &str,
) -> Result<BalanceOutcome, String> {
    let credits_url = format!("{origin}/api/v1/credits");
    if let Ok(value) = request_json(client, &credits_url, api_key).await {
        if let Ok(outcome) = parse_openrouter_credits(&value) {
            return Ok(outcome);
        }
    }
    let key_url = format!("{origin}/api/v1/key");
    let value = request_json(client, &key_url, api_key).await?;
    parse_openrouter_key(&value)
}

async fn fetch_vendor(
    client: &reqwest::Client,
    provider: &ModelProvider,
    vendor: Vendor,
    origin: &str,
) -> Result<Option<BalanceOutcome>, String> {
    let api_key = provider.api_key.trim();
    match vendor {
        Vendor::DeepSeek => {
            let value = request_json(client, &format!("{origin}/user/balance"), api_key).await?;
            parse_deepseek(&value).map(Some)
        }
        Vendor::Moonshot => {
            let value =
                request_json(client, &format!("{origin}/v1/users/me/balance"), api_key).await?;
            let currency = if is_global_host(&provider.base_url, "moonshot.ai") {
                "USD"
            } else {
                "CNY"
            };
            parse_moonshot(&value, currency).map(Some)
        }
        Vendor::SiliconFlow => {
            let value = request_json(client, &format!("{origin}/v1/user/info"), api_key).await?;
            let currency = if is_global_host(&provider.base_url, "siliconflow.com") {
                "USD"
            } else {
                "CNY"
            };
            parse_siliconflow(&value, currency).map(Some)
        }
        Vendor::StepFun => {
            let value = request_json(client, &format!("{origin}/v1/accounts"), api_key).await?;
            let currency = if is_global_host(&provider.base_url, "stepfun.ai") {
                "USD"
            } else {
                "CNY"
            };
            parse_stepfun(&value, currency).map(Some)
        }
        Vendor::OpenRouter => fetch_openrouter(client, api_key, origin).await.map(Some),
        Vendor::OpenCodeGo => {
            let value =
                request_json(client, &format!("{origin}/inference/go/v1/usage"), api_key).await?;
            parse_opencode_go(&value).map(Some)
        }
        Vendor::Generic => fetch_generic(client, api_key, &provider.base_url).await,
        Vendor::Unsupported => Ok(None),
    }
}

pub async fn fetch_one(client: &reqwest::Client, provider: ModelProvider) -> ProviderBalance {
    let vendor = detect_vendor(&provider.base_url);
    let label = if vendor.supported() && vendor != Vendor::Generic {
        vendor.label().to_string()
    } else {
        fallback_label(&provider)
    };
    let mut result = ProviderBalance {
        provider_id: provider.id.clone(),
        provider_name: provider.name.clone(),
        vendor: vendor.id().to_string(),
        label,
        status: STATUS_UNSUPPORTED.to_string(),
        currency: None,
        balance: None,
        unlimited: false,
        detail: None,
        error: None,
        updated_at: now_iso(),
    };
    if !vendor.supported() {
        return result;
    }
    if provider.api_key.trim().is_empty() {
        result.status = STATUS_MISSING_KEY.to_string();
        result.error = Some("未配置 API Key".to_string());
        return result;
    }
    let Some(origin) = origin_of(&provider.base_url) else {
        result.status = STATUS_ERROR.to_string();
        result.error = Some("接口地址无效".to_string());
        return result;
    };
    match fetch_vendor(client, &provider, vendor, &origin).await {
        Ok(Some(outcome)) => {
            result.status = STATUS_OK.to_string();
            result.currency = Some(outcome.currency);
            result.balance = Some(outcome.balance);
            result.unlimited = outcome.unlimited;
            result.detail = outcome.detail;
        }
        Ok(None) => {}
        Err(message) => {
            result.status = STATUS_ERROR.to_string();
            result.error = Some(message);
        }
    }
    result
}

pub async fn fetch_all(providers: Vec<ModelProvider>) -> Vec<ProviderBalance> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(REQUEST_TIMEOUT)
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    let tasks = providers
        .into_iter()
        .map(|provider| fetch_one(&client, provider));
    join_all(tasks).await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn detects_supported_vendors_by_host() {
        assert_eq!(detect_vendor("https://api.deepseek.com"), Vendor::DeepSeek);
        assert_eq!(detect_vendor("https://api.moonshot.cn/v1"), Vendor::Moonshot);
        assert_eq!(detect_vendor("https://api.moonshot.ai/v1"), Vendor::Moonshot);
        assert_eq!(
            detect_vendor("https://api.siliconflow.cn/v1"),
            Vendor::SiliconFlow
        );
        assert_eq!(
            detect_vendor("https://api.stepfun.com/v1"),
            Vendor::StepFun
        );
        assert_eq!(
            detect_vendor("https://openrouter.ai/api/v1"),
            Vendor::OpenRouter
        );
        assert_eq!(
            detect_vendor("https://api.openai.com/v1"),
            Vendor::Unsupported
        );
        assert_eq!(
            detect_vendor("https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1"),
            Vendor::Unsupported
        );
        assert_eq!(
            detect_vendor("https://opencode.ai/inference/go/openai/v1"),
            Vendor::OpenCodeGo
        );
        assert_eq!(
            detect_vendor("https://hanbao.party/v1"),
            Vendor::Generic
        );
        assert_eq!(detect_vendor("not a url"), Vendor::Unsupported);
    }

    #[test]
    fn parses_opencode_go_usage() {
        let outcome = parse_opencode_go(&json!({
            "usage": {
                "rolling": { "status": "ok", "percent": 30, "resetsAt": "2026-11-21T15:00:00.000Z" },
                "weekly": { "status": "ok", "percent": 70, "resetsAt": "2026-11-23T00:00:00.000Z" },
                "monthly": { "status": "ok", "percent": 50, "resetsAt": "2026-12-01T00:00:00.000Z" }
            }
        }))
        .unwrap();
        assert_eq!(outcome.currency, "%");
        assert!((outcome.balance - 70.0).abs() < f64::EPSILON);
        assert!(outcome.detail.unwrap().contains("5 小时已用 30%"));
    }

    #[test]
    fn parses_new_api_usage_with_cny_display() {
        let outcome = parse_new_api_usage(
            &json!({
                "success": true,
                "data": {
                    "total_granted": 5_000_000,
                    "total_used": 500_000,
                    "total_available": 4_500_000,
                    "unlimited_quota": false
                }
            }),
            Some(&json!({
                "success": true,
                "data": {
                    "quota_per_unit": 500_000,
                    "display_in_currency": true,
                    "quota_display_type": "CNY",
                    "usd_exchange_rate": 6.84
                }
            })),
        )
        .unwrap();
        assert_eq!(outcome.currency, "CNY");
        assert!((outcome.balance - 61.56).abs() < 1e-6);
        assert_eq!(outcome.detail.as_deref(), Some("已用 ¥6.84"));
        assert!(!outcome.unlimited);
    }

    #[test]
    fn parses_new_api_unlimited_token() {
        let outcome = parse_new_api_usage(
            &json!({
                "success": true,
                "data": {
                    "total_used": 500_000,
                    "total_available": -500_000,
                    "unlimited_quota": true
                }
            }),
            None,
        )
        .unwrap();
        assert!(outcome.unlimited);
        assert_eq!(outcome.currency, "USD");
    }

    #[test]
    fn parses_sub2api_usage() {
        let outcome = parse_sub2api_usage(&json!({
            "isValid": true,
            "unit": "USD",
            "remaining": 12.34,
            "quota": { "limit": 20, "used": 7.66, "unit": "USD" },
            "planName": "Pro"
        }))
        .unwrap();
        assert_eq!(outcome.currency, "USD");
        assert!((outcome.balance - 12.34).abs() < 1e-6);
        assert_eq!(
            outcome.detail.as_deref(),
            Some("Pro · 已用 $7.66 / 总额 $20.00")
        );
    }

    #[test]
    fn parses_billing_pair() {
        let outcome = parse_billing(
            &json!({ "hard_limit_usd": 100.0 }),
            &json!({ "total_usage": 1557.0296 }),
        )
        .unwrap();
        assert_eq!(outcome.currency, "USD");
        assert!((outcome.balance - 84.429704).abs() < 1e-5);
        assert_eq!(outcome.detail.as_deref(), Some("已用 $15.57"));
    }

    #[test]
    fn parses_deepseek_balance() {
        let outcome = parse_deepseek(&json!({
            "is_available": true,
            "balance_infos": [{
                "currency": "CNY",
                "total_balance": "9.58",
                "granted_balance": "0.00",
                "topped_up_balance": "9.58"
            }]
        }))
        .unwrap();
        assert_eq!(outcome.currency, "CNY");
        assert!((outcome.balance - 9.58).abs() < f64::EPSILON);
        assert_eq!(outcome.detail.as_deref(), Some("充值 ¥9.58 · 赠送 ¥0.00"));
    }

    #[test]
    fn parses_moonshot_balance() {
        let outcome = parse_moonshot(
            &json!({
                "code": 0,
                "data": {
                    "available_balance": 49.58894,
                    "voucher_balance": 46.58893,
                    "cash_balance": 3.00001
                }
            }),
            "CNY",
        )
        .unwrap();
        assert_eq!(outcome.currency, "CNY");
        assert!((outcome.balance - 49.58894).abs() < 1e-6);
        assert_eq!(outcome.detail.as_deref(), Some("现金 ¥3.00 · 代金券 ¥46.59"));
    }

    #[test]
    fn parses_siliconflow_balance() {
        let outcome = parse_siliconflow(
            &json!({
                "code": 20000,
                "data": {
                    "balance": "0.88",
                    "chargeBalance": "88.00",
                    "totalBalance": "88.88"
                }
            }),
            "CNY",
        )
        .unwrap();
        assert_eq!(outcome.currency, "CNY");
        assert!((outcome.balance - 88.88).abs() < 1e-6);
        assert_eq!(outcome.detail.as_deref(), Some("充值 ¥88.00 · 赠送 ¥0.88"));
    }

    #[test]
    fn parses_stepfun_balance() {
        let outcome = parse_stepfun(
            &json!({
                "object": "account",
                "type": "prepaid",
                "balance": 12.5,
                "total_cash_balance": 10.0,
                "total_voucher_balance": 2.5
            }),
            "CNY",
        )
        .unwrap();
        assert_eq!(outcome.currency, "CNY");
        assert!((outcome.balance - 12.5).abs() < f64::EPSILON);
        assert_eq!(outcome.detail.as_deref(), Some("充值 ¥10.00 · 赠送 ¥2.50"));
    }

    #[test]
    fn parses_openrouter_credits() {
        let outcome = parse_openrouter_credits(&json!({
            "data": { "total_credits": 100.5, "total_usage": 25.75 }
        }))
        .unwrap();
        assert_eq!(outcome.currency, "USD");
        assert!((outcome.balance - 74.75).abs() < 1e-6);
        assert_eq!(outcome.detail.as_deref(), Some("已用 $25.75 · 总额 $100.50"));
    }

    #[test]
    fn parses_openrouter_key_limit() {
        let outcome =
            parse_openrouter_key(&json!({ "data": { "limit": 4, "limit_remaining": 3.5, "usage": 0.5 } }))
                .unwrap();
        assert!((outcome.balance - 3.5).abs() < f64::EPSILON);
        assert_eq!(outcome.detail.as_deref(), Some("Key 限额 $4.00"));
        let unlimited = parse_openrouter_key(&json!({ "data": { "limit": null, "limit_remaining": null } }));
        assert!(unlimited.is_err());
    }

    #[test]
    fn maps_http_status_messages() {
        assert_eq!(status_error(401, "{}"), "API Key 无效或已过期");
        assert_eq!(status_error(403, "{}"), "无权查询余额");
        assert_eq!(
            status_error(500, r#"{"error":{"message":"boom"}}"#),
            "查询失败（HTTP 500）：boom"
        );
    }
}
