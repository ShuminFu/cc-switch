//! Localized texts of the OS notifications sent for activity events.
//!
//! Templates use `{name}` placeholders that are filled in a single pass, so
//! values (error messages, provider names) are never expanded again.

use crate::services::activity::ActivityKind;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NotifyLang {
    En,
    Zh,
    Ja,
    De,
    Fr,
    Es,
    Ko,
    PtBr,
}

impl NotifyLang {
    /// Maps a settings / UI language code to a notification language.
    /// Unknown codes use English.
    pub(crate) fn from_code(code: &str) -> Self {
        let code = code.trim().to_ascii_lowercase();
        let primary = code.split(['-', '_']).next().unwrap_or_default();
        match primary {
            "zh" => Self::Zh,
            "ja" => Self::Ja,
            "de" => Self::De,
            "fr" => Self::Fr,
            "es" => Self::Es,
            "ko" => Self::Ko,
            "pt" => Self::PtBr,
            _ => Self::En,
        }
    }

    #[cfg(test)]
    pub(crate) const ALL: [Self; 8] = [
        Self::En,
        Self::Zh,
        Self::Ja,
        Self::De,
        Self::Fr,
        Self::Es,
        Self::Ko,
        Self::PtBr,
    ];
}

/// Notification body template for `kind` (`weekly` only matters for the
/// usage digest).
fn template(lang: NotifyLang, kind: ActivityKind, weekly: bool) -> &'static str {
    use ActivityKind as K;
    use NotifyLang as L;
    match (kind, lang) {
        (K::FailoverSwitched, L::En) => "{app}: failover switched to {provider}",
        (K::FailoverSwitched, L::Zh) => "{app}：已故障转移到 {provider}",
        (K::FailoverSwitched, L::Ja) => "{app}: {provider} にフェイルオーバーしました",
        (K::FailoverSwitched, L::De) => "{app}: Failover auf {provider} umgeschaltet",
        (K::FailoverSwitched, L::Fr) => "{app} : basculement vers {provider}",
        (K::FailoverSwitched, L::Es) => "{app}: la conmutación cambió a {provider}",
        (K::FailoverSwitched, L::Ko) => "{app}: 장애 조치로 {provider}(으)로 전환했습니다",
        (K::FailoverSwitched, L::PtBr) => "{app}: failover mudou para {provider}",

        (K::BreakerOpened, L::En) => "{app}: circuit breaker opened for {provider}",
        (K::BreakerOpened, L::Zh) => "{app}：{provider} 的熔断器已打开",
        (K::BreakerOpened, L::Ja) => "{app}: {provider} のサーキットブレーカーが作動しました",
        (K::BreakerOpened, L::De) => "{app}: Schutzschalter für {provider} ausgelöst",
        (K::BreakerOpened, L::Fr) => "{app} : disjoncteur ouvert pour {provider}",
        (K::BreakerOpened, L::Es) => "{app}: disyuntor abierto para {provider}",
        (K::BreakerOpened, L::Ko) => "{app}: {provider}의 서킷 브레이커가 열렸습니다",
        (K::BreakerOpened, L::PtBr) => "{app}: disjuntor aberto para {provider}",

        (K::LimitReached, L::En) => "{app}: {provider} reached its spending limit",
        (K::LimitReached, L::Zh) => "{app}：{provider} 已达到消费限额",
        (K::LimitReached, L::Ja) => "{app}: {provider} が利用上限に達しました",
        (K::LimitReached, L::De) => "{app}: {provider} hat sein Ausgabenlimit erreicht",
        (K::LimitReached, L::Fr) => "{app} : {provider} a atteint sa limite de dépenses",
        (K::LimitReached, L::Es) => "{app}: {provider} alcanzó su límite de gasto",
        (K::LimitReached, L::Ko) => "{app}: {provider}이(가) 지출 한도에 도달했습니다",
        (K::LimitReached, L::PtBr) => "{app}: {provider} atingiu o limite de gastos",

        (K::SyncDone, L::En) => "{service} sync succeeded again",
        (K::SyncDone, L::Zh) => "{service} 同步已恢复",
        (K::SyncDone, L::Ja) => "{service} 同期が復旧しました",
        (K::SyncDone, L::De) => "{service}-Synchronisierung funktioniert wieder",
        (K::SyncDone, L::Fr) => "La synchronisation {service} fonctionne de nouveau",
        (K::SyncDone, L::Es) => "La sincronización de {service} vuelve a funcionar",
        (K::SyncDone, L::Ko) => "{service} 동기화가 다시 성공했습니다",
        (K::SyncDone, L::PtBr) => "A sincronização do {service} voltou a funcionar",

        (K::SyncFailed, L::En) => "{service} sync failed: {error}",
        (K::SyncFailed, L::Zh) => "{service} 同步失败：{error}",
        (K::SyncFailed, L::Ja) => "{service} 同期に失敗しました: {error}",
        (K::SyncFailed, L::De) => "{service}-Synchronisierung fehlgeschlagen: {error}",
        (K::SyncFailed, L::Fr) => "Échec de la synchronisation {service} : {error}",
        (K::SyncFailed, L::Es) => "Error en la sincronización de {service}: {error}",
        (K::SyncFailed, L::Ko) => "{service} 동기화 실패: {error}",
        (K::SyncFailed, L::PtBr) => "Falha na sincronização do {service}: {error}",

        (K::MigrationDone, L::En) => "Database upgraded from v{from} to v{to}",
        (K::MigrationDone, L::Zh) => "数据库已从 v{from} 升级到 v{to}",
        (K::MigrationDone, L::Ja) => "データベースを v{from} から v{to} にアップグレードしました",
        (K::MigrationDone, L::De) => "Datenbank von v{from} auf v{to} aktualisiert",
        (K::MigrationDone, L::Fr) => "Base de données mise à niveau de la v{from} à la v{to}",
        (K::MigrationDone, L::Es) => "Base de datos actualizada de v{from} a v{to}",
        (K::MigrationDone, L::Ko) => "데이터베이스를 v{from}에서 v{to}(으)로 업그레이드했습니다",
        (K::MigrationDone, L::PtBr) => "Banco de dados atualizado da v{from} para a v{to}",

        (K::ImportDone, L::En) => "Configuration imported",
        (K::ImportDone, L::Zh) => "配置已导入",
        (K::ImportDone, L::Ja) => "設定をインポートしました",
        (K::ImportDone, L::De) => "Konfiguration importiert",
        (K::ImportDone, L::Fr) => "Configuration importée",
        (K::ImportDone, L::Es) => "Configuración importada",
        (K::ImportDone, L::Ko) => "구성을 가져왔습니다",
        (K::ImportDone, L::PtBr) => "Configuração importada",

        (K::BudgetThreshold, L::En) => "Budget \"{name}\" reached {pct}% (${spent} / ${amount})",
        (K::BudgetThreshold, L::Zh) => "预算「{name}」已用 {pct}%（${spent} / ${amount}）",
        (K::BudgetThreshold, L::Ja) => {
            "予算「{name}」が {pct}% に達しました（${spent} / ${amount}）"
        }
        (K::BudgetThreshold, L::De) => "Budget „{name}“ hat {pct}% erreicht (${spent} / ${amount})",
        (K::BudgetThreshold, L::Fr) => {
            "Le budget « {name} » a atteint {pct} % ({spent} $ / {amount} $)"
        }
        (K::BudgetThreshold, L::Es) => {
            "El presupuesto «{name}» alcanzó el {pct} % ({spent} $ / {amount} $)"
        }
        (K::BudgetThreshold, L::Ko) => {
            "예산 \"{name}\"이(가) {pct}%에 도달했습니다(${spent} / ${amount})"
        }
        (K::BudgetThreshold, L::PtBr) => {
            "O orçamento \"{name}\" atingiu {pct}% (US$ {spent} / US$ {amount})"
        }

        (K::WebhookFailed, L::En) => "Usage webhook delivery failed: {error}",
        (K::WebhookFailed, L::Zh) => "用量 Webhook 发送失败：{error}",
        (K::WebhookFailed, L::Ja) => "使用量 Webhook の送信に失敗しました: {error}",
        (K::WebhookFailed, L::De) => "Nutzungs-Webhook konnte nicht zugestellt werden: {error}",
        (K::WebhookFailed, L::Fr) => "Échec de l'envoi du webhook d'utilisation : {error}",
        (K::WebhookFailed, L::Es) => "Falló el envío del webhook de uso: {error}",
        (K::WebhookFailed, L::Ko) => "사용량 웹훅 전송 실패: {error}",
        (K::WebhookFailed, L::PtBr) => "Falha ao entregar o webhook de uso: {error}",

        (K::UsageDigest, L::En) if weekly => "Last week's spend: ${cost}, top model {model}",
        (K::UsageDigest, L::En) => "Yesterday's spend: ${cost}, top model {model}",
        (K::UsageDigest, L::Zh) if weekly => "上周花费 ${cost}，最常用模型 {model}",
        (K::UsageDigest, L::Zh) => "昨日花费 ${cost}，最常用模型 {model}",
        (K::UsageDigest, L::Ja) if weekly => "先週の利用額 ${cost}、最多モデル {model}",
        (K::UsageDigest, L::Ja) => "昨日の利用額 ${cost}、最多モデル {model}",
        (K::UsageDigest, L::De) if weekly => "Letzte Woche ausgegeben: ${cost}, Top-Modell {model}",
        (K::UsageDigest, L::De) => "Gestern ausgegeben: ${cost}, Top-Modell {model}",
        (K::UsageDigest, L::Fr) if weekly => {
            "Dépenses de la semaine dernière : {cost} $, modèle principal {model}"
        }
        (K::UsageDigest, L::Fr) => "Dépenses d'hier : {cost} $, modèle principal {model}",
        (K::UsageDigest, L::Es) if weekly => {
            "Gasto de la semana pasada: {cost} $, modelo principal {model}"
        }
        (K::UsageDigest, L::Es) => "Gasto de ayer: {cost} $, modelo principal {model}",
        (K::UsageDigest, L::Ko) if weekly => "지난주 지출 ${cost}, 최다 모델 {model}",
        (K::UsageDigest, L::Ko) => "어제 지출 ${cost}, 최다 모델 {model}",
        (K::UsageDigest, L::PtBr) if weekly => {
            "Gastos da semana passada: US$ {cost}, modelo principal {model}"
        }
        (K::UsageDigest, L::PtBr) => "Gastos de ontem: US$ {cost}, modelo principal {model}",

        (K::SyncRemoteApplied, L::En) => "{service}: applied {n} changes from other devices",
        (K::SyncRemoteApplied, L::Zh) => "{service}：已应用来自其他设备的 {n} 项更改",
        (K::SyncRemoteApplied, L::Ja) => "{service}: 他のデバイスからの変更 {n} 件を適用しました",
        (K::SyncRemoteApplied, L::De) => "{service}: {n} Änderungen von anderen Geräten übernommen",
        (K::SyncRemoteApplied, L::Fr) => {
            "{service} : {n} modifications d'autres appareils appliquées"
        }
        (K::SyncRemoteApplied, L::Es) => {
            "{service}: se aplicaron {n} cambios de otros dispositivos"
        }
        (K::SyncRemoteApplied, L::Ko) => "{service}: 다른 기기의 변경 {n}건을 적용했습니다",
        (K::SyncRemoteApplied, L::PtBr) => {
            "{service}: {n} alterações de outros dispositivos aplicadas"
        }

        (K::KeyRotated, L::En) => "API key rotated in {n} providers",
        (K::KeyRotated, L::Zh) => "已在 {n} 个供应商中轮换 API 密钥",
        (K::KeyRotated, L::Ja) => "{n} 件のプロバイダーで API キーをローテーションしました",
        (K::KeyRotated, L::De) => "API-Schlüssel in {n} Anbietern rotiert",
        (K::KeyRotated, L::Fr) => "Clé API renouvelée dans {n} fournisseurs",
        (K::KeyRotated, L::Es) => "Clave API renovada en {n} proveedores",
        (K::KeyRotated, L::Ko) => "공급자 {n}개의 API 키를 교체했습니다",
        (K::KeyRotated, L::PtBr) => "Chave de API renovada em {n} provedores",

        (K::UsageAnomaly, L::En) => "{app}: unusual {metric} detected",
        (K::UsageAnomaly, L::Zh) => "{app}：检测到异常（{metric}）",
        (K::UsageAnomaly, L::Ja) => "{app}: 異常を検出しました（{metric}）",
        (K::UsageAnomaly, L::De) => "{app}: Auffälligkeit erkannt ({metric})",
        (K::UsageAnomaly, L::Fr) => "{app} : anomalie détectée ({metric})",
        (K::UsageAnomaly, L::Es) => "{app}: anomalía detectada ({metric})",
        (K::UsageAnomaly, L::Ko) => "{app}: 이상을 감지했습니다({metric})",
        (K::UsageAnomaly, L::PtBr) => "{app}: anomalia detectada ({metric})",

        (K::HookFailed, L::En) => "{app}: request hook of {provider} failed: {error}",
        (K::HookFailed, L::Zh) => "{app}：{provider} 的请求钩子失败：{error}",
        (K::HookFailed, L::Ja) => "{app}: {provider} のリクエストフックが失敗しました: {error}",
        (K::HookFailed, L::De) => "{app}: Request-Hook von {provider} fehlgeschlagen: {error}",
        (K::HookFailed, L::Fr) => "{app} : échec du hook de requête de {provider} : {error}",
        (K::HookFailed, L::Es) => "{app}: falló el hook de solicitud de {provider}: {error}",
        (K::HookFailed, L::Ko) => "{app}: {provider}의 요청 훅 실패: {error}",
        (K::HookFailed, L::PtBr) => "{app}: falha no hook de requisição de {provider}: {error}",

        (K::ApplyRolledBack, L::En) => "{app}: writing the config for {provider} failed; all files were rolled back: {error}",
        (K::ApplyRolledBack, L::Zh) => "{app}：切换到 {provider} 时写入配置失败，已回滚所有文件：{error}",
        (K::ApplyRolledBack, L::Ja) => "{app}: {provider} への切り替え中に書き込みが失敗したため、すべてのファイルを元に戻しました: {error}",
        (K::ApplyRolledBack, L::De) => "{app}: Schreiben beim Wechsel zu {provider} fehlgeschlagen, alle Dateien wurden zurückgesetzt: {error}",
        (K::ApplyRolledBack, L::Fr) => "{app} : l'écriture de la configuration pour {provider} a échoué ; tous les fichiers ont été restaurés : {error}",
        (K::ApplyRolledBack, L::Es) => "{app}: falló la escritura de la configuración para {provider}; se restauraron todos los archivos: {error}",
        (K::ApplyRolledBack, L::Ko) => "{app}: {provider}(으)로 전환하는 중 설정 쓰기에 실패하여 모든 파일을 되돌렸습니다: {error}",
        (K::ApplyRolledBack, L::PtBr) => "{app}: falha ao gravar a configuração de {provider}; todos os arquivos foram restaurados: {error}",

        (K::SkillUpdatesAvailable, L::En) => "Skill updates available ({n}): {skills}",
        (K::SkillUpdatesAvailable, L::Zh) => "有 {n} 个 Skill 可更新：{skills}",
        (K::SkillUpdatesAvailable, L::Ja) => "{n} 個のスキルに更新があります: {skills}",
        (K::SkillUpdatesAvailable, L::De) => "Updates für {n} Skills verfügbar: {skills}",
        (K::SkillUpdatesAvailable, L::Fr) => "Mises à jour disponibles pour {n} skills : {skills}",
        (K::SkillUpdatesAvailable, L::Es) => "Hay actualizaciones para {n} skills: {skills}",
        (K::SkillUpdatesAvailable, L::Ko) => "스킬 {n}개에 업데이트가 있습니다: {skills}",
        (K::SkillUpdatesAvailable, L::PtBr) => "Atualizações disponíveis para {n} skills: {skills}",

        (K::SecretDetected, L::En) => "{app}: a prompt contained a possible secret ({kinds})",
        (K::SecretDetected, L::Zh) => "{app}：提示词中疑似包含密钥（{kinds}）",
        (K::SecretDetected, L::Ja) => "{app}: プロンプトに秘密情報らしき内容がありました（{kinds}）",
        (K::SecretDetected, L::De) => "{app}: Ein Prompt enthielt ein mögliches Geheimnis ({kinds})",
        (K::SecretDetected, L::Fr) => "{app} : un prompt contenait un secret possible ({kinds})",
        (K::SecretDetected, L::Es) => "{app}: un prompt contenía un posible secreto ({kinds})",
        (K::SecretDetected, L::Ko) => "{app}: 프롬프트에 비밀 정보로 보이는 내용이 있었습니다({kinds})",
        (K::SecretDetected, L::PtBr) => "{app}: um prompt continha um possível segredo ({kinds})",

        (K::TeamBundleUpdate, L::En) => "Team \"{service}\" published bundle version {to}",
        (K::TeamBundleUpdate, L::Zh) => "团队「{service}」发布了配置包版本 {to}",
        (K::TeamBundleUpdate, L::Ja) => "チーム「{service}」がバンドルのバージョン {to} を公開しました",
        (K::TeamBundleUpdate, L::De) => "Team „{service}“ hat Bundle-Version {to} veröffentlicht",
        (K::TeamBundleUpdate, L::Fr) => "L'équipe « {service} » a publié la version {to} du bundle",
        (K::TeamBundleUpdate, L::Es) => "El equipo «{service}» publicó la versión {to} del paquete",
        (K::TeamBundleUpdate, L::Ko) => "팀 \"{service}\"이(가) 번들 버전 {to}을(를) 게시했습니다",
        (K::TeamBundleUpdate, L::PtBr) => "A equipe \"{service}\" publicou a versão {to} do pacote",

        (K::TeamBundleInvalid, L::En) => "Team \"{service}\" bundle failed the signature check: {error}",
        (K::TeamBundleInvalid, L::Zh) => "团队「{service}」的配置包未通过签名校验：{error}",
        (K::TeamBundleInvalid, L::Ja) => "チーム「{service}」のバンドルが署名の検証に失敗しました: {error}",
        (K::TeamBundleInvalid, L::De) => "Bundle von Team „{service}“ hat die Signaturprüfung nicht bestanden: {error}",
        (K::TeamBundleInvalid, L::Fr) => "Le bundle de l'équipe « {service} » a échoué à la vérification de signature : {error}",
        (K::TeamBundleInvalid, L::Es) => "El paquete del equipo «{service}» no superó la verificación de firma: {error}",
        (K::TeamBundleInvalid, L::Ko) => "팀 \"{service}\" 번들의 서명 확인에 실패했습니다: {error}",
        (K::TeamBundleInvalid, L::PtBr) => "O pacote da equipe \"{service}\" falhou na verificação de assinatura: {error}",
        (K::RemoteAction, L::En) => "Remote dashboard: {client} ran {action}",
        (K::RemoteAction, L::Zh) => "远程面板：{client} 执行了 {action}",
        (K::RemoteAction, L::Ja) => "リモートダッシュボード: {client} が {action} を実行しました",
        (K::RemoteAction, L::De) => "Remote-Dashboard: {client} hat {action} ausgeführt",
        (K::RemoteAction, L::Fr) => "Tableau de bord distant : {client} a exécuté {action}",
        (K::RemoteAction, L::Es) => "Panel remoto: {client} ejecutó {action}",
        (K::RemoteAction, L::Ko) => "원격 대시보드: {client}이(가) {action}을(를) 실행했습니다",
        (K::RemoteAction, L::PtBr) => "Painel remoto: {client} executou {action}",
    }
}

/// Fills `{name}` placeholders in one pass; unknown names stay as written.
fn fill(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                match vars.iter().find(|(k, _)| *k == name) {
                    Some((_, value)) => out.push_str(value),
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn field(payload: &Value, key: &str) -> String {
    match payload.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// Text of the webhook test message (OB-10).
pub(crate) fn webhook_test_message(lang: &str) -> &'static str {
    match NotifyLang::from_code(lang) {
        NotifyLang::En => "Test message from CC Switch: the webhook works.",
        NotifyLang::Zh => "来自 CC Switch 的测试消息：Webhook 工作正常。",
        NotifyLang::Ja => "CC Switch からのテストメッセージ: Webhook は正常に動作しています。",
        NotifyLang::De => "Testnachricht von CC Switch: Der Webhook funktioniert.",
        NotifyLang::Fr => "Message de test de CC Switch : le webhook fonctionne.",
        NotifyLang::Es => "Mensaje de prueba de CC Switch: el webhook funciona.",
        NotifyLang::Ko => "CC Switch 테스트 메시지: 웹훅이 정상적으로 작동합니다.",
        NotifyLang::PtBr => "Mensagem de teste do CC Switch: o webhook funciona.",
    }
}

/// Builds the notification body for an activity event.
pub(crate) fn notification_body(
    lang: &str,
    kind: ActivityKind,
    app: Option<&str>,
    payload: &Value,
) -> String {
    let provider = {
        let name = field(payload, "providerName");
        if name.is_empty() {
            field(payload, "providerId")
        } else {
            name
        }
    };
    let weekly = field(payload, "frequency") == "weekly";
    let template = template(NotifyLang::from_code(lang), kind, weekly);
    let vars = [
        ("app", app.unwrap_or("").to_string()),
        ("provider", provider),
        ("service", field(payload, "service")),
        ("error", field(payload, "error")),
        ("from", field(payload, "from")),
        ("to", field(payload, "to")),
        ("name", field(payload, "budgetName")),
        ("pct", field(payload, "threshold")),
        ("spent", field(payload, "spentUsd")),
        ("amount", field(payload, "amountUsd")),
        ("cost", field(payload, "totalCostUsd")),
        ("model", field(payload, "topModel")),
        (
            "n",
            match kind {
                ActivityKind::KeyRotated => field(payload, "providers"),
                ActivityKind::SkillUpdatesAvailable => field(payload, "count"),
                _ => field(payload, "changes"),
            },
        ),
        ("metric", field(payload, "metric")),
        ("skills", field(payload, "skills")),
        ("kinds", field(payload, "kinds")),
        ("client", field(payload, "client")),
        ("action", field(payload, "action")),
    ];
    let refs: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
    fill(template, &refs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn language_codes_map_to_notification_languages() {
        assert_eq!(NotifyLang::from_code("pt-BR"), NotifyLang::PtBr);
        assert_eq!(NotifyLang::from_code("zh-TW"), NotifyLang::Zh);
        assert_eq!(NotifyLang::from_code("ko"), NotifyLang::Ko);
        assert_eq!(NotifyLang::from_code("fr_CA"), NotifyLang::Fr);
        assert_eq!(NotifyLang::from_code("it"), NotifyLang::En);
    }

    #[test]
    fn every_template_is_filled_completely() {
        let payload = json!({
            "providerName": "Backup", "service": "S3", "error": "x", "from": 15, "to": 16,
            "budgetName": "Team", "threshold": 80, "spentUsd": "8.00", "amountUsd": "10.00",
            "totalCostUsd": "1.23", "topModel": "m", "changes": 2, "providers": 3, "metric": "cost",
            "count": 2, "skills": "a, b", "kinds": "api_key", "client": "phone", "action": "pause",
        });
        for lang in NotifyLang::ALL {
            for kind in ActivityKind::ALL {
                for weekly in [false, true] {
                    let t = template(lang, kind, weekly);
                    let names: Vec<&str> = t
                        .split('{')
                        .skip(1)
                        .filter_map(|s| s.split('}').next())
                        .collect();
                    for name in names {
                        assert!(
                            [
                                "app", "provider", "service", "error", "from", "to", "name", "pct",
                                "spent", "amount", "cost", "model", "n", "metric", "skills",
                                "kinds", "client", "action"
                            ]
                            .contains(&name),
                            "{lang:?}/{kind:?}: unknown placeholder {name}"
                        );
                    }
                }
                let code = match lang {
                    NotifyLang::PtBr => "pt-BR".to_string(),
                    other => format!("{other:?}").to_lowercase(),
                };
                let body = notification_body(&code, kind, Some("claude"), &payload);
                assert!(!body.contains('{'), "{lang:?}/{kind:?}: {body}");
            }
        }
    }

    #[test]
    fn values_are_not_expanded_twice() {
        let payload = json!({"service": "S3", "error": "bad {service}"});
        let body = notification_body("fr", ActivityKind::SyncFailed, None, &payload);
        assert_eq!(body, "Échec de la synchronisation S3 : bad {service}");
    }
}
