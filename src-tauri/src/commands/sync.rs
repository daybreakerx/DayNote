use tauri::{AppHandle, Manager, State, WebviewWindow};

pub(super) fn notify_sync_local_content_change(app: &AppHandle) {
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.notify_local_content_change();
    }
}

pub(super) fn notify_sync_local_urgent_change(app: &AppHandle) {
    if let Some(sync) = app.try_state::<crate::sync::SyncManager>() {
        sync.notify_local_urgent_change();
    }
}

#[tauri::command]
pub async fn flush_cloud_sync_now(
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<(), String> {
    sync.flush_sync_now();
    Ok(())
}

#[tauri::command]
pub async fn set_note_editing_dirty(
    window: WebviewWindow,
    sync: State<'_, crate::sync::SyncManager>,
    note_id: String,
    dirty: bool,
) -> Result<(), String> {
    sync.set_note_editing_dirty(window.label(), note_id, dirty);
    Ok(())
}

#[tauri::command]
pub async fn get_sync_snapshot(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    Ok(sync.snapshot(&app))
}

#[tauri::command]
pub async fn set_cloud_region(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    region: crate::sync::state::CloudRegion,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.set_region(&app, region)
}

#[tauri::command]
pub async fn start_cloud_login(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.start_login(&app)
}

#[tauri::command]
pub async fn cancel_cloud_login(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.cancel_login(&app)
}

#[tauri::command]
pub async fn logout_cloud(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.logout(&app).await
}

#[tauri::command]
pub async fn set_cloud_sync_enabled(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    enabled: bool,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.set_sync_enabled(&app, enabled)
}

#[tauri::command]
pub async fn sync_cloud_now(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.sync_now(&app).await
}

#[tauri::command]
pub async fn dismiss_sync_preflight(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.dismiss_preflight(&app)
}

#[tauri::command]
pub async fn dismiss_sync_conflicts(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.dismiss_conflicts(&app)
}

#[tauri::command]
pub async fn dismiss_sync_warnings(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.dismiss_warnings(&app)
}

#[tauri::command]
pub async fn dismiss_sync_alert(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    alert_key: String,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.dismiss_sync_alert(&app, alert_key)
}

#[tauri::command]
pub async fn get_mcp_overview(
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::McpOverviewResponse, String> {
    sync.get_mcp_overview().await
}

#[tauri::command]
pub async fn set_mcp_enabled(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    enabled: bool,
) -> Result<crate::sync::SyncSnapshot, String> {
    sync.set_mcp_enabled(&app, enabled).await
}

#[tauri::command]
pub async fn get_billing_catalog(
    sync: State<'_, crate::sync::SyncManager>,
    region: Option<crate::sync::state::CloudRegion>,
) -> Result<crate::sync::billing::BillingCatalogResponse, String> {
    sync.get_billing_catalog(region).await
}

#[tauri::command]
pub async fn get_billing_plans(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::billing::BillingPlansResponse, String> {
    sync.get_billing_plans(&app).await
}

#[tauri::command]
pub async fn create_nowpay_checkout(
    sync: State<'_, crate::sync::SyncManager>,
    sku_code: String,
    sku_id: Option<String>,
) -> Result<crate::sync::billing::NowPayCheckoutResponse, String> {
    sync.create_nowpay_checkout(sku_code, sku_id).await
}

#[tauri::command]
pub async fn consult_nowpay_entitlement(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    out_order_no: Option<String>,
) -> Result<crate::sync::billing::NowPayConsultResponse, String> {
    sync.consult_nowpay_entitlement(&app, out_order_no).await
}

#[tauri::command]
pub async fn create_alipay_webpay_checkout(
    sync: State<'_, crate::sync::SyncManager>,
    sku_code: String,
    display_mode: Option<String>,
    qrcode_width: Option<u32>,
) -> Result<crate::sync::billing::AlipayWebPayCheckoutResponse, String> {
    sync.create_alipay_webpay_checkout(sku_code, display_mode, qrcode_width)
        .await
}

#[tauri::command]
pub async fn query_alipay_webpay_order_status(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    out_order_no: String,
) -> Result<crate::sync::billing::AlipayWebPayOrderStatusResponse, String> {
    sync.query_alipay_webpay_order_status(&app, out_order_no)
        .await
}

#[tauri::command]
pub async fn close_alipay_webpay_order(
    sync: State<'_, crate::sync::SyncManager>,
    out_order_no: String,
) -> Result<crate::sync::billing::AlipayWebPayCloseResponse, String> {
    sync.close_alipay_webpay_order(out_order_no).await
}

#[tauri::command]
pub async fn create_creem_checkout(
    sync: State<'_, crate::sync::SyncManager>,
    plan_code: String,
) -> Result<crate::sync::billing::CreemCheckoutResponse, String> {
    sync.create_creem_checkout(plan_code).await
}

#[tauri::command]
pub async fn create_creem_portal(
    sync: State<'_, crate::sync::SyncManager>,
) -> Result<crate::sync::billing::CreemPortalResponse, String> {
    sync.create_creem_portal().await
}

#[tauri::command]
pub async fn redeem_code(
    app: AppHandle,
    sync: State<'_, crate::sync::SyncManager>,
    code: String,
) -> Result<crate::sync::billing::RedeemCodeResponse, String> {
    sync.redeem_code(&app, code).await
}
