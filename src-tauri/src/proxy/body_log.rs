//! 代理请求体 / SSE 内容的日志脱敏（PRX-07）。
//!
//! 对话内容默认不写进日志：只有用户在设置中显式开启 `logProxyBodies`
//! 且日志级别为 debug 时才记录，并截断到约 2 KB、把 base64 数据替换为占位符。

/// 单条日志中记录的正文上限（字节）。
pub const MAX_LOGGED_BODY_BYTES: usize = 2048;

/// 是否应记录正文：debug 级别 + 设置项开启。
pub fn should_log_bodies() -> bool {
    log::log_enabled!(log::Level::Debug) && crate::settings::log_proxy_bodies_enabled()
}

/// 截断并脱敏后的正文，适合写入日志。
pub fn redact_for_log(body: &str) -> String {
    let redacted = redact_base64_runs(body);
    truncate_utf8(&redacted, MAX_LOGGED_BODY_BYTES)
}

/// 与 [`redact_for_log`] 相同，但使用调用方给定的截断上限（PRX-F3 检查器）。
pub fn redact_for_log_with_limit(body: &str, max: usize) -> String {
    truncate_utf8(&redact_base64_runs(body), max)
}

/// 把长度 ≥ 256 的 base64 字符串（图片、PDF 等）替换为 `<base64:N bytes>`。
fn redact_base64_runs(input: &str) -> String {
    const MIN_RUN: usize = 256;
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len().min(MAX_LOGGED_BODY_BYTES * 2));
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        while i < bytes.len() && is_base64_byte(bytes[i]) {
            i += 1;
        }
        if i - start >= MIN_RUN {
            out.push_str(&format!("<base64:{} bytes>", i - start));
        } else {
            out.push_str(&input[start..i]);
        }
        if i < bytes.len() {
            // 非 base64 字节：按 UTF-8 字符整体复制
            let ch = input[i..].chars().next().unwrap_or('\u{fffd}');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_base64_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_')
}

fn truncate_utf8(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…(truncated, {} bytes total)", &s[..end], s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_long_base64_and_truncates() {
        let img = "A".repeat(10_000);
        let body = format!(r#"{{"data":"{img}","text":"hello"}}"#);
        let out = redact_for_log(&body);
        assert!(out.contains("<base64:10000 bytes>"));
        assert!(out.contains("hello"));
        assert!(!out.contains(&"A".repeat(300)));

        let long = "你好".repeat(2000);
        let out = redact_for_log(&long);
        assert!(out.len() < MAX_LOGGED_BODY_BYTES + 64);
        assert!(out.contains("truncated"));
    }

    #[test]
    fn bodies_are_not_logged_by_default() {
        assert!(!crate::settings::log_proxy_bodies_enabled() || should_log_bodies());
        assert!(!crate::settings::AppSettings::default()
            .log_proxy_bodies
            .unwrap_or(false));
    }
}
