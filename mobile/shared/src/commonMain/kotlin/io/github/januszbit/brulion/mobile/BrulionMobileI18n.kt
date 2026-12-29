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
        MobileDestination.Calendar -> t(locale, "nav.calendar")
        MobileDestination.Tasks -> t(locale, "nav.tasks")
        MobileDestination.Flashcards -> t(locale, "nav.flashcards")
        MobileDestination.Habits -> t(locale, "nav.habits")
        MobileDestination.Gym -> t(locale, "nav.gym")
        MobileDestination.Canvas -> t(locale, "nav.canvas")
        MobileDestination.Bases -> t(locale, "nav.bases")
        MobileDestination.AllPages -> t(locale, "nav.all_pages")
        MobileDestination.Tags -> t(locale, "nav.tags")
        MobileDestination.Graph -> t(locale, "nav.graph")
        MobileDestination.Search -> t(locale, "nav.search")
        MobileDestination.Attachments -> t(locale, "nav.attachments")
        MobileDestination.Agents -> t(locale, "nav.agents")
        MobileDestination.Projects -> t(locale, "nav.projects")
        MobileDestination.Extensions -> t(locale, "nav.extensions")
        MobileDestination.Extension -> t(locale, "nav.extension")
        MobileDestination.Settings -> t(locale, "nav.settings")
        MobileDestination.Page -> t(locale, "nav.note")
        MobileDestination.Pdf -> t(locale, "nav.pdf")
        MobileDestination.WebViewer -> t(locale, "nav.web_viewer")
    }

    fun settingsSectionLabel(locale: MobileLocale, section: MobileSettingsSection): String =
        t(locale, "settings.sec.${section.id}")

    fun auxiliaryViewLabel(locale: MobileLocale, view: MobileAuxiliaryView): String =
        t(locale, view.titleKey)

    /**
     * Resolves a canonical key through Blood's `brulion_blood_i18n_translate` C11 ABI
     * when available, falling back to the local trilingual catalog for mobile-only keys.
     */
    fun translateWithBridge(
        engine: BrulionEngine?,
        locale: MobileLocale,
        key: String,
        count: Long? = null,
    ): String {
        if (engine != null) {
            val fromBlood = engine.i18nTranslate(locale.code, key, count)
            if (fromBlood.isNotBlank() && fromBlood != key) {
                return fromBlood
            }
        }
        return t(locale, key)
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

    private val EN_WEEKDAYS = arrayOf("Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday")
    private val PL_WEEKDAYS = arrayOf("Niedziela", "Poniedziałek", "Wtorek", "Środa", "Czwartek", "Piątek", "Sobota")
    private val DE_WEEKDAYS = arrayOf("Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag")

    private val EN_MONTHS = arrayOf(
        "January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November", "December",
    )
    private val PL_MONTHS_GEN = arrayOf(
        "stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca",
        "lipca", "sierpnia", "września", "października", "listopada", "grudnia",
    )
    private val DE_MONTHS = arrayOf(
        "Januar", "Februar", "März", "April", "Mai", "Juni",
        "Juli", "August", "September", "Oktober", "November", "Dezember",
    )

    fun formatDayEyebrowHeadingBadge(
        locale: MobileLocale,
        iso: String,
        todayIso: String,
    ): Triple<String, String, String> {
        val parts = BrulionIsoDates.parse(iso) ?: return Triple(t(locale, "nav.journal"), iso, "")
        val dow = BrulionIsoDates.dayOfWeek(parts)
        val weekday = when (locale) {
            MobileLocale.En -> EN_WEEKDAYS[dow]
            MobileLocale.Pl -> PL_WEEKDAYS[dow]
            MobileLocale.De -> DE_WEEKDAYS[dow]
        }
        val heading = when (locale) {
            MobileLocale.En -> "${EN_MONTHS[parts.month - 1]} ${parts.day}, ${parts.year}"
            MobileLocale.Pl -> "${parts.day} ${PL_MONTHS_GEN[parts.month - 1]} ${parts.year}"
            MobileLocale.De -> "${parts.day}. ${DE_MONTHS[parts.month - 1]} ${parts.year}"
        }
        val yesterdayIso = BrulionIsoDates.addDays(todayIso, -1L)
        return when (iso) {
            todayIso -> when (locale) {
                MobileLocale.En -> Triple("Today · $weekday", heading, "Today")
                MobileLocale.Pl -> Triple("Dziś · $weekday", heading, "Dziś")
                MobileLocale.De -> Triple("Heute · $weekday", heading, "Heute")
            }
            yesterdayIso -> when (locale) {
                MobileLocale.En -> Triple("Yesterday · $weekday", heading, "Yesterday")
                MobileLocale.Pl -> Triple("Wczoraj · $weekday", heading, "Wczoraj")
                MobileLocale.De -> Triple("Gestern · $weekday", heading, "Gestern")
            }
            else -> Triple(weekday, heading, "")
        }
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
        "nav.gym" to "Gym",
        "nav.canvas" to "Canvas",
        "nav.bases" to "Bases",
        "nav.attachments" to "Attachments",
        "nav.projects" to "Projects",
        "nav.extensions" to "Extensions",
        "nav.extension" to "Extension",
        "nav.pdf" to "PDF",
        "nav.web_viewer" to "Web viewer",
        "aux.start" to "Start",
        "aux.intro" to "Introduction",
        "aux.drawing_board" to "Drawing board",
        "aux.scan" to "Scan",
        "aux.backups" to "Backups",
        "aux.logs" to "Logs",
        "settings.sec.appearance" to "Appearance",
        "settings.sec.editor" to "Editor",
        "settings.sec.layout" to "Layout",
        "settings.sec.shortcuts" to "Shortcuts",
        "settings.sec.language" to "Language",
        "settings.sec.vault" to "Vault",
        "settings.sec.sync" to "Sync",
        "settings.sec.ai" to "AI",
        "settings.sec.media" to "Media",
        "settings.sec.security" to "Security",
        "settings.sec.reminders" to "Reminders",
        "settings.sec.backups" to "Backups",
        "settings.sec.system" to "System",
        "settings.sec.about" to "About",
        "settings.sec.integrations" to "Integrations",
        "settings.sec.automation" to "Automation",
        "settings.sec.io" to "Import & export",
        "settings.sec.publish" to "Publish",
        "settings.sec.extensions" to "Extensions",
        "settings.sec.android" to "Android",
        "draw.pen" to "Pen",
        "draw.highlighter" to "Highlighter",
        "draw.eraser" to "Eraser",
        "draw.undo" to "Undo",
        "draw.clear" to "Clear",
        "draw.save" to "Save drawing",
        "scan.notice" to "Document scanning requires an external host vision runtime and does not request the CAMERA permission here.",
        "scan.run" to "Check scanner runtime",
        "logs.refresh" to "Refresh logs",
        "logs.clear" to "Clear logs",
        "logs.empty" to "No diagnostic events recorded yet.",
        "backups.create" to "Create backup",
        "reminders.locked_title" to "Locked",
        "reminders.reconcile" to "Reconcile reminders",
        "lock.screen_protect" to "Protect screen (FLAG_SECURE)",
        "lock.app_lock" to "Lock app preview",
        "lock.cover_title" to "Brulion is locked",
        "lock.cover_subtitle" to "Enter your PIN or passphrase to unlock this notebook.",
        "lock.pin_placeholder" to "PIN or passphrase…",
        "lock.unlock_action" to "Unlock",
        "lock.lock_now" to "Lock now",
        "lock.configure_pin" to "Set PIN",
        "lock.pin_configured" to "PIN configured",
        "lock.pin_not_configured" to "No PIN set yet",
        "lock.new_pin_placeholder" to "New PIN (min. 4 chars)…",
        "lock.current_pin_placeholder" to "Current PIN…",
        "lock.remove_pin" to "Remove PIN",
        "lock.wrong_pin" to "Could not unlock: wrong PIN or passphrase.",
        "lock.pin_saved" to "App Lock PIN saved",
        "lock.pin_removed" to "App Lock PIN removed",
        "lock.hint_prefix" to "Hint",
        "e2ee.title" to "Encrypted note (.mdenc)",
        "e2ee.password_placeholder" to "Note password…",
        "e2ee.encrypt_note" to "Encrypt active note",
        "e2ee.lock_note" to "Lock note",
        "e2ee.unlock_note" to "Unlock note",
        "e2ee.refresh_status" to "Check status",
        "e2ee.state_encrypted_locked" to "Encrypted · Locked",
        "e2ee.state_encrypted_unlocked" to "Encrypted · Unlocked",
        "e2ee.state_plaintext" to "Not encrypted",
        "e2ee.no_active_note" to "Open a note to manage whole-note encryption.",
        "e2ee.encrypted_toast" to "Encrypted note with ChaCha20-Poly1305",
        "e2ee.locked_toast" to "Encrypted note locked",
        "e2ee.unlocked_toast" to "Encrypted note unlocked",
        "host.tls_required" to "HTTPS/TLS host transport required",
        "host.runtime_required" to "External host runtime required",
        "host.delegate_rust" to "Routed fail-closed to Rust FFI",
        "drawer.auxiliary" to "Tools",
        "drawer.more" to "More",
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
        "nav.gym" to "Siłownia",
        "nav.canvas" to "Tablica",
        "nav.bases" to "Bazy",
        "nav.attachments" to "Załączniki",
        "nav.projects" to "Projekty",
        "nav.extensions" to "Rozszerzenia",
        "nav.extension" to "Rozszerzenie",
        "nav.pdf" to "PDF",
        "nav.web_viewer" to "Przeglądarka WWW",
        "aux.start" to "Start",
        "aux.intro" to "Wprowadzenie",
        "aux.drawing_board" to "Szkicownik",
        "aux.scan" to "Skanowanie",
        "aux.backups" to "Kopie zapasowe",
        "aux.logs" to "Logi",
        "settings.sec.appearance" to "Wygląd",
        "settings.sec.editor" to "Edytor",
        "settings.sec.layout" to "Układ",
        "settings.sec.shortcuts" to "Skróty",
        "settings.sec.language" to "Język",
        "settings.sec.vault" to "Notatnik",
        "settings.sec.sync" to "Synchronizacja",
        "settings.sec.ai" to "AI",
        "settings.sec.media" to "Media",
        "settings.sec.security" to "Bezpieczeństwo",
        "settings.sec.reminders" to "Przypomnienia",
        "settings.sec.backups" to "Kopie zapasowe",
        "settings.sec.system" to "System",
        "settings.sec.about" to "O aplikacji",
        "settings.sec.integrations" to "Integracje",
        "settings.sec.automation" to "Automatyzacja",
        "settings.sec.io" to "Import i eksport",
        "settings.sec.publish" to "Publikacja",
        "settings.sec.extensions" to "Rozszerzenia",
        "settings.sec.android" to "Android",
        "draw.pen" to "Pióro",
        "draw.highlighter" to "Zakreślacz",
        "draw.eraser" to "Gumka",
        "draw.undo" to "Cofnij",
        "draw.clear" to "Wyczyść",
        "draw.save" to "Zapisz rysunek",
        "scan.notice" to "Skanowanie dokumentów wymaga zewnętrznego środowiska wizyjnego i nie żąda tu uprawnienia CAMERA.",
        "scan.run" to "Sprawdź środowisko skanera",
        "logs.refresh" to "Odśwież logi",
        "logs.clear" to "Wyczyść logi",
        "logs.empty" to "Brak zapisanych zdarzeń diagnostycznych.",
        "backups.create" to "Utwórz kopię zapasową",
        "reminders.locked_title" to "Zablokowane",
        "reminders.reconcile" to "Uzgodnij przypomnienia",
        "lock.screen_protect" to "Ochrona ekranu (FLAG_SECURE)",
        "lock.app_lock" to "Zablokuj podgląd aplikacji",
        "lock.cover_title" to "Brulion jest zablokowany",
        "lock.cover_subtitle" to "Wprowadź kod PIN lub hasło, aby odblokować ten notatnik.",
        "lock.pin_placeholder" to "Kod PIN lub hasło…",
        "lock.unlock_action" to "Odblokuj",
        "lock.lock_now" to "Zablokuj teraz",
        "lock.configure_pin" to "Ustaw PIN",
        "lock.pin_configured" to "PIN skonfigurowany",
        "lock.pin_not_configured" to "Nie ustawiono jeszcze kodu PIN",
        "lock.new_pin_placeholder" to "Nowy PIN (min. 4 znaki)…",
        "lock.current_pin_placeholder" to "Obecny PIN…",
        "lock.remove_pin" to "Usuń PIN",
        "lock.wrong_pin" to "Nie udało się odblokować: błędny PIN lub hasło.",
        "lock.pin_saved" to "Kod PIN blokady zapisany",
        "lock.pin_removed" to "Kod PIN blokady usunięty",
        "lock.hint_prefix" to "Podpowiedź",
        "e2ee.title" to "Szyfrowana notatka (.mdenc)",
        "e2ee.password_placeholder" to "Hasło notatki…",
        "e2ee.encrypt_note" to "Zaszyfruj aktywną notatkę",
        "e2ee.lock_note" to "Zablokuj notatkę",
        "e2ee.unlock_note" to "Odblokuj notatkę",
        "e2ee.refresh_status" to "Sprawdź stan",
        "e2ee.state_encrypted_locked" to "Zaszyfrowana · Zablokowana",
        "e2ee.state_encrypted_unlocked" to "Zaszyfrowana · Odblokowana",
        "e2ee.state_plaintext" to "Nieszyfrowana",
        "e2ee.no_active_note" to "Otwórz notatkę, aby zarządzać szyfrowaniem.",
        "e2ee.encrypted_toast" to "Zaszyfrowano notatkę (ChaCha20-Poly1305)",
        "e2ee.locked_toast" to "Zaszyfrowana notatka zablokowana",
        "e2ee.unlocked_toast" to "Zaszyfrowana notatka odblokowana",
        "host.tls_required" to "Wymagany transport HTTPS/TLS hosta",
        "host.runtime_required" to "Wymagane zewnętrzne środowisko hosta",
        "host.delegate_rust" to "Przekierowano fail-closed do Rust FFI",
        "drawer.auxiliary" to "Narzędzia",
        "drawer.more" to "Więcej",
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
        "nav.gym" to "Training",
        "nav.canvas" to "Leinwand",
        "nav.bases" to "Datenbanken",
        "nav.attachments" to "Anhänge",
        "nav.projects" to "Projekte",
        "nav.extensions" to "Erweiterungen",
        "nav.extension" to "Erweiterung",
        "nav.pdf" to "PDF",
        "nav.web_viewer" to "Webansicht",
        "aux.start" to "Start",
        "aux.intro" to "Einführung",
        "aux.drawing_board" to "Zeichenfläche",
        "aux.scan" to "Scannen",
        "aux.backups" to "Sicherungen",
        "aux.logs" to "Protokolle",
        "settings.sec.appearance" to "Erscheinungsbild",
        "settings.sec.editor" to "Editor",
        "settings.sec.layout" to "Layout",
        "settings.sec.shortcuts" to "Tastenkürzel",
        "settings.sec.language" to "Sprache",
        "settings.sec.vault" to "Notizbuch",
        "settings.sec.sync" to "Synchronisierung",
        "settings.sec.ai" to "KI",
        "settings.sec.media" to "Medien",
        "settings.sec.security" to "Sicherheit",
        "settings.sec.reminders" to "Erinnerungen",
        "settings.sec.backups" to "Sicherungen",
        "settings.sec.system" to "System",
        "settings.sec.about" to "Über",
        "settings.sec.integrations" to "Integrationen",
        "settings.sec.automation" to "Automatisierung",
        "settings.sec.io" to "Import & Export",
        "settings.sec.publish" to "Veröffentlichen",
        "settings.sec.extensions" to "Erweiterungen",
        "settings.sec.android" to "Android",
        "draw.pen" to "Stift",
        "draw.highlighter" to "Textmarker",
        "draw.eraser" to "Radierer",
        "draw.undo" to "Rückgängig",
        "draw.clear" to "Leeren",
        "draw.save" to "Zeichnung speichern",
        "scan.notice" to "Das Scannen von Dokumenten erfordert eine externe Host-Laufzeit und fragt hier keine CAMERA-Berechtigung an.",
        "scan.run" to "Scanner-Laufzeit prüfen",
        "logs.refresh" to "Protokolle aktualisieren",
        "logs.clear" to "Protokolle leeren",
        "logs.empty" to "Noch keine Diagnoseereignisse vorhanden.",
        "backups.create" to "Sicherung erstellen",
        "reminders.locked_title" to "Gesperrt",
        "reminders.reconcile" to "Erinnerungen abgleichen",
        "lock.screen_protect" to "Bildschirmschutz (FLAG_SECURE)",
        "lock.app_lock" to "App-Vorschau sperren",
        "lock.cover_title" to "Brulion ist gesperrt",
        "lock.cover_subtitle" to "Gib deine PIN oder Passphrase ein, um dieses Notizbuch zu entsperren.",
        "lock.pin_placeholder" to "PIN oder Passphrase…",
        "lock.unlock_action" to "Entsperren",
        "lock.lock_now" to "Jetzt sperren",
        "lock.configure_pin" to "PIN festlegen",
        "lock.pin_configured" to "PIN eingerichtet",
        "lock.pin_not_configured" to "Noch keine PIN festgelegt",
        "lock.new_pin_placeholder" to "Neue PIN (mind. 4 Zeichen)…",
        "lock.current_pin_placeholder" to "Aktuelle PIN…",
        "lock.remove_pin" to "PIN entfernen",
        "lock.wrong_pin" to "Entsperren fehlgeschlagen: falsche PIN oder Passphrase.",
        "lock.pin_saved" to "App-Sperr-PIN gespeichert",
        "lock.pin_removed" to "App-Sperr-PIN entfernt",
        "lock.hint_prefix" to "Hinweis",
        "e2ee.title" to "Verschlüsselte Notiz (.mdenc)",
        "e2ee.password_placeholder" to "Notiz-Passwort…",
        "e2ee.encrypt_note" to "Aktive Notiz verschlüsseln",
        "e2ee.lock_note" to "Notiz sperren",
        "e2ee.unlock_note" to "Notiz entsperren",
        "e2ee.refresh_status" to "Status prüfen",
        "e2ee.state_encrypted_locked" to "Verschlüsselt · Gesperrt",
        "e2ee.state_encrypted_unlocked" to "Verschlüsselt · Entsperrt",
        "e2ee.state_plaintext" to "Nicht verschlüsselt",
        "e2ee.no_active_note" to "Öffne eine Notiz, um die Verschlüsselung zu verwalten.",
        "e2ee.encrypted_toast" to "Notiz mit ChaCha20-Poly1305 verschlüsselt",
        "e2ee.locked_toast" to "Verschlüsselte Notiz gesperrt",
        "e2ee.unlocked_toast" to "Verschlüsselte Notiz entsperrt",
        "host.tls_required" to "HTTPS/TLS-Hosttransport erforderlich",
        "host.runtime_required" to "Externe Host-Laufzeit erforderlich",
        "host.delegate_rust" to "Fail-closed an Rust FFI weitergeleitet",
        "drawer.auxiliary" to "Werkzeuge",
        "drawer.more" to "Mehr",
        "common.untitled" to "Ohne Titel",
    )
}
