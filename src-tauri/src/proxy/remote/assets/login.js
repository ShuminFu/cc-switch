// Dashboard sign-in (MO-06). A paired phone opens /ui/login#key=ccsk_…:
// the fragment never leaves the device; the key is posted once and kept in
// an HttpOnly cookie, then the fragment is removed from the address bar.
"use strict";

const TEXT = {
  en: ["Client key", "Open dashboard", "Invalid or revoked key"],
  zh: ["客户端密钥", "打开面板", "密钥无效或已撤销"],
  "zh-TW": ["用戶端金鑰", "開啟面板", "金鑰無效或已撤銷"],
  ja: ["クライアントキー", "ダッシュボードを開く", "キーが無効か失効しています"],
  de: ["Client-Schlüssel", "Dashboard öffnen", "Ungültiger oder widerrufener Schlüssel"],
  fr: ["Clé client", "Ouvrir le tableau de bord", "Clé invalide ou révoquée"],
  es: ["Clave de cliente", "Abrir el panel", "Clave no válida o revocada"],
  ko: ["클라이언트 키", "대시보드 열기", "키가 잘못되었거나 취소되었습니다"],
  "pt-BR": ["Chave do cliente", "Abrir painel", "Chave inválida ou revogada"],
};

function lang() {
  for (const code of navigator.languages || [navigator.language || "en"]) {
    if (TEXT[code]) return code;
    if (/^zh-(TW|HK|Hant)/i.test(code)) return "zh-TW";
    if (/^pt/i.test(code)) return "pt-BR";
    const primary = code.split("-")[0];
    if (TEXT[primary]) return primary;
  }
  return "en";
}

async function signIn(key) {
  const error = document.getElementById("error");
  error.hidden = true;
  const resp = await fetch("/ui/api/session", {
    method: "POST",
    credentials: "same-origin",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ key }),
  });
  if (resp.ok) {
    location.replace("/ui/");
    return;
  }
  const body = await resp.json().catch(() => null);
  error.textContent =
    (resp.status === 401 && TEXT[lang()][2]) ||
    (body && body.error && body.error.message) ||
    String(resp.status);
  error.hidden = false;
}

document.addEventListener("DOMContentLoaded", () => {
  const [label, submit] = TEXT[lang()];
  document.documentElement.lang = lang();
  document.getElementById("label").textContent = label;
  document.getElementById("submit").textContent = submit;
  const form = document.getElementById("form");
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    signIn(document.getElementById("key").value.trim());
  });
  const params = new URLSearchParams(location.hash.slice(1));
  const key = params.get("key");
  if (key) {
    history.replaceState(null, "", location.pathname);
    signIn(key);
  }
});
