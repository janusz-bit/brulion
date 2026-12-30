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
            "unlocked_keys" -> when (locale) {
                MobileLocale.En -> if (cat == MobilePluralCategory.One) "$count unlocked key" else "$count unlocked keys"
                MobileLocale.Pl -> when (cat) {
                    MobilePluralCategory.One -> "$count odblokowany klucz"
                    MobilePluralCategory.Few -> "$count odblokowane klucze"
                    else -> "$count odblokowanych kluczy"
                }
                MobileLocale.De -> if (cat == MobilePluralCategory.One) "$count entsperrter Schlüssel" else "$count entsperrte Schlüssel"
            }
            "scheduled_reminders" -> when (locale) {
                MobileLocale.En -> if (cat == MobilePluralCategory.One) "$count scheduled reminder" else "$count scheduled reminders"
                MobileLocale.Pl -> when (cat) {
                    MobilePluralCategory.One -> "$count zaplanowane przypomnienie"
                    MobilePluralCategory.Few -> "$count zaplanowane przypomnienia"
                    else -> "$count zaplanowanych przypomnień"
                }
                MobileLocale.De -> if (cat == MobilePluralCategory.One) "$count geplante Erinnerung" else "$count geplante Erinnerungen"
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

    fun screenProtectionSummary(
        locale: MobileLocale,
        enabled: Boolean,
        appLocked: Boolean,
        noteEncrypted: Boolean,
        alwaysOn: Boolean,
    ): String {
        val status = t(locale, if (enabled) "lock.screen_protected_active" else "lock.screen_protected_inactive")
        val reasons = buildList {
            if (appLocked) {
                add(when (locale) {
                    MobileLocale.En -> "app locked"
                    MobileLocale.Pl -> "aplikacja zablokowana"
                    MobileLocale.De -> "App gesperrt"
                })
            }
            if (noteEncrypted) {
                add(when (locale) {
                    MobileLocale.En -> "encrypted note open"
                    MobileLocale.Pl -> "otwarta szyfrowana notatka"
                    MobileLocale.De -> "verschlüsselte Notiz geöffnet"
                })
            }
            if (alwaysOn) {
                add(when (locale) {
                    MobileLocale.En -> "always on"
                    MobileLocale.Pl -> "zawsze włączone"
                    MobileLocale.De -> "immer aktiv"
                })
            }
        }
        return if (reasons.isEmpty()) status else "$status (${reasons.joinToString(", ")})"
    }

    fun tcbStatusLine(locale: MobileLocale, report: CryptoTcbReport): String = when {
        report.bloodFailClosedVerified && report.rustFfiAvailable -> when (locale) {
            MobileLocale.En -> "Verified · notes routed to audited encryption engine"
            MobileLocale.Pl -> "Zweryfikowano · notatki kierowane do audytowanego silnika szyfrowania"
            MobileLocale.De -> "Geprüft · Notizen werden über die auditierte Verschlüsselungs-Engine verarbeitet"
        }
        else -> when (locale) {
            MobileLocale.En -> "Could not verify encryption boundary"
            MobileLocale.Pl -> "Nie udało się zweryfikować granicy szyfrowania"
            MobileLocale.De -> "Verschlüsselungsgrenze konnte nicht geprüft werden"
        }
    }

    fun tcbVersionsLine(locale: MobileLocale, report: CryptoTcbReport): String = when (locale) {
        MobileLocale.En -> "Core v${report.bloodVersion} · Encryption v${report.rustVersion}"
        MobileLocale.Pl -> "Rdzeń v${report.bloodVersion} · Szyfrowanie v${report.rustVersion}"
        MobileLocale.De -> "Kern v${report.bloodVersion} · Verschlüsselung v${report.rustVersion}"
    }

    fun aboutSummary(
        locale: MobileLocale,
        bloodVersion: String,
        rustVersion: String,
        viewCount: Int,
        sectionCount: Int,
        toolCount: Int,
    ): String = when (locale) {
        MobileLocale.En -> "Brulion Mobile · Core v$bloodVersion · Encryption v$rustVersion · $viewCount views · $sectionCount settings sections · $toolCount tools"
        MobileLocale.Pl -> "Brulion Mobile · Rdzeń v$bloodVersion · Szyfrowanie v$rustVersion · widoki: $viewCount · sekcje ustawień: $sectionCount · narzędzia: $toolCount"
        MobileLocale.De -> "Brulion Mobile · Kern v$bloodVersion · Verschlüsselung v$rustVersion · $viewCount Ansichten · $sectionCount Einstellungsbereiche · $toolCount Werkzeuge"
    }

    fun androidPrivacySummary(locale: MobileLocale, screenProtected: Boolean): String {
        val screenState = t(locale, if (screenProtected) "lock.screen_protected_active" else "lock.screen_protected_inactive")
        return when (locale) {
            MobileLocale.En -> "Uses exact alarms and notifications only when allowed. $screenState. No camera, microphone, or network-state permissions."
            MobileLocale.Pl -> "Używa dokładnych alarmów i powiadomień tylko po udzieleniu zgody. $screenState. Bez uprawnień aparatu, mikrofonu ani stanu sieci."
            MobileLocale.De -> "Nutzt exakte Wecker und Benachrichtigungen nur mit Erlaubnis. $screenState. Keine Kamera-, Mikrofon- oder Netzwerkstatus-Berechtigungen."
        }
    }

    fun settingsSectionReadyBody(locale: MobileLocale, sectionLabel: String): String = when (locale) {
        MobileLocale.En -> "Settings section “$sectionLabel” is ready on this device."
        MobileLocale.Pl -> "Sekcja ustawień „$sectionLabel” jest gotowa na tym urządzeniu."
        MobileLocale.De -> "Der Einstellungsbereich „$sectionLabel“ ist auf diesem Gerät bereit."
    }

    fun remindersUpcomingSummary(locale: MobileLocale, scheduledCount: Int): String = when (locale) {
        MobileLocale.En -> "No reminders due yet. ${tp(locale, "scheduled_reminders", scheduledCount)} in this notebook."
        MobileLocale.Pl -> "Brak zaległych przypomnień. W tym notatniku: ${tp(locale, "scheduled_reminders", scheduledCount)}."
        MobileLocale.De -> "Noch keine fälligen Erinnerungen. In diesem Notizbuch: ${tp(locale, "scheduled_reminders", scheduledCount)}."
    }

    fun hostStatusHeading(locale: MobileLocale, kind: HostStatusKind): String = when (kind) {
        HostStatusKind.Ok -> t(locale, "status.local_ready")
        HostStatusKind.DelegateRustFfi -> t(locale, "host.delegate_rust")
        HostStatusKind.HostTlsRequired -> t(locale, "host.tls_required")
        HostStatusKind.HostRuntimeRequired -> t(locale, "host.runtime_required")
        HostStatusKind.Error -> t(locale, "common.error")
    }

    fun t(locale: MobileLocale, key: String): String = when (locale) {
        MobileLocale.En -> EN[key] ?: key
        MobileLocale.Pl -> PL[key] ?: EN[key] ?: key
        MobileLocale.De -> DE[key] ?: EN[key] ?: key
    }

    /** Verifies 100% key parity across EN, PL, and DE and enforces `docs/UI-COPY.md` hygiene. */
    fun verifyTrilingualParity(): Boolean {
        if (EN.keys != PL.keys || EN.keys != DE.keys) return false
        val forbiddenTokens = listOf(
            "...",
            "(s)",
            "->",
            "FLAG_SECURE",
            "delegate_rust_ffi",
            "host_tls_required",
            "host_runtime_required",
            "keys=",
        )
        for (table in listOf(EN, PL, DE)) {
            for ((_, value) in table) {
                if (value.isBlank()) return false
                if (forbiddenTokens.any { value.contains(it) }) return false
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
        "editor.mode_outliner" to "Outliner",
        "editor.mode_source" to "Source",
        "editor.indent" to "Indent",
        "editor.outdent" to "Outdent",
        "editor.move_up" to "Move up",
        "editor.move_down" to "Move down",
        "editor.delete_block" to "Delete block",
        "editor.fold" to "Fold block",
        "editor.unfold" to "Unfold block",
        "editor.frontmatter" to "Properties (anchored)",
        "editor.wikilink_blocked" to "Blocked link outside this notebook.",
        "editor.wikilink_not_found" to "Could not find linked note",
        "editor.block_moved" to "Block moved",
        "editor.block_deleted" to "Block deleted",
        "editor.source_placeholder" to "Markdown source…",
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
        "settings.tcb_title" to "Encryption and security",
        "settings.verify_ffi" to "Verify encryption",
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
        "tcb.verified" to "Encryption verified",
        "tcb.unverified" to "Encryption unverified",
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
        "scan.notice" to "Import documents from device storage without requesting camera permission.",
        "scan.run" to "Check scanner support",
        "logs.refresh" to "Refresh logs",
        "logs.clear" to "Clear logs",
        "logs.empty" to "No diagnostic events recorded yet.",
        "backups.create" to "Create backup",
        "reminders.locked_title" to "Locked",
        "reminders.locked_body" to "Unlock the app to view reminder details.",
        "reminders.reconcile" to "Reconcile reminders",
        "reminders.idle_prompt" to "Tap “Reconcile reminders” to scan reminders in this notebook.",
        "reminders.empty" to "No reminders found in this notebook.",
        "lock.screen_protect" to "Block screenshots and previews",
        "lock.screen_protected_active" to "Screen protection active",
        "lock.screen_protected_inactive" to "Screen protection off",
        "lock.status_error" to "Could not read App Lock status.",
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
        "e2ee.encrypt_error" to "Could not encrypt note.",
        "e2ee.lock_error" to "Could not lock encrypted note.",
        "e2ee.unlock_error" to "Could not unlock encrypted note.",
        "e2ee.state_encrypted_locked" to "Encrypted · Locked",
        "e2ee.state_encrypted_unlocked" to "Encrypted · Unlocked",
        "e2ee.state_plaintext" to "Not encrypted",
        "e2ee.no_active_note" to "Open a note to manage whole-note encryption.",
        "e2ee.encrypted_toast" to "Encrypted note with ChaCha20-Poly1305",
        "e2ee.locked_toast" to "Encrypted note locked",
        "e2ee.unlocked_toast" to "Encrypted note unlocked",
        "host.tls_required" to "Secure HTTPS connection required",
        "host.runtime_required" to "Host app support required",
        "host.delegate_rust" to "Handled by encrypted storage engine",
        "settings.plural_preview" to "Plural sample",
        "settings.sync_body" to "Remote sync requires a secure HTTPS connection configured in the host app.",
        "settings.sync_check_action" to "Check sync connection",
        "settings.ai_body" to "AI answers require an external provider connected to the host app.",
        "settings.ai_check_action" to "Check AI connection",
        "settings.publish_body" to "Publishing requires a secure HTTPS connection configured in the host app.",
        "settings.publish_check_action" to "Check publish target",
        "settings.backups_body" to "Open Backups to create or inspect local notebook backups.",
        "settings.diagnostics_title" to "Diagnostics",
        "settings.diagnostics_body" to "Open Logs to review or clear diagnostic events.",
        "common.dismiss" to "Dismiss",
        "common.refresh" to "Refresh",
        "common.error" to "Error",
        "dest.refresh_subtitle" to "Local notebook view",
        "dest.live_data" to "Notebook data",
        "dest.extension_desc" to "Plugin metadata loads from this notebook. Running custom plugin code requires host app support.",
        "dest.extension_action" to "Check plugin support",
        "dest.canvas_title" to "Drawing board",
        "dest.canvas_desc" to "Open the drawing board to sketch strokes and save them to this notebook.",
        "dest.pdf_path_label" to "PDF path in notebook",
        "dest.pdf_inspect" to "Inspect PDF",
        "dest.pdf_render_title" to "Page preview",
        "dest.pdf_render_desc" to "High-resolution PDF rendering requires PDF support from the host app.",
        "dest.pdf_render_action" to "Check PDF preview",
        "dest.web_url_label" to "Web address (HTTPS required)",
        "dest.web_check" to "Check connection",
        "dest.web_ready" to "Web viewer is ready on this device.",
        "dest.projects_title" to "Code projects",
        "dest.projects_desc" to "Local project threads load from this notebook. Interactive terminals require host app support.",
        "dest.projects_action" to "Check terminal support",
        "drawer.auxiliary" to "Tools",
        "drawer.more" to "More",
        "common.untitled" to "Untitled",
        "a11y.inspector_handle" to "Open inspector",
        "a11y.task_done" to "Done",
        "a11y.task_open" to "Open",
        "a11y.note_title_field" to "Note title",
        "a11y.active_block_field" to "Block text",
        "a11y.agent_prompt_field" to "Agent prompt",
        "a11y.drawing_canvas" to "Drawing canvas",
        "a11y.close_drawer" to "Close menu",
        "a11y.close_modal" to "Close dialog",
        "a11y.overdue_badge" to "has overdue tasks",
        "a11y.new_agent_badge" to "agent activity available",
        "e2ee.locked_body" to "Unlock this note to view or edit its contents.",
        "habits.empty" to "No habits tracked in this notebook yet.",
        "habits.streak" to "Streak",
        "habits.best" to "Best",
        "habits.total" to "Total",
        "habits.toggle" to "Check today",
        "habits.add_placeholder" to "New habit name…",
        "habits.add_action" to "Add habit",
        "habits.toggled" to "Updated habit",
        "habits.created" to "Added habit",
        "flashcards.empty" to "All flashcards are caught up for today.",
        "flashcards.show_answer" to "Show answer",
        "flashcards.hide_answer" to "Hide answer",
        "flashcards.grade_again" to "Again",
        "flashcards.grade_hard" to "Hard",
        "flashcards.grade_good" to "Good",
        "flashcards.grade_easy" to "Easy",
        "flashcards.stats_due" to "Due",
        "flashcards.stats_total" to "Total",
        "flashcards.stats_new" to "New",
        "flashcards.stats_review" to "Review",
        "flashcards.retention" to "Retention",
        "flashcards.reviewed" to "Review saved",
        "gym.empty" to "No workouts logged yet.",
        "gym.sessions" to "Sessions",
        "gym.tonnage" to "Tonnage",
        "gym.latest_weight" to "Bodyweight",
        "gym.records" to "Personal records",
        "gym.volume" to "Weekly volume",
        "gym.log_set_title" to "Log set",
        "gym.exercise_placeholder" to "Exercise name…",
        "gym.weight_placeholder" to "kg",
        "gym.reps_placeholder" to "reps",
        "gym.sets_placeholder" to "sets",
        "gym.log_set_action" to "Save set",
        "gym.bodyweight_placeholder" to "Bodyweight (kg)…",
        "gym.log_weight_action" to "Save weight",
        "gym.logged_set" to "Workout set saved",
        "gym.logged_weight" to "Bodyweight saved",
        "canvas.empty" to "No canvas files in this notebook yet.",
        "canvas.nodes" to "Nodes",
        "canvas.edges" to "Edges",
        "canvas.elements" to "Elements",
        "bases.empty" to "No base files in this notebook yet.",
        "bases.evaluate_hint" to "Tap a base to view its evaluated rows.",
        "bases.rows" to "Rows",
        "bases.columns" to "Columns",
        "bases.filter_placeholder" to "Filter rows…",
        "bases.sort_asc" to "Sort ascending",
        "bases.sort_desc" to "Sort descending",
        "bases.add_row_placeholder" to "New note path (e.g. Notes/Item.md)…",
        "bases.add_row" to "Add row",
        "bases.delete_row" to "Delete row",
        "bases.save" to "Save changes",
        "bases.saving" to "Saving…",
        "bases.saved" to "Base changes saved",
        "bases.dirty" to "Unsaved changes",
        "bases.readonly_cell" to "Read-only field (computed or file metadata).",
        "bases.invalid_row_path" to "Invalid row path outside this notebook.",
        "bases.duplicate_row" to "A row with this path already exists.",
        "bases.save_failed" to "Could not save base changes.",
        "bases.discard_edits" to "Discard edits",
        "attachments.empty" to "No attachments found in this notebook.",
        "attachments.filter_placeholder" to "Filter attachments…",
        "attachments.referenced_by" to "Referenced by",
        "attachments.unreferenced" to "Not referenced in any note",
        "projects.empty" to "No local project threads recorded yet.",
        "projects.projects_heading" to "Projects",
        "projects.threads_heading" to "Threads",
        "projects.turns" to "Turns",
        "ext.empty" to "No extensions found in this notebook.",
        "ext.enabled" to "Enabled",
        "ext.disabled" to "Disabled",
        "ext.enable" to "Enable",
        "ext.disable" to "Disable",
        "ext.run_command" to "Run command",
        "ext.command_placeholder" to "Command ID…",
        "ext.permissions" to "Permissions",
        "ext.approved" to "Approved",
        "ext.pending_approval" to "Approval required",
        "ext.builtin" to "Built-in",
        "ext.luau" to "Luau note",
        "ext.wasm" to "WASM plugin",
        "ext.open_detail" to "Details",
        "ext.command_ran" to "Command executed",
        "pdf.empty" to "Enter a PDF path to inspect its metadata.",
        "pdf.annotations" to "Annotations",
        "pdf.pages" to "Pages",
        "pdf.file_size" to "Size",
        "pdf.prev_page" to "Prev page",
        "pdf.next_page" to "Next page",
        "pdf.zoom_out" to "Zoom out",
        "pdf.zoom_in" to "Zoom in",
        "pdf.render_page" to "Render page",
        "pdf.page_indicator" to "Page",
        "pdf.renderer_unavailable" to "Could not render PDF: no PDF renderer is available on this host.",
        "pdf.invalid_png" to "Could not display PDF page: host returned invalid or non-PNG image data.",
        "pdf.invalid_path" to "Could not render PDF: path escapes this notebook or is invalid.",
        "pdf.app_locked" to "Could not render PDF while the app is locked.",
        "pdf.rendered_status" to "Rendered page",
        "pdf.render_failed" to "Could not render PDF page.",
        "pdf.no_preview" to "No rendered page preview yet.",
        "agents.queue_title" to "Agent queue",
        "agents.prompt_placeholder" to "Queue prompt…",
        "agents.start_queue" to "Start / queue",
        "agents.finish_turn" to "Finish turn",
        "agents.cancel_turn" to "Cancel",
        "agents.active_prompt" to "Active prompt",
        "agents.streamed_response" to "Response stream",
        "agents.queued_prompts" to "Queued prompts",
        "agents.permission_pending" to "Approval requested",
        "agents.empty_queue" to "No queued prompts.",
        "agents.phase_idle" to "Idle",
        "agents.phase_starting" to "Starting",
        "agents.phase_streaming" to "Streaming",
        "agents.phase_permission" to "Waiting",
        "agents.phase_canceling" to "Canceling",
        "agents.phase_errored" to "Error",
        "backups.empty" to "No backups created yet.",
        "backups.restore" to "Restore",
        "backups.restored" to "Backup restored",
        "backups.checksum" to "Checksum",
        "backups.created" to "Created",
        "logs.filter_all" to "All",
        "logs.filter_info" to "Info",
        "logs.filter_warn" to "Warn",
        "logs.filter_error" to "Error",
        "logs.filter_debug" to "Debug",
        "logs.empty_filtered" to "No log entries match this filter.",
        "common.invalid_number" to "Enter a valid positive number.",
        "common.no_data" to "No data available.",
        "canvas.board_heading" to "Interactive canvas board",
        "canvas.zoom_in" to "Zoom in",
        "canvas.zoom_out" to "Zoom out",
        "canvas.reset_view" to "Reset view",
        "canvas.add_node" to "Add node",
        "canvas.add_node_placeholder" to "Node text, file path, or URL…",
        "canvas.kind_text" to "Text",
        "canvas.kind_file" to "File",
        "canvas.kind_link" to "Link",
        "canvas.kind_group" to "Group",
        "canvas.move_node" to "Move",
        "canvas.delete_node" to "Delete",
        "canvas.activate_node" to "Open",
        "canvas.save" to "Save board",
        "canvas.dirty" to "Unsaved changes",
        "canvas.saved" to "Canvas saved",
        "canvas.save_failed" to "Could not save Canvas board. Unsaved changes were preserved.",
        "canvas.unsafe_link" to "Blocked disallowed or invalid link target",
        "canvas.empty_board" to "Select a canvas board above or add a node.",
        "canvas.selected" to "Selected",
        "a11y.canvas_surface" to "Interactive Canvas board",
        "graph.board_heading" to "Interactive knowledge graph",
        "graph.open_selected" to "Open selected note",
        "graph.empty_board" to "No notes available to plot in the graph.",
        "a11y.graph_surface" to "Interactive Graph viewport",
        "ext.view_heading" to "Extension view",
        "ext.render_view" to "Render view",
        "ext.view_id_placeholder" to "View ID (e.g. overview)…",
        "ext.view_empty" to "No declarative view loaded yet.",
        "ext.view_rendered" to "Rendered view",
        "ext.err_sandbox_required" to "Running this extension requires the host Luau/WASM sandbox runtime (host_sandbox_vm_required).",
        "ext.err_max_depth" to "Extension ViewTree exceeded the maximum nesting depth (16).",
        "ext.err_max_nodes" to "Extension ViewTree exceeded the maximum node count (512).",
        "ext.err_max_children" to "Extension ViewTree exceeded the maximum children per node (128).",
        "ext.err_unsafe_link" to "Unsafe link in extension ViewTree was blocked by security policy.",
        "ext.err_view_generic" to "Extension view error",
        "ext.link_ready" to "Safe external link ready",
        "draw.select" to "Select",
        "draw.rect" to "Rect",
        "draw.ellipse" to "Ellipse",
        "draw.arrow" to "Arrow",
        "draw.text" to "Text",
        "draw.redo" to "Redo",
        "draw.delete_selected" to "Delete",
        "draw.text_placeholder" to "Text annotation…",
        "draw.add_text" to "Place text",
        "draw.swatches" to "Ink swatches",
        "draw.import_excalidraw" to "Import Excalidraw",
        "draw.export_excalidraw" to "Export v2",
        "draw.imported_notice" to "Imported Excalidraw drawing",
        "draw.exported_notice" to "Exported Excalidraw v2 snapshot",
        "draw.import_failed" to "Could not import Excalidraw JSON.",
        "draw.save_failed" to "Could not save drawing.",
        "draw.dirty" to "Unsaved drawing",
        "draw.elements_count" to "Elements",
        "code.diff_heading" to "Git diff viewer",
        "code.diff_empty" to "No git diff loaded.",
        "code.diff_files" to "Files",
        "code.diff_paste_placeholder" to "Paste unified git diff…",
        "code.diff_load" to "Parse diff",
        "code.diff_clear" to "Clear",
        "pty.heading" to "Host terminal (PTY)",
        "pty.open" to "Open PTY",
        "pty.read" to "Read PTY",
        "pty.close" to "Close PTY",
        "pty.resize" to "Resize 100×30",
        "pty.send" to "Send",
        "pty.input_placeholder" to "Command to send to PTY…",
        "pty.state_closed" to "Closed",
        "pty.state_open" to "Open",
        "pty.state_unavailable" to "Unavailable",
        "pty.state_error" to "Error",
        "pty.empty_output" to "No terminal output yet.",
        "pty.err_host_required" to "Interactive PTY terminal requires an attached host runtime (host_pty_required).",
        "pty.err_not_open" to "No active PTY session — open a terminal session first.",
        "pty.err_generic" to "PTY session error",
        "pty.opened" to "PTY session open",
        "pty.closed" to "PTY session closed",
        "pty.resized" to "PTY resized",
        "pty.exited" to "PTY session exited",
        "pty.exit_code" to "code",
        "common.app_locked" to "Brulion is locked.",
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
        "editor.mode_outliner" to "Konspekt",
        "editor.mode_source" to "Źródło",
        "editor.indent" to "Wcięcie",
        "editor.outdent" to "Cofnij wcięcie",
        "editor.move_up" to "Przesuń wyżej",
        "editor.move_down" to "Przesuń niżej",
        "editor.delete_block" to "Usuń blok",
        "editor.fold" to "Zwiń blok",
        "editor.unfold" to "Rozwiń blok",
        "editor.frontmatter" to "Właściwości (zakotwiczone)",
        "editor.wikilink_blocked" to "Zablokowano link spoza tego notatnika.",
        "editor.wikilink_not_found" to "Nie znaleziono powiązanej notatki",
        "editor.block_moved" to "Przesunięto blok",
        "editor.block_deleted" to "Usunięto blok",
        "editor.source_placeholder" to "Źródło Markdown…",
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
        "settings.tcb_title" to "Szyfrowanie i bezpieczeństwo",
        "settings.verify_ffi" to "Sprawdź szyfrowanie",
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
        "tcb.verified" to "Szyfrowanie zweryfikowane",
        "tcb.unverified" to "Szyfrowanie niezweryfikowane",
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
        "scan.notice" to "Importuj dokumenty z pamięci urządzenia bez proszenia o uprawnienie aparatu.",
        "scan.run" to "Sprawdź wsparcie skanera",
        "logs.refresh" to "Odśwież logi",
        "logs.clear" to "Wyczyść logi",
        "logs.empty" to "Brak zapisanych zdarzeń diagnostycznych.",
        "backups.create" to "Utwórz kopię zapasową",
        "reminders.locked_title" to "Zablokowane",
        "reminders.locked_body" to "Odblokuj aplikację, aby zobaczyć treść przypomnienia.",
        "reminders.reconcile" to "Uzgodnij przypomnienia",
        "reminders.idle_prompt" to "Kliknij „Uzgodnij przypomnienia”, aby sprawdzić przypomnienia w tym notatniku.",
        "reminders.empty" to "Brak przypomnień w tym notatniku.",
        "lock.screen_protect" to "Blokuj zrzuty ekranu i podgląd",
        "lock.screen_protected_active" to "Ochrona ekranu aktywna",
        "lock.screen_protected_inactive" to "Ochrona ekranu wyłączona",
        "lock.status_error" to "Nie udało się odczytać stanu blokady aplikacji.",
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
        "e2ee.encrypt_error" to "Nie udało się zaszyfrować notatki.",
        "e2ee.lock_error" to "Nie udało się zablokować szyfrowanej notatki.",
        "e2ee.unlock_error" to "Nie udało się odblokować szyfrowanej notatki.",
        "e2ee.state_encrypted_locked" to "Zaszyfrowana · Zablokowana",
        "e2ee.state_encrypted_unlocked" to "Zaszyfrowana · Odblokowana",
        "e2ee.state_plaintext" to "Nieszyfrowana",
        "e2ee.no_active_note" to "Otwórz notatkę, aby zarządzać szyfrowaniem.",
        "e2ee.encrypted_toast" to "Zaszyfrowano notatkę (ChaCha20-Poly1305)",
        "e2ee.locked_toast" to "Zaszyfrowana notatka zablokowana",
        "e2ee.unlocked_toast" to "Zaszyfrowana notatka odblokowana",
        "host.tls_required" to "Wymagane bezpieczne połączenie HTTPS",
        "host.runtime_required" to "Wymagane wsparcie aplikacji hosta",
        "host.delegate_rust" to "Obsługiwane przez silnik szyfrowania",
        "settings.plural_preview" to "Przykład odmiany",
        "settings.sync_body" to "Zdalna synchronizacja wymaga bezpiecznego połączenia HTTPS skonfigurowanego w aplikacji hosta.",
        "settings.sync_check_action" to "Sprawdź połączenie synchronizacji",
        "settings.ai_body" to "Odpowiedzi AI wymagają zewnętrznego dostawcy połączonego z aplikacją hosta.",
        "settings.ai_check_action" to "Sprawdź połączenie AI",
        "settings.publish_body" to "Publikacja wymaga bezpiecznego połączenia HTTPS skonfigurowanego w aplikacji hosta.",
        "settings.publish_check_action" to "Sprawdź cel publikacji",
        "settings.backups_body" to "Otwórz Kopie zapasowe, aby utworzyć lub przejrzeć lokalne kopie notatnika.",
        "settings.diagnostics_title" to "Diagnostyka",
        "settings.diagnostics_body" to "Otwórz Logi, aby przejrzeć lub wyczyścić zdarzenia diagnostyczne.",
        "common.dismiss" to "Zamknij",
        "common.refresh" to "Odśwież",
        "common.error" to "Błąd",
        "dest.refresh_subtitle" to "Widok lokalnego notatnika",
        "dest.live_data" to "Dane notatnika",
        "dest.extension_desc" to "Metadane wtyczki pochodzą z tego notatnika. Uruchamianie kodu wtyczki wymaga wsparcia aplikacji hosta.",
        "dest.extension_action" to "Sprawdź wsparcie wtyczek",
        "dest.canvas_title" to "Szkicownik",
        "dest.canvas_desc" to "Otwórz szkicownik, aby rysować i zapisywać szkice w tym notatniku.",
        "dest.pdf_path_label" to "Ścieżka pliku PDF w notatniku",
        "dest.pdf_inspect" to "Sprawdź PDF",
        "dest.pdf_render_title" to "Podgląd strony",
        "dest.pdf_render_desc" to "Renderowanie PDF w wysokiej rozdzielczości wymaga wsparcia PDF w aplikacji hosta.",
        "dest.pdf_render_action" to "Sprawdź podgląd PDF",
        "dest.web_url_label" to "Adres strony (wymagane HTTPS)",
        "dest.web_check" to "Sprawdź połączenie",
        "dest.web_ready" to "Przeglądarka WWW jest gotowa na tym urządzeniu.",
        "dest.projects_title" to "Projekty kodu",
        "dest.projects_desc" to "Lokalne wątki projektów ładują się z tego notatnika. Interaktywny terminal wymaga wsparcia aplikacji hosta.",
        "dest.projects_action" to "Sprawdź wsparcie terminala",
        "drawer.auxiliary" to "Narzędzia",
        "drawer.more" to "Więcej",
        "common.untitled" to "Bez tytułu",
        "a11y.inspector_handle" to "Otwórz inspektora",
        "a11y.task_done" to "Ukończone",
        "a11y.task_open" to "Otwarte",
        "a11y.note_title_field" to "Tytuł notatki",
        "a11y.active_block_field" to "Tekst bloku",
        "a11y.agent_prompt_field" to "Polecenie agenta",
        "a11y.drawing_canvas" to "Obszar rysowania",
        "a11y.close_drawer" to "Zamknij menu",
        "a11y.close_modal" to "Zamknij okno",
        "a11y.overdue_badge" to "ma zaległe zadania",
        "a11y.new_agent_badge" to "dostępna aktywność agenta",
        "e2ee.locked_body" to "Odblokuj tę notatkę, aby zobaczyć lub edytować jej treść.",
        "habits.empty" to "Brak nawyków w tym notatniku.",
        "habits.streak" to "Seria",
        "habits.best" to "Rekord",
        "habits.total" to "Łącznie",
        "habits.toggle" to "Odhacz dziś",
        "habits.add_placeholder" to "Nazwa nowego nawyku…",
        "habits.add_action" to "Dodaj nawyk",
        "habits.toggled" to "Zaktualizowano nawyk",
        "habits.created" to "Dodano nawyk",
        "flashcards.empty" to "Wszystkie fiszki na dziś zostały powtórzone.",
        "flashcards.show_answer" to "Pokaż odpowiedź",
        "flashcards.hide_answer" to "Ukryj odpowiedź",
        "flashcards.grade_again" to "Od nowa",
        "flashcards.grade_hard" to "Trudna",
        "flashcards.grade_good" to "Dobra",
        "flashcards.grade_easy" to "Łatwa",
        "flashcards.stats_due" to "Do powtórki",
        "flashcards.stats_total" to "Łącznie",
        "flashcards.stats_new" to "Nowe",
        "flashcards.stats_review" to "Powtórki",
        "flashcards.retention" to "Retencja",
        "flashcards.reviewed" to "Zapisano ocenę",
        "gym.empty" to "Brak zapisanych treningów.",
        "gym.sessions" to "Treningi",
        "gym.tonnage" to "Tonaż",
        "gym.latest_weight" to "Masa ciała",
        "gym.records" to "Rekordy osobiste",
        "gym.volume" to "Objętość tygodniowa",
        "gym.log_set_title" to "Zapisz serię",
        "gym.exercise_placeholder" to "Nazwa ćwiczenia…",
        "gym.weight_placeholder" to "kg",
        "gym.reps_placeholder" to "powt.",
        "gym.sets_placeholder" to "serie",
        "gym.log_set_action" to "Zapisz serię",
        "gym.bodyweight_placeholder" to "Masa ciała (kg)…",
        "gym.log_weight_action" to "Zapisz wagę",
        "gym.logged_set" to "Zapisano serię treningową",
        "gym.logged_weight" to "Zapisano masę ciała",
        "canvas.empty" to "Brak tablic w tym notatniku.",
        "canvas.nodes" to "Węzły",
        "canvas.edges" to "Połączenia",
        "canvas.elements" to "Elementy",
        "bases.empty" to "Brak plików baz w tym notatniku.",
        "bases.evaluate_hint" to "Dotknij bazy, aby zobaczyć wyniki.",
        "bases.rows" to "Wiersze",
        "bases.columns" to "Kolumny",
        "bases.filter_placeholder" to "Filtruj wiersze…",
        "bases.sort_asc" to "Sortuj rosnąco",
        "bases.sort_desc" to "Sortuj malejąco",
        "bases.add_row_placeholder" to "Nowa ścieżka notatki (np. Notes/Pozycja.md)…",
        "bases.add_row" to "Dodaj wiersz",
        "bases.delete_row" to "Usuń wiersz",
        "bases.save" to "Zapisz zmiany",
        "bases.saving" to "Zapisywanie…",
        "bases.saved" to "Zapisano zmiany w bazie",
        "bases.dirty" to "Niezapisane zmiany",
        "bases.readonly_cell" to "Pole tylko do odczytu (obliczane lub metadane pliku).",
        "bases.invalid_row_path" to "Nieprawidłowa ścieżka wiersza spoza tego notatnika.",
        "bases.duplicate_row" to "Wiersz o tej ścieżce już istnieje.",
        "bases.save_failed" to "Nie udało się zapisać zmian w bazie.",
        "bases.discard_edits" to "Odrzuć zmiany",
        "attachments.empty" to "Brak załączników w tym notatniku.",
        "attachments.filter_placeholder" to "Filtruj załączniki…",
        "attachments.referenced_by" to "Używane w",
        "attachments.unreferenced" to "Niepowiązany z żadną notatką",
        "projects.empty" to "Brak lokalnych wątków projektów.",
        "projects.projects_heading" to "Projekty",
        "projects.threads_heading" to "Wątki",
        "projects.turns" to "Tury",
        "ext.empty" to "Brak rozszerzeń w tym notatniku.",
        "ext.enabled" to "Włączone",
        "ext.disabled" to "Wyłączone",
        "ext.enable" to "Włącz",
        "ext.disable" to "Wyłącz",
        "ext.run_command" to "Uruchom polecenie",
        "ext.command_placeholder" to "ID polecenia…",
        "ext.permissions" to "Uprawnienia",
        "ext.approved" to "Zatwierdzone",
        "ext.pending_approval" to "Wymaga zatwierdzenia",
        "ext.builtin" to "Wbudowane",
        "ext.luau" to "Notatka Luau",
        "ext.wasm" to "Wtyczka WASM",
        "ext.open_detail" to "Szczegóły",
        "ext.command_ran" to "Wykonano polecenie",
        "pdf.empty" to "Wpisz ścieżkę pliku PDF, aby sprawdzić metadane.",
        "pdf.annotations" to "Adnotacje",
        "pdf.pages" to "Strony",
        "pdf.file_size" to "Rozmiar",
        "pdf.prev_page" to "Poprzednia strona",
        "pdf.next_page" to "Następna strona",
        "pdf.zoom_out" to "Pomniejsz",
        "pdf.zoom_in" to "Powiększ",
        "pdf.render_page" to "Renderuj stronę",
        "pdf.page_indicator" to "Strona",
        "pdf.renderer_unavailable" to "Nie udało się wyrenderować PDF: brak renderera PDF na tym hoście.",
        "pdf.invalid_png" to "Nie udało się wyświetlić strony PDF: host zwrócił nieprawidłowe dane obrazu (nie-PNG).",
        "pdf.invalid_path" to "Nie udało się wyrenderować PDF: ścieżka wychodzi poza notatnik lub jest nieprawidłowa.",
        "pdf.app_locked" to "Nie udało się wyrenderować PDF, gdy aplikacja jest zablokowana.",
        "pdf.rendered_status" to "Wyrenderowano stronę",
        "pdf.render_failed" to "Nie udało się wyrenderować strony PDF.",
        "pdf.no_preview" to "Brak wyrenderowanego podglądu strony.",
        "agents.queue_title" to "Kolejka agenta",
        "agents.prompt_placeholder" to "Dodaj polecenie do kolejki…",
        "agents.start_queue" to "Uruchom / kolejkuj",
        "agents.finish_turn" to "Zakończ turę",
        "agents.cancel_turn" to "Anuluj",
        "agents.active_prompt" to "Aktywne polecenie",
        "agents.streamed_response" to "Strumień odpowiedzi",
        "agents.queued_prompts" to "W kolejce",
        "agents.permission_pending" to "Wymagane zatwierdzenie",
        "agents.empty_queue" to "Brak poleceń w kolejce.",
        "agents.phase_idle" to "Bezczynny",
        "agents.phase_starting" to "Uruchamianie",
        "agents.phase_streaming" to "Strumieniowanie",
        "agents.phase_permission" to "Oczekuje",
        "agents.phase_canceling" to "Anulowanie",
        "agents.phase_errored" to "Błąd",
        "backups.empty" to "Nie utworzono jeszcze żadnych kopii.",
        "backups.restore" to "Przywróć",
        "backups.restored" to "Przywrócono kopię zapasową",
        "backups.checksum" to "Suma kontrolna",
        "backups.created" to "Utworzono",
        "logs.filter_all" to "Wszystkie",
        "logs.filter_info" to "Info",
        "logs.filter_warn" to "Ostrz.",
        "logs.filter_error" to "Błędy",
        "logs.filter_debug" to "Debug",
        "logs.empty_filtered" to "Brak wpisów spełniających filtr.",
        "common.invalid_number" to "Wpisz poprawną liczbę dodatnią.",
        "common.no_data" to "Brak danych.",
        "canvas.board_heading" to "Interaktywna tablica Canvas",
        "canvas.zoom_in" to "Powiększ",
        "canvas.zoom_out" to "Pomniejsz",
        "canvas.reset_view" to "Resetuj widok",
        "canvas.add_node" to "Dodaj węzeł",
        "canvas.add_node_placeholder" to "Treść węzła, ścieżka pliku lub adres URL…",
        "canvas.kind_text" to "Tekst",
        "canvas.kind_file" to "Plik",
        "canvas.kind_link" to "Link",
        "canvas.kind_group" to "Grupa",
        "canvas.move_node" to "Przesuń",
        "canvas.delete_node" to "Usuń",
        "canvas.activate_node" to "Otwórz",
        "canvas.save" to "Zapisz tablicę",
        "canvas.dirty" to "Niezapisane zmiany",
        "canvas.saved" to "Zapisano tablicę Canvas",
        "canvas.save_failed" to "Nie udało się zapisać tablicy Canvas. Niezapisane zmiany zostały zachowane.",
        "canvas.unsafe_link" to "Zablokowano niebezpieczny lub nieprawidłowy odnośnik",
        "canvas.empty_board" to "Wybierz tablicę Canvas powyżej lub dodaj węzeł.",
        "canvas.selected" to "Zaznaczono",
        "a11y.canvas_surface" to "Interaktywna powierzchnia tablicy Canvas",
        "graph.board_heading" to "Interaktywny graf wiedzy",
        "graph.open_selected" to "Otwórz zaznaczoną notatkę",
        "graph.empty_board" to "Brak notatek do wyświetlenia na grafie.",
        "a11y.graph_surface" to "Interaktywny widok grafu",
        "ext.view_heading" to "Widok rozszerzenia",
        "ext.render_view" to "Renderuj widok",
        "ext.view_id_placeholder" to "ID widoku (np. overview)…",
        "ext.view_empty" to "Nie załadowano jeszcze widoku deklaratywnego.",
        "ext.view_rendered" to "Wyrenderowano widok",
        "ext.err_sandbox_required" to "Uruchomienie tego rozszerzenia wymaga piaskownicy hosta Luau/WASM (host_sandbox_vm_required).",
        "ext.err_max_depth" to "Widok rozszerzenia przekroczył maksymalną głębokość zagnieżdżenia (16).",
        "ext.err_max_nodes" to "Widok rozszerzenia przekroczył maksymalną liczbę węzłów (512).",
        "ext.err_max_children" to "Widok rozszerzenia przekroczył maksymalną liczbę elementów potomnych (128).",
        "ext.err_unsafe_link" to "Zablokowano niebezpieczny odnośnik w widoku rozszerzenia.",
        "ext.err_view_generic" to "Błąd widoku rozszerzenia",
        "ext.link_ready" to "Bezpieczny link zewnętrzny gotowy",
        "draw.select" to "Zaznacz",
        "draw.rect" to "Prostokąt",
        "draw.ellipse" to "Elipsa",
        "draw.arrow" to "Strzałka",
        "draw.text" to "Tekst",
        "draw.redo" to "Ponów",
        "draw.delete_selected" to "Usuń",
        "draw.text_placeholder" to "Adnotacja tekstowa…",
        "draw.add_text" to "Dodaj tekst",
        "draw.swatches" to "Próbki tuszu",
        "draw.import_excalidraw" to "Importuj Excalidraw",
        "draw.export_excalidraw" to "Eksportuj v2",
        "draw.imported_notice" to "Zaimportowano rysunek Excalidraw",
        "draw.exported_notice" to "Wyeksportowano migawkę Excalidraw v2",
        "draw.import_failed" to "Nie udało się zaimportować JSON Excalidraw.",
        "draw.save_failed" to "Nie udało się zapisać rysunku.",
        "draw.dirty" to "Niezapisany rysunek",
        "draw.elements_count" to "Elementy",
        "code.diff_heading" to "Przeglądarka diff Git",
        "code.diff_empty" to "Nie załadowano zmian Git.",
        "code.diff_files" to "Pliki",
        "code.diff_paste_placeholder" to "Wklej zunifikowany diff Git…",
        "code.diff_load" to "Parsuj diff",
        "code.diff_clear" to "Wyczyść",
        "pty.heading" to "Terminal hosta (PTY)",
        "pty.open" to "Otwórz PTY",
        "pty.read" to "Odczytaj PTY",
        "pty.close" to "Zamknij PTY",
        "pty.resize" to "Rozmiar 100×30",
        "pty.send" to "Wyślij",
        "pty.input_placeholder" to "Polecenie do wysłania do PTY…",
        "pty.state_closed" to "Zamknięty",
        "pty.state_open" to "Otwarty",
        "pty.state_unavailable" to "Niedostępny",
        "pty.state_error" to "Błąd",
        "pty.empty_output" to "Brak wyjścia terminala.",
        "pty.err_host_required" to "Interaktywny terminal PTY wymaga podłączonego modułu hosta (host_pty_required).",
        "pty.err_not_open" to "Brak aktywnej sesji PTY — otwórz terminal przed wysłaniem polecenia.",
        "pty.err_generic" to "Błąd sesji PTY",
        "pty.opened" to "Sesja PTY otwarta",
        "pty.closed" to "Sesja PTY zamknięta",
        "pty.resized" to "Zmieniono rozmiar PTY",
        "pty.exited" to "Sesja PTY zakończona",
        "pty.exit_code" to "kod",
        "common.app_locked" to "Brulion jest zablokowany.",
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
        "editor.mode_outliner" to "Gliederung",
        "editor.mode_source" to "Quelltext",
        "editor.indent" to "Einrücken",
        "editor.outdent" to "Ausrücken",
        "editor.move_up" to "Nach oben",
        "editor.move_down" to "Nach unten",
        "editor.delete_block" to "Block löschen",
        "editor.fold" to "Block einklappen",
        "editor.unfold" to "Block ausklappen",
        "editor.frontmatter" to "Eigenschaften (verankert)",
        "editor.wikilink_blocked" to "Link außerhalb dieses Notizbuchs blockiert.",
        "editor.wikilink_not_found" to "Verknüpfte Notiz konnte nicht gefunden werden",
        "editor.block_moved" to "Block verschoben",
        "editor.block_deleted" to "Block gelöscht",
        "editor.source_placeholder" to "Markdown-Quelltext…",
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
        "settings.tcb_title" to "Verschlüsselung und Sicherheit",
        "settings.verify_ffi" to "Verschlüsselung prüfen",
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
        "tcb.verified" to "Verschlüsselung geprüft",
        "tcb.unverified" to "Verschlüsselung nicht geprüft",
        "unsaved.title" to "Ungespeicherte Änderungen",
        "unsaved.body" to "Änderungen vor dem Verlassen im Notizbuch speichern?",
        "unsaved.cancel" to "Abbrechen",
        "status.local_ready" to "Dieses Gerät · Bereit",
        "tick.editing" to "Bearbeitung",
        "tick.conflict" to "Konflikt",
        "nav.gym" to "Training",
        "nav.canvas" to "Canvas",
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
        "scan.notice" to "Dokumente aus dem Gerätespeicher importieren, ohne Kamera-Berechtigung anzufordern.",
        "scan.run" to "Scanner-Unterstützung prüfen",
        "logs.refresh" to "Protokolle aktualisieren",
        "logs.clear" to "Protokolle leeren",
        "logs.empty" to "Noch keine Diagnoseereignisse vorhanden.",
        "backups.create" to "Sicherung erstellen",
        "reminders.locked_title" to "Gesperrt",
        "reminders.locked_body" to "Entsperre die App, um Erinnerungsdetails zu sehen.",
        "reminders.reconcile" to "Erinnerungen abgleichen",
        "reminders.idle_prompt" to "Tippe auf „Erinnerungen abgleichen“, um Erinnerungen in diesem Notizbuch zu prüfen.",
        "reminders.empty" to "Keine Erinnerungen in diesem Notizbuch.",
        "lock.screen_protect" to "Screenshots und Vorschauen blockieren",
        "lock.screen_protected_active" to "Bildschirmschutz aktiv",
        "lock.screen_protected_inactive" to "Bildschirmschutz aus",
        "lock.status_error" to "Status der App-Sperre konnte nicht gelesen werden.",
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
        "e2ee.encrypt_error" to "Notiz konnte nicht verschlüsselt werden.",
        "e2ee.lock_error" to "Verschlüsselte Notiz konnte nicht gesperrt werden.",
        "e2ee.unlock_error" to "Verschlüsselte Notiz konnte nicht entsperrt werden.",
        "e2ee.state_encrypted_locked" to "Verschlüsselt · Gesperrt",
        "e2ee.state_encrypted_unlocked" to "Verschlüsselt · Entsperrt",
        "e2ee.state_plaintext" to "Nicht verschlüsselt",
        "e2ee.no_active_note" to "Öffne eine Notiz, um die Verschlüsselung zu verwalten.",
        "e2ee.encrypted_toast" to "Notiz mit ChaCha20-Poly1305 verschlüsselt",
        "e2ee.locked_toast" to "Verschlüsselte Notiz gesperrt",
        "e2ee.unlocked_toast" to "Verschlüsselte Notiz entsperrt",
        "host.tls_required" to "Sichere HTTPS-Verbindung erforderlich",
        "host.runtime_required" to "Unterstützung durch die Host-App erforderlich",
        "host.delegate_rust" to "Wird von der Verschlüsselungs-Engine verarbeitet",
        "settings.plural_preview" to "Pluralbeispiel",
        "settings.sync_body" to "Die Synchronisierung erfordert eine sichere HTTPS-Verbindung in der Host-App.",
        "settings.sync_check_action" to "Synchronisierung prüfen",
        "settings.ai_body" to "KI-Antworten erfordern einen externen Anbieter in der Host-App.",
        "settings.ai_check_action" to "KI-Verbindung prüfen",
        "settings.publish_body" to "Das Veröffentlichen erfordert eine sichere HTTPS-Verbindung in der Host-App.",
        "settings.publish_check_action" to "Veröffentlichungsziel prüfen",
        "settings.backups_body" to "Öffne Sicherungen, um lokale Sicherungen dieses Notizbuchs zu erstellen oder zu prüfen.",
        "settings.diagnostics_title" to "Diagnose",
        "settings.diagnostics_body" to "Öffne Protokolle, um Diagnoseereignisse anzusehen oder zu leeren.",
        "common.dismiss" to "Schließen",
        "common.refresh" to "Aktualisieren",
        "common.error" to "Fehler",
        "dest.refresh_subtitle" to "Lokale Notizbuch-Ansicht",
        "dest.live_data" to "Notizbuchdaten",
        "dest.extension_desc" to "Plugin-Metadaten werden aus diesem Notizbuch geladen. Die Ausführung erfordert Unterstützung durch die Host-App.",
        "dest.extension_action" to "Plugin-Unterstützung prüfen",
        "dest.canvas_title" to "Zeichenfläche",
        "dest.canvas_desc" to "Öffne die Zeichenfläche, um Skizzen zu erstellen und im Notizbuch zu speichern.",
        "dest.pdf_path_label" to "PDF-Pfad im Notizbuch",
        "dest.pdf_inspect" to "PDF prüfen",
        "dest.pdf_render_title" to "Seitenvorschau",
        "dest.pdf_render_desc" to "Die hochauflösende PDF-Darstellung erfordert PDF-Unterstützung der Host-App.",
        "dest.pdf_render_action" to "PDF-Vorschau prüfen",
        "dest.web_url_label" to "Webadresse (HTTPS erforderlich)",
        "dest.web_check" to "Verbindung prüfen",
        "dest.web_ready" to "Die Webansicht ist auf diesem Gerät bereit.",
        "dest.projects_title" to "Code-Projekte",
        "dest.projects_desc" to "Lokale Projekt-Threads werden aus diesem Notizbuch geladen. Interaktive Terminals erfordern Unterstützung der Host-App.",
        "dest.projects_action" to "Terminal-Unterstützung prüfen",
        "drawer.auxiliary" to "Werkzeuge",
        "drawer.more" to "Mehr",
        "common.untitled" to "Ohne Titel",
        "a11y.inspector_handle" to "Inspektor öffnen",
        "a11y.task_done" to "Erledigt",
        "a11y.task_open" to "Offen",
        "a11y.note_title_field" to "Notiztitel",
        "a11y.active_block_field" to "Blocktext",
        "a11y.agent_prompt_field" to "Agenten-Eingabe",
        "a11y.drawing_canvas" to "Zeichenfläche",
        "a11y.close_drawer" to "Menü schließen",
        "a11y.close_modal" to "Dialog schließen",
        "a11y.overdue_badge" to "hat überfällige Aufgaben",
        "a11y.new_agent_badge" to "Agentenaktivität verfügbar",
        "e2ee.locked_body" to "Entsperre diese Notiz, um ihren Inhalt anzuzeigen oder zu bearbeiten.",
        "habits.empty" to "Noch keine Gewohnheiten in diesem Notizbuch.",
        "habits.streak" to "Serie",
        "habits.best" to "Bestwert",
        "habits.total" to "Gesamt",
        "habits.toggle" to "Heute abhaken",
        "habits.add_placeholder" to "Name der neuen Gewohnheit…",
        "habits.add_action" to "Gewohnheit hinzufügen",
        "habits.toggled" to "Gewohnheit aktualisiert",
        "habits.created" to "Gewohnheit hinzugefügt",
        "flashcards.empty" to "Alle Lernkarten für heute sind erledigt.",
        "flashcards.show_answer" to "Antwort zeigen",
        "flashcards.hide_answer" to "Antwort verbergen",
        "flashcards.grade_again" to "Nochmal",
        "flashcards.grade_hard" to "Schwer",
        "flashcards.grade_good" to "Gut",
        "flashcards.grade_easy" to "Einfach",
        "flashcards.stats_due" to "Fällig",
        "flashcards.stats_total" to "Gesamt",
        "flashcards.stats_new" to "Neu",
        "flashcards.stats_review" to "Wiederholung",
        "flashcards.retention" to "Merkrate",
        "flashcards.reviewed" to "Bewertung gespeichert",
        "gym.empty" to "Noch keine Trainings erfasst.",
        "gym.sessions" to "Einheiten",
        "gym.tonnage" to "Tonnage",
        "gym.latest_weight" to "Körpergewicht",
        "gym.records" to "Bestleistungen",
        "gym.volume" to "Wochenvolumen",
        "gym.log_set_title" to "Satz erfassen",
        "gym.exercise_placeholder" to "Name der Übung…",
        "gym.weight_placeholder" to "kg",
        "gym.reps_placeholder" to "Wdh.",
        "gym.sets_placeholder" to "Sätze",
        "gym.log_set_action" to "Satz speichern",
        "gym.bodyweight_placeholder" to "Körpergewicht (kg)…",
        "gym.log_weight_action" to "Gewicht speichern",
        "gym.logged_set" to "Trainingssatz gespeichert",
        "gym.logged_weight" to "Körpergewicht gespeichert",
        "canvas.empty" to "Noch keine Canvas-Dateien in diesem Notizbuch.",
        "canvas.nodes" to "Knoten",
        "canvas.edges" to "Verbindungen",
        "canvas.elements" to "Elemente",
        "bases.empty" to "Noch keine Datenbank-Dateien in diesem Notizbuch.",
        "bases.evaluate_hint" to "Tippe auf eine Datenbank, um die Einträge zu sehen.",
        "bases.rows" to "Zeilen",
        "bases.columns" to "Spalten",
        "bases.filter_placeholder" to "Zeilen filtern…",
        "bases.sort_asc" to "Aufsteigend sortieren",
        "bases.sort_desc" to "Absteigend sortieren",
        "bases.add_row_placeholder" to "Neuer Notizpfad (z. B. Notes/Eintrag.md)…",
        "bases.add_row" to "Zeile hinzufügen",
        "bases.delete_row" to "Zeile löschen",
        "bases.save" to "Änderungen speichern",
        "bases.saving" to "Speichert…",
        "bases.saved" to "Datenbankänderungen gespeichert",
        "bases.dirty" to "Ungespeicherte Änderungen",
        "bases.readonly_cell" to "Schreibgeschütztes Feld (berechnet oder Dateimetadaten).",
        "bases.invalid_row_path" to "Ungültiger Zeilenpfad außerhalb dieses Notizbuchs.",
        "bases.duplicate_row" to "Eine Zeile mit diesem Pfad existiert bereits.",
        "bases.save_failed" to "Datenbankänderungen konnten nicht gespeichert werden.",
        "bases.discard_edits" to "Änderungen verwerfen",
        "attachments.empty" to "Keine Anhänge in diesem Notizbuch gefunden.",
        "attachments.filter_placeholder" to "Anhänge filtern…",
        "attachments.referenced_by" to "Verwendet in",
        "attachments.unreferenced" to "In keiner Notiz verknüpft",
        "projects.empty" to "Noch keine lokalen Projekt-Threads vorhanden.",
        "projects.projects_heading" to "Projekte",
        "projects.threads_heading" to "Threads",
        "projects.turns" to "Züge",
        "ext.empty" to "Keine Erweiterungen in diesem Notizbuch gefunden.",
        "ext.enabled" to "Aktiv",
        "ext.disabled" to "Deaktiviert",
        "ext.enable" to "Aktivieren",
        "ext.disable" to "Deaktivieren",
        "ext.run_command" to "Befehl ausführen",
        "ext.command_placeholder" to "Befehls-ID…",
        "ext.permissions" to "Berechtigungen",
        "ext.approved" to "Freigegeben",
        "ext.pending_approval" to "Freigabe nötig",
        "ext.builtin" to "Integriert",
        "ext.luau" to "Luau-Notiz",
        "ext.wasm" to "WASM-Plugin",
        "ext.open_detail" to "Details",
        "ext.command_ran" to "Befehl ausgeführt",
        "pdf.empty" to "PDF-Pfad eingeben, um Metadaten zu prüfen.",
        "pdf.annotations" to "Anmerkungen",
        "pdf.pages" to "Seiten",
        "pdf.file_size" to "Größe",
        "pdf.prev_page" to "Vorherige Seite",
        "pdf.next_page" to "Nächste Seite",
        "pdf.zoom_out" to "Verkleinern",
        "pdf.zoom_in" to "Vergrößern",
        "pdf.render_page" to "Seite rendern",
        "pdf.page_indicator" to "Seite",
        "pdf.renderer_unavailable" to "PDF konnte nicht gerendert werden: Auf diesem Host ist kein PDF-Renderer verfügbar.",
        "pdf.invalid_png" to "PDF-Seite konnte nicht angezeigt werden: Der Host lieferte ungültige Bilddaten (kein PNG).",
        "pdf.invalid_path" to "PDF konnte nicht gerendert werden: Der Pfad verlässt dieses Notizbuch oder ist ungültig.",
        "pdf.app_locked" to "PDF konnte nicht gerendert werden, während die App gesperrt ist.",
        "pdf.rendered_status" to "Gerenderte Seite",
        "pdf.render_failed" to "PDF-Seite konnte nicht gerendert werden.",
        "pdf.no_preview" to "Noch keine gerenderte Seitenvorschau.",
        "agents.queue_title" to "Agenten-Warteschlange",
        "agents.prompt_placeholder" to "Eingabe einreihen…",
        "agents.start_queue" to "Starten / einreihen",
        "agents.finish_turn" to "Zug beenden",
        "agents.cancel_turn" to "Abbrechen",
        "agents.active_prompt" to "Aktive Eingabe",
        "agents.streamed_response" to "Antwort-Stream",
        "agents.queued_prompts" to "In Warteschlange",
        "agents.permission_pending" to "Freigabe angefordert",
        "agents.empty_queue" to "Keine eingereihten Eingaben.",
        "agents.phase_idle" to "Bereit",
        "agents.phase_starting" to "Startet",
        "agents.phase_streaming" to "Überträgt",
        "agents.phase_permission" to "Wartet",
        "agents.phase_canceling" to "Abbruch",
        "agents.phase_errored" to "Fehler",
        "backups.empty" to "Noch keine Sicherungen erstellt.",
        "backups.restore" to "Wiederherstellen",
        "backups.restored" to "Sicherung wiederhergestellt",
        "backups.checksum" to "Prüfsumme",
        "backups.created" to "Erstellt",
        "logs.filter_all" to "Alle",
        "logs.filter_info" to "Info",
        "logs.filter_warn" to "Warnung",
        "logs.filter_error" to "Fehler",
        "logs.filter_debug" to "Debug",
        "logs.empty_filtered" to "Keine Protokolleinträge für diesen Filter.",
        "common.invalid_number" to "Gib eine gültige positive Zahl ein.",
        "common.no_data" to "Keine Daten verfügbar.",
        "canvas.board_heading" to "Interaktive Canvas-Fläche",
        "canvas.zoom_in" to "Vergrößern",
        "canvas.zoom_out" to "Verkleinern",
        "canvas.reset_view" to "Ansicht zurücksetzen",
        "canvas.add_node" to "Knoten hinzufügen",
        "canvas.add_node_placeholder" to "Knotentext, Dateipfad oder URL…",
        "canvas.kind_text" to "Text",
        "canvas.kind_file" to "Datei",
        "canvas.kind_link" to "Link",
        "canvas.kind_group" to "Gruppe",
        "canvas.move_node" to "Verschieben",
        "canvas.delete_node" to "Löschen",
        "canvas.activate_node" to "Öffnen",
        "canvas.save" to "Board speichern",
        "canvas.dirty" to "Ungespeicherte Änderungen",
        "canvas.saved" to "Canvas gespeichert",
        "canvas.save_failed" to "Canvas konnte nicht gespeichert werden. Ungespeicherte Änderungen bleiben erhalten.",
        "canvas.unsafe_link" to "Unsicherer oder ungültiger Link blockiert",
        "canvas.empty_board" to "Wähle oben ein Canvas-Board oder füge einen Knoten hinzu.",
        "canvas.selected" to "Ausgewählt",
        "a11y.canvas_surface" to "Interaktive Canvas-Oberfläche",
        "graph.board_heading" to "Interaktiver Wissensgraph",
        "graph.open_selected" to "Ausgewählte Notiz öffnen",
        "graph.empty_board" to "Keine Notizen für den Graphen verfügbar.",
        "a11y.graph_surface" to "Interaktive Graph-Ansicht",
        "ext.view_heading" to "Erweiterungsansicht",
        "ext.render_view" to "Ansicht rendern",
        "ext.view_id_placeholder" to "Ansichts-ID (z. B. overview)…",
        "ext.view_empty" to "Noch keine deklarative Ansicht geladen.",
        "ext.view_rendered" to "Ansicht gerendert",
        "ext.err_sandbox_required" to "Diese Erweiterung erfordert die Host-Sandbox (Luau/WASM) (host_sandbox_vm_required).",
        "ext.err_max_depth" to "Die Erweiterungsansicht hat die maximale Verschachtelungstiefe (16) überschritten.",
        "ext.err_max_nodes" to "Die Erweiterungsansicht hat die maximale Knotenanzahl (512) überschritten.",
        "ext.err_max_children" to "Die Erweiterungsansicht hat die maximale Kinderanzahl (128) überschritten.",
        "ext.err_unsafe_link" to "Unsicherer Link in der Erweiterungsansicht wurde blockiert.",
        "ext.err_view_generic" to "Fehler der Erweiterungsansicht",
        "ext.link_ready" to "Sicherer externer Link bereit",
        "draw.select" to "Auswählen",
        "draw.rect" to "Rechteck",
        "draw.ellipse" to "Ellipse",
        "draw.arrow" to "Pfeil",
        "draw.text" to "Text",
        "draw.redo" to "Wiederholen",
        "draw.delete_selected" to "Löschen",
        "draw.text_placeholder" to "Textanmerkung…",
        "draw.add_text" to "Text einfügen",
        "draw.swatches" to "Tintenfarben",
        "draw.import_excalidraw" to "Excalidraw importieren",
        "draw.export_excalidraw" to "v2 exportieren",
        "draw.imported_notice" to "Excalidraw-Zeichnung importiert",
        "draw.exported_notice" to "Excalidraw-v2-Snapshot exportiert",
        "draw.import_failed" to "Excalidraw-JSON konnte nicht importiert werden.",
        "draw.save_failed" to "Zeichnung konnte nicht gespeichert werden.",
        "draw.dirty" to "Ungespeicherte Zeichnung",
        "draw.elements_count" to "Elemente",
        "code.diff_heading" to "Git-Diff-Ansicht",
        "code.diff_empty" to "Kein Git-Diff geladen.",
        "code.diff_files" to "Dateien",
        "code.diff_paste_placeholder" to "Unified-Git-Diff einfügen…",
        "code.diff_load" to "Diff parsen",
        "code.diff_clear" to "Leeren",
        "pty.heading" to "Host-Terminal (PTY)",
        "pty.open" to "PTY öffnen",
        "pty.read" to "PTY lesen",
        "pty.close" to "PTY schließen",
        "pty.resize" to "Größe 100×30",
        "pty.send" to "Senden",
        "pty.input_placeholder" to "Befehl an PTY senden…",
        "pty.state_closed" to "Geschlossen",
        "pty.state_open" to "Offen",
        "pty.state_unavailable" to "Nicht verfügbar",
        "pty.state_error" to "Fehler",
        "pty.empty_output" to "Noch keine Terminalausgabe.",
        "pty.err_host_required" to "Das interaktive PTY-Terminal erfordert die verbundene Hostlaufzeit (host_pty_required).",
        "pty.err_not_open" to "Keine aktive PTY-Sitzung — öffnen Sie zuerst das Terminal.",
        "pty.err_generic" to "PTY-Sitzungsfehler",
        "pty.opened" to "PTY-Sitzung geöffnet",
        "pty.closed" to "PTY-Sitzung geschlossen",
        "pty.resized" to "PTY-Größe geändert",
        "pty.exited" to "PTY-Sitzung beendet",
        "pty.exit_code" to "Code",
        "common.app_locked" to "Brulion ist gesperrt.",
    )
}
