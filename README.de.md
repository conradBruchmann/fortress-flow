# Fortress Flow

[English](./README.md) · **Deutsch**

**Local-first-Workflow-Automation mit KI. Ein Binary. Deine Daten bleiben deine.**

Beschreibe in natürlicher Sprache, was du automatisieren willst. Der eingebaute LLM-Planner verwandelt deine Anfrage in einen lauffähigen Workflow. Beobachte die Ausführung als Live-Graph. Alles — Workflows, Secrets, Vektor-Embeddings, Run-Historie — bleibt in einer einzigen SQLite-Datei auf deinem Rechner.

Für alle, die etwas automatisieren wollen: Entwickler, Self-Hoster, Agenturen, Creators, kleine Unternehmen, Forschende, Hobbyistinnen. Wenn du deine Daten lieber nicht in fremde Clouds schickst, ist das hier für dich.

## Warum es Fortress Flow gibt

Das Feld der Workflow-Automation ist voll, aber sortiert. Cloud-first-Tools (n8n, Zapier, Make, Pipedream) sind stark im Point-and-Click, halten deine Credentials aber in ihrer Cloud und rechnen pro Task ab. Self-hostbare Runtimes (Node-RED, Activepieces, Windmill, Kestra) geben dir die Kontrolle zurück, wurden aber entworfen, bevor LLMs Mainstream wurden — KI ist dort eine Node-Kategorie von vielen, nicht die Eingangstür. LLM-first-Tools (Flowise, LangFlow, Dify) stellen Chains und Agenten in den Mittelpunkt, bringen aber die Alltagsprimitiven nicht mit — Cron, Filewatch, sandboxierte Shell, Webhooks mit HMAC — die aus einem Prompt eine echte Automation machen.

Fortress Flow sitzt dort, wo diese drei Cluster zusammenlaufen — mit Absicht:

- **Local-first.** Ein Rust-Binary bindet an `127.0.0.1`. Keine Cloud-Accounts, kein Phone-Home. Workflows, Secrets, Vektoren, Logs — alles in `~/.fortress-flow/data.db`.
- **LLM-native von Tag eins.** Der Planner ist erstklassiger Bürger: Ein Satz rein, ein validierter DAG raus. Die Runtime hat dedizierte Nodes für Chat, Token-Streaming und Embeddings — keine Wrapper um ein externes Chain-Framework.
- **Universal-Glue.** Cron, Filewatch, HMAC-verifizierte Webhooks und ein sandboxierter `shell.exec`-Node, der ffmpeg, pandoc, curl, `aws`, `gh` — oder jede CLI, der du vertraust — einbindet. Kein 400-Integrationen-Katalog zu pflegen, keine Zusatzdienste zu betreiben.
- **Ein Binary, eine Datei.** Rust-Backend + React-Frontend eingebettet. SQLite für Workflows, Runs, Credentials und Vektoren. Kein Postgres, kein Redis, kein Kafka, kein Orchestrator — nichts, was beim Deploy kaputtgehen kann.

## Features

- **Chat-basierter Planner** — beschreibe einen Workflow in einem Satz, erhalte einen validierten JSON-DAG zurück. Funktioniert mit jedem Ollama-Modell.
- **Visueller Editor** — Drag-and-Drop-DAG-Editor mit Node-Palette (nach Kategorie gruppiert), schema-getriebenem Konfigformular pro Node-Typ, MiniJinja-/jq-/Credential-bewussten Widgets, Undo/Redo und Live-Status-Overlays während der Ausführung.
- **17 Node-Typen** über Trigger (manual, cron, webhook mit HMAC, filewatch, mail via IMAP), Kontrollfluss (if / Conditional Branch), Daten (http.request, imap.fetch, transform/jq, template/Jinja, log), LLM (call, stream, embed), Vector Store (upsert, query) und Shell (Docker-sandboxiert, mit Approval-Gate).
- **Lokales RAG** — eingebauter Vector Store (SQLite BLOB + Cosine-Similarity in Rust). `llm.embed` via Ollama. Chat mit deinen Dokumenten, ohne sie irgendwo hinzusenden.
- **Verschlüsselte Credentials** — AES-256-GCM mit lokal erzeugtem Masterkey. Secrets landen nie unverschlüsselt auf der Platte.
- **Autonome Trigger** — Cron für Zeitpläne, Webhooks mit HMAC-Signaturverifikation (Stil GitHub, Stripe, Slack, Twilio), Dateisystem-Watcher mit Glob-Filtern, IMAP-Mailbox-Polling mit UID-basierter Exactly-once-Zustellung.
- **Shell mit Approval-Gate** — jeder `shell.exec` fragt dich: Run/Skip/Abort. Läuft in einem Docker-Container, per Default ohne Netzwerk, mit Speicher- und PID-Limits.
- **Einzelnes Binary** — Rust-Backend mit eingebettetem React-Frontend via `rust-embed`. Keine getrennten Prozesse, keine Orchestrierung, nichts, was im Deploy brechen kann.

## Schnellstart

### Voraussetzungen

- **Rust** (stable) für den Build
- **Node 20+** für den Frontend-Build
- **[Ollama](https://ollama.com)**, lokal laufend mit mindestens einem Modell. Empfehlung: `qwen3-coder:30b` für den Planner, `nomic-embed-text` für RAG.
- **Docker** (nur falls du `shell.exec`-Workflows nutzt)

### Installieren (macOS / Linux)

One-Line-Install aus einem GitHub-Release — lädt das passende Binary, bietet Ollama-Install und das Pullen des empfohlenen Modells an, warnt wenn Port 27489 belegt ist:

```sh
curl -fsSL https://raw.githubusercontent.com/conradBruchmann/fortress-flow/main/install.sh | bash
```

Defaults per Env-Var überschreiben: `FF_VERSION=v0.1.0`, `FF_INSTALL_DIR=~/.local/bin`, `FF_SKIP_DEPS=1`, `FF_NO_MODEL=1`. Bei Sicherheitsbedenken vorher lesen: [`install.sh`](./install.sh).

Windows: Installer-Script ist geplant — bis dahin entweder manuell bauen (unten) oder ein Pre-Built-`.exe` aus [Releases](https://github.com/conradBruchmann/fortress-flow/releases).

### Aus dem Quellcode bauen

```sh
git clone https://github.com/conradBruchmann/fortress-flow.git
cd fortress-flow/frontend && npm install && npm run build && cd ..
cargo build --release
./target/release/fortress-flow
```

Dann <http://127.0.0.1:27489> im Browser öffnen.

### Dein erster Workflow

1. Im **Chat-Planner** eingeben:
   > *„Pinge https://httpbin.org/uuid jede Minute an und logge die Antwort."*
2. Auf **Plan** klicken. Binnen Sekunden erscheint ein Workflow-JSON.
3. Auf **↓ In RunPanel laden** klicken, dann **Speichern**, um ihn zu persistieren.
4. Den grünen Punkt umschalten, um den Cron-Zeitplan zu aktivieren. Der Workflow läuft jetzt jede Minute, autonom, für immer.

Oder wähle einen der [Beispiel-Workflows](./examples) — vom täglichen Hacker-News-Digest über einen GitHub-PR-KI-Reviewer bis zur lokalen RAG-Pipeline.

## Wie es funktioniert

Workflows sind gerichtete azyklische Graphen (DAGs) aus Nodes. Jeder Node hat ein `kind` (den Typ), eine `id` (eindeutig im Graph) und ein `config` (kind-spezifische Parameter). Die Runtime führt den DAG wellenweise aus — alle Nodes mit Eingangsgrad null laufen parallel, dann deren Nachfolger, und so weiter.

Ein minimales Beispiel:

```json
{
  "name": "health-check",
  "nodes": [
    {"id": "tick", "kind": "trigger.cron", "config": {"expression": "*/5 * * * *"}},
    {"id": "ping", "kind": "http.request", "config": {"method": "GET", "url": "https://api.example.com/health"}},
    {"id": "log",  "kind": "log",          "config": {"message": "checked", "level": "info"}}
  ],
  "edges": [
    {"from": "tick", "to": "ping"},
    {"from": "ping", "to": "log"}
  ]
}
```

Runs streamen Events über einen WebSocket: jeder Node-Start, Erfolg, Fehler, jede Log-Zeile, jedes LLM-Token und jeder Approval-Request erscheint in Echtzeit in der UI.

## Beispiel-Workflows

Das Verzeichnis [`examples/`](./examples) liefert eine kuratierte Auswahl an Workflows für gängige Automations-Muster:

| # | Was es tut | Verwendete Primitiven |
|---|---|---|
| 01 | Täglicher Hacker-News-Digest | cron, http, llm.stream |
| 02 | PDF ablegen, KI klassifiziert und sortiert | filewatch, shell (pdftotext), llm.call |
| 03 | GitHub-PR-Review-Bot | webhook + HMAC, http, llm.call |
| 04 | Multi-Endpoint-Health-Monitor mit KI-Diagnose | cron, http × N, transform, llm |
| 05 | Meeting-Aufnahme → Transkript → Zusammenfassung | filewatch, shell (whisper), llm.stream |
| 06 | Log-Anomalie-Detektor mit if-Node-Gate | filewatch, shell, llm, if, log |
| 07 | Stripe- / Mollie-Webhook → Beleg-E-Mail | webhook + HMAC, http, transform, template |
| 08 | Rechnungs-OCR → POST ans Buchhaltungssystem | filewatch, shell (pdftotext), llm, http |
| 09a | Lokales RAG — Markdown-Dokumente ingesten | filewatch, shell, llm.embed, vector.upsert |
| 09b | Lokales RAG — mit deinen Dokumenten chatten | manual, llm.embed, vector.query, template, llm.stream |
| 10 | Security-Alert-Anreicherung | webhook, llm, shell |
| 11 | n8n-Workflow-Importer — bestehende n8n-Workflows migrieren | manual, llm.call, transform |
| 12 | Mail-Triage — IMAP-Poll + LLM-Klassifikation + if-gated Alert | trigger.mail, llm.call, if, log |
| **13** | **Tägliches Mail-Digest** — Cron + imap.fetch + LLM-Zusammenfassung + HTML-Report | cron, imap.fetch, llm.call, template, shell |

Jedes Beispiel hat ein eigenes `README.md` mit Setup-Schritten, benötigten Credentials und einer Beschreibung der erwarteten Ausgabe.

## Tech-Stack

- **Backend**: Rust · Axum · Tokio · sqlx · notify · tokio-cron-scheduler · aes-gcm · hmac
- **Frontend**: React · TypeScript · Vite · Tailwind · [React Flow](https://reactflow.dev) · Dagre
- **LLM**: [Ollama](https://ollama.com) via HTTP
- **Vector Store**: SQLite BLOB + Cosine-Similarity in Rust (kein externer Dienst — läuft locker bis ~10⁵ Vektoren)
- **Embed**: das Frontend wird via `rust-embed` direkt ins Rust-Binary kompiliert

## Entwicklung

```sh
# Terminal 1 — Backend
cargo run -p ff-server

# Terminal 2 — Frontend-Dev-Server mit Hot-Reload (proxyt /api und /ws nach :27489)
cd frontend && npm run dev   # http://localhost:27490
```

Nützliche Umgebungsvariablen:

- `FORTRESS_FLOW_BIND=127.0.0.1:27489` — Bind-Adresse überschreiben
- `FORTRESS_FLOW_DB=/tmp/x.db` — Datenbankpfad überschreiben (der Masterkey liegt daneben als `/tmp/x.master.key`)
- `RUST_LOG=ff_server=debug,info` — Tracing-Verbosität
- `FF_OLLAMA_URL=http://127.0.0.1:11434` — Ollama-Basis-URL (z. B. auf einen Remote-GPU-Server zeigen)
- `FF_OLLAMA_TIMEOUT_SECS=600` — Timeout pro Ollama-Aufruf
- `FF_PLANNER_MAX_ATTEMPTS=3` — wie oft der Planner mit Critic-Feedback neu versucht, bevor er aufgibt (geklammert auf 1..=10)
- `FF_WS_BROADCAST_CAP=1024` — Kapazität des WebSocket-Broadcast-Kanals pro Run (geklammert auf 64..=65536; erhöhen, wenn ein langsamer Subscriber Events verliert)

## Backup & Recovery

Der gesamte Zustand von Fortress Flow liegt in zwei Dateien unter `~/.fortress-flow/` (oder dort, wohin `FORTRESS_FLOW_DB` zeigt):

- `data.db` — SQLite: Workflows, Runs, Event-Historie, Vektoren und die verschlüsselten Credentials.
- `data.master.key` — 32-Byte-AES-256-GCM-Schlüssel, Rechte `0600`. Entschlüsselt die Credentials.

**Du brauchst beide. Jedes für sich ist wertlos.** Der Key liegt absichtlich *nicht* in der DB — die Datei-Permissions sind eine zusätzliche Verteidigungsebene, und ein gestohlener DB-Dump ohne Key leakt nichts. Heißt aber auch: sicherst du `data.db` und vergisst `data.master.key`, sind alle hinterlegten Credentials beim Restore unwiederbringlich verloren. Es gibt kein Cloud-Escrow, keine Recovery-Phrase — Local-first hat zwei Seiten.

### Einfache Sicherung (kurzer Stop)

```sh
# Fortress Flow mit Ctrl-C stoppen, dann:
cp ~/.fortress-flow/data.db         /pfad/zum/backup/
cp ~/.fortress-flow/data.master.key /pfad/zum/backup/
# Binary neu starten.
```

Sekunden Downtime. Funktioniert genauso über Time Machine / Arq / jedes datei­basierte Backup — *solange der Key im Backup-Set enthalten ist*.

### Hot-Backup (ohne Downtime)

SQLite hat eine eingebaute Online-Backup-API, die parallele Writer korrekt behandelt:

```sh
sqlite3 ~/.fortress-flow/data.db ".backup /pfad/zum/backup/data.db"
cp ~/.fortress-flow/data.master.key /pfad/zum/backup/
```

Für kontinuierliche Replikation auf ein Remote-Ziel (S3 / B2 / rsync über SSH) streamt [Litestream](https://litestream.io) SQLite-WAL-Seiten live. Der Key muss trotzdem separat gesichert werden — er ist kein DB-Inhalt.

### Wiederherstellung

`data.db` + `data.master.key` zurück in `~/.fortress-flow/` legen (Key wieder mit `0600`), Binary starten. Der Server macht weiter wo er aufhörte: Cron-Schedules werden neu armiert, Webhooks bleiben erreichbar, Mail-Poller setzen ab ihrem `last_uid` fort.

### Wenn der Key verloren geht

Workflows, Runs und Vektoren bleiben lesbar — die liegen im Klartext. Jede `credentials`-Zeile wird zu unlesbarem Ciphertext. Beim nächsten Start wird automatisch ein frischer Master-Key erzeugt und du musst jede Credential neu eintragen. Kein anderer Zustand geht verloren.

## Status

Fortress Flow ist pre-1.0. Die Primitiven stehen stabil (DAG-Runtime, Planner, Credentials, Vector Store, Trigger, visueller Editor mit Drag-and-Drop, Input-Templating). Die Beispielsammlung und die Dokumentation werden aktiv erweitert.

Bekannte, noch nicht gefixte Eigenheiten sind offen in [`docs/KNOWN-ISSUES.md`](./docs/KNOWN-ISSUES.md) dokumentiert (auf Englisch). Performance-Baseline-Zahlen aus der Criterion-Benchmark-Suite liegen in [`docs/BENCHMARKS.md`](./docs/BENCHMARKS.md).

**Migrations-Pfad.** `sqlx::migrate!` führt beim Start nur Forward-only-Migrationen aus; Schema-Änderungen bekommen eine neue `000N_*.sql`-Datei, bestehende Migrations werden nie umgeschrieben. Ein Downgrade von Version N+1 zurück auf N nach erfolgter Migration wird **nicht** durch Reverse-Migrationen unterstützt — stattdessen den `data.db` + `data.master.key` aus dem Backup von vor dem Upgrade zurückspielen. Die Begründung (local-first, single-installation, keine shared Prod-DB) steht in [KNOWN-ISSUES.md](./docs/KNOWN-ISSUES.md#no-down-migrations).

Wenn dir eine raue Kante auffällt, mach ein Issue auf — das Projekt ist jung und empfänglich.

## Was wir bewusst nicht bauen

Dinge, die Fortress Flow absichtlich **nicht** tut — vorab geklärt spart das allen Beteiligten Zeit in PR-Diskussionen:

- **Multi-User-Authentifizierung / Rollenmodell.** Bind an `127.0.0.1` ist Absicht. Eine Person, eine Maschine, eine `data.db`. Team-Zugriff per Reverse-Proxy mit Auth davor.
- **Cloud / Managed Deployment.** Es gibt kein gehostetes Fortress Flow, keine „Enterprise-Tier", keine Cloud-Sync. Das Produkt ist das lokale Binary. Self-Hosting ist okay (hinter eigener Auth); unsere Support-Oberfläche bleibt local-first.
- **Plugin-Marktplatz oder Third-Party-Code-Loading zur Laufzeit.** Alle 17 Node-Typen liegen im Binary und wurden geprüft. Wir laden keinen unkontrollierten Code. Ein Plugin-System bräuchte ein ordentliches Capability-Modell + Sandbox; den Aufwand nicht vor konkreter Nachfrage.
- **Spezialisierter Vector-Index (HNSW / sqlite-vec) unterhalb ~100 k Embeddings.** In-Rust-Brute-Force-Cosinus reicht für persönliche RAG-Größe und hält den Dependency-Graph klein. Zahlen, die einen Wechsel rechtfertigen, stehen in `docs/BENCHMARKS.md`.
- **Down-Migrations.** Forward-only, Backup-basiertes Rollback. Begründung in `docs/KNOWN-ISSUES.md#no-down-migrations`.
- **Andere LLM-Provider als Ollama** (OpenAI, Anthropic etc.) als First-Class-Citizen. Local-first heißt: Daten verlassen die Maschine nicht automatisch. `FF_OLLAMA_URL` erlaubt einen Remote-Ollama (etwa auf einem eigenen GPU-Server), aber wir liefern keine eingebauten Wrapper um kommerzielle Remote-APIs.

## Lizenz

**Apache License 2.0.** Siehe [`LICENSE`](./LICENSE) für den vollen Text.

Kurz gesagt: Du darfst Fortress Flow nutzen, modifizieren und weitergeben — kommerziell oder nicht — solange du den Copyright-Hinweis erhältst und nennenswerte Änderungen dokumentierst, die du veröffentlichst. Patent-Grant der Contributors ist enthalten.

Der Name *Fortress Flow* und die zugehörige Marke gehören zu BRUCHMANN [TEC] INNOVATION GMBH. Wenn du einen öffentlichen Fork pflegst, bitte wähle einen anderen Namen, um Nutzerverwechslungen zu vermeiden.

## Gebaut von

[BRUCHMANN [TEC] INNOVATION GMBH](mailto:conrad@bruchmann-tec.com)
