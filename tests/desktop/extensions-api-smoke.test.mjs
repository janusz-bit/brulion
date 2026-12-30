// SPDX-License-Identifier: MIT
//
// Smoke test of the working `brulion`, `brulion.ui` and `brulion.app` extension APIs in the real
// desktop app (paired with `tests/scripts/extensions-api-manifest.json` and
// `tests/scripts/tst_extensions_manifest.py`):
//   1. Approves a shared helper page (`Rozszerzenia/Wspólne funkcje.md`) and an extension page
//      (`Rozszerzenia/Dymny.md`) from the real Extensions view, disables Restricted Mode, runs a
//      command that exercises every working read/write/helper/settings/require/app-registry call,
//      and verifies `Raport.md` and the mutated notes on disk;
//   2. Exercises `brulion.ask`, `brulion.choose` and `brulion.form` through the real dialog;
//   3. Opens a `brulion.view` using every working `brulion.ui.*` component and taps a button
//      action that writes `Akcja.md`.
//
// Functions/events/slots/ops that are currently broken or disconnected in the running app are
// listed honestly as gaps in `tests/scripts/extensions-api-manifest.json` and are NOT faked here.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, test } from 'node:test';
import { until, useApp } from './lib/app.mjs';

const session = useApp({ after, afterEach }, { setup: true, pooled: true });

const SHARED_PAGE = 'Rozszerzenia/Wspólne funkcje.md';
const SHARED_ID = `page:${SHARED_PAGE}`;
const SMOKE_PAGE = 'Rozszerzenia/Dymny.md';
const SMOKE_ID = `page:${SMOKE_PAGE}`;

// Valid 1x1 transparent PNG for `brulion.attachments()` and `brulion.ui.pictures`.
const TINY_PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
  'base64',
);

const SHARED_SOURCE = `---
tags: [extension]
---

Wspólne funkcje do testu dymnego.

\`\`\`luau
local M = {}
function M.hello(name)
    return "Cześć, " .. name
end
return M
\`\`\`
`;

const SMOKE_SOURCE = `---
tags: [extension]
permissions: [write, app, ai]
---

Test dymny działającego API rozszerzeń.

\`\`\`luau
local shared = brulion.require("Wspólne funkcje")
local declared = brulion.settings({
    { key = "znak", label = "Znak", value = "żółw" },
    { key = "krok", label = "Krok", value = 2, step = 1 },
})

brulion.app.theme({ accent = "#ff3366" })
brulion.app.contribute("statusbar", { id = "smoke-status", label = "Dymny OK", tone = "success", command = "smoke" })
brulion.app.contribute("statusbar", { id = "smoke-tmp", label = "Tmp", command = "smoke" })
local removed = brulion.app.remove("statusbar", "smoke-tmp")
brulion.app.contribute("sidebar", { id = "smoke-side", label = "Dymny", view = "dymny" })
brulion.app.contribute("pageMenu", { id = "smoke-page", label = "Dymny strona", command = "smoke" })
brulion.app.contribute("blockMenu", { id = "smoke-block", label = "Dymny blok", command = "smoke" })
brulion.app.contribute("keyboardToolbar", { id = "smoke-kbd", label = "Dymny kbd", icon = "flame", command = "smoke" })
brulion.app.inputRule({ match = "zolw", replace = "żółw", word = true })
brulion.app.tagStyle({ tag = "pilne", tint = "danger" })
brulion.app.replaceView("graph", "dymny")
brulion.app.replaceView("tasks", "dymny")
brulion.app.replaceView("calendar", "dymny")
brulion.app.replaceView("habits", "dymny")
brulion.app.replaceView("allPages", "dymny")
brulion.app.replaceView("tags", "dymny")
brulion.app.replaceView("search", "dymny")

local function assertOk(cond, label)
    if not cond then
        error("smoke failed: " .. label)
    end
end

brulion.command("smoke", function(ctx)
    local out = {}
    local function rec(k, v)
        table.insert(out, k .. "=" .. tostring(v))
    end

    -- Logging & globals
    print("smoke print żółw")
    brulion.log("smoke log żółw")

    -- Shared code & settings
    rec("require", shared.hello("Żółw"))
    rec("setting_init", declared.znak .. ":" .. tostring(brulion.setting("krok")))
    brulion.setSetting("znak", "lis")
    rec("setting_after", brulion.setting("znak"))

    -- Reading
    local allPages = brulion.pages()
    assertOk(#allPages >= 2, "pages")
    rec("pages", #allPages)
    local dom = brulion.page("Dom")
    assertOk(dom ~= nil and dom.name == "Dom", "page")
    rec("page", dom.name)
    local rawDom = brulion.read("Dom")
    assertOk(rawDom ~= nil and rawDom:find("czynsz", 1, true) ~= nil, "read")
    local domLines = brulion.lines("Dom")
    assertOk(domLines ~= nil and #domLines >= 1, "lines")
    rec("lines", #domLines)
    local tagged = brulion.blocks({ tag = "smoke" })
    assertOk(#tagged >= 1, "blocks")
    rec("blocks", #tagged)
    local hits = brulion.search("czynsz", 5)
    assertOk(#hits >= 1, "search")
    rec("search", #hits)
    local q = brulion.query("type:tasks status:todo", 10, 0)
    assertOk(q ~= nil and q.total >= 1, "query")
    rec("query", q.total)
    local atts = brulion.attachments()
    assertOk(#atts >= 1, "attachments")
    rec("attachments", #atts)
    local lnks = brulion.links()
    assertOk(type(lnks) == "table", "links")
    rec("links", #lnks)
    local rev0 = brulion.revision()
    local fence = string.rep(string.char(96), 3)
    local chk = brulion.checkExtension("Sprawdzona", "---\\ntags: [extension]\\n---\\n" .. fence .. "luau\\nbrulion.command(\\"ok\\", function() return \\"ok\\" end)\\n" .. fence .. "\\n")
    assertOk(chk ~= nil and chk.ok == true, "checkExtension")
    rec("checkExtension", chk.ok)

    -- Helpers
    local today = brulion.today()
    local now = brulion.now()
    assertOk(#today == 10 and #now >= 16, "today/now")
    local utc = brulion.toUtc("2026-11-10 12:00")
    local localBack = brulion.fromUtc(utc)
    assertOk(type(utc) == "string" and #utc > 0 and localBack ~= nil, "toUtc/fromUtc")
    rec("daysBetween", brulion.daysBetween("2026-11-01", "2026-11-10"))
    rec("addDays", brulion.addDays("2026-11-10", 5))
    rec("addMonths", brulion.addMonths("2026-11-10", 1))
    rec("weekday", brulion.weekday("2026-11-10"))
    rec("weekStart", brulion.weekStart())
    assertOk(#brulion.weekdayName(1) > 0, "weekdayName")
    assertOk(#brulion.monthName(11) > 0, "monthName")
    local sorted = brulion.sorted({ "żółw", "ala", "ćma" })
    rec("sorted", table.concat(sorted, ","))
    rec("fold", brulion.fold("ŻÓŁW"))
    rec("lower", brulion.lower("ŻÓŁW"))
    rec("plain", brulion.plain("- [ ] **Mleko** #dom 📅 2026-11-12"))
    local rule = brulion.parseRecurrence("co 2 tygodnie w poniedziałek i piątek")
    assertOk(rule ~= nil, "parseRecurrence")
    local wds = brulion.parseWeekdays("mon, fri")
    assertOk(wds ~= nil and #wds == 2, "parseWeekdays")
    assertOk(#brulion.formatRecurrence(rule, "en") > 0, "formatRecurrence")
    assertOk(#brulion.formatNumber(12.5, 1) > 0, "formatNumber")
    assertOk(#brulion.lang() >= 2, "lang")
    assertOk(#brulion.uiLang() >= 2, "uiLang")
    rec("data_nil", brulion.data("brak") == nil)
    local _model = brulion.aiModel()
    rec("aiModel_checked", true)

    -- App registry helpers
    assertOk(removed == true, "app.remove")
    local contribs = brulion.app.contributions("statusbar")
    assertOk(#contribs >= 1, "app.contributions")
    rec("app_contributions", #contribs)
    rec("app_inputRules", #brulion.app.inputRules())
    rec("app_tagStyles", #brulion.app.tagStyles())
    rec("app_replacedViews", #brulion.app.replacedViews())

    -- Writing: pages, journals, blocks, lines
    assertOk(brulion.write("Dopisana", "- pierwszy\\n") == true, "write")
    brulion.appendToPage("Dopisana", "- drugi")
    brulion.appendToJournal("2026-11-10", "- wpis z testu dymnego żółw")
    assertOk(brulion.revision() > rev0, "revision")

    brulion.write("Bloki", "- [ ] zadanie bazowe #ed\\n- drugi blok\\n")
    local ref = brulion.blocks({ page = "Bloki" })[1].ref
    ref = brulion.replaceBlock(ref, "zadanie zmienione", " ")
    ref = brulion.setTask(ref, "x")
    ref = brulion.setProperty(ref, "stan", "ok")
    ref = brulion.setProperties(ref, { { "a", "1" }, { "b", "2" } })
    local inserted = brulion.insertBlock(ref, "- wstawiony", "after")
    brulion.removeBlock(inserted)

    brulion.write("Linie", "alfa\\nbeta\\ngamma\\n")
    local lref = brulion.lines("Linie")[2].ref
    lref = brulion.replaceLine(lref, "BETA")
    local added = brulion.insertLine(lref, "DELTA", "after")
    brulion.removeLine(added)

    rec("ctx_page", ctx.page or "")
    brulion.write("Raport", table.concat(out, "\\n") .. "\\n")
    return { message = "Raport zapisany", tone = "success" }
end, { label = "Uruchom dymny test API" })

brulion.command("pytania", function()
    local answer = brulion.ask("Twoje słowo")
    local picked = brulion.choose("Wybierz zwierzę", { "żółw", "lis" })
    local filled = brulion.form("Dane", {
        { key = "imie", label = "Imię", value = "Ala" },
    })
    brulion.write("Pytania", answer .. "|" .. tostring(picked) .. "|" .. tostring(filled and filled.imie or "") .. "\\n")
    return "Pytania zapisane"
end, { label = "Test pytań API" })

brulion.view("dymny", function(params)
    return brulion.ui.column({
        brulion.ui.header("Widok dymny", {
            text = "Sprawdzenie komponentów brulion.ui",
            button = brulion.ui.run("Uruchom dymny", "smoke"),
        }),
        brulion.ui.tabs({
            { label = "Główna karta", view = "dymny", icon = "sparkles" },
        }, { selected = "dymny", label = "Karty dymne" }),
        brulion.ui.pager("Listopad 2026", {
            previous = { label = "Poprzedni", params = { month = "2026-10" } },
            next = { label = "Następny", params = { month = "2026-12" } },
        }),
        brulion.ui.card({
            brulion.ui.heading("Wszystkie elementy"),
            brulion.ui.text("Tekst testowy żółw", { muted = true }),
            brulion.ui.markdown("Tekst **pogrubiony dymny**"),
            brulion.ui.link("Dom", "Otwórz Dom", 1),
            brulion.ui.stats({ { label = "Wynik dymny", value = "42" } }),
            brulion.ui.progress(3, 10, "3 z 10"),
            brulion.ui.divider(),
            brulion.ui.row({
                brulion.ui.button("Zapisz akcję", "zapisz", { tag = "ok" }, { primary = true }),
                brulion.ui.open("Otwórz widok", "dymny"),
                brulion.ui.check(true, "zapisz", { tag = "chk" }, { label = "Gotowe czek" }),
                brulion.ui.toggle(false, "zapisz", { tag = "tgl" }, { label = "Przełącznik dymny" }),
                brulion.ui.stepper({ value = 2, step = 1, unit = "kg", action = "zapisz" }),
                brulion.ui.menu({ { label = "Akcja z menu", action = "zapisz" } }, "Więcej opcji"),
            }),
            brulion.ui.input({ value = "tekst", label = "Pole tekstowe", action = "zapisz" }),
            brulion.ui.select({ options = { "kg", "lb" }, value = "kg", label = "Jednostka wyboru", action = "zapisz" }),
            brulion.ui.slider({ value = 3, min = 0, max = 5, step = 1, label = "Poziom suwaka", action = "zapisz" }),
            brulion.ui.date({ value = params.date or "2026-11-10", label = "Data dymna", action = "zapisz" }),
        }),
        brulion.ui.table({ "Klucz", "Wartość" }, { { "żółw", "komórka żółw" } }),
        brulion.ui.chart({
            kind = "bar",
            title = "Wykres dymny",
            labels = { "Pn", "Wt" },
            series = { { name = "Wartość", values = { 1, 2 } } },
        }),
        brulion.ui.month({
            month = "2026-11",
            days = { ["2026-11-10"] = { state = "done" } },
            label = "Miesiąc dymny",
        }),
        brulion.ui.heatmap({
            columns = { "T1", "T2" },
            rows = { { label = "Ćw", values = { 1, 2 } } },
            label = "Mapa ciepła",
        }),
        brulion.ui.pictures({ { src = "assets/kropla.png", alt = "Kropla dymna" } }, { label = "Obrazki dymne" }),
        brulion.ui.empty("Pusty stan", "Przykład komponentu empty."),
    })
end, {
    zapisz = function(args)
        brulion.write("Akcja", "ok:" .. tostring(args and args.tag or "") .. "\\n")
        return "Akcja zapisana"
    end,
}, { label = "Widok dymny API" })
\`\`\`
`;

async function approveExtension(app, id) {
  await app.waitFor({ objectName: `ext-approve-btn-${id}` }, 30_000);
  await app.click({ objectName: `ext-approve-btn-${id}` });
  await app.waitFor({ objectName: 'ext-approval-summary' }, 20_000);
  await app.click({ objectName: 'ext-approval-run' });
  await app.waitFor({ objectName: 'ext-approval', gone: true }, 30_000);
}

async function openExtensions(app) {
  await app.control.call('navigate', { route: 'extensions' });
  await app.waitFor({ objectName: 'extensions-view' }, 30_000);
}

async function toastWith(app, text) {
  return until(
    async () => (await app.state()).lastToasts?.find((toast) => toast.text?.includes(text)) ?? null,
    `a message with "${text}"`,
    30_000,
  );
}

test('working brulion and brulion.app registry APIs execute in the running app', async () => {
  const app = await session.app();
  const vault = await app.vault();

  await app.writeNote('Dom.md', '# Dom\n\n- [ ] Zapłacić czynsz #smoke 📅 2026-11-13\n- [[Zakupy]]\n');
  await app.writeNote('Zakupy.md', '- [ ] mleko\n');
  await app.writeNote('journals/2026-11-10.md', '- Początek dnia\n');
  fs.mkdirSync(path.join(vault, 'assets'), { recursive: true });
  fs.writeFileSync(path.join(vault, 'assets', 'kropla.png'), TINY_PNG);

  const sharedPath = path.join(vault, ...SHARED_PAGE.split('/'));
  const smokePath = path.join(vault, ...SMOKE_PAGE.split('/'));
  fs.mkdirSync(path.dirname(smokePath), { recursive: true });
  fs.writeFileSync(sharedPath, SHARED_SOURCE);
  fs.writeFileSync(smokePath, SMOKE_SOURCE);

  await openExtensions(app);
  await approveExtension(app, SHARED_ID);
  await approveExtension(app, SMOKE_ID);

  // `extensions-restricted-hint` only renders once a notebook extension is enabled.
  await app.waitFor({ objectName: 'extensions-restricted-hint' }, 20_000);
  await app.click({ objectName: 'extensions-restricted-mode-toggle' });
  await app.waitFor({ objectName: 'extensions-restricted-hint', gone: true }, 20_000);

  await until(
    async () => {
      const { commands } = await app.control.call('commands');
      return commands.some((c) => c.id === `ext.${SMOKE_ID}.smoke`) ? true : null;
    },
    'the smoke command is registered',
    30_000,
  );

  // Verify rendered UI contribution slot items appear in status bar and sidebar rail.
  await app.waitFor({ objectName: 'ext-contrib-statusbar-smoke-status' }, 20_000);
  await app.waitFor({ objectName: 'ext-contrib-sidebar-smoke-side' }, 20_000);

  await app.control.call('open', { ref: 'Dom' });
  await app.waitFor({ route: 'page' }, 15_000);

  // Verify pageMenu slot renders when the desktop page menu opens.
  await app.waitFor({ objectName: 'page-desktop-more-btn' }, 20_000);
  await app.click({ objectName: 'page-desktop-more-btn' });
  await app.waitFor({ objectName: 'ext-contrib-pageMenu-smoke-page' }, 20_000);
  await app.key('Escape');
  await app.waitFor({ objectName: 'ext-contrib-pageMenu-smoke-page', gone: true }, 10_000);

  // Verify blockMenu slot renders when a block's context menu opens.
  await app.waitFor({ text: 'Zapłacić czynsz' }, 20_000);
  await app.click({ text: 'Zapłacić czynsz', exact: false });
  const [pageView] = await app.find({ objectName: 'page-view' });
  const actionBtn = await until(async () => {
    const btns = await app.find({ type: 'button', within: pageView?.handle, limit: 200 });
    return btns.find((b) => b.objectName.startsWith('block-actions-')) ?? null;
  }, 'block-actions-* trigger on focused block');
  await app.click({ handle: actionBtn.handle });
  await app.waitFor({ objectName: 'ext-contrib-blockMenu-smoke-block' }, 20_000);
  await app.key('Escape');
  await app.waitFor({ objectName: 'ext-contrib-blockMenu-smoke-block', gone: true }, 10_000);

  await app.control.call('command', { id: `ext.${SMOKE_ID}.smoke` });
  await toastWith(app, 'Raport zapisany');

  const report = await until(async () => (await app.read('Raport.md')) || null, 'Raport.md written');
  assert.match(report, /^require=Cześć, Żółw$/m);
  assert.match(report, /^setting_init=żółw:2$/m);
  assert.match(report, /^setting_after=lis$/m);
  assert.match(report, /^checkExtension=true$/m);
  assert.match(report, /^daysBetween=9$/m);
  assert.match(report, /^addDays=2026-11-15$/m);
  assert.match(report, /^addMonths=2026-12-10$/m);
  assert.match(report, /^fold=zolw$/m);
  assert.match(report, /^lower=żółw$/m);
  assert.match(report, /^data_nil=true$/m);
  assert.match(report, /^aiModel_checked=true$/m);
  assert.match(report, /^app_contributions=1$/m);
  assert.match(report, /^app_inputRules=1$/m);
  assert.match(report, /^app_tagStyles=1$/m);
  assert.match(report, /^app_replacedViews=7$/m);
  assert.match(report, /^ctx_page=Dom$/m);

  assert.match(await app.read('Dopisana.md'), /- pierwszy\n- drugi/);
  assert.match(await app.read('journals/2026-11-10.md'), /wpis z testu dymnego żółw/);
  const blocks = await app.read('Bloki.md');
  assert.match(blocks, /\[x\] zadanie zmienione/);
  assert.match(blocks, /stan:: ok/);
  assert.match(blocks, /a:: 1/);
  assert.match(blocks, /b:: 2/);
  assert.doesNotMatch(blocks, /wstawiony/);
  assert.equal(await app.read('Linie.md'), 'alfa\nBETA\ngamma\n');

  await app.assertNoJsErrors();
});

test('brulion.ask, brulion.choose and brulion.form run through the real question dialog', async () => {
  const app = await session.app();
  await app.control.call('command', { id: `ext.${SMOKE_ID}.pytania` });

  await app.waitFor({ objectName: 'ext-question' }, 20_000);
  await app.waitFor({ objectName: 'ext-question-input' }, 10_000);
  await app.click({ objectName: 'ext-question-input' });
  await app.type('zażółć');
  await app.click({ objectName: 'ext-question-ok' });

  await app.waitFor({ objectName: 'ext-question-option-0' }, 20_000);
  await app.click({ objectName: 'ext-question-option-0' });

  await app.waitFor({ objectName: 'ext-question-field-imie' }, 20_000);
  await app.click({ objectName: 'ext-question-ok' });

  await toastWith(app, 'Pytania zapisane');
  const answers = await until(async () => (await app.read('Pytania.md')) || null, 'Pytania.md written');
  assert.equal(answers.trim(), 'zażółć|żółw|Ala');
  await app.assertNoJsErrors();
});

test('brulion.view renders every working brulion.ui component and runs its action', async () => {
  const app = await session.app();
  await app.control.call('command', { id: `extview.${SMOKE_ID}.dymny` });
  await app.waitFor({ objectName: 'extension-host-view' }, 20_000);
  await app.waitFor({ objectName: 'extension-view-renderer' }, 20_000);
  const [renderer] = await app.find({ objectName: 'extension-view-renderer' });
  assert.ok(renderer?.handle, 'extension-view-renderer handle exists');

  // One explicit rendered assertion per working `brulion.ui.*` builder so removing any
  // `case` in ExtensionViewRenderer.tsx fails this test instead of silently drawing nothing.
  const uiChecks = [
    ['brulion.ui.column', { text: 'Wszystkie elementy', within: renderer.handle }],
    ['brulion.ui.header', { text: 'Sprawdzenie komponentów brulion.ui', within: renderer.handle }],
    ['brulion.ui.run', { type: 'button', text: 'Uruchom dymny', within: renderer.handle }],
    ['brulion.ui.tabs', { type: 'tab', text: 'Główna karta', within: renderer.handle }],
    ['brulion.ui.pager', { text: 'Listopad 2026', within: renderer.handle }],
    ['brulion.ui.card', { text: 'Tekst testowy żółw', within: renderer.handle }],
    ['brulion.ui.heading', { type: 'h3', text: 'Wszystkie elementy', within: renderer.handle }],
    ['brulion.ui.text', { text: 'Tekst testowy żółw', within: renderer.handle }],
    ['brulion.ui.markdown', { type: 'strong', text: 'pogrubiony dymny', within: renderer.handle }],
    ['brulion.ui.link', { text: 'Otwórz Dom', within: renderer.handle }],
    ['brulion.ui.stats', { text: 'Wynik dymny', within: renderer.handle }],
    ['brulion.ui.progress', { type: 'progressbar', within: renderer.handle }],
    ['brulion.ui.divider', { type: 'hr', within: renderer.handle }],
    ['brulion.ui.row', { text: 'Zapisz akcję', within: renderer.handle }],
    ['brulion.ui.button', { type: 'button', text: 'Zapisz akcję', within: renderer.handle }],
    ['brulion.ui.open', { type: 'button', text: 'Otwórz widok', within: renderer.handle }],
    ['brulion.ui.check', { type: 'checkbox', text: 'Gotowe czek', within: renderer.handle }],
    ['brulion.ui.toggle', { type: 'switch', text: 'Przełącznik dymny', within: renderer.handle }],
    ['brulion.ui.stepper', { text: '2 kg', within: renderer.handle }],
    ['brulion.ui.menu', { type: 'button', text: 'Więcej opcji', within: renderer.handle }],
    ['brulion.ui.input', { text: 'Pole tekstowe', within: renderer.handle }],
    ['brulion.ui.select', { text: 'Jednostka wyboru', within: renderer.handle }],
    ['brulion.ui.slider', { text: 'Poziom suwaka', within: renderer.handle }],
    ['brulion.ui.date', { text: 'Data dymna', within: renderer.handle }],
    ['brulion.ui.table', { type: 'td', text: 'komórka żółw', within: renderer.handle }],
    ['brulion.ui.chart', { text: 'Wykres dymny', within: renderer.handle }],
    ['brulion.ui.month', { text: 'Miesiąc dymny', within: renderer.handle }],
    ['brulion.ui.heatmap', { text: 'Mapa ciepła', within: renderer.handle }],
    ['brulion.ui.pictures', { type: 'img', text: 'Kropla dymna', within: renderer.handle }],
    ['brulion.ui.empty', { text: 'Przykład komponentu empty.', within: renderer.handle }],
  ];
  for (const [label, selector] of uiChecks) {
    assert.ok(
      await app.exists(selector),
      `${label} did not render (selector: ${JSON.stringify(selector)})`,
    );
  }

  await app.click({ text: 'Zapisz akcję', exact: true });
  await toastWith(app, 'Akcja zapisana');
  const actionOut = await until(async () => (await app.read('Akcja.md')) || null, 'Akcja.md written');
  assert.equal(actionOut.trim(), 'ok:ok');

  // Verify each of the 7 supported replaceable built-in views opens the extension view.
  for (const route of ['graph', 'tasks', 'calendar', 'habits', 'allPages', 'tags', 'search']) {
    await app.control.call('navigate', { route });
    await app.waitFor({ route }, 20_000);
    await app.waitFor({ objectName: 'ext-replace-use-builtin' }, 20_000);
    await app.waitFor({ text: 'Widok dymny' }, 20_000);
  }
  await app.assertNoJsErrors();
});
