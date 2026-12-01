# CC Switch Benutzerhandbuch

> Der All-in-One-Assistent für Claude Code / Claude Desktop / Codex / Gemini CLI / OpenCode / OpenClaw / Hermes

## Inhaltsverzeichnis

```
CC Switch Benutzerhandbuch
│
├── 1. Erste Schritte
│   ├── 1.1 Einführung
│   ├── 1.2 Installationsanleitung
│   ├── 1.3 Überblick über die Oberfläche
│   ├── 1.4 Schnellstart
│   └── 1.5 Personalisierung
│
├── 2. Anbieterverwaltung
│   ├── 2.1 Anbieter hinzufügen
│   ├── 2.2 Anbieter wechseln
│   ├── 2.3 Anbieter bearbeiten
│   ├── 2.4 Sortieren & Duplizieren
│   ├── 2.5 Nutzungsabfrage
│   ├── 2.6 Claude Desktop
│   ├── 2.7 Grok Build
│   └── 2.9 Weitere Apps und Plugins
│
├── 3. Erweiterungen
│   ├── 3.1 MCP-Server-Verwaltung
│   ├── 3.2 Prompts-Verwaltung
│   ├── 3.3 Skills-Verwaltung
│   ├── 3.4 Sitzungsmanager
│   ├── 3.5 Workspace & Memory
│   ├── 3.6 Projekte
│   └── 3.7 Projekte teilen & nach Verzeichnis aktivieren
│
├── 4. Proxy & Hochverfügbarkeit
│   ├── 4.1 Proxy-Dienst
│   ├── 4.2 App-Übernahme
│   ├── 4.3 Failover
│   ├── 4.4 Nutzungsstatistiken
│   └── 4.5 Modelltest
│
├── 5. FAQ
│   ├── 5.1 Konfigurationsdateien
│   ├── 5.2 FAQ
│   ├── 5.3 Deep-Link-Protokoll
│   ├── 5.4 Konflikte mit Umgebungsvariablen
│   └── 5.5 Fehlercodes
│
└── 6. Sicherheit, Synchronisierung & Updates
    ├── 6.1 Sichere Speicherung (Schlüsselbund)
    ├── 6.2 Verschlüsselte Synchronisierung
    ├── 6.3 Papierkorb & Rückgängig
    ├── 6.4 Aktivitätszentrum
    ├── 6.5 Update-Kanäle
    └── 6.6 Remote-Katalog für Voreinstellungen
```

## Dateiliste

### 1. Erste Schritte

| Datei | Beschreibung |
|------|-------------|
| [1.1-introduction.md](./1-getting-started/1.1-introduction.md) | Einführung, Kernfunktionen, unterstützte Plattformen |
| [1.2-installation.md](./1-getting-started/1.2-installation.md) | Installationsanleitung für Windows/macOS/Linux |
| [1.3-interface.md](./1-getting-started/1.3-interface.md) | Oberflächenlayout, Navigationsleiste, Anbieterkarten |
| [1.4-quickstart.md](./1-getting-started/1.4-quickstart.md) | Schnellstart-Tutorial in 5 Minuten |
| [1.5-settings.md](./1-getting-started/1.5-settings.md) | Sprache, Design, Verzeichnisse, Cloud-Synchronisierung |

### 2. Anbieterverwaltung

| Datei | Beschreibung |
|------|-------------|
| [2.1-add.md](./2-providers/2.1-add.md) | Voreinstellungen verwenden, benutzerdefinierte Konfiguration, universelle Anbieter |
| [2.2-switch.md](./2-providers/2.2-switch.md) | Wechsel in der Hauptoberfläche, Wechsel über das Tray, Aktivierungsmethoden |
| [2.3-edit.md](./2-providers/2.3-edit.md) | Konfiguration bearbeiten, API-Key ändern, Backfill-Mechanismus |
| [2.4-sort-duplicate.md](./2-providers/2.4-sort-duplicate.md) | Per Drag-and-drop sortieren, Anbieter duplizieren, löschen |
| [2.5-usage-query.md](./2-providers/2.5-usage-query.md) | Nutzungsabfrage, Restguthaben, Anzeige mehrerer Tarife |
| [2.6-claude-desktop.md](./2-providers/2.6-claude-desktop.md) | Claude-Desktop-Drittanbieter, Direktmodus und Modell-Mapping |
| [2.7-grok-build.md](./2-providers/2.7-grok-build.md) | Grok-Build-Anbieter, MCP, Proxy und Sitzungen |
| [2.9-more-apps.md](./2-providers/2.9-more-apps.md) | Qwen Code, Crush, Goose, Aider und deklarative Plugins |

### 3. Erweiterungen

| Datei | Beschreibung |
|------|-------------|
| [3.1-mcp.md](./3-extensions/3.1-mcp.md) | MCP-Protokoll, Server hinzufügen, App-Zuordnung |
| [3.2-prompts.md](./3-extensions/3.2-prompts.md) | Voreinstellungen erstellen, aktivieren/wechseln, intelligenter Backfill |
| [3.3-skills.md](./3-extensions/3.3-skills.md) | Skills entdecken, installieren/deinstallieren, Repository-Verwaltung |
| [3.4-sessions.md](./3-extensions/3.4-sessions.md) | Sitzungsmanager: Sitzungen durchsuchen, suchen, fortsetzen, löschen |
| [3.5-workspace.md](./3-extensions/3.5-workspace.md) | Workspace-Dateien und tägliches Memory (OpenClaw) |
| [3.6-projects.md](./3-extensions/3.6-projects.md) | Projekte: Anbieter / MCP / Skills / Memory-Snapshots wechseln |
| [3.7-project-sharing.md](./3-extensions/3.7-project-sharing.md) | Projekte als JSON teilen, `.cc-switch.toml` und Shell-Hooks zur Aktivierung pro Verzeichnis |

### 4. Proxy & Hochverfügbarkeit

| Datei | Beschreibung |
|------|-------------|
| [4.1-service.md](./4-proxy/4.1-service.md) | Proxy starten, Konfiguration, Betriebsstatus |
| [4.2-routing.md](./4-proxy/4.2-routing.md) | App-Routing, Konfigurationsänderungen, Statusanzeigen |
| [4.3-failover.md](./4-proxy/4.3-failover.md) | Failover-Warteschlange, Schutzschalter, Gesundheitsstatus |
| [4.4-usage.md](./4-proxy/4.4-usage.md) | Nutzungsstatistiken, Trenddiagramme, Preiskonfiguration |
| [4.5-model-test.md](./4-proxy/4.5-model-test.md) | Modelltest, Health-Check, Latenztest |

### 5. FAQ

| Datei | Beschreibung |
|------|-------------|
| [5.1-config-files.md](./5-faq/5.1-config-files.md) | CC-Switch-Speicherung, Formate der CLI-Konfigurationsdateien |
| [5.2-questions.md](./5-faq/5.2-questions.md) | Häufig gestellte Fragen |
| [5.3-deeplink.md](./5-faq/5.3-deeplink.md) | Deep-Link-Protokoll, Erzeugung und Verwendung |
| [5.4-env-conflict.md](./5-faq/5.4-env-conflict.md) | Erkennung und Behebung von Konflikten mit Umgebungsvariablen |
| [5.5-errors.md](./5-faq/5.5-errors.md) | Wenn etwas fehlschlägt: Fehlercodes und was zu tun ist |

### 6. Sicherheit, Synchronisierung & Updates

| Datei | Beschreibung |
|------|-------------|
| [6.1-secure-storage.md](./6-security-sync/6.1-secure-storage.md) | Geheimnisse im Schlüsselbund des Systems, Export mit/ohne Schlüssel, Downgrade-Schritte |
| [6.2-encrypted-sync.md](./6-security-sync/6.2-encrypted-sync.md) | Ende-zu-Ende-verschlüsselte WebDAV/S3-Synchronisierung mit Passphrase |
| [6.3-trash.md](./6-security-sync/6.3-trash.md) | Löschen rückgängig machen, gelöschte Anbieter und MCP-Server wiederherstellen |
| [6.4-activity.md](./6-security-sync/6.4-activity.md) | Aktivitätszentrum und Systembenachrichtigungen pro Typ |
| [6.5-updates.md](./6-security-sync/6.5-updates.md) | Update-Kanäle Stabil/Beta und lokalisierte Versionshinweise |
| [6.6-catalog.md](./6-security-sync/6.6-catalog.md) | Signierter Remote-Katalog für Voreinstellungen und Preise, Abschaltung |

### 7. Automatisierung

| Datei | Beschreibung |
|------|------|
| [7.1-cli.md](../en/7-automation/7.1-cli.md) | `cc-switch-cli`, Vervollständigung, Projekt-Hook ohne Dialog, lokale API (Englisch) |
| [7.2-launchers.md](./7-automation/7.2-launchers.md) | Raycast-, Alfred- und PowerToys-Befehle: Installation |

## Schnellzugriff

- **Neue Benutzer**: Beginnen Sie mit [1.1 Einführung](./1-getting-started/1.1-introduction.md)
- **Installationsprobleme**: Siehe [1.2 Installationsanleitung](./1-getting-started/1.2-installation.md)
- **Anbieter konfigurieren**: Siehe [2.1 Anbieter hinzufügen](./2-providers/2.1-add.md)
- **Claude Desktop verwenden**: Siehe [2.6 Claude Desktop](./2-providers/2.6-claude-desktop.md)
- **Proxy verwenden**: Siehe [4.1 Proxy-Dienst](./4-proxy/4.1-service.md)
- **Probleme?** Siehe [5.2 FAQ](./5-faq/5.2-questions.md)
- **Schlüssel schützen**: Siehe [6.1 Sichere Speicherung](./6-security-sync/6.1-secure-storage.md)
- **Ein Fehlercode wird angezeigt**: Siehe [5.5 Fehlercodes](./5-faq/5.5-errors.md)

## Versionsinformationen

- Dokumentationsversion: v3.16.0
- Zuletzt aktualisiert: 2026-05-29
- Gilt für CC Switch v3.16.0+

### Highlights von v3.16.0

- **Codex-Chat-Completions-Routing**: Leiten Sie reine Chat-Anbieter wie DeepSeek, Kimi, GLM und MiniMax über Codex. Siehe [2.1 Anbieter hinzufügen](./2-providers/2.1-add.md)
- **Verwalteter Lebenszyklus der CLI-Tools**: Installieren, aktualisieren, alle aktualisieren und diagnostizieren Sie Claude / Codex / Gemini / OpenCode / OpenClaw / Hermes unter Einstellungen / Über. Siehe [1.5 Personalisierung](./1-getting-started/1.5-settings.md)
- **Aktualisierung von Anbietern und Modellen**: neue Partner-Voreinstellungen, aktualisierte Standardmodelle und Preise, Claude-Opus-4.8-Standards und GPT-5.5-Standards, wo zutreffend
- **Badges für Routing-Unterstützung**: Die Anbieterkarten für Claude Code / Codex zeigen an, ob ein Anbieter über das lokale Routing bedient werden kann
- **Live-Modellerkennung für Codex OAuth**: ChatGPT-Codex-Anbieter rufen die verfügbaren Modelle bei Bedarf vom ChatGPT-Backend ab
- **Filtergesteuerter Nutzungs-Hero**: zeigt die cache-normalisierten tatsächlichen Gesamt-Token und die Cache-Trefferquote und aktualisiert sich mit den Filtern für Datum / Anbieter / Modell, siehe [4.4 Nutzungsstatistiken](./4-proxy/4.4-usage.md)
- **Leichtgewichtiger Modus**: Zerstört beim Minimieren ins Tray das Hauptfenster, mit nahezu null Ressourcenverbrauch im Leerlauf. Siehe [1.5 Personalisierung](./1-getting-started/1.5-settings.md)
- **Kontingent- und Guthabenanzeige**: Offizielle Abonnements (Claude/Codex/Gemini/Copilot/Codex OAuth) zeigen Kontingente automatisch an; Token Plan und Guthaben von Drittanbietern nutzen integrierte Vorlagen, die sich mit einem Klick aktivieren lassen, siehe [2.5 Nutzungsabfrage](./2-providers/2.5-usage-query.md)
- **Codex-OAuth-Reverse-Proxy**: Nutzen Sie den Codex-Dienst Ihres ChatGPT-Kontos in Claude Code, siehe [2.1 Anbieter hinzufügen](./2-providers/2.1-add.md)
- **Tray-Untermenüs pro App**: Die Untermenüs für Claude / Codex / Gemini zeigen den aktuellen Anbieter und verfügbare Nutzungsübersichten, siehe [2.2 Anbieter wechseln](./2-providers/2.2-switch.md)
- **Skills-Erkennung & Stapelaktualisierungen**: SHA-256-Update-Erkennung, Stapelaktualisierungen, Suche in der öffentlichen Registry skills.sh, siehe [3.3 Skills-Verwaltung](./3-extensions/3.3-skills.md)
- **Modus „Vollständige URL als Endpunkt“**: Erweiterte Option, die `base_url` als vollständigen Upstream-Endpunkt behandelt, siehe [2.1 Anbieter hinzufügen](./2-providers/2.1-add.md)
- **Stream-Check-Abdeckung für OpenCode / OpenClaw / Hermes**: Der Stream Check deckt Claude / Codex / Gemini / OpenCode / OpenClaw / Hermes ab, siehe [4.5 Modelltest](./4-proxy/4.5-model-test.md)

## Mitwirken

Reichen Sie gern Issues oder PRs ein, um die Dokumentation zu verbessern:

- [GitHub Issues](https://github.com/farion1231/cc-switch/issues)
- [GitHub-Repository](https://github.com/farion1231/cc-switch)
