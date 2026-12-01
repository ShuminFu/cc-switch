//! OpenCode / OpenClaw / Hermes 的代理接管（FEAT-09）。
//!
//! 这三个应用在同一个配置文件里同时保留多个供应商，由用户在应用内选择，
//! 所以不能像 Claude / Codex 那样只把"当前供应商"指向代理。接管时把每个可转发的
//! 供应商条目改写为 `http://<proxy>/<app>/p/<provider_key>`，并把密钥换成占位符；
//! 代理按路径里的 key 从数据库取出该供应商的真实地址与凭据再转发
//! （`proxy/handlers/additive.rs`）。
//!
//! live 值统一为 `{"raw": "<配置文件原文>"}`：备份保存原文，释放接管时逐字节写回。
//! 如果接管期间文件被改动过（CC Switch 增删改供应商、MCP 同步、用户手改），
//! 直接写回备份会丢掉这些改动；此时改为"反接管"：只把仍指向代理的条目恢复为
//! 备份（或数据库）中的真实地址与密钥，其余内容保持现状。
//!
//! 不改写的条目（保持直连，记日志）：协议不支持（Bedrock / Vertex / Azure、Hermes 未
//! 声明 `api_mode`）、没有显式 http(s) 基础地址、密钥是 `{env:X}` / `${X}` 之类的模板、
//! 数据库里没有同 key 且地址与密钥一致的供应商。Hermes 只改写 `custom_providers:`
//! 列表，`providers:` 字典由 Hermes 自己管理，保持只读。

#[allow(unused_imports)]
use super::*;
use crate::proxy::providers::additive::{
    base_url_for, entry_field_paths, get_path, is_literal_secret, protocol_for, raw_api_key_for,
    ADDITIVE_KEY_PLACEHOLDER,
};

const RAW_FIELD: &str = "raw";

/// 一个供应商条目的真实基础地址与密钥（`None` 表示该字段不存在）
#[derive(Debug, Clone, Default, PartialEq)]
struct RealFields {
    base_url: Option<String>,
    api_key: Option<String>,
}

pub(super) struct AdditiveLive {
    app: AppType,
}

pub(super) static OPENCODE_LIVE: AdditiveLive = AdditiveLive {
    app: AppType::OpenCode,
};
pub(super) static OPENCLAW_LIVE: AdditiveLive = AdditiveLive {
    app: AppType::OpenClaw,
};
pub(super) static HERMES_LIVE: AdditiveLive = AdditiveLive {
    app: AppType::Hermes,
};

fn label(app: &AppType) -> &'static str {
    match app {
        AppType::OpenCode => "OpenCode",
        AppType::OpenClaw => "OpenClaw",
        _ => "Hermes",
    }
}

// ---------------------------------------------------------------------------
// 文件原文读写与解析
// ---------------------------------------------------------------------------

fn read_text(app: &AppType) -> Result<Option<String>, String> {
    let result = match app {
        AppType::OpenCode => crate::opencode_config::read_opencode_config_text(),
        AppType::OpenClaw => crate::openclaw_config::read_openclaw_config_text(),
        _ => crate::hermes_config::read_hermes_config_text(),
    };
    result.map_err(|e| format!("读取 {} 配置失败: {e}", label(app)))
}

fn write_text(app: &AppType, text: &str) -> Result<(), String> {
    let result = match app {
        AppType::OpenCode => crate::opencode_config::write_opencode_config_text(text),
        AppType::OpenClaw => crate::openclaw_config::write_openclaw_config_text(text),
        _ => crate::hermes_config::write_hermes_config_text(text),
    };
    result.map_err(|e| format!("写入 {} 配置失败: {e}", label(app)))
}

/// 把配置原文解析为 JSON 文档
fn parse_doc(app: &AppType, text: &str) -> Result<Value, String> {
    match app {
        AppType::OpenCode | AppType::OpenClaw => {
            if text.trim().is_empty() {
                return Ok(json!({}));
            }
            json5::from_str::<Value>(text).map_err(|e| format!("解析 {} 配置失败: {e}", label(app)))
        }
        _ => crate::hermes_config::parse_hermes_config_text(text)
            .and_then(|yaml| crate::hermes_config::yaml_to_json(&yaml))
            .map_err(|e| format!("解析 Hermes 配置失败: {e}")),
    }
}

/// 接管只会改动的根级段落
fn root_sections(app: &AppType) -> &'static [&'static str] {
    match app {
        AppType::OpenCode => &["provider"],
        AppType::OpenClaw => &["models"],
        _ => &["custom_providers", "model"],
    }
}

/// 只重写与原文相比发生变化的根级段落，其余内容（注释、格式）保持原样
fn render_doc(app: &AppType, original: &str, doc: &Value) -> Result<String, String> {
    let before = parse_doc(app, original)?;
    let changed: Vec<(&str, &Value)> = root_sections(app)
        .iter()
        .filter_map(|section| {
            let next = doc.get(*section)?;
            (before.get(*section) != Some(next)).then_some((*section, next))
        })
        .collect();
    if changed.is_empty() {
        return Ok(original.to_string());
    }

    match app {
        AppType::OpenCode | AppType::OpenClaw => {
            match crate::openclaw_config::rewrite_json5_root_sections(original, &changed) {
                Ok(text) if json5::from_str::<Value>(&text).ok().as_ref() == Some(doc) => Ok(text),
                _ => {
                    log::warn!("{} 保留格式改写失败，回退为整体写入", label(app));
                    serde_json::to_string_pretty(doc)
                        .map(|mut text| {
                            text.push('\n');
                            text
                        })
                        .map_err(|e| format!("序列化 {} 配置失败: {e}", label(app)))
                }
            }
        }
        _ => {
            let mut text = original.to_string();
            for (section, value) in changed {
                let yaml = crate::hermes_config::json_to_yaml(value)
                    .map_err(|e| format!("转换 Hermes 配置失败: {e}"))?;
                text = crate::hermes_config::replace_hermes_section_text(&text, section, &yaml)
                    .map_err(|e| format!("改写 Hermes 配置失败: {e}"))?;
            }
            Ok(text)
        }
    }
}

// ---------------------------------------------------------------------------
// 供应商条目
// ---------------------------------------------------------------------------

fn entries(app: &AppType, doc: &Value) -> Vec<(String, Value)> {
    match app {
        AppType::OpenCode | AppType::OpenClaw => {
            let map = if matches!(app, AppType::OpenCode) {
                doc.get("provider")
            } else {
                doc.get("models").and_then(|m| m.get("providers"))
            };
            map.and_then(Value::as_object)
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default()
        }
        _ => doc
            .get("custom_providers")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|item| {
                        let name = item.get("name")?.as_str()?.to_string();
                        Some((name, item.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

fn for_each_entry_mut(app: &AppType, doc: &mut Value, mut f: impl FnMut(&str, &mut Value)) {
    match app {
        AppType::OpenCode | AppType::OpenClaw => {
            let map = if matches!(app, AppType::OpenCode) {
                doc.get_mut("provider")
            } else {
                doc.get_mut("models").and_then(|m| m.get_mut("providers"))
            };
            if let Some(map) = map.and_then(Value::as_object_mut) {
                for (key, entry) in map.iter_mut() {
                    f(key, entry);
                }
            }
        }
        _ => {
            if let Some(list) = doc
                .get_mut("custom_providers")
                .and_then(Value::as_array_mut)
            {
                for entry in list.iter_mut() {
                    let Some(name) = entry.get("name").and_then(Value::as_str).map(String::from)
                    else {
                        continue;
                    };
                    f(&name, entry);
                }
            }
        }
    }
}

fn set_path(value: &mut Value, path: &[&str], new: Value) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut cur = value;
    for key in parents {
        if !cur.get(*key).is_some_and(Value::is_object) {
            cur[*key] = json!({});
        }
        cur = &mut cur[*key];
    }
    if let Some(obj) = cur.as_object_mut() {
        obj.insert((*last).to_string(), new);
    }
}

fn remove_path(value: &mut Value, path: &[&str]) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut cur = value;
    for key in parents {
        match cur.get_mut(*key) {
            Some(next) => cur = next,
            None => return,
        }
    }
    if let Some(obj) = cur.as_object_mut() {
        obj.remove(*last);
    }
}

fn set_or_remove(value: &mut Value, path: &[&str], new: Option<&str>) {
    match new {
        Some(text) => set_path(value, path, json!(text)),
        None => remove_path(value, path),
    }
}

fn str_at<'a>(value: &'a Value, path: &[&str]) -> Option<&'a str> {
    get_path(value, path).and_then(Value::as_str)
}

fn urls_equal(a: &str, b: &str) -> bool {
    a.trim().trim_end_matches('/') == b.trim().trim_end_matches('/')
}

// ---------------------------------------------------------------------------
// 代理地址
// ---------------------------------------------------------------------------

/// 路径段编码：保留 RFC 3986 unreserved 字符，其余按字节百分号编码
fn encode_segment(key: &str) -> String {
    key.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn decode_segment(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn route_marker(app: &AppType) -> String {
    format!("/{}/p/", app.as_str())
}

/// 供应商条目接管后的基础地址
pub(super) fn takeover_base_url(origin: &str, app: &AppType, key: &str) -> String {
    format!(
        "{}{}{}",
        origin.trim().trim_end_matches('/'),
        route_marker(app),
        encode_segment(key)
    )
}

/// 是否是本地代理为该应用生成的逐供应商地址
fn is_takeover_url(app: &AppType, url: &str) -> bool {
    ProxyService::is_local_proxy_url(url) && url.contains(&route_marker(app))
}

/// 从接管地址中取回供应商 key
fn key_from_takeover_url(app: &AppType, url: &str) -> Option<String> {
    let marker = route_marker(app);
    let idx = url.find(&marker)?;
    let segment = url[idx + marker.len()..].split(['/', '?']).next()?;
    (!segment.is_empty()).then(|| decode_segment(segment))
}

// ---------------------------------------------------------------------------
// 纯文档变换（便于单测）
// ---------------------------------------------------------------------------

/// 条目是否带有接管痕迹（指向本地代理的逐供应商地址，或占位符密钥）
fn entry_is_taken_over(app: &AppType, entry: &Value) -> bool {
    let Some((base_path, key_path)) = entry_field_paths(app) else {
        return false;
    };
    str_at(entry, base_path).is_some_and(|url| is_takeover_url(app, url))
        || str_at(entry, key_path) == Some(ADDITIVE_KEY_PLACEHOLDER)
}

/// 供应商配置（数据库或 live 条目）是否带有接管痕迹；导入 live 时据此跳过，
/// 避免把代理地址 / 占位符当成真实配置写进数据库
pub(crate) fn settings_look_taken_over(app: &AppType, settings: &Value) -> bool {
    entry_is_taken_over(app, settings)
}

fn doc_is_taken_over(app: &AppType, doc: &Value) -> bool {
    entries(app, doc)
        .iter()
        .any(|(_, entry)| entry_is_taken_over(app, entry))
        || (matches!(app, AppType::Hermes)
            && str_at(doc, &["model", "base_url"]).is_some_and(|url| is_takeover_url(app, url)))
}

fn doc_points_at(app: &AppType, doc: &Value, origin: &str) -> bool {
    let Some((base_path, _)) = entry_field_paths(app) else {
        return false;
    };
    let prefix = format!(
        "{}{}",
        origin.trim().trim_end_matches('/'),
        route_marker(app)
    );
    entries(app, doc).iter().any(|(_, entry)| {
        str_at(entry, base_path).is_some_and(|url| url.trim().starts_with(&prefix))
    })
}

/// 改写可转发的条目；`routable(key, base_url, api_key)` 判断数据库能否按该 key 转发。
/// 已经指向代理的条目只更新地址（端口变化时的刷新），因此可重复执行。
/// 返回接管的条目数。
fn takeover_doc(
    app: &AppType,
    doc: &mut Value,
    origin: &str,
    routable: &dyn Fn(&str, &str, Option<&str>) -> bool,
) -> usize {
    let Some((base_path, key_path)) = entry_field_paths(app) else {
        return 0;
    };
    let mut count = 0;
    // Hermes `model.base_url` 与当前供应商地址相同时需要一并改写：key → (原地址, 新地址)
    let mut rewritten: Vec<(String, String, String)> = Vec::new();

    for_each_entry_mut(app, doc, |key, entry| {
        let proxied = takeover_base_url(origin, app, key);
        if let Some(current) = str_at(entry, base_path) {
            if is_takeover_url(app, current) {
                set_path(entry, base_path, json!(proxied));
                count += 1;
                return;
            }
        }

        if protocol_for(app, entry).is_none() {
            log::info!(
                "{} 供应商 '{key}' 的协议不支持本地代理转发，保持直连",
                label(app)
            );
            return;
        }
        let Some(base_url) = base_url_for(app, entry) else {
            log::info!("{} 供应商 '{key}' 没有显式的基础地址，保持直连", label(app));
            return;
        };
        let api_key = raw_api_key_for(app, entry).filter(|k| !k.is_empty());
        if api_key.as_deref().is_some_and(|k| !is_literal_secret(k)) {
            log::info!(
                "{} 供应商 '{key}' 的密钥由客户端展开（模板引用），代理无法替换，保持直连",
                label(app)
            );
            return;
        }
        if !routable(key, &base_url, api_key.as_deref()) {
            log::warn!(
                "{} 供应商 '{key}' 与数据库中的配置不一致（或不存在），保持直连",
                label(app)
            );
            return;
        }

        set_path(entry, base_path, json!(proxied.clone()));
        if api_key.is_some() {
            set_path(entry, key_path, json!(ADDITIVE_KEY_PLACEHOLDER));
        }
        rewritten.push((key.to_string(), base_url, proxied));
        count += 1;
    });

    if matches!(app, AppType::Hermes) {
        let provider = str_at(doc, &["model", "provider"]).map(String::from);
        let model_base = str_at(doc, &["model", "base_url"]).map(String::from);
        if let (Some(provider), Some(model_base)) = (provider, model_base) {
            if is_takeover_url(app, &model_base) {
                if let Some(key) = key_from_takeover_url(app, &model_base) {
                    set_path(
                        doc,
                        &["model", "base_url"],
                        json!(takeover_base_url(origin, app, &key)),
                    );
                }
            } else if let Some((_, _, proxied)) = rewritten
                .iter()
                .find(|(key, base, _)| *key == provider && urls_equal(base, &model_base))
            {
                set_path(doc, &["model", "base_url"], json!(proxied));
            }
        }
    }
    count
}

/// 把仍指向代理的条目恢复为 `real(key)` 给出的真实地址与密钥；
/// 找不到真实值时移除代理地址与占位符（最后兜底，避免长期卡在失效的本地地址）
fn revert_doc(app: &AppType, doc: &mut Value, real: &dyn Fn(&str) -> Option<RealFields>) {
    let Some((base_path, key_path)) = entry_field_paths(app) else {
        return;
    };
    for_each_entry_mut(app, doc, |key, entry| {
        if !entry_is_taken_over(app, entry) {
            return;
        }
        match real(key) {
            Some(fields) => {
                set_or_remove(entry, base_path, fields.base_url.as_deref());
                set_or_remove(entry, key_path, fields.api_key.as_deref());
            }
            None => {
                if str_at(entry, base_path).is_some_and(|url| is_takeover_url(app, url)) {
                    remove_path(entry, base_path);
                }
                if str_at(entry, key_path) == Some(ADDITIVE_KEY_PLACEHOLDER) {
                    remove_path(entry, key_path);
                }
            }
        }
    });

    if matches!(app, AppType::Hermes) {
        if let Some(model_base) = str_at(doc, &["model", "base_url"]).map(String::from) {
            if is_takeover_url(app, &model_base) {
                let restored = key_from_takeover_url(app, &model_base)
                    .and_then(|key| real(&key))
                    .and_then(|fields| fields.base_url);
                set_or_remove(doc, &["model", "base_url"], restored.as_deref());
            }
        }
    }
}

/// 某个文档（备份）里该 key 条目的真实字段；条目本身已被接管则不可信
fn real_from_doc(app: &AppType, doc: &Value, key: &str) -> Option<RealFields> {
    let (base_path, key_path) = entry_field_paths(app)?;
    let (_, entry) = entries(app, doc).into_iter().find(|(k, _)| k == key)?;
    if entry_is_taken_over(app, &entry) {
        return None;
    }
    Some(RealFields {
        base_url: str_at(&entry, base_path).map(String::from),
        api_key: str_at(&entry, key_path).map(String::from),
    })
}

// ---------------------------------------------------------------------------
// 适配器
// ---------------------------------------------------------------------------

impl AdditiveLive {
    fn raw<'a>(&self, config: &'a Value) -> Result<&'a str, String> {
        config
            .get(RAW_FIELD)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{} live 配置缺少原文", label(&self.app)))
    }

    /// 数据库中的该供应商（真实地址与密钥）
    fn real_from_db(&self, svc: &ProxyService, key: &str) -> Option<RealFields> {
        let (base_path, key_path) = entry_field_paths(&self.app)?;
        let provider = svc
            .db
            .get_provider_by_id(key, self.app.as_str())
            .ok()
            .flatten()?;
        if entry_is_taken_over(&self.app, &provider.settings_config) {
            return None;
        }
        Some(RealFields {
            base_url: str_at(&provider.settings_config, base_path).map(String::from),
            api_key: str_at(&provider.settings_config, key_path).map(String::from),
        })
    }

    fn routable_in_db(
        &self,
        svc: &ProxyService,
        key: &str,
        base: &str,
        api_key: Option<&str>,
    ) -> bool {
        let Ok(Some(provider)) = svc.db.get_provider_by_id(key, self.app.as_str()) else {
            return false;
        };
        let settings = &provider.settings_config;
        protocol_for(&self.app, settings).is_some()
            && base_url_for(&self.app, settings).is_some_and(|db_base| urls_equal(&db_base, base))
            && api_key.is_none_or(|k| raw_api_key_for(&self.app, settings).as_deref() == Some(k))
    }
}

impl live_adapter::AppLiveAdapter for AdditiveLive {
    fn app(&self) -> AppType {
        self.app.clone()
    }

    fn read_live(&self, _svc: &ProxyService) -> Result<Value, String> {
        match read_text(&self.app)? {
            Some(text) => Ok(json!({ RAW_FIELD: text })),
            None => Err(format!("{} 配置文件不存在", label(&self.app))),
        }
    }

    fn write_live(&self, _svc: &ProxyService, config: &Value) -> Result<(), String> {
        write_text(&self.app, self.raw(config)?)
    }

    fn detect_takeover(&self, config: &Value) -> bool {
        self.raw(config)
            .ok()
            .and_then(|text| parse_doc(&self.app, text).ok())
            .is_some_and(|doc| doc_is_taken_over(&self.app, &doc))
    }

    fn strip_takeover(&self, svc: &ProxyService) -> Result<(), String> {
        let Some(text) = read_text(&self.app)? else {
            return Ok(());
        };
        let mut doc = parse_doc(&self.app, &text)?;
        if !doc_is_taken_over(&self.app, &doc) {
            return Ok(());
        }
        revert_doc(&self.app, &mut doc, &|key| self.real_from_db(svc, key));
        let next = render_doc(&self.app, &text, &doc)?;
        write_text(&self.app, &next)
    }

    fn live_points_at(&self, config: &Value, url: &str) -> bool {
        self.raw(config)
            .ok()
            .and_then(|text| parse_doc(&self.app, text).ok())
            .is_some_and(|doc| doc_points_at(&self.app, &doc, url))
    }

    fn apply_takeover(
        &self,
        svc: &ProxyService,
        config: &mut Value,
        urls: &live_adapter::TakeoverUrls,
        _provider: Option<&Provider>,
    ) -> Result<(), String> {
        let text = self.raw(config)?.to_string();
        let mut doc = parse_doc(&self.app, &text)?;
        let count = takeover_doc(
            &self.app,
            &mut doc,
            &urls.proxy_url,
            &|key, base, api_key| self.routable_in_db(svc, key, base, api_key),
        );
        if count == 0 {
            log::warn!(
                "{} 没有可经本地代理转发的供应商条目，live 配置保持不变",
                label(&self.app)
            );
            return Ok(());
        }
        config[RAW_FIELD] = json!(render_doc(&self.app, &text, &doc)?);
        Ok(())
    }

    /// 释放接管：文件自接管后未被改动则逐字节写回备份；否则只反接管仍指向代理的条目
    fn restore_backup(&self, svc: &ProxyService, backup: &Value) -> Result<(), String> {
        let backup_text = self.raw(backup)?;
        let current = match read_text(&self.app) {
            Ok(Some(text)) => text,
            _ => return write_text(&self.app, backup_text),
        };
        let (Ok(mut doc), Ok(backup_doc)) = (
            parse_doc(&self.app, &current),
            parse_doc(&self.app, backup_text),
        ) else {
            return write_text(&self.app, backup_text);
        };

        revert_doc(&self.app, &mut doc, &|key| {
            real_from_doc(&self.app, &backup_doc, key).or_else(|| self.real_from_db(svc, key))
        });
        // Hermes `model.base_url` 接管时只在与条目地址等价（忽略末尾斜杠）时改写；
        // 恢复时优先用备份里的原值，保持逐字节一致
        if let (Some(restored), Some(original)) = (
            str_at(&doc, &["model", "base_url"]).map(String::from),
            str_at(&backup_doc, &["model", "base_url"]),
        ) {
            if restored != original && urls_equal(&restored, original) {
                set_path(&mut doc, &["model", "base_url"], json!(original));
            }
        }
        if doc == backup_doc {
            return write_text(&self.app, backup_text);
        }
        log::info!(
            "{} 配置在接管期间被修改过，仅恢复仍指向代理的供应商条目",
            label(&self.app)
        );
        let next = render_doc(&self.app, &current, &doc)?;
        write_text(&self.app, &next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "http://127.0.0.1:15721";

    fn opencode_doc() -> Value {
        json!({
            "$schema": "https://opencode.ai/config.json",
            "provider": {
                "deepseek": {
                    "npm": "@ai-sdk/openai-compatible",
                    "options": { "baseURL": "https://api.deepseek.com/v1", "apiKey": "sk-ds" }
                },
                "claude relay": {
                    "npm": "@ai-sdk/anthropic",
                    "options": { "baseURL": "https://relay.example.com/v1", "apiKey": "sk-cr" }
                },
                "templated": {
                    "npm": "@ai-sdk/openai-compatible",
                    "options": { "baseURL": "https://t.example.com/v1", "apiKey": "{env:T_KEY}" }
                },
                "bedrock": {
                    "npm": "@ai-sdk/amazon-bedrock",
                    "options": { "region": "us-east-1" }
                }
            }
        })
    }

    #[test]
    fn segment_encoding_round_trips() {
        for key in ["simple", "with space", "a/b", "中文", "x%y"] {
            let url = takeover_base_url(ORIGIN, &AppType::OpenCode, key);
            assert_eq!(
                key_from_takeover_url(&AppType::OpenCode, &url).as_deref(),
                Some(key)
            );
        }
        assert_eq!(
            takeover_base_url(ORIGIN, &AppType::Hermes, "a b"),
            "http://127.0.0.1:15721/hermes/p/a%20b"
        );
    }

    #[test]
    fn takeover_rewrites_routable_entries_and_reverts() {
        let app = AppType::OpenCode;
        let original = opencode_doc();
        let mut doc = original.clone();
        let count = takeover_doc(&app, &mut doc, ORIGIN, &|_, _, _| true);
        assert_eq!(count, 2, "templated and bedrock entries stay direct");
        assert_eq!(
            doc["provider"]["deepseek"]["options"]["baseURL"],
            "http://127.0.0.1:15721/opencode/p/deepseek"
        );
        assert_eq!(
            doc["provider"]["deepseek"]["options"]["apiKey"],
            ADDITIVE_KEY_PLACEHOLDER
        );
        assert_eq!(
            doc["provider"]["claude relay"]["options"]["baseURL"],
            "http://127.0.0.1:15721/opencode/p/claude%20relay"
        );
        assert_eq!(
            doc["provider"]["templated"],
            original["provider"]["templated"]
        );
        assert!(doc_is_taken_over(&app, &doc));
        assert!(doc_points_at(&app, &doc, ORIGIN));
        assert!(!doc_points_at(&app, &doc, "http://127.0.0.1:9999"));

        // 端口变化时重复接管只更新地址
        let mut moved = doc.clone();
        assert_eq!(
            takeover_doc(&app, &mut moved, "http://127.0.0.1:9999", &|_, _, _| false),
            2
        );
        assert!(doc_points_at(&app, &moved, "http://127.0.0.1:9999"));

        revert_doc(&app, &mut doc, &|key| real_from_doc(&app, &original, key));
        assert_eq!(doc, original);
        assert!(!doc_is_taken_over(&app, &doc));
    }

    #[test]
    fn takeover_skips_entries_the_database_cannot_route() {
        let app = AppType::OpenCode;
        let mut doc = opencode_doc();
        let count = takeover_doc(&app, &mut doc, ORIGIN, &|key, _, _| key == "deepseek");
        assert_eq!(count, 1);
        assert_eq!(
            doc["provider"]["claude relay"]["options"]["baseURL"],
            "https://relay.example.com/v1"
        );
    }

    #[test]
    fn revert_without_real_values_strips_proxy_fields() {
        let app = AppType::OpenClaw;
        let mut doc = json!({ "models": { "providers": { "k": {
            "baseUrl": "https://up.example.com",
            "apiKey": "sk",
            "api": "openai-completions",
            "models": [{ "id": "m" }]
        }}}});
        takeover_doc(&app, &mut doc, ORIGIN, &|_, _, _| true);
        revert_doc(&app, &mut doc, &|_| None);
        let entry = &doc["models"]["providers"]["k"];
        assert!(entry.get("baseUrl").is_none());
        assert!(entry.get("apiKey").is_none());
        assert_eq!(entry["api"], "openai-completions");
    }

    #[test]
    fn hermes_rewrites_matching_model_base_url_and_skips_unknown_api_mode() {
        let app = AppType::Hermes;
        let original = json!({
            "model": { "provider": "relay", "base_url": "https://relay.example.com/v1", "default": "m" },
            "custom_providers": [
                { "name": "relay", "base_url": "https://relay.example.com/v1", "api_key": "hk", "api_mode": "anthropic_messages" },
                { "name": "auto", "base_url": "https://auto.example.com/v1", "api_key": "ak" }
            ]
        });
        let mut doc = original.clone();
        assert_eq!(takeover_doc(&app, &mut doc, ORIGIN, &|_, _, _| true), 1);
        assert_eq!(
            doc["model"]["base_url"],
            "http://127.0.0.1:15721/hermes/p/relay"
        );
        assert_eq!(doc["custom_providers"][1], original["custom_providers"][1]);
        revert_doc(&app, &mut doc, &|key| real_from_doc(&app, &original, key));
        assert_eq!(doc, original);
    }

    #[test]
    fn render_keeps_unrelated_text_untouched() {
        let app = AppType::OpenCode;
        let text = "{\n  // keep me\n  \"$schema\": \"https://opencode.ai/config.json\",\n  \"provider\": {\n    \"p\": { \"npm\": \"@ai-sdk/openai-compatible\", \"options\": { \"baseURL\": \"https://u.example.com/v1\", \"apiKey\": \"sk\" } }\n  }\n}\n";
        let mut doc = parse_doc(&app, text).unwrap();
        takeover_doc(&app, &mut doc, ORIGIN, &|_, _, _| true);
        let rendered = render_doc(&app, text, &doc).unwrap();
        assert!(rendered.contains("// keep me"), "{rendered}");
        assert_eq!(parse_doc(&app, &rendered).unwrap(), doc);
        // 未改动时原文不变
        let same = parse_doc(&app, text).unwrap();
        assert_eq!(render_doc(&app, text, &same).unwrap(), text);
    }
}
