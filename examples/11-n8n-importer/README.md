# 11 — n8n Importer

Konvertiert einen n8n-Workflow-JSON-Export nach Fortress Flow via LLM. Zielgruppe: **n8n-Nutzer, die auf Fortress Flow migrieren wollen**, ohne jede Workflow neu von Hand zu bauen.

## Wie es funktioniert

```
trigger.manual   (Run-Input = n8n-Workflow-JSON)
     ↓
llm.call         (System-Prompt mit vollständigem Fortress-Flow-Katalog
                  + n8n→FF-Mapping-Regeln. JSON-Mode, strukturierte Ausgabe.)
     ↓
transform        (.inputs.convert.content | fromjson)
     ↓
log              ("konvertiert — bitte notes prüfen")
```

Die LLM-Antwort hat die Form:
```json
{
  "converted": true,
  "notes": ["Slack-Node braucht ein 'slack' Credential (Bot-Token)"],
  "workflow": {
    "name": "github-issue-to-slack",
    "nodes": [
      {"id": "webhook_in", "kind": "trigger.webhook", "config": {"token": "<REPLACE_ME_WITH_32_CHAR_SECRET>"}},
      {"id": "fetch_issue", "kind": "http.request", "config": {"method": "GET", "url": "https://api.github.com/repos/…", "credential": "github"}},
      {"id": "notify_slack", "kind": "http.request", "config": {"method": "POST", "url": "https://slack.com/api/chat.postMessage", "body": {…}, "credential": "slack"}}
    ],
    "edges": [
      {"from": "webhook_in", "to": "fetch_issue"},
      {"from": "fetch_issue", "to": "notify_slack"}
    ]
  }
}
```

Das `workflow`-Feld kannst Du direkt als neuen Workflow speichern.

## Setup

1. **Workflow laden**: Inhalt von `workflow.json` in den Fortress-Flow-JSON-Editor pasten, dann „Speichern" oder gleich „Run".
2. **n8n-Workflow exportieren**: In n8n Workflow-Canvas → Menu → „Download" / „Export" → JSON-Datei.
3. **Run-Input füllen**: Den Inhalt der n8n-Export-Datei in das „Run-Input (JSON)"-Feld unterhalb des Run-Buttons einfügen. Als Test-Input-Start kannst Du auch `sample-n8n-input.json` aus diesem Verzeichnis nehmen.
4. **„Run"** drücken.

## Was Du im Graph siehst

- `convert` streamt live während das LLM arbeitet (typisch 5–30 s bei qwen3-coder:30b)
- `extract` pickt das `workflow`-Feld raus
- `summary` loggt eine kurze Erfolgsmeldung

Den fertigen Fortress-Flow-Workflow findest Du im Output von **`extract`** (Graph-View → Klick auf den Node → Config-Card → JSON kopieren, oder im Event-Log nach `node_succeeded` für `extract` suchen).

## Coverage

Die LLM-Conversion deckt sauber ab:
- `webhook`, `scheduleTrigger`, `httpRequest`
- `slack`, `discord`, `telegram`, `email` (jeweils als `http.request` mit Credential)
- `openAi`, `anthropic`, andere LLM-Integrations → `llm.call`
- `set`, `edit-fields` → `transform` (jq)

Manuelle Nacharbeit nötig bei:
- **`code` / `function` Nodes mit JavaScript**: LLM fügt einen `log`-Node mit TODO-Hinweis ein. Du musst den JS-Code auf `transform` (wenn reine Datenmanipulation) oder `shell.exec` (wenn externe Operationen) umschreiben.
- **`if` / `switch` (conditional branching)**: Fortress Flow hat in M1 noch keinen native Branch-Node. Die Notes weisen darauf hin.

Alle unbekannten oder komplexen Nodes landen als `log`-Node mit einem `notes`-Eintrag — dadurch bleibt der Import immer vollständig, Du bekommst eine explizite Liste, was noch zu tun ist.

## Credentials

Nach dem Import musst Du typischerweise im **Credential-Manager** (Panel im UI oder `POST /api/credentials`) die Auth-Profile anlegen, die die konvertierten `http.request`-Nodes referenzieren. Beispiel:

```bash
curl -X POST http://127.0.0.1:27489/api/credentials \
  -H 'Content-Type: application/json' \
  -d '{"name": "slack", "kind": "bearer", "data": {"token": "xoxb-…"}}'
```

## Kleiner Trick

Wenn Dein n8n-Workflow sehr groß ist (>50 Nodes), splittet das LLM manchmal den Output. In dem Fall: starte mit einem simpleren Teilausschnitt oder wechsle auf ein größeres Modell via `model`-Feld im `convert`-Node.
