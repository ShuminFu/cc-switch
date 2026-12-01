//! Tray menu texts (i18n). The tray is built in Rust, so its strings live
//! here rather than in the frontend locale files; every language the app
//! offers has a full set (UX-09 / UX-14).

/// 托盘菜单文本（国际化）
#[derive(Clone, Copy)]
pub struct TrayTexts {
    pub show_main: &'static str,
    pub open_website: &'static str,
    pub no_providers_label: &'static str,
    pub lightweight_mode: &'static str,
    pub quit: &'static str,
    pub _auto_label: &'static str,
    pub projects_label: &'static str,
    pub no_project_label: &'static str,
    /// CO-01: "Budget left" prefix (followed by `$remaining / $amount`).
    pub budget_left: &'static str,
    pub budget_daily: &'static str,
    pub budget_monthly: &'static str,
    /// OB-02: weekly period label.
    pub budget_weekly: &'static str,
    /// OB-02: rolling window label; `{h}` is replaced by the hours.
    pub budget_rolling: &'static str,
    /// UX-09: "Project: <name>" prefix of the current-project line.
    pub current_project: &'static str,
    /// UX-09: proxy line; `{addr}` is replaced by `host:port`.
    pub proxy_running: &'static str,
    pub proxy_stopped: &'static str,
    /// UX-09: "Today: $1.23" prefix.
    pub today_spend: &'static str,
    pub open_inspector: &'static str,
}

/// Languages with tray texts (the app's UI languages).
#[cfg(test)]
pub const TRAY_LANGUAGES: [&str; 9] = ["en", "de", "ja", "zh-TW", "zh", "fr", "es", "ko", "pt-BR"];

/// 将系统区域标识映射为托盘支持的语言码。
///
/// 镜像前端 `i18n/getInitialLanguage` 的判定顺序，确保首次安装
/// （`settings.language` 尚未写入）时托盘语言与界面语言一致：
/// 繁中系统（zh-TW/HK/MO/Hant）→ `zh-TW`，其余 zh → `zh`，日文 → `ja`，
/// 德/法/西/韩/葡 → 对应语言，英文 → `en`，未知区域回退到 `zh`。
pub fn map_locale_to_tray_language(locale: &str) -> &'static str {
    let locale = locale.to_lowercase().replace('_', "-");
    if locale == "zh" {
        "zh"
    } else if locale.starts_with("zh-tw")
        || locale.starts_with("zh-hk")
        || locale.starts_with("zh-mo")
        || locale.starts_with("zh-hant")
    {
        "zh-TW"
    } else if locale.starts_with("zh") {
        "zh"
    } else if locale.starts_with("ja") {
        "ja"
    } else if locale.starts_with("de") {
        "de"
    } else if locale.starts_with("fr") {
        "fr"
    } else if locale.starts_with("es") {
        "es"
    } else if locale.starts_with("ko") {
        "ko"
    } else if locale.starts_with("pt") {
        "pt-BR"
    } else if locale.starts_with("en") {
        "en"
    } else {
        "zh"
    }
}

impl TrayTexts {
    pub fn from_language(language: &str) -> Self {
        match language {
            "en" => Self {
                show_main: "Open main window",
                open_website: "Open Official Website",
                no_providers_label: "(no providers)",
                lightweight_mode: "Lightweight Mode",
                quit: "Quit",
                _auto_label: "Auto (Failover)",
                projects_label: "Projects",
                no_project_label: "No project",
                budget_left: "Budget left",
                budget_daily: "today",
                budget_monthly: "this month",
                budget_weekly: "this week",
                budget_rolling: "last {h} h",
                current_project: "Project",
                proxy_running: "Local routing: on ({addr})",
                proxy_stopped: "Local routing: off",
                today_spend: "Spent today",
                open_inspector: "Open request inspector",
            },
            "de" => Self {
                show_main: "Hauptfenster öffnen",
                open_website: "Offizielle Website öffnen",
                no_providers_label: "(keine Anbieter)",
                lightweight_mode: "Leichtgewichtiger Modus",
                quit: "Beenden",
                _auto_label: "Automatisch (Failover)",
                projects_label: "Projekte",
                no_project_label: "Kein Projekt",
                budget_left: "Verbleibendes Budget",
                budget_daily: "heute",
                budget_monthly: "diesen Monat",
                budget_weekly: "diese Woche",
                budget_rolling: "letzte {h} Std.",
                current_project: "Projekt",
                proxy_running: "Lokales Routing: an ({addr})",
                proxy_stopped: "Lokales Routing: aus",
                today_spend: "Heute ausgegeben",
                open_inspector: "Anfrage-Inspektor öffnen",
            },
            "ja" => Self {
                show_main: "メインウィンドウを開く",
                open_website: "公式サイトを開く",
                no_providers_label: "(プロバイダーなし)",
                lightweight_mode: "軽量モード",
                quit: "終了",
                _auto_label: "自動 (フェイルオーバー)",
                projects_label: "プロジェクト",
                no_project_label: "プロジェクトを使用しない",
                budget_left: "予算残高",
                budget_daily: "今日",
                budget_monthly: "今月",
                budget_weekly: "今週",
                budget_rolling: "直近 {h} 時間",
                current_project: "プロジェクト",
                proxy_running: "ローカルルーティング: オン ({addr})",
                proxy_stopped: "ローカルルーティング: オフ",
                today_spend: "今日の支出",
                open_inspector: "リクエストインスペクターを開く",
            },
            "zh-TW" => Self {
                show_main: "開啟主介面",
                open_website: "開啟官方網站",
                no_providers_label: "(無供應商)",
                lightweight_mode: "輕量模式",
                quit: "退出",
                _auto_label: "自動 (故障轉移)",
                projects_label: "專案",
                no_project_label: "不使用專案",
                budget_left: "剩餘預算",
                budget_daily: "今日",
                budget_monthly: "本月",
                budget_weekly: "本週",
                budget_rolling: "最近 {h} 小時",
                current_project: "目前專案",
                proxy_running: "本機路由：已開啟（{addr}）",
                proxy_stopped: "本機路由：已關閉",
                today_spend: "今日花費",
                open_inspector: "開啟請求檢視器",
            },
            "fr" => Self {
                show_main: "Ouvrir la fenêtre principale",
                open_website: "Ouvrir le site officiel",
                no_providers_label: "(aucun fournisseur)",
                lightweight_mode: "Mode léger",
                quit: "Quitter",
                _auto_label: "Auto (basculement)",
                projects_label: "Projets",
                no_project_label: "Aucun projet",
                budget_left: "Budget restant",
                budget_daily: "aujourd'hui",
                budget_monthly: "ce mois-ci",
                budget_weekly: "cette semaine",
                budget_rolling: "{h} dernières h",
                current_project: "Projet",
                proxy_running: "Routage local : activé ({addr})",
                proxy_stopped: "Routage local : désactivé",
                today_spend: "Dépensé aujourd'hui",
                open_inspector: "Ouvrir l'inspecteur de requêtes",
            },
            "es" => Self {
                show_main: "Abrir ventana principal",
                open_website: "Abrir sitio web oficial",
                no_providers_label: "(sin proveedores)",
                lightweight_mode: "Modo ligero",
                quit: "Salir",
                _auto_label: "Auto (conmutación por error)",
                projects_label: "Proyectos",
                no_project_label: "Sin proyecto",
                budget_left: "Presupuesto restante",
                budget_daily: "hoy",
                budget_monthly: "este mes",
                budget_weekly: "esta semana",
                budget_rolling: "últimas {h} h",
                current_project: "Proyecto",
                proxy_running: "Enrutamiento local: activado ({addr})",
                proxy_stopped: "Enrutamiento local: desactivado",
                today_spend: "Gastado hoy",
                open_inspector: "Abrir inspector de solicitudes",
            },
            "ko" => Self {
                show_main: "메인 창 열기",
                open_website: "공식 웹사이트 열기",
                no_providers_label: "(공급자 없음)",
                lightweight_mode: "경량 모드",
                quit: "종료",
                _auto_label: "자동(장애 조치)",
                projects_label: "프로젝트",
                no_project_label: "프로젝트 없음",
                budget_left: "남은 예산",
                budget_daily: "오늘",
                budget_monthly: "이번 달",
                budget_weekly: "이번 주",
                budget_rolling: "최근 {h}시간",
                current_project: "프로젝트",
                proxy_running: "로컬 라우팅: 켜짐 ({addr})",
                proxy_stopped: "로컬 라우팅: 꺼짐",
                today_spend: "오늘 지출",
                open_inspector: "요청 검사기 열기",
            },
            "pt-BR" => Self {
                show_main: "Abrir janela principal",
                open_website: "Abrir site oficial",
                no_providers_label: "(nenhum provedor)",
                lightweight_mode: "Modo leve",
                quit: "Sair",
                _auto_label: "Auto (failover)",
                projects_label: "Projetos",
                no_project_label: "Sem projeto",
                budget_left: "Orçamento restante",
                budget_daily: "hoje",
                budget_monthly: "este mês",
                budget_weekly: "esta semana",
                budget_rolling: "últimas {h} h",
                current_project: "Projeto",
                proxy_running: "Roteamento local: ligado ({addr})",
                proxy_stopped: "Roteamento local: desligado",
                today_spend: "Gasto hoje",
                open_inspector: "Abrir inspetor de requisições",
            },
            _ => Self {
                show_main: "打开主界面",
                open_website: "打开官方网站",
                no_providers_label: "(无供应商)",
                lightweight_mode: "轻量模式",
                quit: "退出",
                _auto_label: "自动 (故障转移)",
                projects_label: "项目",
                no_project_label: "不使用项目",
                budget_left: "剩余预算",
                budget_daily: "今日",
                budget_monthly: "本月",
                budget_weekly: "本周",
                budget_rolling: "最近 {h} 小时",
                current_project: "当前项目",
                proxy_running: "本地路由：已开启（{addr}）",
                proxy_stopped: "本地路由：已关闭",
                today_spend: "今日花费",
                open_inspector: "打开请求检查器",
            },
        }
    }

    /// The proxy status line.
    pub fn proxy_label(&self, running: Option<(&str, u16)>) -> String {
        match running {
            Some((host, port)) => self
                .proxy_running
                .replace("{addr}", &format!("{host}:{port}")),
            None => self.proxy_stopped.to_string(),
        }
    }

    /// The "spent today" line.
    pub fn spend_label(&self, usd: f64) -> String {
        format!("{}: ${usd:.2}", self.today_spend)
    }

    /// One budget line: `Name: $left / $amount (period)` (CO-01, OB-01/02).
    pub fn budget_label(
        &self,
        status: &crate::services::usage_controls::budget::BudgetStatus,
    ) -> String {
        use crate::services::usage_controls::budget::BudgetPeriod;
        let b = &status.budget;
        let period = match b.period {
            BudgetPeriod::Daily => self.budget_daily.to_string(),
            BudgetPeriod::Weekly => self.budget_weekly.to_string(),
            BudgetPeriod::Monthly => self.budget_monthly.to_string(),
            BudgetPeriod::Rolling => self
                .budget_rolling
                .replace("{h}", &b.rolling_hours.unwrap_or(5).to_string()),
        };
        format!(
            "{}: ${:.2} / ${:.2} ({period})",
            b.name, status.remaining_usd, b.amount_usd
        )
    }

    /// The current-project line.
    pub fn project_label(&self, name: Option<&str>) -> String {
        format!(
            "{}: {}",
            self.current_project,
            name.unwrap_or(self.no_project_label)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_its_own_complete_texts() {
        let en = TrayTexts::from_language("en");
        for lang in TRAY_LANGUAGES {
            let t = TrayTexts::from_language(lang);
            for text in [
                t.show_main,
                t.open_website,
                t.no_providers_label,
                t.lightweight_mode,
                t.quit,
                t.projects_label,
                t.no_project_label,
                t.budget_left,
                t.budget_weekly,
                t.budget_rolling,
                t.current_project,
                t.proxy_running,
                t.proxy_stopped,
                t.today_spend,
                t.open_inspector,
            ] {
                assert!(!text.trim().is_empty(), "{lang}");
            }
            assert!(t.proxy_running.contains("{addr}"), "{lang}");
            assert!(t.budget_rolling.contains("{h}"), "{lang}");
            if lang != "en" {
                assert_ne!(t.open_inspector, en.open_inspector, "{lang} untranslated");
                assert_ne!(t.proxy_stopped, en.proxy_stopped, "{lang} untranslated");
            }
        }
    }

    #[test]
    fn labels_are_formatted() {
        let t = TrayTexts::from_language("en");
        assert_eq!(
            t.proxy_label(Some(("127.0.0.1", 15721))),
            "Local routing: on (127.0.0.1:15721)"
        );
        assert_eq!(t.proxy_label(None), "Local routing: off");
        assert_eq!(t.spend_label(1.234), "Spent today: $1.23");
        assert_eq!(t.project_label(Some("Work")), "Project: Work");
        assert_eq!(t.project_label(None), "Project: No project");

        use crate::services::usage_controls::budget::*;
        let budget: Budget = serde_json::from_value(serde_json::json!({
            "id": "s", "name": "Per session", "scope": "session", "period": "rolling",
            "rollingHours": 5, "amountUsd": 5.0, "action": "block"
        }))
        .unwrap();
        let status = BudgetStatus {
            budget,
            spent_usd: 1.5,
            remaining_usd: 3.5,
            percent: 30.0,
            period_key: "rolling-5h".into(),
            exceeded: false,
            session_id: Some("abc".into()),
        };
        assert_eq!(
            t.budget_label(&status),
            "Per session: $3.50 / $5.00 (last 5 h)"
        );
    }

    #[test]
    fn new_ui_languages_map_from_system_locales() {
        assert_eq!(map_locale_to_tray_language("fr-FR"), "fr");
        assert_eq!(map_locale_to_tray_language("es_ES"), "es");
        assert_eq!(map_locale_to_tray_language("es-419"), "es");
        assert_eq!(map_locale_to_tray_language("ko-KR"), "ko");
        assert_eq!(map_locale_to_tray_language("pt-BR"), "pt-BR");
        assert_eq!(map_locale_to_tray_language("pt"), "pt-BR");
    }
}
