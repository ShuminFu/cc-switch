// CC Switch web dashboard (MO-03 / MO-04). No inline code: the page runs
// under a strict Content-Security-Policy. All values are written with
// textContent, never as HTML.
"use strict";

const STRINGS = {
  en: {
    today: "Today", cost: "Cost", requests: "Requests", tokens: "Tokens",
    successRate: "Success", proxy: "Proxy", pause: "Pause", resume: "Resume",
    budgets: "Budgets", providers: "Providers", alerts: "Alerts",
    acknowledge: "Mark all read", recentRequests: "Recent requests",
    time: "Time", provider: "Provider", model: "Model", status: "Status",
    latency: "Latency", client: "Client", logout: "Sign out",
    running: "Running on port {port}", paused: "Paused", stopped: "Stopped",
    current: "current", use: "Use", none: "Nothing yet",
    unread: "{n} unread", confirmSwitch: "Switch {app} to {name}?",
    failed: "Request failed: {msg}",
  },
  zh: {
    today: "今日", cost: "费用", requests: "请求", tokens: "Token",
    successRate: "成功率", proxy: "代理", pause: "暂停", resume: "恢复",
    budgets: "预算", providers: "供应商", alerts: "提醒",
    acknowledge: "全部标为已读", recentRequests: "最近请求",
    time: "时间", provider: "供应商", model: "模型", status: "状态",
    latency: "延迟", client: "客户端", logout: "退出",
    running: "运行中，端口 {port}", paused: "已暂停", stopped: "已停止",
    current: "当前", use: "使用", none: "暂无",
    unread: "{n} 条未读", confirmSwitch: "将 {app} 切换到 {name}？",
    failed: "请求失败：{msg}",
  },
  "zh-TW": {
    today: "今日", cost: "費用", requests: "請求", tokens: "Token",
    successRate: "成功率", proxy: "代理", pause: "暫停", resume: "恢復",
    budgets: "預算", providers: "供應商", alerts: "提醒",
    acknowledge: "全部標為已讀", recentRequests: "最近請求",
    time: "時間", provider: "供應商", model: "模型", status: "狀態",
    latency: "延遲", client: "用戶端", logout: "登出",
    running: "執行中，連接埠 {port}", paused: "已暫停", stopped: "已停止",
    current: "目前", use: "使用", none: "暫無",
    unread: "{n} 則未讀", confirmSwitch: "將 {app} 切換到 {name}？",
    failed: "請求失敗：{msg}",
  },
  ja: {
    today: "今日", cost: "費用", requests: "リクエスト", tokens: "トークン",
    successRate: "成功率", proxy: "プロキシ", pause: "一時停止", resume: "再開",
    budgets: "予算", providers: "プロバイダー", alerts: "通知",
    acknowledge: "すべて既読にする", recentRequests: "最近のリクエスト",
    time: "時刻", provider: "プロバイダー", model: "モデル", status: "状態",
    latency: "レイテンシ", client: "クライアント", logout: "ログアウト",
    running: "ポート {port} で稼働中", paused: "一時停止中", stopped: "停止中",
    current: "使用中", use: "使用", none: "まだありません",
    unread: "未読 {n} 件", confirmSwitch: "{app} を {name} に切り替えますか？",
    failed: "リクエストに失敗しました: {msg}",
  },
  de: {
    today: "Heute", cost: "Kosten", requests: "Anfragen", tokens: "Tokens",
    successRate: "Erfolg", proxy: "Proxy", pause: "Pausieren", resume: "Fortsetzen",
    budgets: "Budgets", providers: "Anbieter", alerts: "Hinweise",
    acknowledge: "Alle als gelesen markieren", recentRequests: "Letzte Anfragen",
    time: "Zeit", provider: "Anbieter", model: "Modell", status: "Status",
    latency: "Latenz", client: "Client", logout: "Abmelden",
    running: "Läuft auf Port {port}", paused: "Pausiert", stopped: "Gestoppt",
    current: "aktiv", use: "Verwenden", none: "Noch nichts",
    unread: "{n} ungelesen", confirmSwitch: "{app} auf {name} umschalten?",
    failed: "Anfrage fehlgeschlagen: {msg}",
  },
  fr: {
    today: "Aujourd’hui", cost: "Coût", requests: "Requêtes", tokens: "Jetons",
    successRate: "Succès", proxy: "Proxy", pause: "Mettre en pause", resume: "Reprendre",
    budgets: "Budgets", providers: "Fournisseurs", alerts: "Alertes",
    acknowledge: "Tout marquer comme lu", recentRequests: "Requêtes récentes",
    time: "Heure", provider: "Fournisseur", model: "Modèle", status: "Statut",
    latency: "Latence", client: "Client", logout: "Se déconnecter",
    running: "Actif sur le port {port}", paused: "En pause", stopped: "Arrêté",
    current: "actuel", use: "Utiliser", none: "Rien pour l’instant",
    unread: "{n} non lues", confirmSwitch: "Basculer {app} vers {name} ?",
    failed: "Échec de la requête : {msg}",
  },
  es: {
    today: "Hoy", cost: "Coste", requests: "Solicitudes", tokens: "Tokens",
    successRate: "Éxito", proxy: "Proxy", pause: "Pausar", resume: "Reanudar",
    budgets: "Presupuestos", providers: "Proveedores", alerts: "Alertas",
    acknowledge: "Marcar todo como leído", recentRequests: "Solicitudes recientes",
    time: "Hora", provider: "Proveedor", model: "Modelo", status: "Estado",
    latency: "Latencia", client: "Cliente", logout: "Cerrar sesión",
    running: "En marcha en el puerto {port}", paused: "En pausa", stopped: "Detenido",
    current: "actual", use: "Usar", none: "Nada todavía",
    unread: "{n} sin leer", confirmSwitch: "¿Cambiar {app} a {name}?",
    failed: "La solicitud falló: {msg}",
  },
  ko: {
    today: "오늘", cost: "비용", requests: "요청", tokens: "토큰",
    successRate: "성공률", proxy: "프록시", pause: "일시 중지", resume: "재개",
    budgets: "예산", providers: "공급자", alerts: "알림",
    acknowledge: "모두 읽음으로 표시", recentRequests: "최근 요청",
    time: "시간", provider: "공급자", model: "모델", status: "상태",
    latency: "지연 시간", client: "클라이언트", logout: "로그아웃",
    running: "포트 {port}에서 실행 중", paused: "일시 중지됨", stopped: "중지됨",
    current: "현재", use: "사용", none: "아직 없음",
    unread: "읽지 않음 {n}개", confirmSwitch: "{app}을(를) {name}(으)로 전환할까요?",
    failed: "요청 실패: {msg}",
  },
  "pt-BR": {
    today: "Hoje", cost: "Custo", requests: "Requisições", tokens: "Tokens",
    successRate: "Sucesso", proxy: "Proxy", pause: "Pausar", resume: "Retomar",
    budgets: "Orçamentos", providers: "Provedores", alerts: "Alertas",
    acknowledge: "Marcar tudo como lido", recentRequests: "Requisições recentes",
    time: "Hora", provider: "Provedor", model: "Modelo", status: "Status",
    latency: "Latência", client: "Cliente", logout: "Sair",
    running: "Em execução na porta {port}", paused: "Pausado", stopped: "Parado",
    current: "atual", use: "Usar", none: "Nada ainda",
    unread: "{n} não lidas", confirmSwitch: "Mudar {app} para {name}?",
    failed: "A requisição falhou: {msg}",
  },
};

function pickLang() {
  for (const code of navigator.languages || [navigator.language || "en"]) {
    if (STRINGS[code]) return code;
    if (/^zh-(TW|HK|Hant)/i.test(code)) return "zh-TW";
    if (/^pt/i.test(code)) return "pt-BR";
    const primary = code.split("-")[0];
    if (STRINGS[primary]) return primary;
  }
  return "en";
}

const LANG = pickLang();

function t(key, vars) {
  const text = (STRINGS[LANG] && STRINGS[LANG][key]) || STRINGS.en[key] || key;
  return text.replace(/\{(\w+)\}/g, (_, name) =>
    vars && name in vars ? String(vars[name]) : "",
  );
}

let csrf = "";

async function api(path, options) {
  const opts = Object.assign({ credentials: "same-origin", headers: {} }, options);
  if (opts.method && opts.method !== "GET") {
    opts.headers["content-type"] = "application/json";
    opts.headers["x-ccs-csrf"] = csrf;
  }
  const resp = await fetch(path, opts);
  if (resp.status === 401) {
    location.replace("/ui/login");
    throw new Error("unauthorized");
  }
  const body = resp.status === 204 ? null : await resp.json().catch(() => null);
  if (!resp.ok) {
    const msg = body && body.error && body.error.message;
    throw new Error(msg || String(resp.status));
  }
  return body;
}

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = String(text);
  return node;
}

function showError(err) {
  const box = document.getElementById("error");
  if (!err) {
    box.hidden = true;
    return;
  }
  box.textContent = t("failed", { msg: err.message || String(err) });
  box.hidden = false;
}

const fmtUsd = (v) => "$" + Number(v || 0).toFixed(Number(v) < 1 ? 4 : 2);
const fmtNum = (v) => Number(v || 0).toLocaleString(LANG);

function renderSummary(s) {
  document.getElementById("today-cost").textContent = fmtUsd(s.today.costUsd);
  document.getElementById("today-requests").textContent = fmtNum(s.today.requests);
  document.getElementById("today-tokens").textContent = fmtNum(
    s.today.inputTokens + s.today.outputTokens,
  );
  document.getElementById("today-success").textContent =
    Math.round(Number(s.today.successRate || 0)) + "%";
  const state = document.getElementById("proxy-state");
  state.textContent = !s.proxy.running
    ? t("stopped")
    : s.proxy.paused
      ? t("paused")
      : t("running", { port: s.proxy.port });
  document.getElementById("pause").hidden = !s.proxy.running || s.proxy.paused;
  document.getElementById("resume").hidden = !s.proxy.paused;
  document.getElementById("client").textContent = s.client.name;
  const control = s.client.scopes.includes("control");
  for (const node of document.querySelectorAll(".control")) node.hidden = !control;
  document.body.classList.toggle("can-control", control);
}

function renderBudgets(list) {
  const root = document.getElementById("budgets");
  root.replaceChildren();
  if (!list.length) root.append(el("li", "muted", t("none")));
  for (const b of list) {
    const li = el("li", b.exceeded ? "exceeded" : "");
    li.append(el("span", "name", b.name));
    const bar = el("progress");
    bar.max = 100;
    bar.value = Math.min(100, Number(b.percent || 0));
    li.append(bar);
    li.append(el("span", "num", fmtUsd(b.spentUsd) + " / " + fmtUsd(b.amountUsd)));
    root.append(li);
  }
}

function renderProviders(apps) {
  const root = document.getElementById("providers");
  root.replaceChildren();
  for (const app of apps) {
    if (!app.providers.length) continue;
    root.append(el("h3", "", app.app));
    const ul = el("ul", "list");
    for (const p of app.providers) {
      const li = el("li");
      const dot = el("span", "dot " + healthClass(p));
      dot.setAttribute("aria-hidden", "true");
      li.append(dot, el("span", "name", p.name));
      if (p.current) li.append(el("span", "badge", t("current")));
      else {
        const btn = el("button", "use", t("use"));
        btn.type = "button";
        btn.addEventListener("click", () => switchProvider(app.app, p));
        li.append(btn);
      }
      ul.append(li);
    }
    root.append(ul);
  }
}

function healthClass(p) {
  if (p.breaker === "open") return "bad";
  if (p.breaker === "halfopen" || p.healthy === false) return "warn";
  return p.healthy === true || p.breaker === "closed" ? "ok" : "unknown";
}

function renderAlerts(data) {
  const root = document.getElementById("alerts");
  root.replaceChildren();
  document.getElementById("h-alerts").textContent =
    t("alerts") + (data.unread ? " · " + t("unread", { n: data.unread }) : "");
  if (!data.items.length) root.append(el("li", "muted", t("none")));
  for (const a of data.items.slice(0, 10)) {
    const li = el("li", a.read ? "read" : "unread");
    li.append(el("span", "num", new Date(a.createdAt).toLocaleString(LANG)));
    const name = a.details.providerName || a.details.budgetName || a.details.name;
    li.append(el("span", "name", [a.app, a.kind, name].filter(Boolean).join(" · ")));
    root.append(li);
  }
}

function renderRequests(rows) {
  const root = document.getElementById("requests");
  root.replaceChildren();
  for (const r of rows) {
    const tr = el("tr", r.status >= 400 ? "failed" : "");
    tr.append(
      el("td", "num", new Date(r.createdAt * 1000).toLocaleTimeString(LANG)),
      el("td", "", r.providerName || r.providerId),
      el("td", "", r.model),
      el("td", "num", r.status),
      el("td", "num", r.latencyMs + " ms"),
      el("td", "num", fmtUsd(r.costUsd)),
      el("td", "", r.client || "–"),
    );
    root.append(tr);
  }
}

async function refresh() {
  try {
    const [summary, budgets, providers, alerts, requests] = await Promise.all([
      api("/ui/api/summary"),
      api("/ui/api/budgets"),
      api("/ui/api/providers"),
      api("/ui/api/alerts"),
      api("/ui/api/requests?limit=30"),
    ]);
    renderSummary(summary);
    renderBudgets(budgets);
    renderProviders(providers);
    renderAlerts(alerts);
    renderRequests(requests);
    showError(null);
  } catch (err) {
    if (err.message !== "unauthorized") showError(err);
  }
}

async function act(path, body) {
  try {
    await api(path, { method: "POST", body: JSON.stringify(body || {}) });
    await refresh();
  } catch (err) {
    showError(err);
  }
}

function switchProvider(app, provider) {
  if (!confirm(t("confirmSwitch", { app, name: provider.name }))) return;
  act("/ui/api/actions/switch-provider", { app, provider: provider.id });
}

async function init() {
  document.documentElement.lang = LANG;
  for (const node of document.querySelectorAll("[data-i18n]")) {
    node.textContent = t(node.getAttribute("data-i18n"));
  }
  try {
    const session = await api("/ui/api/session");
    csrf = session.csrf;
  } catch (err) {
    return;
  }
  document.getElementById("pause").addEventListener("click", () =>
    act("/ui/api/actions/pause"),
  );
  document.getElementById("resume").addEventListener("click", () =>
    act("/ui/api/actions/resume"),
  );
  document.getElementById("ack").addEventListener("click", () =>
    act("/ui/api/actions/ack-alerts"),
  );
  document.getElementById("logout").addEventListener("click", async () => {
    await fetch("/ui/api/session", { method: "DELETE", credentials: "same-origin" });
    location.replace("/ui/login");
  });
  await refresh();
  setInterval(() => {
    if (!document.hidden) refresh();
  }, 10000);
}

document.addEventListener("DOMContentLoaded", init);
