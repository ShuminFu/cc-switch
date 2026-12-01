//! Usage script execution
//!
//! Handles executing and formatting usage query results.

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::{UsageData, UsageResult, UsageScript};
use crate::store::AppState;
use crate::usage_script;

/// Execute usage script and format result (private helper method)
#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_and_format_usage_result(
    script_code: &str,
    api_key: &str,
    base_url: &str,
    timeout: u64,
    access_token: Option<&str>,
    user_id: Option<&str>,
    template_type: Option<&str>,
    allow_private_network: bool,
) -> Result<UsageResult, AppError> {
    match usage_script::execute_usage_script(
        script_code,
        api_key,
        base_url,
        timeout,
        access_token,
        user_id,
        template_type,
        allow_private_network,
    )
    .await
    {
        Ok(data) => {
            let usage_list: Vec<UsageData> = if data.is_array() {
                serde_json::from_value(data).map_err(|e| {
                    AppError::localized(
                        "usage_script.data_format_error",
                        crate::tr!("usageScript.dataFormatError", e),
                    )
                })?
            } else {
                let single: UsageData = serde_json::from_value(data).map_err(|e| {
                    AppError::localized(
                        "usage_script.data_format_error",
                        crate::tr!("usageScript.dataFormatError", e),
                    )
                })?;
                vec![single]
            };

            Ok(UsageResult {
                success: true,
                data: Some(usage_list),
                error: None,
                error_code: None,
            })
        }
        Err(err) => {
            // 瞬时传输失败（send 失败/超时、读体中断）以 Err 传播，让前端 invoke
            // reject → react-query retry 并保留上次成功值；按错误 key 判定而非
            // 文案匹配。其余脚本/配置/HTTP 业务错误折叠成 success:false 展示文案。
            if let AppError::Localized { key, .. } = &err {
                if matches!(
                    *key,
                    "usage_script.request_failed" | "usage_script.read_response_failed"
                ) {
                    return Err(err);
                }
            }

            // Display 已按界面语言渲染（I18N-03）
            let msg = err.to_string();
            Ok(UsageResult::failure(msg, script_error_code(&err)))
        }
    }
}

/// I18N-04: `errorCode` of a usage-script failure that is shown (not retried).
pub(crate) fn script_error_code(err: &AppError) -> &'static str {
    use crate::provider::usage_error_code as code;
    match err {
        AppError::Localized {
            key: "usage_script.http_transient",
            ..
        } => code::HTTP_TRANSIENT,
        AppError::Localized {
            key: "usage_script.http_error",
            ..
        } => code::HTTP_CLIENT,
        AppError::Localized {
            key: "usage_script.request_failed" | "usage_script.read_response_failed",
            ..
        } => code::NETWORK,
        _ => code::SCRIPT,
    }
}

/// Resolve `(api_key, base_url)` for the JS-script path: explicit non-empty
/// script values win, otherwise fall back to the provider's stored config via
/// `Provider::resolve_usage_credentials` — the same per-app resolver the
/// native balance/coding-plan path and the frontend `getProviderCredentials`
/// use, so `{{apiKey}}`/`{{baseUrl}}` match what the UI shows for them.
fn resolve_script_credentials(
    app_type: &AppType,
    provider: &crate::provider::Provider,
    api_key: Option<&str>,
    base_url: Option<&str>,
) -> (String, String) {
    let (provider_base_url, provider_api_key) = provider.resolve_usage_credentials(app_type);

    let api_key = api_key
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or(provider_api_key);

    let base_url = base_url
        .map(str::trim)
        .filter(|value| !value.is_empty())
        // Trim like the provider path so `{{baseUrl}}/path` never doubles the slash.
        .map(|value| value.trim_end_matches('/').to_owned())
        .unwrap_or(provider_base_url);

    (api_key, base_url)
}

/// Query provider usage (using saved script configuration)
pub async fn query_usage(
    state: &AppState,
    app_type: AppType,
    provider_id: &str,
) -> Result<UsageResult, AppError> {
    let (
        script_code,
        timeout,
        api_key,
        base_url,
        access_token,
        user_id,
        template_type,
        allow_private_network,
    ) = {
        let providers = state.db.get_all_providers(app_type.as_str())?;
        let provider = providers.get(provider_id).ok_or_else(|| {
            AppError::localized(
                "provider.not_found",
                crate::tr!("provider.notFoundUsage", provider_id),
            )
        })?;

        let usage_script = provider
            .meta
            .as_ref()
            .and_then(|m| m.usage_script.as_ref())
            .ok_or_else(|| {
                AppError::localized(
                    "provider.usage.script.missing",
                    crate::tr!("usageScript.missing"),
                )
            })?;
        if !usage_script.enabled {
            return Err(AppError::localized(
                "provider.usage.disabled",
                crate::tr!("usageScript.disabled"),
            ));
        }

        // Get credentials: prioritize UsageScript values, fallback to provider config
        let (api_key, base_url) = resolve_script_credentials(
            &app_type,
            provider,
            usage_script.api_key.as_deref(),
            usage_script.base_url.as_deref(),
        );

        (
            usage_script.code.clone(),
            usage_script.timeout.unwrap_or(10),
            api_key,
            base_url,
            usage_script.access_token.clone(),
            usage_script.user_id.clone(),
            usage_script.template_type.clone(),
            usage_script.allow_private_network.unwrap_or(false),
        )
    };

    execute_and_format_usage_result(
        &script_code,
        &api_key,
        &base_url,
        timeout,
        access_token.as_deref(),
        user_id.as_deref(),
        template_type.as_deref(),
        allow_private_network,
    )
    .await
}

/// Test usage script (using temporary script content, not saved)
#[allow(clippy::too_many_arguments)]
pub async fn test_usage_script(
    state: &AppState,
    app_type: AppType,
    provider_id: &str,
    script_code: &str,
    timeout: u64,
    api_key: Option<&str>,
    base_url: Option<&str>,
    access_token: Option<&str>,
    user_id: Option<&str>,
    template_type: Option<&str>,
    allow_private_network: bool,
) -> Result<UsageResult, AppError> {
    let providers = state.db.get_all_providers(app_type.as_str())?;
    let provider = providers.get(provider_id).ok_or_else(|| {
        AppError::localized(
            "provider.not_found",
            crate::tr!("provider.notFoundUsage", provider_id),
        )
    })?;

    // Resolve like the real query so testing matches what a saved script does:
    // explicit values win, empty ones fall back to the provider config.
    let (api_key, base_url) = resolve_script_credentials(&app_type, provider, api_key, base_url);

    execute_and_format_usage_result(
        script_code,
        &api_key,
        &base_url,
        timeout,
        access_token,
        user_id,
        template_type,
        allow_private_network,
    )
    .await
}

/// FEAT-09: auto-query never runs more often than once a minute
/// (`src/lib/usageAutoQuery.ts` uses the same bounds).
pub(crate) const MIN_AUTO_QUERY_INTERVAL_MINUTES: u64 = 1;
/// Auto-query runs at least once a day when enabled.
pub(crate) const MAX_AUTO_QUERY_INTERVAL_MINUTES: u64 = 1440;

/// Validate UsageScript configuration (boundary checks)
pub(crate) fn validate_usage_script(script: &UsageScript) -> Result<(), AppError> {
    // Auto query interval: 0 disables it, otherwise 1..=1440 minutes.
    if let Some(interval) = script.auto_query_interval {
        if interval != 0 && interval < MIN_AUTO_QUERY_INTERVAL_MINUTES {
            return Err(AppError::localized(
                "usage_script.interval_too_small",
                crate::tr!(
                    "usageScript.intervalTooSmall",
                    interval,
                    min = MIN_AUTO_QUERY_INTERVAL_MINUTES
                ),
            ));
        }
        if interval > MAX_AUTO_QUERY_INTERVAL_MINUTES {
            return Err(AppError::localized(
                "usage_script.interval_too_large",
                crate::tr!("usageScript.intervalTooLarge", interval),
            ));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        resolve_script_credentials, validate_usage_script, MAX_AUTO_QUERY_INTERVAL_MINUTES,
        MIN_AUTO_QUERY_INTERVAL_MINUTES,
    };
    use crate::app_config::AppType;
    use crate::provider::Provider;
    use serde_json::json;

    fn provider_with_settings(settings_config: serde_json::Value) -> Provider {
        Provider::with_id(
            "provider-1".to_string(),
            "Provider".to_string(),
            settings_config,
            None,
        )
    }

    #[test]
    fn script_values_override_provider_credentials() {
        let provider = provider_with_settings(json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "provider-key",
                "ANTHROPIC_BASE_URL": "https://provider.example.com/"
            }
        }));

        let (api_key, base_url) = resolve_script_credentials(
            &AppType::Claude,
            &provider,
            Some(" script-key "),
            Some(" https://script.example.com/ "),
        );
        assert_eq!(api_key, "script-key");
        assert_eq!(base_url, "https://script.example.com");
    }

    #[test]
    fn empty_script_values_fall_back_to_provider_credentials() {
        let provider = provider_with_settings(json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "provider-key",
                "ANTHROPIC_BASE_URL": "https://provider.example.com/"
            }
        }));

        let (api_key, base_url) =
            resolve_script_credentials(&AppType::Claude, &provider, Some(""), None);
        assert_eq!(api_key, "provider-key");
        assert_eq!(base_url, "https://provider.example.com");
    }

    #[test]
    fn codex_fallback_reads_auth_and_config_toml() {
        let provider = provider_with_settings(json!({
            "auth": {
                "OPENAI_API_KEY": "openai-key"
            },
            "config": r#"model_provider = "azure"

[model_providers.azure]
base_url = "https://azure.example.com/v1/"

[model_providers.other]
base_url = "https://other.example.com/v1"
"#
        }));

        let (api_key, base_url) =
            resolve_script_credentials(&AppType::Codex, &provider, None, None);
        assert_eq!(api_key, "openai-key");
        assert_eq!(base_url, "https://azure.example.com/v1");
    }

    fn script_with_interval(interval: Option<u64>) -> crate::provider::UsageScript {
        serde_json::from_value(json!({
            "enabled": true,
            "language": "javascript",
            "code": "return {};",
            "autoQueryInterval": interval,
        }))
        .expect("usage script")
    }

    /// FEAT-09: the backend enforces the auto-query bounds (0 = off,
    /// otherwise at least one minute and at most a day).
    #[test]
    fn validate_usage_script_enforces_auto_query_interval_bounds() {
        assert_eq!(MIN_AUTO_QUERY_INTERVAL_MINUTES, 1, "60 s minimum");
        assert_eq!(MAX_AUTO_QUERY_INTERVAL_MINUTES, 1440);
        for ok in [None, Some(0), Some(1), Some(5), Some(1440)] {
            assert!(
                validate_usage_script(&script_with_interval(ok)).is_ok(),
                "{ok:?} must be accepted"
            );
        }
        for bad in [Some(1441), Some(u64::MAX)] {
            assert!(
                validate_usage_script(&script_with_interval(bad)).is_err(),
                "{bad:?} must be rejected"
            );
        }
        // Sub-minute values cannot be expressed in whole minutes; a
        // fractional value is refused when the script is deserialized.
        assert!(
            serde_json::from_value::<crate::provider::UsageScript>(json!({
                "enabled": true,
                "language": "javascript",
                "code": "",
                "autoQueryInterval": 0.5,
            }))
            .is_err()
        );
    }
}
