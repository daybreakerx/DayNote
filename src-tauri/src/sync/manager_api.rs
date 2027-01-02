use tauri::AppHandle;

use super::auth::SubscriptionSummary;
use super::billing;
use super::scheduler::should_schedule_sync;
use super::state::CloudRegion;
use super::types::{McpEndpoints, McpOverviewResponse, SyncSnapshot, SyncStatusKind};
use super::SyncManager;

impl SyncManager {
    pub async fn get_mcp_overview(&self) -> Result<McpOverviewResponse, String> {
        let (origin, _, _, access_token) = self.ensure_valid_access_token().await?;
        let url = format!("{}/v1/mcp/status", origin.trim_end_matches('/'));
        let resp = self
            .http
            .get(&url)
            .bearer_auth(&access_token)
            .send()
            .await
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("获取 MCP 配置失败", "Failed to fetch MCP settings")))?;
        if !resp.status().is_success() {
            // Fallback to derived endpoints when server is unreachable or returns error
            let mcp_enabled = self
                .inner
                .lock()
                .map(|g| g.mcp_enabled)
                .unwrap_or(false);
            return Ok(McpOverviewResponse {
                mcp_enabled,
                endpoints: McpEndpoints {
                    standard: format!("{}/mcp", origin.trim_end_matches('/')),
                },
            });
        }
        let parsed: McpOverviewResponse = resp
            .json()
            .await
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("解析 MCP 配置失败", "Failed to parse MCP settings")))?;
        if let Ok(mut guard) = self.inner.lock() {
            guard.mcp_enabled = parsed.mcp_enabled;
        }
        Ok(parsed)
    }

    pub async fn set_mcp_enabled(
        &self,
        app: &AppHandle,
        enabled: bool,
    ) -> Result<SyncSnapshot, String> {
        let (origin, _, _, access_token) = self.ensure_valid_access_token().await?;
        let url = format!("{}/v1/mcp/settings", origin.trim_end_matches('/'));
        let resp = self
            .http
            .patch(&url)
            .bearer_auth(&access_token)
            .json(&serde_json::json!({ "mcpEnabled": enabled }))
            .send()
            .await
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("更新 MCP 开关失败", "Failed to update MCP toggle")))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("{} ({status}): {text}", crate::i18n::pick("更新 MCP 开关失败", "Failed to update MCP toggle")));
        }
        if let Ok(mut guard) = self.inner.lock() {
            guard.mcp_enabled = enabled;
        }
        self.emit_changed(app);
        Ok(self.snapshot(app))
    }

    fn apply_subscription_update(
        &self,
        app: &AppHandle,
        sub: Option<SubscriptionSummary>,
        trigger_sync_if_writable: bool,
    ) {
        let Some(next_sub) = sub else {
            return;
        };
        let writable = next_sub.writable;
        let should_trigger = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            guard.subscription = Some(next_sub);
            guard.me_flags_fetched_at = None;
            if writable && guard.status == SyncStatusKind::ExpiredReadonly {
                guard.status = if guard.config.sync_enabled {
                    SyncStatusKind::Idle
                } else {
                    SyncStatusKind::Paused
                };
            } else if !writable
                && guard.config.account_id.is_some()
                && !guard.config.deletion_pending
            {
                guard.status = SyncStatusKind::ExpiredReadonly;
            }
            trigger_sync_if_writable
                && writable
                && should_schedule_sync(&guard.config, guard.status, guard.paused_for_dir_switch)
        };
        self.emit_changed(app);
        if should_trigger {
            self.ensure_sse_running(app.clone());
            self.sync_trigger.notify_one();
        }
    }

    pub async fn get_billing_catalog(
        &self,
        region: Option<CloudRegion>,
    ) -> Result<billing::BillingCatalogResponse, String> {
        let target_region = region.unwrap_or_else(|| {
            self.inner
                .lock()
                .map(|g| g.config.region)
                .unwrap_or_else(|_| CloudRegion::default_for_locale())
        });
        Ok(billing::fetch_billing_catalog_with_cache(
            &self.http,
            &self.config_dir,
            target_region,
        )
        .await)
    }


    pub async fn get_billing_plans(
        &self,
        app: &AppHandle,
    ) -> Result<billing::BillingPlansResponse, String> {
        let http = self.http.clone();
        let res = self
            .with_auth_retry(|origin, token| {
                let client = http.clone();
                async move { billing::fetch_billing_plans(&client, &origin, &token).await }
            })
            .await?;
        if res.subscription.is_some() {
            self.apply_subscription_update(app, res.subscription.clone(), false);
        }
        Ok(res)
    }

    pub async fn create_nowpay_checkout(
        &self,
        sku_code: String,
        sku_id: Option<String>,
    ) -> Result<billing::NowPayCheckoutResponse, String> {
        let http = self.http.clone();
        self.with_auth_retry(|origin, token| {
            let client = http.clone();
            let code = sku_code.clone();
            let id = sku_id.clone();
            async move {
                billing::post_nowpay_checkout(&client, &origin, &token, &code, id.as_deref()).await
            }
        })
        .await
    }

    pub async fn consult_nowpay_entitlement(
        &self,
        app: &AppHandle,
        out_order_no: Option<String>,
    ) -> Result<billing::NowPayConsultResponse, String> {
        let http = self.http.clone();
        let res = self
            .with_auth_retry(|origin, token| {
                let client = http.clone();
                let order = out_order_no.clone();
                async move {
                    billing::post_nowpay_consult(&client, &origin, &token, order.as_deref()).await
                }
            })
            .await?;
        if res.active && res.subscription.is_some() {
            self.apply_subscription_update(app, res.subscription.clone(), true);
        }
        Ok(res)
    }

    pub async fn create_alipay_webpay_checkout(
        &self,
        sku_code: String,
        display_mode: Option<String>,
        qrcode_width: Option<u32>,
    ) -> Result<billing::AlipayWebPayCheckoutResponse, String> {
        let http = self.http.clone();
        self.with_auth_retry(|origin, token| {
            let client = http.clone();
            let code = sku_code.clone();
            let mode = display_mode.clone();
            async move {
                billing::post_alipay_webpay_checkout(
                    &client,
                    &origin,
                    &token,
                    &code,
                    mode.as_deref(),
                    qrcode_width,
                )
                .await
            }
        })
        .await
    }

    pub async fn query_alipay_webpay_order_status(
        &self,
        app: &AppHandle,
        out_order_no: String,
    ) -> Result<billing::AlipayWebPayOrderStatusResponse, String> {
        let http = self.http.clone();
        let res = self
            .with_auth_retry(|origin, token| {
                let client = http.clone();
                let order = out_order_no.clone();
                async move {
                    billing::get_alipay_webpay_order_status(&client, &origin, &token, &order).await
                }
            })
            .await?;
        if res.order_status == "paid" && res.subscription.is_some() {
            self.apply_subscription_update(app, res.subscription.clone(), true);
        }
        Ok(res)
    }

    pub async fn close_alipay_webpay_order(
        &self,
        out_order_no: String,
    ) -> Result<billing::AlipayWebPayCloseResponse, String> {
        let http = self.http.clone();
        self.with_auth_retry(|origin, token| {
            let client = http.clone();
            let order = out_order_no.clone();
            async move {
                billing::post_alipay_webpay_order_close(&client, &origin, &token, &order).await
            }
        })
        .await
    }

    pub async fn create_creem_checkout(
        &self,
        plan_code: String,
    ) -> Result<billing::CreemCheckoutResponse, String> {
        let http = self.http.clone();
        self.with_auth_retry(|origin, token| {
            let client = http.clone();
            let code = plan_code.clone();
            async move { billing::post_creem_checkout(&client, &origin, &token, &code).await }
        })
        .await
    }

    pub async fn create_creem_portal(&self) -> Result<billing::CreemPortalResponse, String> {
        let http = self.http.clone();
        self.with_auth_retry(|origin, token| {
            let client = http.clone();
            async move { billing::post_creem_portal(&client, &origin, &token).await }
        })
        .await
    }

    pub async fn redeem_code(
        &self,
        app: &AppHandle,
        code: String,
    ) -> Result<billing::RedeemCodeResponse, String> {
        let http = self.http.clone();
        let res = self
            .with_auth_retry(|origin, token| {
                let client = http.clone();
                let c = code.clone();
                async move { billing::post_redeem_code(&client, &origin, &token, &c).await }
            })
            .await?;
        if res.subscription.is_some() {
            self.apply_subscription_update(app, res.subscription.clone(), true);
        }
        Ok(res)
    }
}
