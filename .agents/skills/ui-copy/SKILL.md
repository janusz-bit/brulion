---
name: ui-copy
description: "Check and write Brulion's interface text against the copy standard (docs/UI-COPY.md): voice, sentence case, terms, plural forms, placeholders, punctuation, English/Polish/German parity, and that the text says what the code does. Use it when adding or changing any user-visible string: a key of web/src/i18n/{en,pl,de}.ts, a tr! text in Rust, a label, placeholder, tooltip, aria-label, toast, error or empty state."
---

# Checking and writing Brulion UI copy

Apply `docs/UI-COPY.md` to every user-visible string you add or change.

## Procedure

1. **Collect every changed string** against the base branch:

   ```bash
   git diff origin/main... -- web/src/i18n/en.ts web/src/i18n/pl.ts web/src/i18n/de.ts
   git diff origin/main... -- 'web/src/**/*.tsx'
   git diff origin/main... -- rust/crates/brulion-tr/src/catalog.rs 'rust/crates/**/*.rs'
   git diff origin/main... -- 'blood/packages/brulion_ui_state/i18n.blood' 'blood/packages/brulion_desktop_ui/*.blood' 'mobile/shared/src/**/*.kt' 'mobile/androidApp/src/**/*.kt' 'contracts/i18n/*'
   ```

   Scan `.tsx` diffs for hard-coded user-visible literals in text nodes, `placeholder=`, `title=`,
   `aria-label=`, and `alt=`, Rust diffs for new or edited `tr!(` calls, Blood diffs
   (`blood/packages/brulion_ui_state/i18n.blood`, `blood/packages/brulion_desktop_ui/views.blood`,
   `blood/packages/brulion_desktop_ui/model.blood`),
   and Kotlin Compose diffs
   (`mobile/shared/src/commonMain/kotlin/io/github/januszbit/brulion/mobile/BrulionMobileApp.kt`,
   `mobile/shared/src/commonMain/kotlin/io/github/januszbit/brulion/mobile/BrulionMobileController.kt`)
   for user-visible labels, `contentDescription`, empty states, status banners, and pluralization.

2. **Check each string against `docs/UI-COPY.md`** by section:
   - *Voice and tone* (plain, short, no `!`, no apologies or filler, no emoji as icons)
   - *Letter case* (sentence case; German nouns capitalised; proper nouns/acronyms preserved)
   - *Terms* (established `en` / `pl` / `de` terms; German uses *Lernkarten*, never *Karteikarten*)
   - *Punctuation* (`…` U+2026, language quotes “ ” / „ ” / „ “, spaced ` — `, `·`, `→`, full stops)
   - *Errors and empty states* (`Could not …` / `Nie udało się …` / `… konnte nicht …`; one-line empty states)
   - *No hard-coded strings* (for native UI strings not yet wired to `contracts/i18n/`, still
     enforce sentence case, clean singular/plural forms, no raw metadata emoji, and honest status copy)

3. **Verify parity and plurals:**
   - Every key exists in `web/src/i18n/en.ts`, `web/src/i18n/pl.ts`, and `web/src/i18n/de.ts` with
     the exact same `{placeholder}` set (no glued fragments).
   - Any string whose noun depends on `{count}` is a `One` / `Few` / `Many` triple using `tp()`,
     with its row added to `web/src/i18n/plurals.test.ts`. Read the Polish forms aloud for `1`, `2`,
     `5`, `12`, and `22`.
   - When updating shared native localization catalogs under `contracts/i18n/`, keep `en` / `pl` /
     `de` parity identical to `web/src/i18n/`.

4. **Verify truth in copy:** check every state word (`saved`, `synced`, `encrypted`, `deleted`),
   number, or privacy claim against the code and cite `file:line`.

5. **Run the i18n unit tests by name:**

   ```bash
   npx --prefix web vitest run src/i18n/i18n.test.ts src/i18n/plurals.test.ts
   ```

6. **Report** one line per checked string: `key | en | pl | de | PASS` (or `FAIL: <rule broken>`).
   Checking layout, truncation, or phone-width wrapping in the running app belongs to `app-control`.
