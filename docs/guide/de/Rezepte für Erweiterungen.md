---
tags: [dokumentation]
aliases: [Plugin-Rezepte, WASM-Rezepte, Blood-Rezepte, Rust-Rezepte, Extension recipes]
brulion: document
---
# Rezepte für Erweiterungen

Sofort baubare WebAssembly-Plugin-Rezepte (Plugin Kernel ABI v2) für **Blood (`v0.0.30`)** und **Rust (`brulion-plugin-sdk`)**. Jedes Projekt beginnst du mit:

```sh
brulion-cli plugin new mein-plugin --lang blood   # oder --lang rust
brulion-cli plugin test ./mein-plugin
brulion-cli plugin check ./mein-plugin
brulion-cli --vault ~/Notizen plugin apply ./mein-plugin --vault-note
```

Alle unten verwendeten Host-Operationen und UI-Knoten sind in [[Erweiterungs-API]] erklärt. Wo ein Rezept **Benötigt: write** (oder **app** / **ai**) sagt, gib `--permissions write` an (oder trage die Berechtigung sowohl in `declaredCaps`/`permissions` des Manifests als auch im Frontmatter der Notiz in `Erweiterungen/` ein).

## 1. Minimales Blood-v0.0.30-Plugin in ABI v2 (empfohlen)
Ein Blood-Plugin ohne Systemrechte (`caps: []` in `package.blood`), angelegt mit `brulion-cli plugin new notizbuch-zahlen --lang blood`. Die erzeugte `abi.blood` stellt `host_call_json`, `guest_alloc`, `guest_dealloc`, `read_guest_utf8` und `leak_guest_str` bereit.

```blood
namespace brulion_plugin_notizbuch_zahlen

pub fn plugin_manifest_json() -> str {
    "{\"abiVersion\":2,\"id\":\"notizbuch-zahlen\",\"name\":\"Notizbuch in Zahlen\",\"version\":\"0.1.0\",\"sourceLang\":\"blood\",\"declaredCaps\":[],\"permissions\":[],\"commands\":[{\"name\":\"summary\",\"label\":\"Notizbuch in Zahlen\",\"palette\":true}]}"
}

pub fn plugin_dispatch_json(req_json: str) -> str needs { WasmBrulionHost } {
    if req_json.contains("\"name\":\"summary\"") {
        let today = host_call_json("today", "{}")
        let open = host_call_json("query", "{\"query\":\"type:tasks status:open\",\"limit\":1}")
        return "{\"ok\":true,\"value\":{\"today\":" + today + ",\"openTasks\":" + open + "}}"
    }
    "{\"ok\":false,\"error\":\"unknown call\"}"
}

@export("brulion_abi_version")
pub fn brulion_abi_version() -> i32 { ABI_VERSION_V2 }

@export("brulion_alloc")
pub fn brulion_alloc(len: i32) -> i32 {
    provide { BloodRtAlloc } { guest_alloc(len) }
}

@export("brulion_dealloc")
pub fn brulion_dealloc(ptr: i32, len: i32) {
    provide { BloodRtAlloc } { guest_dealloc(ptr, len) }
}

@export("brulion_manifest")
pub fn brulion_manifest() -> i64 {
    provide { BloodRtAlloc, std.Unsafe } { leak_guest_str(plugin_manifest_json()) }
}

@export("brulion_call")
pub fn brulion_call(req_ptr: i32, req_len: i32) -> i64 {
    provide { BloodRtAlloc, WasmBrulionHost, std.Unsafe } {
        let req = read_guest_utf8(req_ptr, req_len)
        leak_guest_str(plugin_dispatch_json(req))
    }
}

@export("brulion_dispose")
pub fn brulion_dispose() -> i32 { 0i32 }
```

## 2. Rust ABI v2: Befehl mit `form` und Journaleintrag
**Benötigt: write.** Nutzt `brulion-plugin-sdk` (`export_plugin_v2!`), um per `brulion::form` einen Spaziergang abzufragen, Zahlen lokalisiert zu formatieren und eine Zeile ans heutige Journal anzuhängen.

```rust
#![forbid(unsafe_code)]

use brulion_plugin_sdk::prelude::*;

#[derive(Default)]
struct WalkPlugin;

impl Plugin for WalkPlugin {
    fn manifest(&mut self) -> Value {
        json!({
            "abiVersion": 2,
            "id": "spaziergang",
            "name": "Spaziergänge",
            "version": "0.1.0",
            "sourceLang": "rust",
            "declaredCaps": ["write"],
            "permissions": ["write"],
            "commands": [
                { "name": "log-walk", "label": "Spaziergang eintragen", "palette": true }
            ]
        })
    }

    fn call(&mut self, req: CallRequest) -> Result<Value, String> {
        match (req.kind.as_str(), req.name.as_str()) {
            ("command", "log-walk") => {
                let answer = brulion::form(
                    "Spaziergang",
                    vec![
                        json!({ "key": "km", "label": "Strecke", "value": 3, "step": 0.5, "unit": "km" }),
                        json!({ "key": "min", "label": "Dauer", "value": 40, "step": 5, "unit": "min" }),
                        json!({ "key": "wo", "label": "Wo", "kind": "text", "value": "", "placeholder": "z. B. im Park" }),
                    ],
                )?;
                if answer.is_null() {
                    return Ok(Value::Null);
                }
                let km = brulion::format_number(answer["km"].as_f64().unwrap_or(0.0), Some(1))?;
                let min = brulion::format_number(answer["min"].as_f64().unwrap_or(0.0), Some(0))?;
                let place = answer["wo"].as_str().unwrap_or("").trim();
                let suffix = if place.is_empty() { String::new() } else { format!(" ({place})") };
                let today = brulion::today()?;
                brulion::append_to_journal(&today, &format!("- Spaziergang: {km} km in {min} min{suffix}"))?;
                Ok(json!("Im heutigen Journal eingetragen"))
            }
            _ => Err(format!("unknown call {}/{}", req.kind, req.name)),
        }
    }
}

brulion_plugin_sdk::export_plugin_v2!(WalkPlugin);
```

## 3. Interaktive Ansicht mit Kontrollkästchen und Compare-and-Swap
**Benötigt: write.** Zeigt offene Aufgaben der nächsten 7 Tage und hakt sie über `brulion::set_task` mit Rückgängig-Schaltfläche ab. Durch Übergabe des `ref` in den Aktions-`args` werden gleichzeitige Änderungen sauber abgewiesen (`stale`) statt überschrieben.

```rust
// Innerhalb von Plugin::call(&mut self, req: CallRequest)
("view", "woche", _) => {
    let res = brulion::query("type:tasks status:open due:<=+7d sort:due", Some(50), None)?;
    let items = res["items"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        return Ok(ui::empty("Nichts fällig", "Keine offene Aufgabe ist in den nächsten sieben Tagen fällig.", Some("calendar-check")));
    }
    let mut rows = vec![ui::heading(&format!("Diese Woche fällig: {}", res["total"]))];
    for task in items {
        let r = task["ref"].as_str().unwrap_or_default();
        let plain = task["plain"].as_str().unwrap_or_default();
        let page = task["page"].as_str().unwrap_or_default();
        rows.push(ui::row(vec![
            ui::check(false, "set", json!({ "ref": r, "status": "x" }), Some(json!({ "label": plain }))),
            ui::text(plain, None),
            ui::link(page, None, None),
        ]));
    }
    Ok(ui::column(rows))
}
("action", "woche", "set") => {
    let r = req.params["ref"].as_str().unwrap_or_default();
    let status = req.params["status"].as_str().unwrap_or("x");
    let next_ref = brulion::set_task(r, status)?;
    Ok(json!({
        "message": if status == "x" { "Erledigt" } else { "Wieder geöffnet" },
        "tone": "success",
        "button": {
            "label": "Rückgängig",
            "action": "set",
            "args": { "ref": next_ref, "status": if status == "x" { " " } else { "x" } }
        }
    }))
}
```

## 4. Einen UI-Platz mit `brulion.ui.builtinSlot` umhüllen
**Benötigt: app.** Dekoriert `page.footer` rund um Brulions eingebaute Fußzeile, ohne sie zu verdrängen. Fällt das Plugin aus, zeigt Brulion automatisch wieder die eingebaute Fußzeile.

```json
{
  "abiVersion": 2,
  "id": "seiten-wortzahl",
  "declaredCaps": ["app"],
  "permissions": ["app"],
  "views": [{ "name": "footer-wrap" }],
  "decorators": [
    {
      "id": "word-count-wrap",
      "slot": "page.footer",
      "cardinality": "wrap",
      "priority": 10,
      "view": "footer-wrap"
    }
  ]
}
```

```rust
("view", "footer-wrap", _) => {
    let page = req.params["page"].as_str().unwrap_or_default();
    let words = brulion::read(page)
        .ok()
        .flatten()
        .map(|s| s.split_whitespace().count())
        .unwrap_or(0);
    Ok(ui::column(vec![
        ui::muted_text(&format!("Wörter auf {page}: {words}")),
        ui::builtin_slot("page.footer", None),
    ]))
}
```

## 5. Reaktion (`save`-Hook) und Makro im Text
**Benötigt: write** (für den `save`-Hook; Makros sind immer schreibgeschützt).

```json
{
  "hooks": ["save"],
  "macros": [
    {
      "name": "fortschritt",
      "description": "Erledigte und offene Aufgaben einer Seite",
      "args": ["seite"],
      "example": "Projekte/Haus"
    }
  ]
}
```

```rust
("hook", "save", _) => {
    let page = req.params["page"].as_str().unwrap_or_default();
    let info = brulion::page(page)?;
    if info.is_null() || !info["date"].is_null() {
        return Ok(Value::Null); // Fehlende Seiten und Journaltage selbst überspringen
    }
    let today = brulion::today()?;
    let link = format!("[[{page}]]");
    let body = brulion::read(&today)?.unwrap_or_default();
    if !body.contains(&link) {
        brulion::append_to_journal(&today, &format!("- Gearbeitet an {link}"))?;
    }
    Ok(Value::Null)
}
("macro", "fortschritt", _) => {
    let target = req.params["args"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| req.params["page"].as_str().unwrap_or_default());
    let open = brulion::query(&format!("type:tasks status:open page:\"{target}\""), Some(1), None)?["total"].as_u64().unwrap_or(0);
    let done = brulion::query(&format!("type:tasks status:done page:\"{target}\""), Some(1), None)?["total"].as_u64().unwrap_or(0);
    let all = open + done;
    if all == 0 {
        return Ok(ui::muted_text("keine Aufgaben"));
    }
    let pct = (done * 100 + all / 2) / all;
    Ok(ui::text(
        &format!("{done} von {all} erledigt ({pct}%)"),
        Some(json!({ "tone": if open == 0 { "success" } else { "accent" } })),
    ))
}
```

Verwende das Makro in jeder Notiz als `{{ext:mein-plugin/fortschritt}}` oder `{{ext:mein-plugin/fortschritt Projekte/Haus}}`.

## 6. Agenten-Toolset-Seam (ABI v2 Stage 4)
Stelle eigene Nur-Lese-Werkzeuge für Brulions KI-Assistenten und ACP-Agenten bereit (pro Ebene aktivierbar mit `brulion-cli wasm toolset mein-plugin:tools --scope notebook --enable`):

```json
{
  "toolsets": [
    {
      "id": "tools",
      "label": "Projekt-Kennzahlen",
      "defaultEnabled": false,
      "tools": [
        {
          "name": "projekt_status",
          "description": "Zählt offene und erledigte Aufgaben einer Projektseite.",
          "mutates": false,
          "inputSchema": {
            "type": "object",
            "properties": { "page": { "type": "string" } },
            "required": ["page"],
            "additionalProperties": false
          }
        }
      ]
    }
  ]
}
```

Behandle `("tool", "projekt_status", _)` in `Plugin::call` mit `req.params["args"]["page"]`. Werkzeugausgaben sind auf 64 KiB begrenzt und werden automatisch protokolliert.

## Gute Gewohnheiten
- **Minimale Rechte**: Lass `declaredCaps` / `permissions` leer, solange das Plugin nicht wirklich schreibt (`write`), `brulion.ai` nutzt (`ai`) oder die Oberfläche ändert (`app`). In `package.blood` bleibt immer `caps: []`.
- **Sicheres Bearbeiten**: Nutze `replaceBlock`, `insertBlock`, `setTask`, `setProperty` und `appendToPage` statt ganze Seiten neu zu schreiben, und reiche den `ref` aus Leseaufrufen an Aktionen weiter, damit Synchronisierungen nie überschrieben werden.
- **Sprachbewusst arbeiten**: Vergleiche mit `brulion.fold`, sortiere mit `brulion.sorted`, formatiere Zahlen mit `brulion.formatNumber` und teste Umlaute sowie polnische Buchstaben (`äöüß`, `ąćęłńóśźż`) in Unit-Tests.
- **Schnelle Ansichten**: Filtere mit `brulion.query(..., limit, offset)`, statt jede Seite einzeln einzulesen, und nutze `brulion.revision()` für Caching.
- **Vor dem Verpacken prüfen**: Führe vor `plugin apply` immer `brulion-cli plugin test .` und `brulion-cli plugin check .` aus.
