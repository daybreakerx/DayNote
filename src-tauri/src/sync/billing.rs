use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::runtime_env::atomic_write_text;

use super::auth::SubscriptionSummary;
use super::state::CloudRegion;

const BILLING_CATALOG_TIMEOUT_SECS: u64 = 8;
const BILLING_REQUEST_TIMEOUT_SECS: u64 = 15;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BillingTrialSpec {
    pub duration_days: i64,
    pub note_quota_count: i64,
    pub storage_quota_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BillingProSpec {
    pub note_quota_count: i64,
    pub storage_quota_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BillingCatalogPlan {
    pub code: String,
    pub duration_days: i64,
    pub amount_minor: i64,
    #[serde(default)]
    pub original_amount_minor: Option<i64>,
    pub currency: String,
    #[serde(default)]
    pub early_bird: bool,
    #[serde(default)]
    pub recommended: bool,
    #[serde(default = "default_true")]
    pub available: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BillingCatalogResponse {
    pub edition: String,
    pub currency: String,
    pub trial: BillingTrialSpec,
    pub pro: BillingProSpec,
    #[serde(default)]
    pub early_bird_ends_at: Option<String>,
    #[serde(default)]
    pub supports_auto_renew: bool,
    #[serde(default)]
    pub plans: Vec<BillingCatalogPlan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BillingPlansResponse {
    pub edition: String,
    #[serde(default)]
    pub user_origin_edition: Option<String>,
    #[serde(default)]
    pub edition_mismatch: bool,
    pub currency: String,
    #[serde(default)]
    pub out_product_id: Option<String>,
    #[serde(default)]
    pub now_pay_enabled: bool,
    #[serde(default)]
    pub now_pay_mode: Option<String>,
    #[serde(default)]
    pub capability_status: Option<String>,
    #[serde(default)]
    pub charging_options: Vec<serde_json::Value>,
    #[serde(default)]
    pub can_purchase_now_pay: bool,
    #[serde(default)]
    pub alipay_web_pay_enabled: bool,
    #[serde(default)]
    pub alipay_web_pay_mode: Option<String>,
    #[serde(default)]
    pub can_purchase_alipay_web_pay: bool,
    #[serde(default)]
    pub creem_enabled: bool,
    #[serde(default)]
    pub creem_mode: Option<String>,
    #[serde(default)]
    pub can_purchase_creem: bool,
    #[serde(default)]
    pub can_manage_creem_portal: bool,
    #[serde(default)]
    pub blocked_reason: Option<String>,
    #[serde(default)]
    pub supports_auto_renew: bool,
    #[serde(default)]
    pub skus: Vec<serde_json::Value>,
    #[serde(default)]
    pub plans: Vec<serde_json::Value>,
    #[serde(default)]
    pub subscription: Option<SubscriptionSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPayCheckoutInfo {
    pub out_order_no: String,
    pub sku_code: String,
    pub amount_fen: i64,
    pub checkout_url: String,
    #[serde(default)]
    pub purchase_qr_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPayCheckoutResponse {
    pub checkout: NowPayCheckoutInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPayConsultResponse {
    pub consulted: bool,
    pub active: bool,
    #[serde(default)]
    pub external_order_id: Option<String>,
    #[serde(default)]
    pub subscription: Option<SubscriptionSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlipayWebPayCheckoutInfo {
    pub out_order_no: String,
    pub sku_code: String,
    pub amount_fen: i64,
    #[serde(default)]
    pub duration_days: i64,
    #[serde(default)]
    pub display_mode: String,
    pub payment_html: String,
    #[serde(default)]
    pub fallback_page_html: Option<String>,
    #[serde(default)]
    pub return_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlipayWebPayCheckoutResponse {
    pub checkout: AlipayWebPayCheckoutInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlipayWebPayOrderStatusResponse {
    pub out_order_no: String,
    pub order_status: String,
    #[serde(default)]
    pub trade_status: Option<String>,
    #[serde(default)]
    pub external_order_id: Option<String>,
    #[serde(default)]
    pub subscription: Option<SubscriptionSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlipayWebPayCloseResponse {
    pub out_order_no: String,
    pub closed: bool,
    pub order_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreemCheckoutInfo {
    pub checkout_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreemCheckoutResponse {
    pub checkout: CreemCheckoutInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreemPortalResponse {
    pub portal_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedeemCodeResponse {
    pub subscription: Option<SubscriptionSummary>,
}

pub fn catalog_cache_path(config_dir: &Path, region: CloudRegion) -> PathBuf {
    let suffix = match region {
        CloudRegion::Cn => "cn",
        CloudRegion::Global => "global",
    };
    config_dir.join(format!("billing-catalog-{suffix}.json"))
}

pub fn load_cached_catalog(
    config_dir: &Path,
    region: CloudRegion,
) -> Option<BillingCatalogResponse> {
    let path = catalog_cache_path(config_dir, region);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<BillingCatalogResponse>(&raw).ok()
}

pub fn save_cached_catalog(
    config_dir: &Path,
    region: CloudRegion,
    catalog: &BillingCatalogResponse,
) -> Result<(), String> {
    let path = catalog_cache_path(config_dir, region);
    let json = serde_json::to_string_pretty(catalog).map_err(|e| e.to_string())?;
    atomic_write_text(&path, &json)
}

pub fn fallback_billing_catalog(region: CloudRegion) -> BillingCatalogResponse {
    let trial_bytes: i64 = 200 * 1024 * 1024;
    let one_gb: i64 = 1024 * 1024 * 1024;
    match region {
        CloudRegion::Cn => BillingCatalogResponse {
            edition: "cn".to_string(),
            currency: "CNY".to_string(),
            trial: BillingTrialSpec {
                duration_days: 7,
                note_quota_count: 200,
                storage_quota_bytes: trial_bytes,
            },
            pro: BillingProSpec {
                note_quota_count: 2000,
                storage_quota_bytes: one_gb,
            },
            early_bird_ends_at: Some("2027-03-01T00:00:00+08:00".to_string()),
            supports_auto_renew: false,
            plans: vec![
                BillingCatalogPlan {
                    code: "pro_monthly".to_string(),
                    duration_days: 30,
                    amount_minor: 900,
                    original_amount_minor: None,
                    currency: "CNY".to_string(),
                    early_bird: false,
                    recommended: false,
                    available: true,
                },
                BillingCatalogPlan {
                    code: "pro_quarterly".to_string(),
                    duration_days: 90,
                    amount_minor: 2400,
                    original_amount_minor: None,
                    currency: "CNY".to_string(),
                    early_bird: false,
                    recommended: false,
                    available: true,
                },
                BillingCatalogPlan {
                    code: "pro_yearly_earlybird".to_string(),
                    duration_days: 365,
                    amount_minor: 4900,
                    original_amount_minor: Some(6800),
                    currency: "CNY".to_string(),
                    early_bird: true,
                    recommended: true,
                    available: true,
                },
            ],
        },
        CloudRegion::Global => BillingCatalogResponse {
            edition: "global".to_string(),
            currency: "USD".to_string(),
            trial: BillingTrialSpec {
                duration_days: 7,
                note_quota_count: 200,
                storage_quota_bytes: trial_bytes,
            },
            pro: BillingProSpec {
                note_quota_count: 2000,
                storage_quota_bytes: one_gb,
            },
            early_bird_ends_at: None,
            supports_auto_renew: true,
            plans: vec![
                BillingCatalogPlan {
                    code: "pro_monthly".to_string(),
                    duration_days: 30,
                    amount_minor: 499,
                    original_amount_minor: None,
                    currency: "USD".to_string(),
                    early_bird: false,
                    recommended: false,
                    available: true,
                },
                BillingCatalogPlan {
                    code: "pro_yearly_earlybird".to_string(),
                    duration_days: 365,
                    amount_minor: 1900,
                    original_amount_minor: Some(2900),
                    currency: "USD".to_string(),
                    early_bird: true,
                    recommended: true,
                    available: true,
                },
            ],
        },
    }
}

/// Fetches the public billing catalog from `<origin>/v1/billing/catalog` and persists it on disk.
/// Falls back to the disk cache when offline or unreachable, and finally to the built-in static catalog.
pub async fn fetch_billing_catalog_with_cache(
    client: &reqwest::Client,
    config_dir: &Path,
    region: CloudRegion,
) -> BillingCatalogResponse {
    let origin = region.resolve_origin();
    let url = format!("{}/v1/billing/catalog", origin.trim_end_matches('/'));
    if let Ok(resp) = client
        .get(&url)
        .timeout(Duration::from_secs(BILLING_CATALOG_TIMEOUT_SECS))
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(catalog) = resp.json::<BillingCatalogResponse>().await {
                if !catalog.plans.is_empty() {
                    let _ = save_cached_catalog(config_dir, region, &catalog);
                    return catalog;
                }
            }
        }
    }
    load_cached_catalog(config_dir, region).unwrap_or_else(|| fallback_billing_catalog(region))
}

fn localize_api_error_code(code: &str) -> Option<&'static str> {
    let (zh, en) = match code {
        "REDEMPTION_CODE_INVALID" => (
            "兑换码无效，请核对后重试。",
            "Invalid redemption code. Please check and try again.",
        ),
        "REDEMPTION_CODE_NOT_FOUND" => (
            "未找到该兑换码，请核对后重试。",
            "Redemption code not found.",
        ),
        "REDEMPTION_CODE_EXPIRED" => ("该兑换码已过期。", "This redemption code has expired."),
        "REDEMPTION_CODE_REVOKED" => ("该兑换码已作废。", "This redemption code has been revoked."),
        "REDEMPTION_CODE_EXHAUSTED" => (
            "该兑换码已达到使用次数上限。",
            "This redemption code has reached its redemption limit.",
        ),
        "REDEMPTION_CODE_EDITION_MISMATCH" => (
            "该兑换码不适用于当前服务区。",
            "This redemption code is not valid for the current region edition.",
        ),
        "ACTIVE_CREEM_SUBSCRIPTION_CANNOT_REDEEM" => (
            "当前存在有效的海外自动续费订阅，暂不支持叠加兑换码。",
            "Cannot redeem a code while an active recurring subscription exists.",
        ),
        "REDEEM_RATE_LIMITED" => (
            "兑换尝试过于频繁，请稍后再试。",
            "Too many redemption attempts. Please try again later.",
        ),
        "BILLING_RATE_LIMITED" => (
            "支付请求过于频繁，请稍后再试。",
            "Too many billing requests. Please try again shortly.",
        ),
        "EDITION_MISMATCH" => (
            "当前账号归属其他服务区，请前往对应服务区完成结算。",
            "This account belongs to another region edition.",
        ),
        "PROVIDER_NOT_AVAILABLE"
        | "ALIPAY_WEBPAY_NOT_CONFIGURED"
        | "NOWPAY_NOT_CONFIGURED"
        | "CREEM_NOT_CONFIGURED" => (
            "当前地区支付渠道暂未开放，请稍后再试或使用兑换码。",
            "Online checkout is currently unavailable for this region.",
        ),
        "ALIPAY_PAGE_PAY_FAILED"
        | "ALIPAY_QUERY_FAILED"
        | "ALIPAY_CLOSE_FAILED"
        | "ALIPAY_API_ERROR"
        | "ALIPAY_GATEWAY_ERROR" => (
            "支付宝接口通信异常，请稍后重试。",
            "Alipay gateway error. Please try again shortly.",
        ),
        "CREEM_API_ERROR" | "CREEM_INVALID_CHECKOUT_URL" | "CREEM_INVALID_PORTAL_URL" => (
            "国际版支付服务通信异常，请稍后重试。",
            "International checkout gateway error. Please try again shortly.",
        ),
        _ => return None,
    };
    Some(crate::i18n::pick(zh, en))
}

fn extract_api_error_message(status: u16, body: &str, fallback_zh: &str, fallback_en: &str) -> String {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(code) = val
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(|c| c.as_str())
            .or_else(|| val.get("code").and_then(|c| c.as_str()))
        {
            if let Some(localized) = localize_api_error_code(code.trim()) {
                return localized.to_string();
            }
        }
        if let Some(msg) = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .or_else(|| val.get("message").and_then(|m| m.as_str()))
        {
            let trimmed = msg.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    let fallback = crate::i18n::pick(fallback_zh, fallback_en);
    format!("{fallback} (HTTP {status})")
}

pub async fn fetch_billing_plans(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
) -> Result<BillingPlansResponse, String> {
    let url = format!("{}/v1/billing/plans", origin.trim_end_matches('/'));
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(BILLING_REQUEST_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| {
            format!(
                "{}: {e}",
                crate::i18n::pick("获取订阅方案失败", "Failed to load billing plans")
            )
        })?;
    let status = resp.status().as_u16();
    if status == 401 {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_401:{body}"));
    }
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(extract_api_error_message(
            status,
            &body,
            "获取订阅方案失败",
            "Failed to load billing plans",
        ));
    }
    resp.json::<BillingPlansResponse>().await.map_err(|e| {
        format!(
            "{}: {e}",
            crate::i18n::pick("解析订阅方案失败", "Failed to parse billing plans")
        )
    })
}

pub async fn post_nowpay_checkout(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    sku_code: &str,
    sku_id: Option<&str>,
) -> Result<NowPayCheckoutResponse, String> {
    let url = format!("{}/v1/billing/nowpay/checkout", origin.trim_end_matches('/'));
    let mut payload = serde_json::json!({ "skuCode": sku_code });
    if let Some(id) = sku_id.map(str::trim).filter(|s| !s.is_empty()) {
        payload["skuId"] = serde_json::Value::String(id.to_string());
    }
    let resp = client
        .post(&url)
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(BILLING_REQUEST_TIMEOUT_SECS))
        .json(&payload)
        .send()
        .await
        .map_err(|e| {
            format!(
                "{}: {e}",
                crate::i18n::pick("创建支付订单失败", "Failed to create checkout order")
            )
        })?;
    let status = resp.status().as_u16();
    if status == 401 {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_401:{body}"));
    }
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(extract_api_error_message(
            status,
            &body,
            "创建支付订单失败",
            "Failed to create checkout order",
        ));
    }
    resp.json::<NowPayCheckoutResponse>().await.map_err(|e| {
        format!(
            "{}: {e}",
            crate::i18n::pick("解析支付订单失败", "Failed to parse checkout response")
        )
    })
}

pub async fn post_nowpay_consult(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    out_order_no: Option<&str>,
) -> Result<NowPayConsultResponse, String> {
    let url = format!("{}/v1/billing/nowpay/consult", origin.trim_end_matches('/'));
    let payload = match out_order_no.map(str::trim).filter(|s| !s.is_empty()) {
        Some(no) => serde_json::json!({ "outOrderNo": no }),
        None => serde_json::json!({}),
    };
    let resp = client
        .post(&url)
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(BILLING_REQUEST_TIMEOUT_SECS))
        .json(&payload)
        .send()
        .await
        .map_err(|e| {
            format!(
                "{}: {e}",
                crate::i18n::pick("查询支付状态失败", "Failed to check payment status")
            )
        })?;
    let status = resp.status().as_u16();
    if status == 401 {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_401:{body}"));
    }
    if status == 429 {
        return Err("HTTP_429:Too many requests".to_string());
    }
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(extract_api_error_message(
            status,
            &body,
            "查询支付状态失败",
            "Failed to check payment status",
        ));
    }
    resp.json::<NowPayConsultResponse>().await.map_err(|e| {
        format!(
            "{}: {e}",
            crate::i18n::pick("解析支付状态失败", "Failed to parse payment status")
        )
    })
}

pub async fn post_alipay_webpay_checkout(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    sku_code: &str,
    display_mode: Option<&str>,
    qrcode_width: Option<u32>,
) -> Result<AlipayWebPayCheckoutResponse, String> {
    let base = origin.trim_end_matches('/');
    let url = format!("{base}/v1/billing/alipay/checkout");
    let mut payload = serde_json::json!({
        "skuCode": sku_code,
        "returnUrl": format!("{base}/billing/alipay/return"),
    });
    if let Some(mode) = display_mode.map(str::trim).filter(|s| !s.is_empty()) {
        payload["displayMode"] = serde_json::Value::String(mode.to_string());
    }
    if let Some(width) = qrcode_width {
        payload["qrcodeWidth"] = serde_json::Value::Number(serde_json::Number::from(width));
    }
    let resp = client
        .post(&url)
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(BILLING_REQUEST_TIMEOUT_SECS))
        .json(&payload)
        .send()
        .await
        .map_err(|e| {
            format!(
                "{}: {e}",
                crate::i18n::pick("创建支付订单失败", "Failed to create checkout order")
            )
        })?;
    let status = resp.status().as_u16();
    if status == 401 {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_401:{body}"));
    }
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(extract_api_error_message(
            status,
            &body,
            "创建支付订单失败",
            "Failed to create checkout order",
        ));
    }
    resp.json::<AlipayWebPayCheckoutResponse>().await.map_err(|e| {
        format!(
            "{}: {e}",
            crate::i18n::pick("解析支付订单失败", "Failed to parse checkout response")
        )
    })
}

pub async fn get_alipay_webpay_order_status(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    out_order_no: &str,
) -> Result<AlipayWebPayOrderStatusResponse, String> {
    let mut parsed = url::Url::parse(origin.trim_end_matches('/'))
        .map_err(|e| format!("Invalid cloud origin: {e}"))?;
    {
        let mut segs = parsed
            .path_segments_mut()
            .map_err(|_| "Invalid cloud origin path".to_string())?;
        segs.extend(["v1", "billing", "alipay", "orders", out_order_no.trim(), "status"]);
    }
    let url = parsed.to_string();
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(BILLING_REQUEST_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| {
            format!(
                "{}: {e}",
                crate::i18n::pick("查询支付状态失败", "Failed to check payment status")
            )
        })?;
    let status = resp.status().as_u16();
    if status == 401 {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_401:{body}"));
    }
    if status == 429 {
        return Err("HTTP_429:Too many requests".to_string());
    }
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(extract_api_error_message(
            status,
            &body,
            "查询支付状态失败",
            "Failed to check payment status",
        ));
    }
    resp.json::<AlipayWebPayOrderStatusResponse>().await.map_err(|e| {
        format!(
            "{}: {e}",
            crate::i18n::pick("解析支付状态失败", "Failed to parse payment status")
        )
    })
}

pub async fn post_alipay_webpay_order_close(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    out_order_no: &str,
) -> Result<AlipayWebPayCloseResponse, String> {
    let mut parsed = url::Url::parse(origin.trim_end_matches('/'))
        .map_err(|e| format!("Invalid cloud origin: {e}"))?;
    {
        let mut segs = parsed
            .path_segments_mut()
            .map_err(|_| "Invalid cloud origin path".to_string())?;
        segs.extend(["v1", "billing", "alipay", "orders", out_order_no.trim(), "close"]);
    }
    let url = parsed.to_string();
    let resp = client
        .post(&url)
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(BILLING_REQUEST_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| {
            format!(
                "{}: {e}",
                crate::i18n::pick("关闭支付订单失败", "Failed to close payment order")
            )
        })?;
    let status = resp.status().as_u16();
    if status == 401 {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_401:{body}"));
    }
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(extract_api_error_message(
            status,
            &body,
            "关闭支付订单失败",
            "Failed to close payment order",
        ));
    }
    resp.json::<AlipayWebPayCloseResponse>().await.map_err(|e| {
        format!(
            "{}: {e}",
            crate::i18n::pick("解析关闭订单结果失败", "Failed to parse close order response")
        )
    })
}

pub async fn post_creem_checkout(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    plan_code: &str,
) -> Result<CreemCheckoutResponse, String> {
    let url = format!("{}/v1/billing/creem/checkout", origin.trim_end_matches('/'));
    let resp = client
        .post(&url)
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(BILLING_REQUEST_TIMEOUT_SECS))
        .json(&serde_json::json!({ "planCode": plan_code }))
        .send()
        .await
        .map_err(|e| {
            format!(
                "{}: {e}",
                crate::i18n::pick("创建结账链接失败", "Failed to create checkout session")
            )
        })?;
    let status = resp.status().as_u16();
    if status == 401 {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_401:{body}"));
    }
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(extract_api_error_message(
            status,
            &body,
            "创建结账链接失败",
            "Failed to create checkout session",
        ));
    }
    resp.json::<CreemCheckoutResponse>().await.map_err(|e| {
        format!(
            "{}: {e}",
            crate::i18n::pick("解析结账链接失败", "Failed to parse checkout session")
        )
    })
}

pub async fn post_creem_portal(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
) -> Result<CreemPortalResponse, String> {
    let url = format!("{}/v1/billing/creem/portal", origin.trim_end_matches('/'));
    let resp = client
        .post(&url)
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(BILLING_REQUEST_TIMEOUT_SECS))
        .json(&serde_json::json!({}))
        .send()
        .await
        .map_err(|e| {
            format!(
                "{}: {e}",
                crate::i18n::pick("打开订阅管理门户失败", "Failed to open billing portal")
            )
        })?;
    let status = resp.status().as_u16();
    if status == 401 {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_401:{body}"));
    }
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(extract_api_error_message(
            status,
            &body,
            "打开订阅管理门户失败",
            "Failed to open billing portal",
        ));
    }
    resp.json::<CreemPortalResponse>().await.map_err(|e| {
        format!(
            "{}: {e}",
            crate::i18n::pick("解析订阅管理门户失败", "Failed to parse billing portal response")
        )
    })
}

pub async fn post_redeem_code(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    code: &str,
) -> Result<RedeemCodeResponse, String> {
    let trimmed = code.trim();
    if trimmed.len() < 4 {
        return Err(crate::i18n::pick("请输入有效的兑换码", "Please enter a valid redemption code").to_string());
    }
    let url = format!("{}/v1/billing/redeem", origin.trim_end_matches('/'));
    let resp = client
        .post(&url)
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(BILLING_REQUEST_TIMEOUT_SECS))
        .json(&serde_json::json!({ "code": trimmed }))
        .send()
        .await
        .map_err(|e| {
            format!(
                "{}: {e}",
                crate::i18n::pick("兑换失败，请检查网络连接", "Failed to redeem code")
            )
        })?;
    let status = resp.status().as_u16();
    if status == 401 {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_401:{body}"));
    }
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(extract_api_error_message(
            status,
            &body,
            "兑换码无效或已使用",
            "Invalid or already used redemption code",
        ));
    }
    resp.json::<RedeemCodeResponse>().await.map_err(|e| {
        format!(
            "{}: {e}",
            crate::i18n::pick("解析兑换响应失败", "Failed to parse redemption response")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn billing_catalog_cache_round_trips_per_region() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-billing-catalog-test-{}",
            Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();

        assert!(load_cached_catalog(&dir, CloudRegion::Cn).is_none());
        let cn = fallback_billing_catalog(CloudRegion::Cn);
        save_cached_catalog(&dir, CloudRegion::Cn, &cn).expect("save cn catalog");
        let loaded = load_cached_catalog(&dir, CloudRegion::Cn).expect("load cn catalog");
        assert_eq!(loaded, cn);
        assert!(load_cached_catalog(&dir, CloudRegion::Global).is_none());

        let global = fallback_billing_catalog(CloudRegion::Global);
        assert_eq!(global.currency, "USD");
        assert!(global.supports_auto_renew);
        assert!(global.plans.iter().any(|p| p.code == "pro_yearly_earlybird"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_cloud_billing_catalog_contract() {
        let json = r#"{
            "edition": "cn",
            "currency": "CNY",
            "trial": { "durationDays": 7, "noteQuotaCount": 2000, "storageQuotaBytes": 1073741824 },
            "pro": { "noteQuotaCount": 2000, "storageQuotaBytes": 1073741824 },
            "earlyBirdEndsAt": "2026-12-31T15:59:59.000Z",
            "supportsAutoRenew": false,
            "plans": [
                {
                    "code": "pro_monthly",
                    "durationDays": 30,
                    "amountMinor": 1200,
                    "originalAmountMinor": null,
                    "currency": "CNY",
                    "earlyBird": false,
                    "recommended": false,
                    "available": true
                }
            ]
        }"#;
        let parsed: BillingCatalogResponse = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.edition, "cn");
        assert_eq!(parsed.trial.duration_days, 7);
        assert_eq!(parsed.plans.len(), 1);
        assert_eq!(parsed.plans[0].amount_minor, 1200);
    }
}
