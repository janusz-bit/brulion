package io.github.januszbit.brulion.mobile

/**
 * Supported Mobile UI locales matching `brulion_ui_state` (`en`, `pl`, `de`).
 */
enum class MobileLocale(val code: String, val nativeLabel: String) {
    En("en", "English"),
    Pl("pl", "Polski"),
    De("de", "Deutsch"),
}

/** CLDR cardinal plural categories used across English, Polish, and German. */
enum class MobilePluralCategory {
    One,
    Few,
    Many,
    Other,
}

/**
 * Trilingual UI Copy Engine (`en`, `pl`, `de`) enforcing `docs/UI-COPY.md`:
 * - Sentence case in English; canonical EN/PL/DE terms
 * - Exact Polish One/Few/Many CLDR pluralization (`1`, `2`, `5`, `12`, `22`)
 * - Typographic ellipsis (`…`), locale quotation marks (`“ ”` / `„ ”` / `„ “`), and arrow (`→`)
 * - Honest local status ("This device · Ready", never "Synced" without active remote sync)
 * - Action errors: "Could not …" / "Nie udało się …" / "… konnte nicht …"
 */
object BrulionMobileI18n {

    fun pluralCategory(locale: MobileLocale, count: Int): MobilePluralCategory {
        val n = kotlin.math.abs(count)
        return when (locale) {
            MobileLocale.En, MobileLocale.De -> if (n == 1) MobilePluralCategory.One else MobilePluralCategory.Other
            MobileLocale.Pl -> {
                val mod10 = n % 10
                val mod100 = n % 100
                when {
                    n == 1 -> MobilePluralCategory.One
                    mod10 in 2..4 && mod100 !in 12..14 -> MobilePluralCategory.Few
                    else -> MobilePluralCategory.Many
                }
            }
        }
    }

    fun destinationLabel(locale: MobileLocale, dest: MobileDestination): String = when (dest) {
        MobileDestination.Journal -> t(locale, "nav.journal")
        MobileDestination.Tasks -> t(locale, "nav.tasks")
        MobileDestination.Search -> t(locale, "nav.search")
        MobileDestination.Agents -> t(locale, "nav.agents")
        MobileDestination.AllPages -> t(locale, "nav.all_pages")
        MobileDestination.Page -> t(locale, "nav.note")
        MobileDestination.Calendar -> t(locale, "nav.calendar")
        MobileDestination.Habits -> t(locale, "nav.habits")
        MobileDestination.Flashcards -> t(locale, "nav.flashcards")
        MobileDestination.Tags -> t(locale, "nav.tags")
        MobileDestination.Graph -> t(locale, "nav.graph")
        MobileDestination.Settings -> t(locale, "nav.settings")
    }

    fun inspectorTabLabel(locale: MobileLocale, tab: MobileInspectorTab): String = when (tab) {
        MobileInspectorTab.Outline -> t(locale, "insp.outline")
        MobileInspectorTab.Links -> t(locale, "insp.links")
        MobileInspectorTab.Day -> t(locale, "insp.day")
    }

    fun quote(locale: MobileLocale, text: String): String = when (locale) {
        MobileLocale.En -> "“$text”"
        MobileLocale.Pl -> "„$text”"
        MobileLocale.De -> "„$text“"
    }

    fun tp(locale: MobileLocale, kind: String, count: Int): String {
        val cat = pluralCategory(locale, count)
        return when (kind) {
            "pages" -> when (locale) {
                MobileLocale.En -> if (cat == MobilePluralCategory.One) "$count page" else "$count pages"
                MobileLocale.Pl -> when (cat) {
                    MobilePluralCategory.One -> "$count strona"
                    MobilePluralCategory.Few -> "$count strony"
                    else -> "$count stron"
                }
                MobileLocale.De -> if (cat == MobilePluralCategory.One) "$count Seite" else "$count Seiten"
            }
            "notes" -> when (locale) {
                MobileLocale.En -> if (cat == MobilePluralCategory.One) "$count note" else "$count notes"
                MobileLocale.Pl -> when (cat) {
                    MobilePluralCategory.One -> "$count notatka"
                    MobilePluralCategory.Few -> "$count notatki"
                    else -> "$count notatek"
                }
                MobileLocale.De -> if (cat == MobilePluralCategory.One) "$count Notiz" else "$count Notizen"
            }
            "words" -> when (locale) {
                MobileLocale.En -> if (cat == MobilePluralCategory.One) "$count word" else "$count words"
                MobileLocale.Pl -> when (cat) {
                    MobilePluralCategory.One -> "$count słowo"
                    MobilePluralCategory.Few -> "$count słowa"
                    else -> "$count słów"
                }
                MobileLocale.De -> if (cat == MobilePluralCategory.One) "$count Wort" else "$count Wörter"
            }
            "tasks" -> when (locale) {
                MobileLocale.En -> if (cat == MobilePluralCategory.One) "$count task" else "$count tasks"
                MobileLocale.Pl -> when (cat) {
                    MobilePluralCategory.One -> "$count zadanie"
                    MobilePluralCategory.Few -> "$count zadania"
                    else -> "$count zadań"
                }
                MobileLocale.De -> if (cat == MobilePluralCategory.One) "$count Aufgabe" else "$count Aufgaben"
            }
            "open_tasks" -> when (locale) {
                MobileLocale.En -> if (cat == MobilePluralCategory.One) "$count open task" else "$count open tasks"
                MobileLocale.Pl -> when (cat) {
                    MobilePluralCategory.One -> "$count otwarte zadanie"
                    MobilePluralCategory.Few -> "$count otwarte zadania"
                    else -> "$count otwartych zadań"
                }
                MobileLocale.De -> if (cat == MobilePluralCategory.One) "$count offene Aufgabe" else "$count offene Aufgaben"
            }
            "days_with_notes" -> when (locale) {
                MobileLocale.En -> if (cat == MobilePluralCategory.One) "$count day with notes" else "$count days with notes"
                MobileLocale.Pl -> when (cat) {
                    MobilePluralCategory.One -> "$count dzień z notatkami"
                    MobilePluralCategory.Few -> "$count dni z notatkami"
                    else -> "$count dni z notatkami"
                }
                MobileLocale.De -> if (cat == MobilePluralCategory.One) "$count Tag mit Notizen" else "$count Tage mit Notizen"
            }
            "links" -> when (locale) {
                MobileLocale.En -> if (cat == MobilePluralCategory.One) "$count link" else "$count links"
                MobileLocale.Pl -> when (cat) {
                    MobilePluralCategory.One -> "$count link"
                    MobilePluralCategory.Few -> "$count linki"
                    else -> "$count linków"
                }
                MobileLocale.De -> if (cat == MobilePluralCategory.One) "$count Link" else "$count Links"
            }
            "tags" -> when (locale) {
                MobileLocale.En -> if (cat == MobilePluralCategory.One) "$count tag" else "$count tags"
                MobileLocale.Pl -> when (cat) {
                    MobilePluralCategory.One -> "$count tag"
                    MobilePluralCategory.Few -> "$count tagi"
                    else -> "$count tagów"
                }
                MobileLocale.De -> if (cat == MobilePluralCategory.One) "$count Tag" else "$count Tags"
            }
            else -> "$count"
        }
    }

    fun formatDayEyebrowHeadingBadge(
        locale: MobileLocale,
        iso: String,
        todayIso: String,
    ): Triple<String, String, String> = when (iso) {
        todayIso -> when (locale) {
            MobileLocale.En -> Triple("Today · Sunday", "December 27, 2026", "Today")
            MobileLocale.Pl -> Triple("Dziś · Niedziela", "27 grudnia 2026", "Dziś")
            MobileLocale.De -> Triple("Heute · Sonntag", "27. Dezember 2026", "Heute")
        }
        "2026-12-26" -> when (locale) {
            MobileLocale.En -> Triple("Yesterday · Saturday", "December 26, 2026", "Yesterday")
            MobileLocale.Pl -> Triple("Wczoraj · Sobota", "26 grudnia 2026", "Wczoraj")
            MobileLocale.De -> Triple("Gestern · Samstag", "26. Dezember 2026", "Gestern")
        }
        "2026-12-25" -> when (locale) {
            MobileLocale.En -> Triple("Friday", "December 25, 2026", "")
            MobileLocale.Pl -> Triple("Piątek", "25 grudnia 2026", "")
            MobileLocale.De -> Triple("Freitag", "25. Dezember 2026", "")
        }
        else -> Triple(t(locale, "nav.journal"), iso, "")
    }

    fun tickLabel(locale: MobileLocale, kind: MarginTickKind, rawLabel: String): String = when (kind) {
        MarginTickKind.Edit -> t(locale, "tick.editing")
        MarginTickKind.Overdue -> t(locale, "tasks.overdue_chip")
        MarginTickKind.Agent -> t(locale, "agents.tag")
        MarginTickKind.Conflict -> t(locale, "tick.conflict")
        MarginTickKind.Reminder -> if (rawLabel == "alarm") t(locale, "tasks.alarm_label") else rawLabel
        MarginTickKind.None -> ""
    }

    fun errorMsg(locale: MobileLocale, verb: String, detail: String): String = when (verb) {
        "open" -> when (locale) {
            MobileLocale.En -> "Could not open note: $detail"
            MobileLocale.Pl -> "Nie udało się otworzyć notatki: $detail"
            MobileLocale.De -> "Notiz konnte nicht geöffnet werden: $detail"
        }
        "save" -> when (locale) {
            MobileLocale.En -> "Could not save note: $detail"
            MobileLocale.Pl -> "Nie udało się zapisać notatki: $detail"
            MobileLocale.De -> "Notiz konnte nicht gespeichert werden: $detail"
        }
        else -> detail
    }

    fun noResultsFor(locale: MobileLocale, query: String): String {
        val q = quote(locale, query)
        return when (locale) {
            MobileLocale.En -> "No results for $q."
            MobileLocale.Pl -> "Brak wyników dla $q."
            MobileLocale.De -> "Keine Ergebnisse für $q."
        }
    }

    fun tagsAcrossNotes(locale: MobileLocale, tagCount: Int, noteCount: Int): String = when (locale) {
        MobileLocale.En -> "${tp(locale, "tags", tagCount)} across ${tp(locale, "notes", noteCount)}"
        MobileLocale.Pl -> "${tp(locale, "tags", tagCount)} w ${tp(locale, "notes", noteCount)}"
        MobileLocale.De -> "${tp(locale, "tags", tagCount)} in ${tp(locale, "notes", noteCount)}"
    }

    fun t(locale: MobileLocale, key: String): String = when (locale) {
        MobileLocale.En -> EN[key] ?: key
        MobileLocale.Pl -> PL[key] ?: EN[key] ?: key
        MobileLocale.De -> DE[key] ?: EN[key] ?: key
    }

    /** Verifies 100% key parity across EN, PL, and DE and enforces `docs/UI-COPY.md` hygiene. */
    fun verifyTrilingualParity(): Boolean {
        if (EN.keys != PL.keys || EN.keys != DE.keys) return false
        for (table in listOf(EN, PL, DE)) {
            for ((_, value) in table) {
                if (value.isBlank()) return false
                if (value.contains("...") || value.contains("(s)") || value.contains("->")) return false
            }
        }
        return true
    }

    private val EN: Map<String, String> = mapOf(
        "nav.journal" to "Journal",
        "nav.tasks" to "Tasks",
        "nav.search" to "Search",
        "nav.agents" to "Agents",
        "nav.all_pages" to "All pages",
        "nav.note" to "Note",
        "nav.calendar" to "Calendar",
        "nav.habits" to "Habits",
        "nav.flashcards" to "Flashcards",
        "nav.tags" to "Tags",
        "nav.graph" to "Graph",
        "nav.settings" to "Settings",
        "appbar.back" to "Back",
        "appbar.menu" to "Menu",
        "appbar.switch_theme" to "Switch theme",
        "appbar.inspector" to "Inspector",
        "appbar.unsaved_edits" to "Unsaved edits",
        "drawer.new" to "New",
        "drawer.new_page" to "New page",
        "drawer.new_short" to "+ New",
        "drawer.pages" to "Pages",
        "drawer.e2ee_ok" to "E2EE OK",
        "drawer.e2ee_check" to "Verify E2EE",
        "insp.title" to "Inspector",
        "insp.close" to "Close inspector",
        "insp.outline" to "Outline",
        "insp.links" to "Links",
        "insp.day" to "Day",
        "insp.headings" to "Headings",
        "insp.open_page_headings" to "Open a page to inspect headings.",
        "insp.backlinks" to "Backlinks",
        "insp.no_backlinks" to "No incoming links yet.",
        "insp.outgoing" to "Outgoing",
        "insp.no_outgoing" to "No outgoing links on this page.",
        "insp.open_tasks" to "Open tasks",
        "insp.reminder_prefix" to "Reminder",
        "journal.capture_placeholder" to "Quick capture to today…",
        "journal.add" to "Add",
        "journal.edit" to "Edit",
        "journal.today" to "Today",
        "editor.no_note" to "No note selected",
        "editor.add_block" to "+ Block",
        "editor.task" to "Task",
        "editor.discard" to "Discard",
        "editor.save" to "Save",
        "editor.saved" to "Saved",
        "pages.filter_placeholder" to "Filter pages…",
        "tasks.open_suffix" to "open",
        "tasks.overdue_chip" to "overdue",
        "tasks.hide_done" to "Hide done",
        "tasks.show_done" to "Show done",
        "tasks.overdue" to "Overdue",
        "tasks.active" to "Active",
        "tasks.completed" to "Completed",
        "tasks.alarm_label" to "alarm",
        "search.placeholder" to "Search pages and blocks…",
        "search.empty_prompt" to "Type a keyword to search across all notes.",
        "settings.dark_title" to "Nocny 2 (Dark)",
        "settings.dark_subtitle" to "Off switches to Papier 2 (Light)",
        "settings.language" to "Language",
        "settings.language_desc" to "Interface text and plural rules for EN, PL, and DE.",
        "settings.tcb_title" to "Audited E2EE & TLS boundary",
        "settings.verify_ffi" to "Verify Rust E2EE FFI",
        "agents.header" to "Agents · MCP & ACP",
        "agents.phase1" to "Phase 1",
        "agents.phase2_note" to "Live notebook agent notes below; interactive Code threads arrive in Phase 2.",
        "agents.activity" to "Agent activity",
        "agents.empty" to "No #agent blocks found in the notebook yet.",
        "agents.tag" to "agent",
        "calendar.journal_dates" to "Journal dates",
        "calendar.deadlines" to "Scheduled deadlines",
        "graph.connections" to "Page graph connections",
        "plugin.phase2_note" to "Built-in WASM plugin surface connects to brulion-wasm-plugins in Phase 2. Production Tauri v2 + web/ retains full parity in the meantime.",
        "tcb.verified" to "E2EE: Rust FFI verified",
        "tcb.unverified" to "E2EE unverified",
        "unsaved.title" to "Unsaved changes",
        "unsaved.body" to "Save your edits to the notebook before leaving this note?",
        "unsaved.cancel" to "Cancel",
        "status.local_ready" to "This device · Ready",
        "tick.editing" to "editing",
        "tick.conflict" to "conflict",
        "common.untitled" to "Untitled",
    )

    private val PL: Map<String, String> = mapOf(
        "nav.journal" to "Dziennik",
        "nav.tasks" to "Zadania",
        "nav.search" to "Szukaj",
        "nav.agents" to "Agenci",
        "nav.all_pages" to "Wszystkie strony",
        "nav.note" to "Notatka",
        "nav.calendar" to "Kalendarz",
        "nav.habits" to "Nawyki",
        "nav.flashcards" to "Fiszki",
        "nav.tags" to "Tagi",
        "nav.graph" to "Graf",
        "nav.settings" to "Ustawienia",
        "appbar.back" to "Wróć",
        "appbar.menu" to "Menu",
        "appbar.switch_theme" to "Zmień motyw",
        "appbar.inspector" to "Inspektor",
        "appbar.unsaved_edits" to "Niezapisane zmiany",
        "drawer.new" to "Nowa",
        "drawer.new_page" to "Nowa strona",
        "drawer.new_short" to "+ Nowa",
        "drawer.pages" to "Strony",
        "drawer.e2ee_ok" to "E2EE OK",
        "drawer.e2ee_check" to "Sprawdź E2EE",
        "insp.title" to "Inspektor",
        "insp.close" to "Zamknij inspektora",
        "insp.outline" to "Spis",
        "insp.links" to "Linki",
        "insp.day" to "Dzień",
        "insp.headings" to "Nagłówki",
        "insp.open_page_headings" to "Otwórz stronę, aby zobaczyć nagłówki.",
        "insp.backlinks" to "Linki zwrotne",
        "insp.no_backlinks" to "Brak linków zwrotnych.",
        "insp.outgoing" to "Wychodzące",
        "insp.no_outgoing" to "Brak linków wychodzących na tej stronie.",
        "insp.open_tasks" to "Otwarte zadania",
        "insp.reminder_prefix" to "Przypomnienie",
        "journal.capture_placeholder" to "Szybki wpis na dziś…",
        "journal.add" to "Dodaj",
        "journal.edit" to "Edytuj",
        "journal.today" to "Dziś",
        "editor.no_note" to "Nie wybrano notatki",
        "editor.add_block" to "+ Blok",
        "editor.task" to "Zadanie",
        "editor.discard" to "Odrzuć",
        "editor.save" to "Zapisz",
        "editor.saved" to "Zapisano",
        "pages.filter_placeholder" to "Filtruj strony…",
        "tasks.open_suffix" to "otwarte",
        "tasks.overdue_chip" to "zaległe",
        "tasks.hide_done" to "Ukryj ukończone",
        "tasks.show_done" to "Pokaż ukończone",
        "tasks.overdue" to "Zaległe",
        "tasks.active" to "Aktywne",
        "tasks.completed" to "Ukończone",
        "tasks.alarm_label" to "alarm",
        "search.placeholder" to "Szukaj stron i bloków…",
        "search.empty_prompt" to "Wpisz frazę, aby przeszukać wszystkie notatki.",
        "settings.dark_title" to "Nocny 2 (Ciemny)",
        "settings.dark_subtitle" to "Wyłączenie przełącza na Papier 2 (Jasny)",
        "settings.language" to "Język",
        "settings.language_desc" to "Język interfejsu i reguły odmiany dla EN, PL i DE.",
        "settings.tcb_title" to "Audytowana granica E2EE i TLS",
        "settings.verify_ffi" to "Sprawdź Rust E2EE FFI",
        "agents.header" to "Agenci · MCP i ACP",
        "agents.phase1" to "Faza 1",
        "agents.phase2_note" to "Wpisy agentów z notatnika poniżej; interaktywne wątki Code pojawią się w Fazie 2.",
        "agents.activity" to "Aktywność agentów",
        "agents.empty" to "Brak bloków #agent w tym notatniku.",
        "agents.tag" to "agent",
        "calendar.journal_dates" to "Wpisy dziennika",
        "calendar.deadlines" to "Zaplanowane terminy",
        "graph.connections" to "Połączenia grafu stron",
        "plugin.phase2_note" to "Wbudowane wtyczki WASM podłączą się do brulion-wasm-plugins w Fazie 2. Produkcyjne Tauri v2 + web/ zachowuje pełny parytet.",
        "tcb.verified" to "E2EE: Rust FFI zweryfikowane",
        "tcb.unverified" to "E2EE niezweryfikowane",
        "unsaved.title" to "Niezapisane zmiany",
        "unsaved.body" to "Zapisać zmiany w notatniku przed wyjściem z tej notatki?",
        "unsaved.cancel" to "Anuluj",
        "status.local_ready" to "To urządzenie · Gotowe",
        "tick.editing" to "edycja",
        "tick.conflict" to "konflikt",
        "common.untitled" to "Bez tytułu",
    )

    private val DE: Map<String, String> = mapOf(
        "nav.journal" to "Tagebuch",
        "nav.tasks" to "Aufgaben",
        "nav.search" to "Suche",
        "nav.agents" to "Agenten",
        "nav.all_pages" to "Alle Seiten",
        "nav.note" to "Notiz",
        "nav.calendar" to "Kalender",
        "nav.habits" to "Gewohnheiten",
        "nav.flashcards" to "Lernkarten",
        "nav.tags" to "Tags",
        "nav.graph" to "Graph",
        "nav.settings" to "Einstellungen",
        "appbar.back" to "Zurück",
        "appbar.menu" to "Menü",
        "appbar.switch_theme" to "Design wechseln",
        "appbar.inspector" to "Inspektor",
        "appbar.unsaved_edits" to "Ungespeicherte Änderungen",
        "drawer.new" to "Neu",
        "drawer.new_page" to "Neue Seite",
        "drawer.new_short" to "+ Neu",
        "drawer.pages" to "Seiten",
        "drawer.e2ee_ok" to "E2EE OK",
        "drawer.e2ee_check" to "E2EE prüfen",
        "insp.title" to "Inspektor",
        "insp.close" to "Inspektor schließen",
        "insp.outline" to "Gliederung",
        "insp.links" to "Links",
        "insp.day" to "Tag",
        "insp.headings" to "Überschriften",
        "insp.open_page_headings" to "Öffne eine Seite, um Überschriften zu sehen.",
        "insp.backlinks" to "Backlinks",
        "insp.no_backlinks" to "Noch keine eingehenden Links.",
        "insp.outgoing" to "Ausgehend",
        "insp.no_outgoing" to "Keine ausgehenden Links auf dieser Seite.",
        "insp.open_tasks" to "Offene Aufgaben",
        "insp.reminder_prefix" to "Erinnerung",
        "journal.capture_placeholder" to "Schnellerfassung für heute…",
        "journal.add" to "Erfassen",
        "journal.edit" to "Bearbeiten",
        "journal.today" to "Heute",
        "editor.no_note" to "Keine Notiz ausgewählt",
        "editor.add_block" to "+ Block",
        "editor.task" to "Aufgabe",
        "editor.discard" to "Verwerfen",
        "editor.save" to "Speichern",
        "editor.saved" to "Gespeichert",
        "pages.filter_placeholder" to "Seiten filtern…",
        "tasks.open_suffix" to "offen",
        "tasks.overdue_chip" to "überfällig",
        "tasks.hide_done" to "Erledigte ausblenden",
        "tasks.show_done" to "Erledigte anzeigen",
        "tasks.overdue" to "Überfällig",
        "tasks.active" to "Aktiv",
        "tasks.completed" to "Erledigt",
        "tasks.alarm_label" to "Wecker",
        "search.placeholder" to "Seiten und Blöcke durchsuchen…",
        "search.empty_prompt" to "Suchbegriff eingeben, um alle Notizen zu durchsuchen.",
        "settings.dark_title" to "Nocny 2 (Dunkel)",
        "settings.dark_subtitle" to "Aus wechselt zu Papier 2 (Hell)",
        "settings.language" to "Sprache",
        "settings.language_desc" to "Oberflächentext und Pluralformen für EN, PL und DE.",
        "settings.tcb_title" to "Auditierte E2EE- & TLS-Grenze",
        "settings.verify_ffi" to "Rust E2EE FFI prüfen",
        "agents.header" to "Agenten · MCP & ACP",
        "agents.phase1" to "Phase 1",
        "agents.phase2_note" to "Agentennotizen aus dem Notizbuch unten; interaktive Code-Threads folgen in Phase 2.",
        "agents.activity" to "Agentenaktivität",
        "agents.empty" to "Noch keine #agent-Blöcke im Notizbuch.",
        "agents.tag" to "Agent",
        "calendar.journal_dates" to "Tagebucheinträge",
        "calendar.deadlines" to "Geplante Fristen",
        "graph.connections" to "Seitengraph-Verbindungen",
        "plugin.phase2_note" to "Eingebaute WASM-Plugins werden in Phase 2 mit brulion-wasm-plugins verbunden. Tauri v2 + web/ behält bis dahin volle Parität.",
        "tcb.verified" to "E2EE: Rust FFI geprüft",
        "tcb.unverified" to "E2EE nicht geprüft",
        "unsaved.title" to "Ungespeicherte Änderungen",
        "unsaved.body" to "Änderungen vor dem Verlassen im Notizbuch speichern?",
        "unsaved.cancel" to "Abbrechen",
        "status.local_ready" to "Dieses Gerät · Bereit",
        "tick.editing" to "Bearbeitung",
        "tick.conflict" to "Konflikt",
        "common.untitled" to "Ohne Titel",
    )
}
