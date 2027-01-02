---
tags: [dokumentacja]
aliases: [Przepisy na wtyczki, Przepisy WASM, Przepisy Blood, Przepisy Rust]
brulion: document
---
# Przepisy na rozszerzenia

Gotowe do zbudowania przepisy na wtyczki WebAssembly (Plugin Kernel ABI v2) w językach **Blood (`v0.0.30`)** i **Rust (`brulion-plugin-sdk`)**. Każdy projekt zaczniesz od:

```sh
brulion-cli plugin new moja-wtyczka --lang blood   # albo --lang rust
brulion-cli plugin test ./moja-wtyczka
brulion-cli plugin check ./moja-wtyczka
brulion-cli --vault ~/Notatki plugin apply ./moja-wtyczka --vault-note
```

Wszystkie użyte niżej operacje hosta i elementy UI są opisane w [[API rozszerzeń]]. Tam, gdzie przepis wymaga **write** (albo **app** / **ai**), przekaż `--permissions write` (albo dodaj uprawnienie w `declaredCaps`/`permissions` manifestu oraz we frontmatterze notatki w `Wtyczki/`).

## 1. Minimalna wtyczka Blood v0.0.30 w ABI v2 (zalecane)
Wtyczka Blood bez uprawnień systemowych (`caps: []` w `package.blood`) wygenerowana przez `brulion-cli plugin new statystyki --lang blood`. Wygenerowany plik `abi.blood` dostarcza `host_call_json`, `guest_alloc`, `guest_dealloc`, `read_guest_utf8` i `leak_guest_str`.

```blood
namespace brulion_plugin_statystyki

pub fn plugin_manifest_json() -> str {
    "{\"abiVersion\":2,\"id\":\"statystyki\",\"name\":\"Statystyki notatnika\",\"version\":\"0.1.0\",\"sourceLang\":\"blood\",\"declaredCaps\":[],\"permissions\":[],\"commands\":[{\"name\":\"summary\",\"label\":\"Notatnik w liczbach\",\"palette\":true}]}"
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

## 2. Rust ABI v2: polecenie z formularzem `form` i zapisem do dziennika
**Wymaga: write.** Używa `brulion-plugin-sdk` (`export_plugin_v2!`), aby zapytać o spacer przez `brulion::form`, sformatować liczby w języku notatnika i dopisać wiersz do dzisiejszego dziennika.

```rust
#![forbid(unsafe_code)]

use brulion_plugin_sdk::prelude::*;

#[derive(Default)]
struct SpacerPlugin;

impl Plugin for SpacerPlugin {
    fn manifest(&mut self) -> Value {
        json!({
            "abiVersion": 2,
            "id": "spacer-log",
            "name": "Dziennik spacerów",
            "version": "0.1.0",
            "sourceLang": "rust",
            "declaredCaps": ["write"],
            "permissions": ["write"],
            "commands": [
                { "name": "zapisz-spacer", "label": "Zapisz spacer", "palette": true }
            ]
        })
    }

    fn call(&mut self, req: CallRequest) -> Result<Value, String> {
        match (req.kind.as_str(), req.name.as_str()) {
            ("command", "zapisz-spacer") => {
                let answer = brulion::form(
                    "Spacer",
                    vec![
                        json!({ "key": "km", "label": "Dystans", "value": 3, "step": 0.5, "unit": "km" }),
                        json!({ "key": "min", "label": "Czas", "value": 40, "step": 5, "unit": "min" }),
                        json!({ "key": "gdzie", "label": "Gdzie", "kind": "text", "value": "", "placeholder": "np. park" }),
                    ],
                )?;
                if answer.is_null() {
                    return Ok(Value::Null);
                }
                let km = brulion::format_number(answer["km"].as_f64().unwrap_or(0.0), Some(1))?;
                let min = brulion::format_number(answer["min"].as_f64().unwrap_or(0.0), Some(0))?;
                let place = answer["gdzie"].as_str().unwrap_or("").trim();
                let suffix = if place.is_empty() { String::new() } else { format!(" ({place})") };
                let today = brulion::today()?;
                brulion::append_to_journal(&today, &format!("- Spacer: {km} km w {min} min{suffix}"))?;
                Ok(json!("Zapisano w dzisiejszym dzienniku"))
            }
            _ => Err(format!("unknown call {}/{}", req.kind, req.name)),
        }
    }
}

brulion_plugin_sdk::export_plugin_v2!(SpacerPlugin);
```

## 3. Interaktywny widok z zadaniami i akcjami compare-and-swap
**Wymaga: write.** Pokazuje otwarte zadania z terminem w ciągu 7 dni i odhacza je przez `brulion::set_task` z przyciskiem **Cofnij**. Przekazanie `ref` w `args` akcji gwarantuje, że zmiana z synchronizacji zostanie odrzucona (`stale`), a nie nadpisana.

```rust
// Wewnątrz Plugin::call(&mut self, req: CallRequest)
("view", "tydzien", _) => {
    let res = brulion::query("type:tasks status:open due:<=+7d sort:due", Some(50), None)?;
    let items = res["items"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        return Ok(ui::empty("Nic pilnego", "Brak otwartych zadań na najbliższy tydzień.", Some("calendar-check")));
    }
    let mut rows = vec![ui::heading(&format!("Do zrobienia w tym tygodniu: {}", res["total"]))];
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
("action", "tydzien", "set") => {
    let r = req.params["ref"].as_str().unwrap_or_default();
    let status = req.params["status"].as_str().unwrap_or("x");
    let next_ref = brulion::set_task(r, status)?;
    Ok(json!({
        "message": if status == "x" { "Zrobione" } else { "Przywrócono" },
        "tone": "success",
        "button": {
            "label": "Cofnij",
            "action": "set",
            "args": { "ref": next_ref, "status": if status == "x" { " " } else { "x" } }
        }
    }))
}
```

## 4. Dekorowanie miejsca w interfejsie przez `brulion.ui.builtinSlot`
**Wymaga: app.** Owija `page.footer` wokół wbudowanej stopki strony, nie zastępując jej. Jeśli wtyczka rzuci błąd, Brulion automatycznie pokaże wbudowaną stopkę.

```json
{
  "abiVersion": 2,
  "id": "stopka-slowa",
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
        ui::muted_text(&format!("Słów na stronie {page}: {words}")),
        ui::builtin_slot("page.footer", None),
    ]))
}
```

## 5. Reakcja (`save`) i makro w treści notatki
**Wymaga: write** (dla reakcji `save`; makra są zawsze tylko do odczytu).

```json
{
  "hooks": ["save"],
  "macros": [
    {
      "name": "postep",
      "description": "Ile zadań na stronie jest zrobionych",
      "args": ["strona"],
      "example": "Projekty/Dom"
    }
  ]
}
```

```rust
("hook", "save", _) => {
    let page = req.params["page"].as_str().unwrap_or_default();
    let info = brulion::page(page)?;
    if info.is_null() || !info["date"].is_null() {
        return Ok(Value::Null); // Pomiń brakujące strony i same dni dziennika
    }
    let today = brulion::today()?;
    let link = format!("[[{page}]]");
    let body = brulion::read(&today)?.unwrap_or_default();
    if !body.contains(&link) {
        brulion::append_to_journal(&today, &format!("- Praca nad {link}"))?;
    }
    Ok(Value::Null)
}
("macro", "postep", _) => {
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
        return Ok(ui::muted_text("brak zadań"));
    }
    let pct = (done * 100 + all / 2) / all;
    Ok(ui::text(
        &format!("{done} z {all} zrobione ({pct}%)"),
        Some(json!({ "tone": if open == 0 { "success" } else { "accent" } })),
    ))
}
```

Użyj makra w dowolnej notatce jako `{{ext:moja-wtyczka/postep}}` albo `{{ext:moja-wtyczka/postep Projekty/Dom}}`.

## 6. Zestaw narzędzi dla agentów AI (ABI v2 Stage 4)
Udostępnij własne narzędzia tylko do odczytu dla Asystenta AI i agentów ACP (włączane jawnie dla wybranego zakresu przez `brulion-cli wasm toolset moja-wtyczka:tools --scope notebook --enable`):

```json
{
  "toolsets": [
    {
      "id": "tools",
      "label": "Metryki projektu",
      "defaultEnabled": false,
      "tools": [
        {
          "name": "stan_projektu",
          "description": "Zlicz otwarte i ukończone zadania na stronie projektu.",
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

Obsłuż `("tool", "stan_projektu", _)` w `Plugin::call`, czytając `req.params["args"]["page"]`. Wynik narzędzia ma limit 64 KiB i podlega automatycznemu audytowi.

## Dobre nawyki
- **Minimum uprawnień**: zostaw `declaredCaps` / `permissions` puste, jeśli wtyczka nie musi zapisywać (`write`), pytać AI (`ai`) ani zmieniać interfejsu (`app`). W `package.blood` zawsze trzymaj `caps: []`.
- **Bezpieczna edycja**: wybieraj `replaceBlock`, `insertBlock`, `setTask`, `setProperty` i `appendToPage` zamiast nadpisywania całej strony, i przekazuj `ref` prosto z odczytu do akcji, aby równoległa synchronizacja nie została nadpisana.
- **Obsługa polskich znaków**: porównuj przez `brulion.fold`, sortuj przez `brulion.sorted`, formatuj liczby przez `brulion.formatNumber` i dodawaj polskie litery (`ąćęłńóśźż`) w testach jednostkowych.
- **Szybkie widoki**: filtruj przez `brulion.query(..., limit, offset)` zamiast czytać każdą stronę z osobna i buforuj ciężkie obliczenia w oparciu o `brulion.revision()`.
- **Sprawdzaj przed spakowaniem**: uruchom `brulion-cli plugin test .` oraz `brulion-cli plugin check .` przed `plugin apply`.
